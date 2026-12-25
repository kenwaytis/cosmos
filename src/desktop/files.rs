//! Local path grants. Never open paths from history, clipboard text or a remote host.
use super::*;
use crate::media::Source;
use FileLabel as F;
use cosmos_agent::attachments::select;
use gpui_kit_assets::IconName as I;
use std::path::{Path, PathBuf};
use view::{col, label, row};

type Key = (usize, String);
pub(super) type Failure = (String, FileLabel);
pub(super) type Batch = Vec<Result<Attachment, Failure>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FileLabel {
    Missing,
    Changed,
    Unsupported,
    Limit,
    Reselect,
}
impl FileLabel {
    fn text(self) -> &'static str {
        tr(match self {
            Self::Missing => "Missing or inaccessible",
            Self::Changed => "Changed · select again",
            Self::Unsupported => "Unsupported file or path",
            Self::Limit => "Attachment count or metadata limit",
            Self::Reselect => "Remote reference · select the original again",
        })
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Remove(String),
    Target(String, String),
    Options(String),
    Dismiss(usize),
}

fn toggle_target(targets: &mut Vec<String>, target: String) {
    if target.is_empty() {
        targets.clear();
        return;
    }
    if targets.contains(&target) {
        targets.retain(|t| t != &target);
        return;
    }
    // A narrower choice must actually narrow an existing Host-wide grant.
    if let Some((host, _)) = target.split_once('/') {
        targets.retain(|t| t != host);
    } else {
        targets.retain(|t| !t.split_once('/').is_some_and(|(host, _)| host == target));
    }
    targets.push(target);
}

fn reason(e: anyhow::Error) -> FileLabel {
    if e.downcast_ref::<std::io::Error>().is_some() {
        F::Missing
    } else {
        F::Unsupported
    }
}
pub(super) fn register(paths: Vec<PathBuf>) -> Batch {
    paths.into_iter().map(register_one).collect()
}
pub(super) fn register_one(p: PathBuf) -> Result<Attachment, Failure> {
    select(&p).map_err(|e| {
        (
            p.file_name()
                .unwrap_or(p.as_os_str())
                .to_string_lossy()
                .into_owned(),
            reason(e),
        )
    })
}
pub(super) fn check(a: Attachment) -> Result<Attachment, Failure> {
    if a.source != "local" || a.path.is_empty() {
        return Err((a.name, F::Reselect));
    }
    match select(Path::new(&a.path)) {
        Ok(now)
            if now.identity == a.identity
                && now.modified == a.modified
                && now.size == a.size
                && now.name == a.name
                && now.kind == a.kind =>
        {
            Ok(a)
        }
        Ok(_) => Err((a.name, F::Changed)),
        Err(e) => Err((a.name, reason(e))),
    }
}

