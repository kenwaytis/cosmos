use super::*;
use anyhow::{Context as _, Result, ensure};
use std::{collections::VecDeque, path::PathBuf};

type Key = (usize, String);
const INVALID: &str = "Invalid or oversized image";

pub(super) enum Input {
    Paths(Vec<PathBuf>),
    Bytes(Vec<u8>),
}

impl Input {
    fn load(self) -> Loaded {
        match self {
            Self::Paths(paths) => Loaded::Files(files::register(paths)),
            Self::Bytes(bytes) => Loaded::Image(clipboard_url(bytes)),
        }
    }
}
enum Loaded {
    Files(files::Batch),
    Image(Result<String>),
}

fn clipboard_url(bytes: Vec<u8>) -> Result<String> {
    if let Some(url) = cosmos_agent::image_data_url(&bytes)? {
        return Ok(url);
    }
    // Some native clipboards provide only a bitmap or TIFF, not PNG.
    use image::{ImageFormat, ImageReader};
    use std::io::Cursor;
    let reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    ensure!(
        matches!(reader.format(), Some(ImageFormat::Bmp | ImageFormat::Tiff)),
        INVALID
    );
    let (w, h) = reader.into_dimensions()?;
    ensure!(
        u64::from(w) * u64::from(h) <= 24_000_000 && w.max(h) <= 16384,
        INVALID
    );
    let mut png = Cursor::new(Vec::new());
    image::load_from_memory(&bytes)?.write_to(&mut png, ImageFormat::Png)?;
    cosmos_agent::image_data_url(png.get_ref())?.context(INVALID)
}

fn clipboard_input(
    item: Option<ClipboardItem>,
    native_files: impl FnOnce() -> Option<Vec<PathBuf>>,
) -> Option<Input> {
    let entries = item.map(|i| i.entries).unwrap_or_default();
    let mut paths = Vec::new();
    for entry in &entries {
        if let ClipboardEntry::ExternalPaths(files) = entry {
            paths.extend_from_slice(files.paths());
        }
    }
    if !paths.is_empty() {
        return Some(Input::Paths(paths));
    }
    // GPUI may expose just the text representation (or nothing) for a file
    // selection. Only trust native file lists, never open pasted text as paths.
    let may_be_files = entries.iter().all(|entry| {
        let ClipboardEntry::String(s) = entry else {
            return false;
        };
        let line = s.text.lines().next().unwrap_or_default();
        line.starts_with('/')
            || line.starts_with("file://")
            || matches!(line, "copy" | "cut")
            || (!line.contains("://") && std::path::Path::new(line).extension().is_some())
    });
    if may_be_files && let Some(paths) = native_files().filter(|p| !p.is_empty()) {
        return Some(Input::Paths(paths));
    }
    entries.into_iter().find_map(|e| match e {
        ClipboardEntry::Image(image) => Some(Input::Bytes(image.bytes)),
        _ => None,
    })
}

#[derive(Default)]
pub(super) struct Attachments {
    pub files: HashMap<Key, Vec<Attachment>>,
    pub failures: HashMap<Key, Vec<files::Failure>>,
    checking: HashSet<Key>,
    // A key can be reused by another branch or a recreated session.
    generations: HashMap<Key, u64>,
    next_generation: u64,
    pub options: Option<String>,
    // Keep insertion order even when a second paste is much smaller.
    pending: HashMap<Key, VecDeque<Input>>,
    // Draft previews use indices as keys. Invalidate when indices can be reused.
    pub revision: u64,
}

impl Attachments {
    pub(super) fn generation(&mut self, key: &Key) -> u64 {
        *self.generations.entry(key.clone()).or_insert_with(|| {
            self.next_generation += 1;
            self.next_generation
        })
    }

    pub(super) fn owns(&self, key: &Key, generation: u64) -> bool {
        self.generations.get(key) == Some(&generation)
    }

