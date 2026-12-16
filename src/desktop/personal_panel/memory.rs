//! The UI holds a copy of the document being edited. The file layer owns all
//! path validation, snapshot locking, compare-and-swap and undo semantics.
use super::*;
#[path = "work_context.rs"]
mod work_context;
use cosmos_agent::personal_files::{self as files, MemoryFile, MemoryList};

#[derive(Clone)]
pub(crate) enum Operation {
    Context(work_context::Edit),
    Refresh,
    Create,
    Edit(String),
    Delete(String),
    Confirm,
    Cancel,
    Reload,
    Undo,
}
use Operation as Op;
impl Operation {
    pub(super) fn keep_scroll(&self) -> bool {
        matches!(
            self,
            Self::Context(work_context::Edit::Change(_) | work_context::Edit::Reports)
        )
    }
}
fn action(op: Op) -> Do {
    PA(Action::Memory(op))
}
enum Form {
    Create,
    Edit(MemoryFile),
    Delete(MemoryFile),
}
#[derive(Default)]
struct Feedback {
    error: String,
    conflict: Option<(MemoryFile, String)>,
}
pub(super) struct Memory {
    work: work_context::Work,
    list: Option<MemoryList>,
    form: Option<Form>,
    path: Entity<InputState>,
    text: Entity<TextareaState>,
    undo: Vec<String>,
    busy: bool,
    feedback: Feedback,
}
impl Memory {
    pub(super) fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        Self {
            work: Default::default(),
            list: None,
            form: None,
            undo: Vec::new(),
            busy: false,
            feedback: Feedback::default(),
            path: cx.new(|cx| InputState::new(win, cx).placeholder("memory/example.md")),
            text: cx.new(|cx| TextareaState::new(win, cx).rows(9)),
        }
    }
    pub(super) fn editing(&self) -> bool {
        self.form.is_some()
    }
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.text.read(cx).is_composing() || self.path.read(cx).is_composing()
    }
    fn file(&self, path: &str) -> Option<&MemoryFile> {
        self.list.as_ref()?.files.iter().find(|f| f.path == path)
    }
}
// The Host creates this folder lazily on first use. Browsing an empty
// profile should neither create files nor report an invalid directory.
fn list() -> anyhow::Result<MemoryList> {
    if !home().join("personal").try_exists()? {
        return Ok(MemoryList {
            files: Vec::new(),
            truncated: false,
        });
    }
    files::list_memory()
}
fn create(path: &str, text: &str) -> anyhow::Result<String> {
    if !home().join("personal").try_exists()? {
        files::ensure()?;
    }
    files::save_memory(path, None, text)
}
fn summary(text: &str) -> String {
    let mut excerpt = String::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .take(3)
    {
        if !excerpt.is_empty() {
            excerpt.push('\n');
        }
        excerpt.push_str(line);
    }
    clip(&excerpt, 300)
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
impl Desk {
    pub(super) fn refresh_memory(&mut self, cx: &mut Context<Self>) {
        if self.menu == Menu::Settings(Page::Memory) {
            self.load_work(cosmos_agent::continuity::Control::Inspect, cx);
        }
        let memory = &mut self.pa_panel.memory;
        if memory.busy || memory.form.is_some() {
            return;
        }
        memory.busy = true;
        memory.feedback = Feedback::default();
        let job = cx.background_executor().spawn(async { list() });
        cx.spawn(async move |this, cx| {
            let list = job.await;
            let _ = this.update(cx, |desk, cx| {
                let memory = &mut desk.pa_panel.memory;
                memory.busy = false;
                match list {
                    Ok(list) => memory.list = Some(list),
                    Err(e) => {
                        memory.list = None;
                        memory.feedback.error = format!("{e:#}");
                    }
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
        if memory.busy {
            return;
        }
        match op {
            Op::Context(e) => self.edit_work(e, win, cx),
            Op::Refresh => self.refresh_memory(cx),
            Op::Cancel => {
                memory.form = None;
                memory.feedback = Feedback::default();
                self.refresh_memory(cx);
            }
            Op::Create | Op::Edit(_) | Op::Delete(_) | Op::Reload => {
                let form = match op {
                    Op::Create => Form::Create,
                    Op::Edit(ref path) | Op::Delete(ref path) => {
                        let Some(file) = memory.file(path).cloned() else {
                            return;
                        };
                        if matches!(op, Op::Delete(_)) {
                            Form::Delete(file)
                        } else {
                            Form::Edit(file)
                        }
                    }
                    Op::Reload => {
                        let Some((file, _)) = memory.feedback.conflict.take() else {
                            return;
                        };
                        Form::Edit(file)
                    }
                    _ => unreachable!(),
                };
                memory.feedback = Feedback::default();
                match &form {
                    Form::Create => {
                        memory.path.update(cx, |q, cx| {
                            q.set_value("", win, cx);
                            q.focus(win, cx);
                        });
                        memory.text.update(cx, |t, cx| t.set_value("", win, cx));
                    }
                    Form::Edit(f) => memory.text.update(cx, |t, cx| {
                        t.set_value(f.text.clone(), win, cx);
                        t.focus(win, cx);
                    }),
                    Form::Delete(_) => {}
                }
                memory.form = Some(form);
                self.pa_panel.scroll[2].set_offset(point(px(0.), px(0.)));
            }
            Op::Confirm | Op::Undo => {
                let form = memory.form.as_ref();
                let key = if matches!(op, Op::Undo) && form.is_none() {
                    memory.undo.last().cloned()
                } else {
                    None
                };
                if form.is_none() && key.is_none() {
                    return;
                }
                let original = match form {
                    Some(Form::Delete(f) | Form::Edit(f)) => Some(f.clone()),
                    _ => None,
                };
                let deleting = matches!(form, Some(Form::Delete(_)));
                let path = memory.path.read(cx).value().trim().to_owned();
                let text = memory.text.read(cx).value().to_string();
                memory.busy = true;
                memory.feedback = Feedback::default();
                let deletion = if deleting && !self.identity.main_id.is_empty() {
                    let host = self.hosts[0].clone();
                    let id = self.identity.main_id.clone();
                    let f = original.clone().unwrap();
                    Some(self.pool.runtime.spawn(async move {
                        anyhow::ensure!(host.ssh.is_empty(), "Local profile required");
                        let mut c = cosmos_agent::transport::Client::connect(&host).await?;
                        let r = c
                            .call(Request::Continuity {
                                id,
                                action: cosmos_agent::continuity::Control::DeleteMarkdown {
                                    path: f.path,
                                    fingerprint: f.fingerprint,
                                },
                            })
                            .await?;
                        anyhow::ensure!(r.error.is_empty(), "{}", r.error);
                        Ok::<_, anyhow::Error>(r.text)
                    }))
                } else {
                    None
                };
                let job = cx.background_executor().spawn(async move {
                    let result = match (key, &original) {
                        (Some(key), _) => files::undo_memory(&key).map(|()| None),
                        (_, Some(f)) if deleting => {
                            if let Some(job) = deletion {
                                job.await
                                    .map_err(anyhow::Error::from)
                                    .and_then(|x| x)
                                    .map(Some)
                            } else {
                                files::delete_memory(&f.path, &f.fingerprint).map(Some)
                            }
                        }
                        (_, Some(f)) => {
                            files::save_memory(&f.path, Some(&f.fingerprint), &text).map(Some)
                        }
                        _ => create(&path, &text).map(Some),
                    };
                    result.map_err(|e| Feedback {
                        error: format!("{e:#}"),
                        conflict: original.as_ref().and_then(conflict),
                    })
                });
                cx.spawn(async move |this, cx| {
                    let result = job.await;
                    let _ = this.update(cx, |desk, cx| {
                        let memory = &mut desk.pa_panel.memory;
                        memory.busy = false;
                        match result {
                            Ok(key) => {
                                if let Some(key) = key {
                                    memory.undo.push(key);
                                } else {
                                    memory.undo.pop();
                                }
                                memory.form = None;
                                desk.refresh_memory(cx);
                            }
                            Err(feedback) => memory.feedback = feedback,
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
    pub(super) fn memory_view(&self, cx: &mut Context<Self>) -> Div {
        let memory = &self.pa_panel.memory;
        if memory.list.is_none() && memory.feedback.error.is_empty() && !memory.busy {
            // Restoring a previously selected tab, not a tab click.
            let desk = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = desk.update(cx, |d, cx| d.refresh_memory(cx));
            });
        }
        let p = cx.ink();
        let mut body = col().pt_2().gap_2();
        if memory.busy {
            return body.child(hint("Loading…", p));
        }
        if !memory.feedback.error.is_empty() {
            body = body.child(label(diagnostic(&memory.feedback.error), p.status.error));
        }
        if let Some(form) = &memory.form {
            let deleting = matches!(form, Form::Delete(_));
            body = match form {
                Form::Create => body
                    .child(header("New memory", p))
                    .child(Input::new(&memory.path).bg(p.surface.input)),
                Form::Delete(f) => body
                    .child(header("Delete memory?", p))
                    .child(label(f.path.clone(), p.foreground.primary))
                    .child(hint(
                        "Deleting restarts main work context. Messages and backups remain.",
                        p,
                    )),
                Form::Edit(f) => body.child(label(f.path.clone(), p.foreground.primary)),
            };
            if !deleting {
                body = body.child(Textarea::new(&memory.text).bg(p.surface.input));
            }
            let mut controls = row().justify_end().gap_1().child(self.button(
                "memo-cancel",
                I::X,
                "Cancel",
                action(Op::Cancel),
                cx,
            ));
            if let Some((_, diff)) = &memory.feedback.conflict {
                body = body.child(label(diff.clone(), p.foreground.secondary));
                controls = controls.child(self.button(
                    "memo-reload",
                    I::RefreshCw,
                    "Reload from disk",
                    action(Op::Reload),
                    cx,
                ));
            } else if deleting {
                controls = controls.child(
                    self.button("memo-confirm", I::Trash, "Delete", action(Op::Confirm), cx)
                        .text_color(p.status.error)
                        .bg(p.status.error_background),
                );
            } else {
                controls = controls.child(self.primary(
                    "memo-save",
                    I::Check,
                    "Save",
                    action(Op::Confirm),
                    cx,
                ));
            }
            return body.child(controls);
        }
        if self.menu == Menu::Settings(Page::Memory) {
            body = body.child(self.work_view(cx));
        }
        body = body
            .child(hint(
                "Shared across chats. These files are not chat history.",
                p,
            ))
            .child(
                row()
                    .gap_1()
                    .child(self.button(
                        "memo-create",
                        I::Plus,
                        "New memory",
                        action(Op::Create),
                        cx,
                    ))
                    .child(grow())
                    .when(!memory.undo.is_empty(), |d| {
                        d.child(self.button("memo-undo", I::Undo2, "Undo", action(Op::Undo), cx))
                    })
                    .child(
                        self.button("memo-refresh", I::RefreshCcw, "", action(Op::Refresh), cx)
                            .tooltip(|w, cx| {
                                gpui_component::tooltip::Tooltip::new(tr("Refresh")).build(w, cx)
                            }),
                    ),
            );
        let Some(list) = &memory.list else {
            return body;
        };
        if list.truncated {
            body = body.child(hint("Some files could not be shown.", p));
        }
        if list.files.is_empty() {
            return body.child(hint("No saved memories yet", p));
        }
        for (i, file) in list.files.iter().enumerate() {
            let index = file.path == "MEMORY.md";
            let title = if index {
                tr("Memory index")
            } else if file.path.starts_with("notes/") {
                tr("Working notes")
            } else {
                file.text
                    .lines()
                    .find_map(|s| s.strip_prefix("# "))
                    .unwrap_or_else(|| file.path.rsplit('/').next().unwrap_or_default())
            };
            let excerpt = summary(&file.text);
            body = body.child(
                col()
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(p.border.default)
                    .child(
                        row()
                            .child(
                                grow()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.to_owned()),
                            )
                            .child(
                                self.button(
                                    ("memo-edit", i),
                                    I::Pencil,
                                    "",
                                    action(Op::Edit(file.path.clone())),
                                    cx,
                                )
                                .size(px(24.))
                                .px_0()
                                .tooltip(|w, cx| {
                                    gpui_component::tooltip::Tooltip::new(tr("Edit memory"))
                                        .build(w, cx)
                                }),
                            )
                            .when(!index, |d| {
                                d.child(
                                    click(
                                        ("memo-delete", i),
                                        action(Op::Delete(file.path.clone())),
                                        cx,
                                    )
                                    .size(px(24.))
                                    .justify_center()
                                    .rounded_md()
                                    .text_color(p.foreground.secondary)
                                    .hover(|d| {
                                        d.bg(p.status.error_background).text_color(p.status.error)
                                    })
                                    .child(glyph(I::Trash, 15.))
                                    .tooltip(|w, cx| {
                                        gpui_component::tooltip::Tooltip::new(tr("Delete memory"))
                                            .build(w, cx)
                                    }),
                                )
                            }),
                    )
                    .when(!excerpt.is_empty(), |d| {
                        d.child(
                            label(excerpt, p.foreground.secondary)
                                .text_size(px(13.))
                                .line_height(px(20.)),
                        )
                    })
                    .child(label(file.path.clone(), p.foreground.muted)),
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn summary_skips_template_headings_but_keeps_the_first_notes() {
        assert_eq!(super::summary("# Memory\n\n## Project links\n"), "");
        assert_eq!(
            super::summary("# Memory\n\n## Project links\n - One\nTwo\nThree\nFour"),
            "- One\nTwo\nThree"
        );
    }
}