// The envelope is bounded, not the original files. Skip oversized metadata
// independently so a later short reference can still fit.
pub(super) fn merge(saved: &mut Vec<Attachment>, batch: Batch) -> Vec<Failure> {
    let mut failures = Vec::new();
    for entry in batch {
        match entry {
            Err(e) => failures.push(e),
            Ok(a) => {
                if saved.iter().any(|old| old.id == a.id) {
                    continue;
                }
                saved.push(a);
                if saved.len() > 64 || serde_json::to_vec(&*saved).map_or(true, |b| b.len() > 65536)
                {
                    failures.push((saved.pop().unwrap().name, F::Limit));
                }
            }
        }
    }
    failures
}
impl Desk {
    // A remote reply is never a local selection, even if it claims to be one.
    pub(super) fn recalled_files(
        &mut self,
        key: &Key,
        mut files: Vec<Attachment>,
    ) -> Vec<Attachment> {
        let local = key.0 == 0 && self.hosts[0].ssh.is_empty();
        files.retain(|a| {
            if local && a.source == "local" && !a.path.is_empty() {
                return true;
            }
            self.attachments
                .failures
                .entry(key.clone())
                .or_default()
                .push((a.name.clone(), F::Reselect));
            false
        });
        files
    }
    pub(super) fn accepts_files(&self) -> bool {
        !self.sending() && self.current().is_some()
    }
    pub(super) fn files(&self) -> &[Attachment] {
        self.blank()
            .map(|d| &d.files)
            .or_else(|| self.attachments.files.get(&(self.host, self.id.clone())))
            .map_or(&[], Vec::as_slice)
    }
    pub(super) fn append_files(&mut self, key: &Key, batch: Batch, cx: &mut Context<Self>) {
        let errors = if let Some(d) = self
            .blanks
            .get_mut(&key.1)
            .filter(|d| d.on(&self.hosts[key.0]))
        {
            if d.sending {
                return;
            }
            let errors = merge(&mut d.files, batch);
            self.persist_blanks();
            errors
        } else {
            let errors = merge(
                self.attachments.files.entry(key.clone()).or_default(),
                batch,
            );
            if self.host == key.0 && self.id == key.1 {
                self.capture_reply(cx);
            }
            errors
        };
        if !errors.is_empty() {
            self.attachments
                .failures
                .entry(key.clone())
                .or_default()
                .extend(errors);
        }
    }
    pub(super) fn file_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.sending() {
            return;
        }
        let key = (self.host, self.id.clone());
        if let Action::Dismiss(i) = action {
            if let Some(errors) = self.attachments.failures.get_mut(&key)
                && i < errors.len()
            {
                errors.remove(i);
            }
            cx.notify();
            return;
        }
        if let Action::Options(id) = action {
            self.attachments.options =
                (self.attachments.options.as_ref() != Some(&id)).then_some(id);
            cx.notify();
            return;
        }
        let blank = self.blank().is_some();
        let saved = if blank {
            &mut self.blanks.get_mut(&self.id).unwrap().files
        } else {
            self.attachments.files.entry(key).or_default()
        };
        match action {
            Action::Remove(id) => saved.retain(|a| a.id != id),
            Action::Target(id, target) => {
                if let Some(a) = saved.iter_mut().find(|a| a.id == id) {
                    toggle_target(&mut a.targets, target);
                }
            }
            _ => return,
        }
        if blank {
            self.persist_blanks();
        } else {
            self.capture_reply(cx);
        }
        cx.notify();
    }
    // Preflight on a worker. Never send an editor that changed while waiting.
    pub(super) fn prepare_files(
        &mut self,
        mode: &'static str,
        message: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if mode == "shell" {
            self.error = tr("Shell commands cannot include file references").into();
            cx.notify();
            return;
        }
        let key = (self.host, self.id.clone());
        let branch = self.current().map(|s| s.branch);
        let text = self.editor.read(cx).value();
        let discussion = self.discussing();
        let images = self.attachments.revision;
        let count = self.attached().len();
        let original = self.files().to_vec();
        let files = original.clone();
        let generation = self.attachments.start_check(&key);
        cx.notify();
        cx.spawn_in(win, async move |this, cx| {
            let batch = cx
                .background_executor()
                .spawn(async move { files.into_iter().map(check).collect::<Batch>() })
                .await;
            let _ = cx.update(|win, cx| {
                this.update(cx, |d, cx| {
                    if !d.attachments.finish_check(&key, generation) {
                        return;
                    }
                    cx.notify();
                    if d.host != key.0
                        || d.id != key.1
                        || d.current().map(|s| s.branch) != branch
                        || d.files() != original
                        || d.discussing() != discussion
                        || d.attachments.revision != images
                        || d.attached().len() != count
                        || d.sending()
                        || d.editor.read(cx).value() != text
                        || d.attaching()
                        || d.menu != Menu::Closed
                    {
                        return;
                    }
                    let mut valid = vec![];
                    let errors = merge(&mut valid, batch);
                    if !errors.is_empty() {
                        d.attachments
                            .failures
                            .entry(key.clone())
                            .or_default()
                            .extend(errors);
                        if d.blank().is_some() {
                            d.blanks.get_mut(&d.id).unwrap().files = valid;
                            d.persist_blanks();
                        } else {
                            d.attachments.files.insert(key, valid);
                            d.capture_reply(cx);
                        }
                    }
                    if !d.files().is_empty() {
                        d.submit_editor(mode, message, win, cx);
                    }
                })
            });
        })
        .detach();
    }
}
fn previewable(a: &Attachment) -> bool {
    a.source == "local" && matches!(a.kind.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")
}
fn attachment_size(a: &Attachment) -> String {
    match a.size {
        0..1024 => format!("{} B", a.size),
        1024..1048576 => format!("{:.1} KiB", a.size as f64 / 1024.),
        _ => format!("{:.1} MiB", a.size as f64 / 1048576.),
    }
}
fn summary(a: &Attachment) -> String {
    let kind = if a.kind.is_empty() { "—" } else { &a.kind };
    let size = attachment_size(a);
    format!("{kind} · {size} · {}", tr("Original reference"))
}
impl Desk {
    fn source_status(&self, a: &Attachment) -> String {
        let source = if a.source.starts_with("delegated:") {
            tr("Delegated reference")
        } else if a.source == "remote" {
            tr("Remote reference")
        } else {
            &self.hosts[self.host].name
        };
        let status = if !self.machines[self.host].online {
            format!(" · {}", tr("Offline"))
        } else {
            String::new()
        };
        format!("{}: {}{}", tr("Source"), source, status)
    }
    fn image_tile(&self, src: Source, id: String, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let muted = p.foreground.muted;
        div()
            .group("image-tile")
            .relative()
            .flex_shrink_0()
            .size(px(80.))
            .rounded_lg()
            .overflow_hidden()
            .bg(p.surface.input)
            .child(
                img(Self::picture(Some(src.clone()), cx.weak_entity()))
                    .id(id)
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .cursor_pointer()
                    .with_loading(move || label(tr("Image"), muted).into_any_element())
                    .with_fallback(move || {
                        label(tr("Invalid or oversized image"), muted).into_any_element()
                    })
                    .on_click(cx.listener(move |d, _, _, cx| d.zoom(&src, cx))),
            )
    }
    fn draft_tile(
        &self,
        src: Source,
        index: usize,
        file: Option<&Attachment>,
        cx: &Context<Self>,
    ) -> Div {
        let control = |id, icon, action| {
            self.button(id, icon, "", action, cx)
                .absolute()
                .top_0()
                .size(px(24.))
                .px_0()
                .bg(cx.ink().surface.canvas)
                .rounded_full()
                .invisible()
                .group_hover("image-tile", |d| d.visible())
        };
        let mut tile = self.image_tile(src, format!("draft-image-{index}"), cx);
        let remove = if let Some(a) = file {
            if self.personal() {
                tile = tile.child(
                    control(
                        ("authorize-image", index),
                        I::SlidersHorizontal,
                        Do::File(Action::Options(a.id.clone())),
                    )
                    .left_0(),
                );
            }
            Do::File(Action::Remove(a.id.clone()))
        } else {
            Do::RemoveImage(index)
        };
        tile.child(control(("remove-image", index), I::X, remove).right_0())
    }
    pub(super) fn attachments(&self, mut item: Div, e: &Entry, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let mut strip = row()
            .id(format!("history-images-{}", e.id))
            .max_w_full()
            .gap_2()
            .overflow_x_scroll();
        let n = e.data["images"].as_array().map_or(0, Vec::len);
        let mut has_images = n > 0;
        for index in 0..n {
            let src = Source::Host(
                self.host,
                self.id.clone(),
                cosmos_agent::ImageRef::Attachment { node: e.id, index },
            );
            strip = strip.child(self.image_tile(src, format!("attachment-{}-{index}", e.id), cx));
        }
        for (index, value) in e.data["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Ok(a) = serde_json::from_value::<Attachment>(value.clone()) else {
                item = item.child(label(tr("Unsupported file or path"), p.status.warning));
                continue;
            };
            if e.kind == "user" && previewable(&a) {
                let src = Source::Host(
                    self.host,
                    self.id.clone(),
                    cosmos_agent::ImageRef::FilePreview { node: e.id, index },
                );
                strip = strip.child(self.image_tile(
                    src,
                    format!("history-image-{}-{index}", e.id),
                    cx,
                ));
                has_images = true;
                continue;
            }
            let scope = if a.targets.is_empty() {
                tr("This session only").to_owned()
            } else {
                a.targets.join(", ")
            };
            if e.kind == "user" {
                let tip = format!(
                    "{}\n{}\n{} · {}",
                    timeline::single_line(&a.name),
                    summary(&a),
                    self.source_status(&a),
                    scope
                );
                item = item.child(
                    row()
                        .id(format!("history-file-{}-{index}", e.id))
                        .min_w_0()
                        .gap_2()
                        .text_color(p.accent.text)
                        .child(view::glyph(I::FileText, 14.))
                        .child(
                            label(timeline::single_line(&a.name), p.accent.text)
                                .min_w_0()
                                .truncate(),
                        )
                        .child(label(attachment_size(&a), p.foreground.muted).flex_shrink_0())
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                        }),
                );
                continue;
            }
            item = item.child(
                col()
                    .min_w_0()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border.default)
                    .bg(p.surface.input)
                    .child(label(timeline::single_line(&a.name), p.foreground.primary).truncate())
                    .child(label(summary(&a), p.foreground.secondary))
                    .child(label(
                        format!("{} · {}", self.source_status(&a), scope),
                        p.foreground.muted,
                    )),
            );
        }
        item.when(has_images, |d| d.child(strip))
    }
    fn target_choices(&self, i: usize, a: &Attachment, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let choice = |target: String, title: String| {
            let selected = if target.is_empty() {
                a.targets.is_empty()
            } else {
                a.targets.contains(&target)
            };
            self.button(
                format!("grant-{i}-{target}"),
                if selected { I::Check } else { I::Plus },
                "",
                Do::File(Action::Target(a.id.clone(), target)),
                cx,
            )
            .child(title)
            .when(selected, |d| {
                d.bg(p.accent.subtle).text_color(p.accent.text)
            })
        };
        let mut hosts = row()
            .id(("grant-host", i))
            .gap_1()
            .overflow_x_scroll()
            .child(choice(String::new(), tr("This session only").into()))
            .child(
                label(tr("Delegate to all sessions on:"), p.foreground.secondary).flex_shrink_0(),
            );
        let mut sessions = row()
            .id(("grant-session", i))
            .gap_1()
            .overflow_x_scroll()
            .child(label(tr("Specific project sessions"), p.foreground.secondary).flex_shrink_0());
        let mut any = false;
        for (j, h) in self.hosts.iter().enumerate() {
            let name = if j == 0 { "local" } else { &h.name };
            let status = if self.machines[j].online {
                String::new()
            } else {
                format!(" · {}", tr("Offline"))
            };
            hosts = hosts.child(choice(name.into(), format!("{name}{status}")));
            for session in self.machines[j]
                .data
                .sessions
                .iter()
                .filter(|s| !s.personal)
            {
                any = true;
                let target = format!("{name}/{}", session.id);
                sessions = sessions.child(choice(
                    target.clone(),
                    format!(
                        "{target} · {}{status}",
                        clip(&timeline::single_line(&session.title), 36)
                    ),
                ));
            }
        }
        col().child(hosts).when(any, |d| d.child(sessions))
    }
    pub(super) fn file_strip(&self, area: Div, cx: &Context<Self>) -> Div {
        let files = self.files();
        let errors = self
            .attachments
            .failures
            .get(&(self.host, self.id.clone()))
            .map_or(&[][..], Vec::as_slice);
        if files.is_empty() && errors.is_empty() && self.attached().is_empty() {
            return area;
        }
        let p = cx.ink();
        let mut list = col()
            .id("draft-files")
            .w_full()
            .gap_1()
            .max_h(px(152.))
            .overflow_y_scroll();
        for (i, (name, why)) in errors.iter().enumerate() {
            list = list.child(
                row()
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        label(timeline::single_line(name), p.foreground.primary)
                            .flex_1()
                            .truncate(),
                    )
                    .child(label(
                        format!("{} · {}", tr("Not attached"), why.text()),
                        p.status.error,
                    ))
                    .child(self.button(("skip", i), I::X, "", Do::File(Action::Dismiss(i)), cx)),
            );
        }
        let mut strip = row()
            .id("draft-images")
            .w_full()
            .gap_2()
            .overflow_x_scroll();
        let mut count = self.attached().len();
        for index in 0..count {
            let src = Source::Draft(self.host, self.id.clone(), self.attachments.revision, index);
            strip = strip.child(self.draft_tile(src, index, None, cx));
        }
        let mut has_rows = !errors.is_empty();
        for (i, a) in files.iter().enumerate() {
            if previewable(a) {
                strip = strip.child(self.draft_tile(
                    Source::File(Box::new(a.clone())),
                    count,
                    Some(a),
                    cx,
                ));
                count += 1;
                if self.personal() && self.attachments.options.as_ref() == Some(&a.id) {
                    list = list.child(self.target_choices(i, a, cx));
                    has_rows = true;
                }
                continue;
            }
            has_rows = true;
            let mut targets = row().id(("grant", i)).gap_1().overflow_x_scroll();
            let scope = if a.targets.is_empty() {
                tr("This session only").into()
            } else {
                a.targets.join(", ")
            };
            targets = targets.child(label(scope, p.foreground.secondary).flex_shrink_0());
            if self.personal() {
                targets = targets.child(self.button(
                    ("authorize", i),
                    I::SlidersHorizontal,
                    "Delegation access",
                    Do::File(Action::Options(a.id.clone())),
                    cx,
                ));
            }
            list = list.child(
                col()
                    .flex_shrink_0()
                    .bg(p.surface.subtle)
                    .rounded_md()
                    .px_2()
                    .child(
                        row()
                            .gap_2()
                            .child(
                                label(timeline::single_line(&a.name), p.foreground.primary)
                                    .flex_1()
                                    .truncate(),
                            )
                            .child(label(summary(a), p.foreground.secondary))
                            .child(self.button(
                                ("rm-file", i),
                                I::X,
                                "",
                                Do::File(Action::Remove(a.id.clone())),
                                cx,
                            )),
                    )
                    .child(targets)
                    .when(
                        self.personal() && self.attachments.options.as_ref() == Some(&a.id),
                        |d| d.child(self.target_choices(i, a, cx)),
                    ),
            );
        }
        area.when(
            !files.is_empty() && !self.hosts[self.host].ssh.is_empty(),
            |d| {
                let offline = if self.machines[self.host].online {
                    String::new()
                } else {
                    format!(" · {}", tr("Offline"))
                };
                d.child(label(
                    format!(
                        "{}{} · {}",
                        self.hosts[self.host].name,
                        offline,
                        tr("Remote Host reads excerpts through this device. Keep it online.")
                    ),
                    p.status.warning,
                ))
            },
        )
        .when(count > 0, |d| d.child(strip))
        .when(has_rows, |d| d.child(list))
    }
}

