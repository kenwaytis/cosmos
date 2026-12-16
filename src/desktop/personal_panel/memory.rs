//! Local document manager. Only the file layer resolves paths, takes locks,
//! maintains the index and compares fingerprints. Drafts stay in this window.
use super::*;
use cosmos_agent::personal_files::{self as files, MemoryFile, MemoryList};
#[path = "memory/dialog.rs"]
mod dialog;
#[path = "memory/tree.rs"]
mod tree;
#[path = "work_context.rs"]
mod work_context;

const INDEX: &str = "MEMORY.md";
const BUILTINS: [&str; 3] = ["projects", "memory", "notes"];
#[derive(Clone)]
pub(crate) enum Operation {
    Context(work_context::Edit),
    Refresh,
    Fold(String),
    Add,
    Read(String),
    Create,
    Edit(String),
    Delete(String),
    Folder(Option<String>),
    Remove(String),
    Select(String),
    Preview(bool),
    Confirm,
    Cancel,
    Reload,
    Undo,
}
use Operation as Op;
fn action(op: Op) -> Do {
    PA(Action::Memory(op))
}
enum Form {
    Add,
    Read(MemoryFile),
    Document(Option<MemoryFile>),
    Delete(MemoryFile),
    Folder(Option<String>),
    Remove(String),
}
#[derive(Default)]
struct Feedback {
    error: String,
    conflict: Option<(MemoryFile, String)>,
}
pub(super) struct Memory {
    work: work_context::Work,
    list: Option<MemoryList>,
    folded: HashSet<String>,
    form: Option<Form>,
    query: Entity<InputState>,
    matches: HashSet<String>,
    title: Entity<InputState>,
    text: Entity<TextareaState>,
    folder: String,
    picker: Option<Bounds<Pixels>>,
    preview: bool,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    undo: Vec<String>,
    busy: bool,
    feedback: Feedback,
    notice: Option<(&'static str, std::time::Instant)>,
}
impl Memory {
    pub(super) fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        let query = cx.new(|cx| {
            InputState::new(win, cx).placeholder(tr("Search document titles or content"))
        });
        cx.subscribe(&query, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.pa_panel.memory.filter_documents(cx);
                cx.notify();
            }
        })
        .detach();
        Self {
            work: Default::default(),
            list: None,
            folded: HashSet::from(["notes".to_owned()]),
            form: None,
            query,
            matches: HashSet::new(),
            title: cx.new(|cx| InputState::new(win, cx)),
            text: cx.new(|cx| {
                TextareaState::new(win, cx)
                    .rows(9)
                    .placeholder(tr("Markdown supported…"))
            }),
            folder: String::new(),
            picker: None,
            preview: false,
            focus: cx.focus_handle(),
            previous: None,
            undo: Vec::new(),
            busy: false,
            feedback: Default::default(),
            notice: None,
        }
    }
    pub(super) fn editing(&self) -> bool {
        self.form.is_some()
    }
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.text.read(cx).is_composing()
            || self.title.read(cx).is_composing()
            || self.query.read(cx).is_composing()
    }
    fn file(&self, path: &str) -> Option<&MemoryFile> {
        self.list.as_ref()?.files.iter().find(|f| f.path == path)
    }
    fn open(&mut self, form: Form, win: &mut Window, cx: &mut Context<Desk>) {
        if self.form.is_none() {
            self.previous = win.focused(cx);
        }
        self.feedback = Feedback::default();
        self.picker = None;
        self.preview = false;
        self.notice = None;
        self.focus.focus(win, cx);
        match &form {
            Form::Document(file) => {
                let path = file.as_ref().map(|f| f.path.as_str());
                self.folder = path.map(parent).unwrap_or("projects").to_owned();
                self.title.update(cx, |q, cx| {
                    q.set_placeholder(tr("e.g. Communication preferences"), win, cx);
                    q.set_value(path.map(doc_title).unwrap_or_default().to_owned(), win, cx);
                    if file.is_none() {
                        q.focus(win, cx);
                    }
                });
                self.text.update(cx, |t, cx| {
                    t.set_placeholder(tr("Markdown supported…"), win, cx);
                    t.set_value(
                        file.as_ref().map(|f| f.text.clone()).unwrap_or_default(),
                        win,
                        cx,
                    );
                    if file.is_some() {
                        t.focus(win, cx);
                    }
                });
            }
            Form::Folder(path) => {
                let name = path
                    .as_deref()
                    .map(|p| self.folder_name(p))
                    .unwrap_or_default();
                self.title.update(cx, |q, cx| {
                    q.set_placeholder("", win, cx);
                    q.set_value(name, win, cx);
                    q.focus(win, cx);
                });
            }
            _ => {}
        }
        self.form = Some(form);
    }
    fn close(&mut self, win: &mut Window, cx: &mut Context<Desk>) {
        self.form = None;
        self.picker = None;
        self.feedback = Feedback::default();
        if let Some(focus) = self.previous.take()
            && self.focus.contains_focused(win, cx)
        {
            focus.focus(win, cx);
        }
    }
    fn folder_name(&self, path: &str) -> String {
        if let Some(name) = self.list.as_ref().and_then(|list| list.labels.get(path)) {
            return name.clone();
        }
        match path {
            "projects" => tr("Project memories"),
            "memory" => tr("Lessons learned"),
            "notes" => tr("Working notes"),
            _ => path.rsplit('/').next().unwrap_or(path),
        }
        .to_owned()
    }
    fn location(&self, path: &str) -> String {
        let (head, rest) = path.split_once('/').unwrap_or((path, ""));
        let mut name = self.folder_name(head);
        if !rest.is_empty() {
            name.push('/');
            name.push_str(rest);
        }
        name
    }
}
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}
fn doc_title(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("md"))
        .map_or(name, |(stem, _)| stem)
}
fn conflict(file: &MemoryFile) -> Option<(MemoryFile, String)> {
    let latest = files::read_memory(&file.path).ok()?;
    if latest.fingerprint == file.fingerprint {
        return None;
    }
    let diff = similar::TextDiff::configure()
        .timeout(std::time::Duration::from_millis(100))
        .diff_lines(&file.text, &latest.text)
        .unified_diff()
        .context_radius(1)
        .to_string();
    Some((latest, clip(&diff, 1400)))
}