    fn cancel(&mut self, key: &Key) {
        self.generations.remove(key);
        self.pending.remove(key);
        self.checking.remove(key);
    }

    pub(super) fn forget(&mut self, key: &Key) {
        self.cancel(key);
        self.files.remove(key);
        self.failures.remove(key);
    }

    pub(super) fn sync_sessions(&mut self, host: usize, old: &[Session], new: &[Session]) {
        // Check background composers too: switching away and back must not
        // revive a picker or a conversion from an earlier branch.
        let stale: Vec<_> = self
            .generations
            .keys()
            .filter(|(n, id)| {
                *n == host
                    && old.iter().find(|s| s.id == *id).is_some_and(|old| {
                        new.iter()
                            .find(|s| s.id == *id)
                            .is_none_or(|new| host == 0 && old.personal && new.branch != old.branch)
                    })
            })
            .cloned()
            .collect();
        for key in stale {
            self.cancel(&key);
        }
    }

    pub(super) fn start_check(&mut self, key: &Key) -> u64 {
        self.checking.insert(key.clone());
        self.generation(key)
    }

    pub(super) fn finish_check(&mut self, key: &Key, generation: u64) -> bool {
        self.owns(key, generation) && self.checking.remove(key)
    }

    fn finish_load(&mut self, key: &Key, generation: u64) -> Option<Option<Input>> {
        if !self.owns(key, generation) {
            return None;
        }
        let next = self.pending.get_mut(key)?.pop_front();
        if next.is_none() {
            self.pending.remove(key);
        }
        Some(next)
    }
}

impl Desk {
    pub(super) fn attached(&self) -> &[String] {
        self.blank()
            .map(|d| &d.images)
            .or_else(|| self.images.get(&(self.host, self.id.clone())))
            .map_or(&[], Vec::as_slice)
    }
    pub(super) fn attaching(&self) -> bool {
        self.attachments
            .checking
            .contains(&(self.host, self.id.clone()))
            || self
                .attachments
                .pending
                .contains_key(&(self.host, self.id.clone()))
    }
    pub(super) fn accepts_images(&self) -> bool {
        !self.sending()
            && self
                .current()
                .is_some_and(|s| self.data().agent(&s.model).is_none_or(|a| a.id == "cell"))
    }
    pub(super) fn paste_image(
        &mut self,
        _: &gpui_component::input::Paste,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.accepts_files() || self.menu != Menu::Closed || self.media.zoom.is_some() {
            return;
        }
        if let Some(input) = clipboard_input(cx.read_from_clipboard(), || {
            #[cfg(target_os = "linux")]
            {
                arboard::Clipboard::new().ok()?.get().file_list().ok()
            }
            #[cfg(not(target_os = "linux"))]
            {
                None
            }
        }) {
            if matches!(input, Input::Bytes(_)) && !self.accepts_images() {
                return;
            }
            cx.stop_propagation();
            self.attach((self.host, self.id.clone()), input, cx);
        }
    }
    fn accepts_attachment_target(&self, key: &Key) -> bool {
        self.blanks
            .find(&key.1)
            .filter(|d| d.on(&self.hosts[key.0]))
            .map_or_else(
                || {
                    self.machines[key.0]
                        .data
                        .sessions
                        .iter()
                        .any(|s| s.id == key.1)
                },
                |d| !d.sending,
            )
    }

    pub(super) fn finish_picker(
        &mut self,
        key: Key,
        generation: u64,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.attachments.owns(&key, generation) {
            self.attach(key, Input::Paths(paths), cx);
        }
    }