#[cfg(test)]
mod tests {
    use super::{F, check, merge, register, select, toggle_target};
    use std::fs;

    #[test]
    fn narrower_consent_revokes_the_host_wildcard() {
        let mut targets = vec!["local".into(), "box".into()];
        toggle_target(&mut targets, "box/a".into());
        toggle_target(&mut targets, "box/b".into());
        assert_eq!(targets, ["local", "box/a", "box/b"]);
        toggle_target(&mut targets, "box".into());
        assert_eq!(targets, ["local", "box"]);
        toggle_target(&mut targets, String::new());
        assert!(targets.is_empty());
    }

    #[test]
    fn mixed_selection_keeps_order_and_only_reference_metadata() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let first = tmp.path().join("甲.PnG");
        let last = tmp.path().join("huge.unknown");
        fs::write(&first, b"must-not-appear-in-drafts")?;
        fs::File::create(&last)?.set_len(26 * 1024 * 1024)?;
        let mut saved = vec![];
        let errors = merge(
            &mut saved,
            register(vec![
                first.clone(),
                tmp.path().join("missing"),
                tmp.path().to_owned(),
                last,
            ]),
        );
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0], ("missing".to_owned(), F::Missing));
        assert_eq!(errors[1].1, F::Unsupported);
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].kind, "png");
        assert_eq!(saved[1].size, 26 * 1024 * 1024);
        assert!(saved.iter().all(|a| a.targets.is_empty()));
        let json = serde_json::to_string(&saved)?;
        assert!(!json.contains("must-not-appear-in-drafts") && !json.contains("base64"));
        fs::write(&first, b"changed")?;
        let mut checked = vec![];
        let errors = merge(&mut checked, saved.into_iter().map(check).collect());
        assert_eq!(errors, [("甲.PnG".to_owned(), F::Changed)]);
        assert_eq!(checked[0].name, "huge.unknown");
        Ok(())
    }
    #[test]
    fn foreign_grants_are_never_reopened_and_metadata_limits_are_per_item() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("doc");
        fs::write(&path, b"synthetic")?;
        let mut a = select(&path)?;
        a.source = "remote".into();
        assert_eq!(check(a).unwrap_err().1, F::Reselect);
        let mut excessive = select(&path)?;
        excessive.targets.push("a".repeat(65536));
        let mut saved = vec![];
        let valid = select(&path)?;
        let failures = merge(
            &mut saved,
            vec![Ok(excessive), Ok(valid.clone()), Ok(valid.clone())],
        );
        assert_eq!(failures, [("doc".to_owned(), F::Limit)]);
        assert_eq!(saved, [valid]);
        Ok(())
    }
}