// Capture the form before leaving the UI thread; no disk access here.
enum Change {
    Write(Option<MemoryFile>, String, String),
    Delete(MemoryFile),
    Folder(Option<String>, String),
    Remove(String),
    Undo(String),
}
impl Memory {
    fn change(&self, cx: &App) -> anyhow::Result<Change> {
        let name = self.title.read(cx).value();
        let name = name.trim();
        match &self.form {
            Some(Form::Document(file)) => {
                let text = self.text.read(cx).value().to_string();
                let old = file.as_ref().map(|f| f.path.as_str());
                let path = document_path(old, &self.folder, name, &text)?;
                anyhow::ensure!(
                    old == Some(&path) || self.file(&path).is_none(),
                    tr("This folder already has a document with that name.")
                );
                Ok(Change::Write(file.clone(), path, text))
            }
            Some(Form::Delete(file)) if file.path != INDEX => Ok(Change::Delete(file.clone())),
            Some(Form::Folder(path)) => {
                let container = path.as_deref().map(parent).unwrap_or_default();
                let duplicate = self.list.iter().flat_map(|l| &l.folders).any(|other| {
                    Some(other) != path.as_ref()
                        && parent(other) == container
                        && self.folder_name(other).eq_ignore_ascii_case(name)
                });
                anyhow::ensure!(
                    !name.is_empty()
                        && !name.contains(['/', '\\'])
                        && ![".", ".."].contains(&name)
                        && !duplicate
                        && !BUILTINS.iter().any(|p| p.eq_ignore_ascii_case(name)),
                    tr("Enter a different folder name.")
                );
                anyhow::ensure!(
                    name.chars().count() <= 45,
                    tr("Use a folder name of up to 45 characters.")
                );
                Ok(Change::Folder(path.clone(), name.to_owned()))
            }
            Some(Form::Remove(path)) if !BUILTINS.contains(&path.as_str()) => {
                Ok(Change::Remove(path.clone()))
            }
            _ => anyhow::bail!(tr("Select a memory document.")),
        }
    }
}
fn document_path(
    old: Option<&str>,
    folder: &str,
    name: &str,
    text: &str,
) -> anyhow::Result<String> {
    if old == Some(INDEX) {
        return Ok(INDEX.to_owned());
    }
    let stem = name
        .rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("md"))
        .map_or(name, |(stem, _)| stem.trim_end());
    anyhow::ensure!(
        !stem.is_empty() && !text.trim().is_empty(),
        tr("Enter a title and content.")
    );
    // Body-only edits must not change legacy names, case, or whitespace.
    if let Some(path) = old.filter(|p| doc_title(p) == name && folder == parent(p)) {
        return Ok(path.to_owned());
    }
    anyhow::ensure!(
        stem.chars().count() <= 60,
        tr("Use a title of up to 60 characters.")
    );
    files::memory_path(folder, name)
}
impl Desk {
    pub(crate) fn refresh_memory(&mut self, cx: &mut Context<Self>) {
        if self.menu == Menu::Settings(Page::Memory) {
            self.load_work(cosmos_agent::continuity::Control::Inspect, cx);
        }
        self.reload_documents(cx);
    }
    fn reload_documents(&mut self, cx: &mut Context<Self>) {
        let memory = &mut self.pa_panel.memory;
        if memory.busy || memory.editing() {
            return;
        }
        memory.busy = true;
        memory.feedback = Feedback::default();
        let job = cx
            .background_executor()
            .spawn(async { files::list_memory() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                let memory = &mut desk.pa_panel.memory;
                memory.busy = false;
                match result {
                    Ok(list) => {
                        memory.list = Some(list);
                        memory.filter_documents(cx);
                    }
                    Err(e) => memory.feedback.error = format!("{e:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn memory_action(
        &mut self,
        op: Operation,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let memory = &mut self.pa_panel.memory;
        match op {
            Op::Context(e) => {
                memory.notice = None;
                self.edit_work(e, win, cx);
            }
            Op::Fold(path) => {
                if !memory.folded.remove(&path) {
                    memory.folded.insert(path);
                }
            }
            _ if memory.busy => return,
            Op::Refresh => self.reload_documents(cx),
            Op::Cancel => {
                if memory.picker.take().is_none() {
                    memory.close(win, cx);
                    self.reload_documents(cx);
                }
            }
            Op::Select(path) => {
                memory.folder = path;
                memory.picker = None;
            }
            Op::Preview(preview) => {
                if preview {
                    memory.focus.focus(win, cx);
                } else {
                    memory.text.update(cx, |t, cx| t.focus(win, cx));
                }
                memory.preview = preview;
            }
            Op::Confirm | Op::Undo => {
                let change = if matches!(op, Op::Undo) {
                    let Some(key) = memory.undo.last() else {
                        return;
                    };
                    Change::Undo(key.clone())
                } else {
                    match memory.change(cx) {
                        Ok(c) => c,
                        Err(e) => {
                            memory.feedback.error = format!("{e:#}");
                            cx.notify();
                            return;
                        }
                    }
                };
                self.apply_document_change(change, win, cx);
            }
            _ => {
                let form = match op {
                    Op::Add => Form::Add,
                    Op::Read(ref path) | Op::Edit(ref path) | Op::Delete(ref path) => {
                        let Some(file) = memory.file(path).cloned() else {
                            return;
                        };
                        match op {
                            Op::Read(_) => Form::Read(file),
                            Op::Delete(_) => Form::Delete(file),
                            _ => Form::Document(Some(file)),
                        }
                    }
                    Op::Reload => {
                        let Some((file, _)) = memory.feedback.conflict.take() else {
                            return;
                        };
                        Form::Document(Some(file))
                    }
                    Op::Create => Form::Document(None),
                    Op::Folder(path) => Form::Folder(path),
                    Op::Remove(path) => Form::Remove(path),
                    _ => unreachable!(),
                };
                memory.open(form, win, cx);
            }
        }
        cx.notify();
    }
    fn apply_document_change(&mut self, change: Change, win: &mut Window, cx: &mut Context<Self>) {
        let memory = &mut self.pa_panel.memory;
        memory.busy = true;
        memory.feedback = Feedback::default();
        // Corrections, moves, undo and deletions invalidate stale proposals on
        // the local Host. Never retry against a newer version after a conflict.
        use cosmos_agent::continuity::Control;
        let guarded = match &change {
            Change::Delete(f) => Some(Control::DeleteMarkdown {
                path: f.path.clone(),
                fingerprint: f.fingerprint.clone(),
            }),
            Change::Write(Some(f), path, text) => Some(Control::ReplaceMarkdown {
                path: f.path.clone(),
                fingerprint: f.fingerprint.clone(),
                destination: path.clone(),
                text: text.clone(),
            }),
            Change::Undo(key) => Some(Control::UndoMarkdown { key: key.clone() }),
            _ => None,
        };
        let remote = if let Some(action) = guarded
            && !self.identity.main_id.is_empty()
        {
            let host = self.hosts[0].clone();
            let id = self.identity.main_id.clone();
            Some(self.pool.runtime.spawn(async move {
                anyhow::ensure!(host.ssh.is_empty(), "Local profile required");
                let mut c = cosmos_agent::transport::Client::connect(&host).await?;
                let r = c.call(Request::Continuity { id, action }).await?;
                anyhow::ensure!(r.error.is_empty(), "{}", r.error);
                Ok::<_, anyhow::Error>(r.text)
            }))
        } else {
            None
        };
        let undo = matches!(change, Change::Undo(_));
        let notice = match &change {
            Change::Delete(_) => Some("Deleted. Memory index updated."),
            Change::Write(..) => Some("Saved. Memory index updated."),
            Change::Undo(_) => Some("Memory change reverted"),
            _ => None,
        };
        let reveal = match &change {
            Change::Write(_, path, _) => Some(parent(path).to_owned()),
            _ => None,
        };
        let clear_query = matches!(change, Change::Write(..) | Change::Folder(..));
        let job = cx.background_executor().spawn(async move {
            let result = if let Some(job) = remote {
                job.await
                    .map_err(anyhow::Error::from)
                    .and_then(|x| x)
                    .map(|key| (!key.is_empty()).then_some(key))
            } else {
                match &change {
                    Change::Undo(key) => files::undo_memory(key).map(|()| None),
                    Change::Folder(Some(path), name) => {
                        files::rename_memory_folder(path, name).map(|()| None)
                    }
                    Change::Folder(None, name) => files::create_memory_folder(name).map(|()| None),
                    Change::Remove(path) => files::remove_memory_folder(path).map(|()| None),
                    Change::Delete(f) => files::delete_memory(&f.path, &f.fingerprint).map(Some),
                    Change::Write(Some(f), path, text) if *path != f.path => {
                        files::move_memory(&f.path, &f.fingerprint, path, text).map(Some)
                    }
                    Change::Write(original, path, text) => files::save_memory(
                        path,
                        original.as_ref().map(|f| f.fingerprint.as_str()),
                        text,
                    )
                    .map(Some),
                }
            };
            result.map_err(|e| Feedback {
                error: format!("{e:#}"),
                conflict: match &change {
                    Change::Write(Some(f), ..) | Change::Delete(f) => conflict(f),
                    _ => None,
                },
            })
        });
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await;
            let _ = cx.update(|win, cx| {
                this.update(cx, |desk, cx| {
                    let memory = &mut desk.pa_panel.memory;
                    memory.busy = false;
                    match result {
                        Ok(key) => {
                            if undo {
                                memory.undo.pop();
                            } else if let Some(key) = key {
                                memory.undo.push(key);
                            }
                            if clear_query {
                                memory.query.update(cx, |q, cx| q.set_value("", win, cx));
                            }
                            if let Some(folder) = reveal {
                                let mut path = folder.as_str();
                                while !path.is_empty() {
                                    memory.folded.remove(path);
                                    path = parent(path);
                                }
                            }
                            memory.close(win, cx);
                            if let Some(message) = notice {
                                let now = std::time::Instant::now();
                                memory.notice = Some((message, now));
                                cx.spawn(async move |desk, cx| {
                                    cx.background_executor()
                                        .timer(std::time::Duration::from_secs(3))
                                        .await;
                                    let _ = desk.update(cx, |desk, cx| {
                                        let memory = &mut desk.pa_panel.memory;
                                        if memory.notice == Some((message, now)) {
                                            memory.notice = None;
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                            }
                            desk.refresh_memory(cx);
                        }
                        Err(feedback) => memory.feedback = feedback,
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{INDEX, doc_title, document_path, parent};
    #[test]
    fn body_only_edits_never_normalize_existing_filenames() {
        for path in [
            "projects/my folder/A Z.MD",
            "notes/old.md.md",
            "memory/提问.md",
        ] {
            assert_eq!(
                document_path(Some(path), parent(path), doc_title(path), "revision").unwrap(),
                path
            );
        }
        assert_eq!(
            document_path(Some(INDEX), "notes", "renamed", "").unwrap(),
            INDEX
        );
    }
    #[test]
    fn creating_or_moving_uses_a_title_not_a_user_supplied_path() {
        assert_eq!(
            document_path(None, "projects", "road/map 1.md", "text").unwrap(),
            "projects/road_map-1.md"
        );
        assert_eq!(
            document_path(Some("projects/road.md"), "notes/sub", "road", "text").unwrap(),
            "notes/sub/road.md"
        );
        assert!(document_path(None, "notes", ".md", "text").is_err());
        assert!(document_path(None, "notes", "valid", "   ").is_err());
        assert!(document_path(None, "../invalid", "name", "text").is_err());
    }
}