    pub(super) fn attach(&mut self, key: Key, input: Input, cx: &mut Context<Self>) {
        if !self.accepts_attachment_target(&key) || matches!(&input,Input::Paths(v) if v.is_empty())
        {
            return;
        }
        if self.recalling.contains(&key) {
            self.error = tr("Recall in progress").into();
            cx.notify();
            return;
        }
        let pending = &mut self.attachments.pending;
        if matches!(input, Input::Bytes(_))
            && pending
                .get(&key)
                .into_iter()
                .flatten()
                .filter(|i| matches!(i, Input::Bytes(_)))
                .count()
                >= 8
        {
            self.error = tr(INVALID).into();
            cx.notify();
            return;
        }
        if let Some(queue) = pending.get_mut(&key) {
            queue.push_back(input);
            return;
        }
        pending.insert(key.clone(), VecDeque::new());
        let generation = self.attachments.generation(&key);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut input = input;
            loop {
                let result = cx
                    .background_executor()
                    .spawn(async move { input.load() })
                    .await;
                let Ok(Some(next)) = this.update(cx, |desk, cx| {
                    let next = desk.attachments.finish_load(&key, generation)?;
                    if !desk.accepts_attachment_target(&key) {
                        desk.attachments.cancel(&key);
                        cx.notify();
                        return None;
                    }
                    match result {
                        Loaded::Files(batch) => desk.append_files(&key, batch, cx),
                        Loaded::Image(url) => {
                            if let Err(e) = url.and_then(|url| desk.append_images(&key, vec![url]))
                            {
                                desk.error = diagnostic(&e.to_string());
                            }
                        }
                    }
                    cx.notify();
                    next
                }) else {
                    break;
                };
                input = next;
            }
        })
        .detach();
    }
    fn append_images(&mut self, key: &Key, urls: Vec<String>) -> Result<()> {
        ensure!(!self.recalling.contains(key), "Recall in progress");
        let blank = self
            .blanks
            .get_mut(&key.1)
            .filter(|d| d.on(&self.hosts[key.0]));
        let project = blank.is_some();
        let saved = match blank {
            Some(d) if d.sending => return Ok(()),
            Some(d) => &mut d.images,
            None => self.images.entry(key.clone()).or_default(),
        };
        append_checked(saved, urls)?;
        if project {
            self.persist_blanks();
        }
        Ok(())
    }
    pub(super) fn remove_image(&mut self, index: usize) {
        if self.sending() || index >= self.attached().len() {
            return;
        }
        self.attachments.revision += 1;
        if let Some(d) = self
            .blanks
            .get_mut(&self.id)
            .filter(|d| d.on(&self.hosts[self.host]))
        {
            d.images.remove(index);
            self.persist_blanks();
        } else if let Some(saved) = self.images.get_mut(&(self.host, self.id.clone())) {
            saved.remove(index);
        }
    }
}

