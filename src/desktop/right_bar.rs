use super::*;
use crate::project_tools::{Change, ChangeRow, Edit, Snapshot};
use std::{path::PathBuf, time::Duration};

#[derive(Clone)]
pub(crate) enum ProjectAction {
    Toggle,
    Cosmos,
    Tab(bool),
    Refresh,
    Copy,
    Reveal,
    Stage(Change),
    Unstage(Change),
    Commit,
}
use ProjectAction as A;

#[derive(Default)]
pub(crate) struct Tools {
    pub(super) project: bool,
    full: bool,
    root: Option<PathBuf>,
    open: HashSet<PathBuf>,
    selected: Option<PathBuf>,
    snapshot: Snapshot,
    message: Option<Entity<InputState>>,
    loading: Option<Task<()>>,
    poll: Option<Task<()>>,
    writing: bool,
    error: String,
}
impl Desk {
    fn local_project(&self) -> Option<PathBuf> {
        if !self.hosts[self.host].ssh.is_empty() {
            return None;
        }
        let session = self.current()?;
        let root = PathBuf::from(&session.path);
        if !root.is_absolute() {
            return None;
        }
        Some(if session.personal {
            root.join("workspace")
        } else {
            root
        })
    }
    pub(crate) fn tools_visible(&self) -> bool {
        self.prefs.right_open && self.menu != Menu::Tree
    }
    fn show_project(&self) -> bool {
        self.tools_visible() && self.tools.project && self.tools.root.is_some()
    }
    pub(super) fn composing_commit(&self, cx: &App) -> bool {
        self.show_project()
            && self.prefs.right_git
            && self
                .tools
                .message
                .as_ref()
                .is_some_and(|input| input.read(cx).is_composing())
    }
    pub(super) fn sync_tools(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let root = self.local_project();
        if root != self.tools.root {
            self.tools = Tools {
                project: self.tools.project,
                root,
                ..Default::default()
            };
        }
        self.tools.full =
            sidebars::Layout::new(w.viewport_size().width, &self.prefs, self.tools_visible()).right
                == Some(w.viewport_size().width);
        if self.tools_visible() && !self.tools.project {
            self.restore_persona(cx);
        }
        if !self.show_project() {
            self.tools.poll = None;
            self.tools.loading = None;
            return;
        }
        if self.tools.message.is_none() {
            self.tools.message =
                Some(cx.new(|cx| InputState::new(w, cx).placeholder(tr("Commit message"))));
        }
        if self.tools.poll.is_none() {
            self.refresh_tools(cx);
            self.tools.poll = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    if this
                        .update(cx, |s, cx| {
                            if s.tools.loading.is_none() {
                                s.refresh_tools(cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
    }
    fn refresh_tools(&mut self, cx: &mut Context<Self>) {
        if !self.show_project() || self.tools.writing {
            return;
        }
        let Some(root) = self.tools.root.clone() else {
            return;
        };
        let open = self.tools.open.clone();
        let git = self.prefs.right_git;
        let job = cx
            .background_executor()
            .spawn(async move { Snapshot::read(&root, &open, git) });
        self.tools.loading = Some(cx.spawn(async move |this, cx| {
            let snapshot = job.await;
            let _ = this.update(cx, |s, cx| {
                s.tools.snapshot = snapshot;
                s.tools.loading = None;
                cx.notify();
            });
        }));
    }
    pub(crate) fn project_action(&mut self, a: A, w: &mut Window, cx: &mut Context<Self>) {
        match a {
            A::Toggle => {
                self.prefs.right_open = !self.prefs.right_open;
                self.save_prefs();
            }
            A::Cosmos => self.tools.project = false,
            A::Tab(git) => {
                self.tools.project = true;
                self.prefs.right_git = git;
                self.save_prefs();
                self.refresh_tools(cx);
            }
            _ if !self.show_project() || self.local_project() != self.tools.root => (),
            A::Refresh => self.refresh_tools(cx),
            A::Copy | A::Reveal => {
                if let Some(path) = &self.tools.selected {
                    if matches!(a, A::Copy) {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            path.to_string_lossy().into_owned(),
                        ));
                    } else {
                        cx.reveal_path(path);
                    }
                }
            }
            _ => {
                let Some(repo) = &self.tools.snapshot.repo else {
                    return;
                };
                if self.tools.writing {
                    return;
                }
                let input = self.tools.message.as_ref().unwrap().clone();
                let edit = match a {
                    A::Stage(c) => Edit::Stage(c),
                    A::Unstage(c) => Edit::Unstage(c),
                    A::Commit => {
                        let message = input.read(cx).value().to_string();
                        if message.trim().is_empty()
                            || !repo.changes.iter().any(|c| c.staged.is_some())
                        {
                            self.tools.error =
                                tr("Stage changes and enter a commit message first").into();
                            return;
                        }
                        Edit::Commit(message)
                    }
                    _ => unreachable!(),
                };
                self.tools.writing = true;
                self.tools.loading = None;
                self.tools.error.clear();
                let root = repo.root.clone();
                let job = cx.background_executor().spawn(async move {
                    let result = project_tools::edit(&root, &edit);
                    (edit, result)
                });
                cx.spawn_in(w, async move |this, cx| {
                    let (edit, result) = job.await;
                    let _ = cx.update(|w, cx| {
                        this.update(cx, |s, cx| {
                            if s.tools.message.as_ref() != Some(&input) {
                                return;
                            }
                            s.tools.writing = false;
                            if let Err(e) = result {
                                s.tools.error = format!("{e:#}");
                            } else if let Edit::Commit(m) = edit
                                && input.read(cx).value().as_ref() == m
                            {
                                input.update(cx, |i, cx| i.set_value("", w, cx));
                            }
                            s.refresh_tools(cx);
                            cx.notify();
                        })
                    });
                })
                .detach();
            }
        }
    }
    pub(super) fn right_bar(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let p = cx.ink();
        let project = self.tools.project;
        let git = self.prefs.right_git;
        let tabs = row()
            .h(px(38.))
            .flex_shrink_0()
            .rounded(px(10.))
            .p(px(3.))
            .bg(p.surface.subtle)
            .children(
                [
                    ("Cosmos", I::Orbit, A::Cosmos, !project),
                    ("Files", I::Files, A::Tab(false), project && !git),
                    ("Git", I::GitBranch, A::Tab(true), project && git),
                ]
                .into_iter()
                .map(|(title, icon, action, active)| {
                    click(title, Do::Project(action), cx)
                        .h_full()
                        .min_w_0()
                        .flex_1()
                        .rounded(px(7.))
                        .gap(px(5.))
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(p.foreground.secondary)
                        .when(active, |d| {
                            d.bg(p.surface.canvas)
                                .shadow_sm()
                                .text_color(p.accent.text)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!active, |d| d.hover(|d| d.bg(p.interaction.hover)))
                        .when(width >= px(275.), |d| d.child(glyph(icon, 14.)))
                        .child(div().truncate().child(tr(title)))
                }),
            );
        let inset = TOOLS_INSET + 11.;
        let body = if !project {
            self.personal_panel(width - px(inset + 16.), cx)
        } else if self.tools.root.is_none() {
            col().pt_4().child(label(
                tr("Select a local project to use Files and Git."),
                p.foreground.secondary,
            ))
        } else {
            col()
                .flex_1()
                .min_h_0()
                .pb_3()
                .child(
                    row()
                        .h(px(44.))
                        .flex_shrink_0()
                        .child(
                            label(
                                tr(if git { "Source Control" } else { "Explorer" }),
                                p.foreground.primary,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(grow())
                        .child(self.button(
                            "tools-refresh",
                            I::RefreshCw,
                            "",
                            Do::Project(A::Refresh),
                            cx,
                        )),
                )
                .child(if git {
                    self.git_panel(cx)
                } else {
                    self.file_panel(cx)
                })
        };
        col()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .pl(px(inset))
            .pr(px(16.))
            .overflow_hidden()
            .child(
                row()
                    .flex_shrink_0()
                    .child(tabs.flex_1())
                    .when(self.tools.full, |d| {
                        d.child(self.button("tools-close", I::X, "", Do::Project(A::Toggle), cx))
                    }),
            )
            .child(body)
    }
}
impl Desk {
    fn file_panel(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let tools = &self.tools;
        let root = tools.root.as_ref().unwrap();
        let mut panel = col()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .gap_1()
                    .child(glyph(I::FolderOpen, 14.))
                    .child(label(leaf(&root.to_string_lossy()), p.foreground.primary).truncate()),
            )
            .child(
                grow().min_h_0().child(
                    uniform_list(
                        "project-files",
                        tools.snapshot.files.len(),
                        cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                            range.map(|i| s.file_row(i, cx)).collect()
                        }),
                    )
                    .size_full(),
                ),
            );
        if let Some(e) = tools.snapshot.errors.first() {
            panel = panel.child(label(clip(e, 150), p.status.error));
        }
        if let Some(path) = &tools.selected {
            panel = panel.child(
                row()
                    .border_t_1()
                    .border_color(p.border.default)
                    .pt_1()
                    .child(
                        grow().child(
                            label(
                                path.strip_prefix(root)
                                    .unwrap_or(path)
                                    .to_string_lossy()
                                    .into_owned(),
                                p.foreground.secondary,
                            )
                            .truncate(),
                        ),
                    )
                    .child(self.button("copy-path", I::Copy, "", Do::Project(A::Copy), cx))
                    .child(self.button(
                        "reveal-path",
                        I::FolderOpen,
                        "",
                        Do::Project(A::Reveal),
                        cx,
                    )),
            );
        }
        panel
    }
    fn file_row(&self, i: usize, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let f = &self.tools.snapshot.files[i];
        let path = f.path.clone();
        let dir = f.dir;
        let open = self.tools.open.contains(&path);
        let selected = self.tools.selected.as_ref() == Some(&path);
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let icon = if dir {
            if open { I::FolderOpen } else { I::Folder }
        } else {
            match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
                "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" => I::Image,
                "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "cpp" | "c" | "go" | "html" | "css"
                | "json" => I::FileCode,
                _ => I::FileText,
            }
        };
        row()
            .id(("file", i))
            .h(px(24.))
            .w_full()
            .rounded_md()
            .pl(px((f.depth.min(12) * 12 + 2) as f32))
            .pr_1()
            .gap_1()
            .cursor_pointer()
            .when(selected, |d| d.bg(p.interaction.selected))
            .when(!selected, |d| d.hover(move |d| d.bg(p.interaction.hover)))
            .child(div().w(px(12.)).flex_shrink_0().when(dir, |d| {
                d.child(glyph(
                    if open {
                        I::ChevronDown
                    } else {
                        I::ChevronRight
                    },
                    12.,
                ))
            }))
            .child(
                div()
                    .text_color(if dir {
                        p.accent.text
                    } else {
                        p.foreground.secondary
                    })
                    .child(glyph(icon, 14.)),
            )
            .child(grow().text_size(px(13.)).truncate().child(name))
            .when_some(f.mark, |d, m| d.child(label(m.to_string(), p.accent.text)))
            .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                s.tools.selected = Some(path.clone());
                if dir && e.click_count() == 1 {
                    if !s.tools.open.remove(&path) {
                        s.tools.open.insert(path.clone());
                    }
                    s.refresh_tools(cx);
                } else if !dir && e.click_count() == 2 {
                    if let Some(file) = targets::safe_file(&path) {
                        cx.open_with_system(&file);
                    } else {
                        s.error = format!("{}: {}", tr("Cannot open path"), path.display());
                    }
                }
                cx.notify();
            }))
    }
    fn change_row(&self, i: usize, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let repo = self.tools.snapshot.repo.as_ref().unwrap();
        let row = row().gap_1().h(px(26.)).w_full();
        match repo.rows[i] {
            ChangeRow::Header { staged, count } => row.child(
                label(
                    format!(
                        "{}  {count}",
                        tr(if staged { "Staged changes" } else { "Changes" })
                    ),
                    p.foreground.secondary,
                )
                .font_weight(FontWeight::SEMIBOLD),
            ),
            ChangeRow::File {
                staged,
                index,
                mark,
            } => {
                let c = &repo.changes[index];
                let (id, icon, a) = if staged {
                    ("unstage", I::Minus, A::Unstage(c.clone()))
                } else {
                    ("stage", I::Plus, A::Stage(c.clone()))
                };
                let path = c.path.to_string_lossy().into_owned();
                let name = c
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let parent = c
                    .path
                    .parent()
                    .unwrap_or(std::path::Path::new(""))
                    .to_string_lossy()
                    .into_owned();
                row.rounded_md()
                    .hover(move |d| d.bg(p.interaction.hover))
                    .child(glyph(I::FileText, 13.))
                    .child(
                        label(name, p.foreground.primary)
                            .id(("git-path", i))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(path.clone()).build(w, cx)
                            })
                            .max_w(relative(0.55))
                            .truncate(),
                    )
                    .child(grow().child(label(parent, p.foreground.muted).truncate()))
                    .child(label(mark.to_string(), p.accent.text))
                    .child(
                        self.button((id, index), icon, "", Do::Project(a), cx)
                            .h(px(24.)),
                    )
            }
        }
    }
    fn git_panel(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let t = &self.tools;
        let mut panel = col().flex_1().min_h_0().gap_1();
        let Some(repo) = &t.snapshot.repo else {
            return panel.child(label(
                if t.snapshot.git_error.is_empty() {
                    "…".to_owned()
                } else {
                    clip(&t.snapshot.git_error, 300)
                },
                p.foreground.secondary,
            ));
        };
        panel = panel
            .child(
                row().gap_1().child(glyph(I::GitBranch, 14.)).child(
                    label(
                        format!("{} · {}", leaf(&repo.root.to_string_lossy()), repo.branch),
                        p.foreground.primary,
                    )
                    .truncate(),
                ),
            )
            .child(Input::new(t.message.as_ref().unwrap()).bg(p.surface.input))
            .child(
                self.primary("commit", I::Check, "Commit", Do::Project(A::Commit), cx)
                    .justify_center()
                    .flex_shrink_0()
                    .when(t.writing, |d| d.opacity(0.5)),
            );
        if !t.error.is_empty() {
            panel = panel.child(
                label(clip(&t.error, 200), p.status.error)
                    .max_h(px(84.))
                    .overflow_hidden(),
            );
        }
        let changes = grow().min_h_0().child(
            uniform_list(
                "git-changes",
                repo.rows.len(),
                cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                    range.map(|i| s.change_row(i, cx)).collect()
                }),
            )
            .size_full(),
        );
        panel
            .child(changes)
            .child(
                label(tr("Commit history"), p.foreground.secondary)
                    .border_t_1()
                    .border_color(p.border.default)
                    .pt_1()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                grow().min_h_0().child(
                    uniform_list(
                        "git-history",
                        repo.history.len(),
                        cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                            let p = cx.ink();
                            let history = &s.tools.snapshot.repo.as_ref().unwrap().history;
                            range
                                .map(|i| {
                                    let line = &history[i];
                                    let split = line
                                        .find(|c: char| c.is_ascii_hexdigit())
                                        .unwrap_or(line.len());
                                    let full = line[split..].to_owned();
                                    row()
                                        .id(("commit-history", i))
                                        .tooltip(move |w, cx| {
                                            gpui_component::tooltip::Tooltip::new(full.clone())
                                                .build(w, cx)
                                        })
                                        .h(px(23.))
                                        .child(
                                            label(line[..split].replace('*', "●"), p.accent.text)
                                                .font_family(mono()),
                                        )
                                        .child(
                                            label(line[split..].to_owned(), p.foreground.primary)
                                                .truncate(),
                                        )
                                })
                                .collect()
                        }),
                    )
                    .size_full(),
                ),
            )
    }
}