fn append_checked(saved: &mut Vec<String>, urls: Vec<String>) -> Result<()> {
    ensure!(
        saved.len() + urls.len() <= 8
            && saved.iter().chain(&urls).map(String::len).sum::<usize>() <= 24 * 1024 * 1024,
        INVALID
    );
    saved.extend(urls);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Attachments, Input, Session, append_checked, clipboard_input, clipboard_url};
    use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat};
    use std::{io::Cursor, path::PathBuf};
    const PNG: &[u8] = include_bytes!("../../assets/cosmos.png");

    #[test]
    fn late_conversion_cannot_drain_replacement_queue_after_branch_switch() {
        let mut state = Attachments::default();
        let session = |branch| Session {
            id: "personal".into(),
            personal: true,
            branch,
            ..Default::default()
        };
        let key = (0, "personal".into());
        let old = state.generation(&key);
        state
            .pending
            .insert(key.clone(), [Input::Bytes(vec![1])].into());
        state.sync_sessions(0, &[session(1)], &[session(2)]);
        state.sync_sessions(0, &[session(2)], &[session(1)]);

        let current = state.generation(&key);
        state
            .pending
            .insert(key.clone(), [Input::Bytes(vec![2])].into());
        assert!(
            !state.owns(&key, old),
            "old picker must not attach even after returning"
        );
        assert!(state.finish_load(&key, old).is_none());
        assert!(
            matches!(state.finish_load(&key, current), Some(Some(Input::Bytes(bytes))) if bytes == [2])
        );
        assert!(matches!(state.finish_load(&key, current), Some(None)));
    }

    #[test]
    fn deleting_session_revokes_picker_and_preflight_without_touching_other_hosts() {
        let mut state = Attachments::default();
        let key = (0, "same-id".into());
        let other = (1, "same-id".into());
        let old = state.start_check(&key);
        let other_generation = state.start_check(&other);
        state.forget(&key);
        let current = state.start_check(&key);
        assert!(!state.owns(&key, old));
        assert!(!state.finish_check(&key, old));
        assert!(state.finish_check(&key, current));
        assert!(state.finish_check(&other, other_generation));

        state.sync_sessions(
            0,
            &[Session {
                id: key.1.clone(),
                ..Default::default()
            }],
            &[],
        );
        assert!(
            !state.owns(&key, current),
            "deletion from another client revokes the picker too"
        );
        assert!(state.owns(&other, other_generation));
    }

    #[test]
    fn paste_prefers_native_images_and_leaves_text_alone() {
        for text in [
            "hello",
            "https://example.org/image.png",
            "/tmp/image.jpg",
            "file:///tmp/image.png",
        ] {
            assert!(
                clipboard_input(Some(ClipboardItem::new_string(text.into())), || None).is_none()
            );
        }
        let mut item = ClipboardItem::new_string("alternative text".into());
        item.entries.push(ClipboardEntry::Image(Image::from_bytes(
            ImageFormat::Png,
            PNG.to_vec(),
        )));
        let input = clipboard_input(Some(item), || panic!()).unwrap();
        let super::Loaded::Image(url) = input.load() else {
            panic!()
        };
        assert_eq!(
            url.unwrap(),
            cosmos_agent::image_data_url(PNG).unwrap().unwrap()
        );
    }

    #[test]
    fn file_lists_keep_order_and_do_not_duplicate_text_or_bitmap() {
        let files = vec![PathBuf::from("b.png"), PathBuf::from("a.jpg")];
        let mut item = ClipboardItem::new_string("b.png\na.jpg".into());
        item.entries
            .push(ClipboardEntry::ExternalPaths(ExternalPaths(
                files.clone().into(),
            )));
        item.entries.push(ClipboardEntry::Image(Image::empty()));
        for input in [
            clipboard_input(Some(item), || panic!()),
            clipboard_input(None, || Some(files.clone())),
        ] {
            assert!(matches!(input,Some(Input::Paths(paths)) if paths==files));
        }
    }

    #[test]
    fn native_bitmaps_are_converted_to_png_and_bad_data_is_rejected() {
        for format in [image::ImageFormat::Bmp, image::ImageFormat::Tiff] {
            let mut buf = Cursor::new(vec![]);
            image::DynamicImage::new_rgba8(3, 2)
                .write_to(&mut buf, format)
                .unwrap();
            assert!(
                clipboard_url(buf.into_inner())
                    .unwrap()
                    .starts_with("data:image/png;base64,")
            );
        }
        assert!(clipboard_url(vec![0; 30]).is_err());
        let mut large = PNG.to_vec();
        large.resize(8 * 1024 * 1024 + 1, 0);
        assert!(clipboard_url(large).is_err());
    }

    #[test]
    fn rejected_batches_do_not_change_the_draft() {
        let mut saved = vec![String::from("existing"); 7];
        assert!(append_checked(&mut saved, vec![String::new(); 2]).is_err());
        assert_eq!(saved.len(), 7);
        assert!(append_checked(&mut saved, vec!["x".repeat(24 * 1024 * 1024)]).is_err());
        assert_eq!(saved.len(), 7);
        append_checked(&mut saved, vec!["last".into()]).unwrap();
        assert_eq!(saved[7], "last");
    }
}
