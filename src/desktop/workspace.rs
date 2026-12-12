use super::*;
impl Desk {
    pub(super) fn composer(&self, s: &Session, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let busy = s.state == "running";
        let mut area = col().w_full().max_w(px(858.)).px_7().pt_2().gap_2();
        if s.archived {
            return row()
                .justify_center()
                .p_4()
                .child(self.primary(
                    "restore",
                    I::Archive,
                    "Restore session",
                    Do::Change("archived".into(), "false".into()),
                    cx,
                ))
                .into_any_element();
        }
        let mut queued = col()
            .id("pending-queue")
            .max_h(px(112.))
            .overflow_y_scroll()
            .gap_1();
        if !busy && !self.data().queue.is_empty() {
            queued = queued.child(self.button(
                "resume",
                I::Play,
                "Resume paused queue",
                Do::Call(Request::Resume { id: s.id.clone() }),
                cx,
            ));
        }
        for q in &self.data().queue {
            queued = queued.child(
                row()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .bg(rgb(p.sidebar))
                    .rounded_md()
                    .child(label(q.mode.clone(), p.accent))
                    .child(grow().truncate().text_size(px(13.)).child(q.text.clone()))
                    .child(self.button(
                        format!("remove-{}", q.id),
                        I::X,
                        "",
                        Do::Call(Request::Dequeue {
                            id: s.id.clone(),
                            key: q.id,
                        }),
                        cx,
                    )),
            );
        }
        if !self.data().queue.is_empty() {
            area = area.child(queued);
        }
        let input = col()
            .w_full()
            .rounded_xl()
            .border_1()
            .border_color(rgb(if busy { p.green } else { p.line }))
            .bg(rgb(p.card))
            .shadow_sm()
            .p_2()
            .gap_2()
            .child(
                Textarea::new(&self.editor)
                    .appearance(false)
                    .bordered(false),
            )
            .child(
                row()
                    .gap_1()
                    .child(self.button("model", I::Boxes, &s.model, Do::Open(Menu::Model), cx))
                    .child(self.button("action", I::Command, "", Do::Open(Menu::Actions), cx))
                    .child(grow())
                    .when(busy, |d| {
                        d.child(
                            self.button(
                                "stop",
                                I::Square,
                                "Stop",
                                Do::Call(Request::Stop { id: s.id.clone() }),
                                cx,
                            )
                            .text_color(rgb(p.red)),
                        )
                        .child(self.button(
                            "steer",
                            I::Zap,
                            "Steer",
                            Do::Send(true),
                            cx,
                        ))
                    })
                    .child(self.primary(
                        "send",
                        I::ArrowUp,
                        if busy { "Queue" } else { "Send" },
                        Do::Send(false),
                        cx,
                    )),
            );
        area = area.child(input).child(
            row()
                .pb_3()
                .px_1()
                .gap_2()
                .child(dot(p.status(&s.state)))
                .child(label(s.state.clone(), p.dim))
                .child(label(format!("·  {} tokens", s.tokens), p.soft))
                .child(grow())
                .child(label(
                    if busy {
                        "Ctrl + Enter to steer"
                    } else {
                        "Shift + Enter for a new line"
                    },
                    p.soft,
                )),
        );
        row()
            .justify_center()
            .flex_shrink_0()
            .child(area)
            .into_any_element()
    }
    fn popup(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let title = match &self.menu {
            Menu::New => "New session",
            Menu::Dispatch => "Run across projects",
            Menu::Rename => "Rename session",
            Menu::Find => "Find a session",
            Menu::Actions => "Session actions",
            Menu::Settings => "Workspace settings",
            Menu::EditConfig => "Local configuration · TOML",
            Menu::Model => "Choose a model",
            Menu::Panel(name) => name.as_str(),
            Menu::Closed => "",
        };
        let mut content = col()
            .id("menu-scroll")
            .overflow_y_scroll()
            .min_h_0()
            .gap_2()
            .p_4();
        let mut choices = Vec::new();
        match self.menu {
            Menu::New | Menu::Rename | Menu::Find => {
                let value = self.field.read(cx).value().to_string();
                if self.menu == Menu::New {
                    content = content.child(label("HOST", p.soft));
                    let mut hosts = row().gap_2().flex_wrap();
                    for (n, h) in self.hosts.iter().enumerate() {
                        hosts = hosts.child(
                            self.button(
                                ("host", n),
                                if n == 0 { I::Monitor } else { I::Server },
                                &h.name,
                                Do::HostNew(n),
                                cx,
                            )
                            .when(n == self.host, |d| {
                                d.bg(rgb(p.selected)).text_color(rgb(p.accent))
                            }),
                        );
                    }
                    content = content
                        .child(hosts)
                        .child(label("PROJECT DIRECTORY", p.soft).mt_3());
                }
                content = content.child(Input::new(&self.field));
                if self.menu == Menu::Find {
                    content = content.child(label(
                        "Filter titles and paths, or press Enter to search messages on this host.",
                        p.dim,
                    ));
                    for (id, e) in &self.hits {
                        choices.push((
                            I::Search,
                            e.text.replace('\n', " "),
                            Do::Jump(id.clone(), e.seq),
                        ));
                    }
                    for (n, m) in self.machines.iter().enumerate() {
                        for s in m
                            .data
                            .sessions
                            .iter()
                            .filter(|s| {
                                format!("{} {}", s.path, s.title)
                                    .to_lowercase()
                                    .contains(&value.to_lowercase())
                            })
                            .take(30)
                        {
                            choices.push((
                                I::MessageSquare,
                                format!("{}   /   {}", leaf(&s.path), s.title),
                                Do::Select(n, s.id.clone()),
                            ));
                        }
                    }
                } else {
                    content = content.child(
                        row()
                            .mt_3()
                            .when(self.menu == Menu::New && self.host == 0, |d| {
                                d.child(self.button(
                                    "browse",
                                    I::FolderOpen,
                                    "Choose folder…",
                                    Do::Pick,
                                    cx,
                                ))
                            })
                            .when(self.menu == Menu::New && self.host != 0, |d| {
                                d.child(self.button(
                                    "remote-browse",
                                    I::FolderOpen,
                                    "Browse",
                                    Do::Browse(value),
                                    cx,
                                ))
                            })
                            .child(grow())
                            .child(self.primary(
                                "confirm",
                                I::Check,
                                if self.menu == Menu::Rename {
                                    "Save"
                                } else {
                                    "Create"
                                },
                                Do::Confirm,
                                cx,
                            )),
                    );
                }
            }
            Menu::Dispatch => {
                content = content
                    .child(label(
                        "A separate session per project. Each uses the model shown below.",
                        p.dim,
                    ))
                    .child(Textarea::new(&self.task));
                let mut seen = HashSet::new();
                for (n, m) in self.machines.iter().enumerate() {
                    for s in m.data.sessions.iter().filter(|s| !s.archived) {
                        let key = (n, s.path.clone());
                        if !seen.insert(key.clone()) {
                            continue;
                        }
                        let checked = self.marked.contains(&key);
                        content = content.child(
                            click(("target", seen.len()), Do::Mark(n, s.path.clone()), cx)
                                .px_3()
                                .h(px(46.))
                                .flex_shrink_0()
                                .gap_2()
                                .rounded_md()
                                .when(checked, |d| d.bg(rgb(p.selected)).text_color(rgb(p.accent)))
                                .child(glyph(if checked { I::Check } else { I::Square }, 16.))
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().truncate().child(format!(
                                            "{}   /   {}",
                                            self.hosts[n].name,
                                            leaf(&s.path)
                                        )))
                                        .child(label(s.path.clone(), p.dim).truncate()),
                                )
                                .child(label(s.model.clone(), p.dim)),
                        );
                    }
                }
                if !self.error.is_empty() {
                    content = content.child(label(clip(&self.error, 170), p.red));
                }
                content = content.child(row().child(grow()).child(self.primary(
                    "dispatch",
                    I::Play,
                    &format!("Start {}", self.marked.len()),
                    Do::Dispatch,
                    cx,
                )));
            }
            Menu::EditConfig => {
                content=content.child(label("Models and extensions reload on save. Reopen Cosmos to apply SSH host changes.",p.dim))
                    .child(div().font_family(mono()).child(Textarea::new(&self.settings)))
                    .when(!self.error.is_empty(),|d|d.child(label(clip(&self.error,350),p.red)))
                    .child(row().child(grow()).child(self.primary("save",I::Check,"Validate & save",Do::SaveConfig,cx)));
            }
            Menu::Model => {
                for name in &self.data().models {
                    choices.push((
                        if self.current().is_some_and(|s| s.model == *name) {
                            I::Check
                        } else {
                            I::Boxes
                        },
                        name.clone(),
                        Do::Change("model".into(), name.clone()),
                    ));
                }
            }
            Menu::Actions => {
                if let Some(s) = self.current() {
                    choices.extend([
                        (I::Pencil, "Rename".into(), Do::Open(Menu::Rename)),
                        (
                            I::Pin,
                            if s.pinned { "Unpin" } else { "Pin" }.into(),
                            Do::Change("pinned".into(), (!s.pinned).to_string()),
                        ),
                        (
                            I::GitFork,
                            "Fork entire session".into(),
                            Do::Call(Request::Fork {
                                id: s.id.clone(),
                                through: 0,
                            }),
                        ),
                        (
                            I::Layers,
                            "Summarize context".into(),
                            Do::Call(Request::Submit {
                                id: s.id.clone(),
                                mode: "compact".into(),
                                text: "Compact context".into(),
                            }),
                        ),
                        (
                            I::Copy,
                            "Copy project path".into(),
                            Do::Copy(s.path.clone()),
                        ),
                        (
                            I::Archive,
                            if s.archived { "Restore" } else { "Archive" }.into(),
                            Do::Change("archived".into(), (!s.archived).to_string()),
                        ),
                    ]);
                    for e in &self.data().extensions {
                        if matches!(e.slot.as_str(), "panel" | "prompt") {
                            choices.push((
                                I::Zap,
                                e.description.clone(),
                                Do::Extension(e.name.clone()),
                            ));
                        }
                    }
                }
            }
            Menu::Settings => {
                content=content.child(self.primary("edit-config",I::Pencil,"Edit local configuration",Do::Open(Menu::EditConfig),cx)).child(label("MODELS & EXTENSIONS",p.accent)).child(div().child("Edit config.toml on the host. Set model keys in the host environment. Restart the host after changing environment variables."))
                    .child(label(home().join("config.toml").display().to_string(),p.dim)).child(row().gap_2().child(self.button("file",I::FolderOpen,"Reveal local config",Do::Config,cx)).child(self.button("reload",I::RefreshCw,"Reload host",Do::Reload,cx)))
                    .child(label("SSH HOSTS",p.accent).mt_4()).child(div().child("Install cosmos on the remote PATH and verify key-based SSH. Add a host to the local configuration, then reopen Cosmos."))
                    .child(div().bg(rgb(p.sidebar)).rounded_md().p_3().font_family(mono()).child("[[hosts]]\nname = \"build\"\nssh = \"my-server\""))
                    .child(label("KEYBOARD",p.accent).mt_4()).child(div().child("Ctrl / ⌘   N  New session     K  Search     B  Sidebar\nShift + Enter   New line      Ctrl / ⌘ + Enter   Steer"));
            }
            Menu::Panel(_) => {
                content = content
                    .child(div().font_family(mono()).child(self.panel.clone()))
                    .child(self.button(
                        "copy-panel",
                        I::Copy,
                        "Copy",
                        Do::Copy(self.panel.clone()),
                        cx,
                    ))
            }
            Menu::Closed => {}
        }
        if self.menu == Menu::New
            && let Some(dir) = &self.directory
        {
            if let Some(parent) = &dir.parent {
                choices.push((
                    I::ArrowUp,
                    "Parent directory".into(),
                    Do::Browse(parent.clone()),
                ));
            }
            for (name, path) in &dir.children {
                choices.push((I::Folder, name.clone(), Do::Browse(path.clone())));
            }
        }
        for (i, (icon, text, action)) in choices.into_iter().enumerate() {
            content = content.child(
                click(("option", i), action, cx)
                    .px_3()
                    .gap_3()
                    .rounded_md()
                    .h(px(36.))
                    .flex_shrink_0()
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(glyph(icon, 15.))
                    .child(grow().truncate().child(text)),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgba(0x080b124d))
            .occlude()
            .child(
                col()
                    .w(px(if self.menu == Menu::EditConfig {
                        640.
                    } else {
                        500.
                    }))
                    .max_h(relative(0.84))
                    .rounded_xl()
                    .bg(rgb(p.card))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(
                        row()
                            .pl_5()
                            .pr_3()
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .child(
                                grow()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.to_string()),
                            )
                            .child(self.button("close", I::X, "", Do::Open(Menu::Closed), cx)),
                    )
                    .child(content),
            )
            .into_any_element()
    }
}
impl Render for Desk {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.ink();
        let narrow = win.viewport_size().width < px(900.);
        let mut header = row()
            .h(px(57.))
            .px_4()
            .flex_shrink_0()
            .gap_2()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(self.button("bar", I::PanelLeft, "", Do::ToggleBar, cx));
        let mut main = col().flex_1().h_full().min_w_0();
        if !self.bar {
            header = header
                .child(self.button("new-mini", I::Plus, "", Do::Open(Menu::New), cx))
                .child(self.button("home-mini", I::LayoutGrid, "", Do::Home, cx));
        }
        if let Some(s) = self.current() {
            header = header
                .when(!narrow, |d| {
                    d.child(label(leaf(&s.path), p.dim).text_size(px(14.)))
                        .child(
                            div()
                                .text_color(rgb(p.soft))
                                .child(glyph(I::ChevronRight, 14.)),
                        )
                })
                .child(
                    grow()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(s.title.clone()),
                )
                .child(self.button("tail", I::ArrowDown, "", Do::Bottom, cx))
                .child(self.button("more", I::Ellipsis, "", Do::Open(Menu::Actions), cx));
            main = main.child(header);
            if !self.machines[self.host].online {
                main = main.child(
                    label("Connection lost · reconnecting automatically", p.red)
                        .px_5()
                        .py_2(),
                );
            }
            if self.data().id == self.id {
                main = main.child(
                    list(
                        self.list.clone(),
                        cx.processor(|desk, i, _, cx| desk.timeline_item(i, cx)),
                    )
                    .flex_1()
                    .w_full()
                    .min_h_0(),
                );
            } else {
                main = main.child(grow());
            }
            main = main.child(self.composer(s, cx));
        } else {
            header = header.child(grow().child("Overview")).child(self.button(
                "refresh",
                I::RefreshCw,
                "",
                Do::Reload,
                cx,
            ));
            main = main.child(header).child(self.overview(cx));
        }
        if !self.error.is_empty() {
            main = main.child(
                row()
                    .px_4()
                    .py_2()
                    .bg(rgb(p.selected))
                    .child(grow().text_color(rgb(p.red)).child(clip(&self.error, 450)))
                    .child(self.button("dismiss", I::X, "", Do::CloseError, cx)),
            );
        }
        let mut root = row()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(rgb(p.paper))
            .text_color(rgb(p.fg))
            .text_size(px(14.))
            .line_height(px(21.))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                let action = if k.key == "escape" && s.menu != Menu::Closed {
                    Some(Do::Open(Menu::Closed))
                } else if k.modifiers.control || k.modifiers.platform {
                    match k.key.as_str() {
                        "n" => Some(Do::Open(Menu::New)),
                        "b" => Some(Do::ToggleBar),
                        "k" => Some(Do::Open(Menu::Find)),
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(a) = action {
                    cx.stop_propagation();
                    w.prevent_default();
                    s.act(a, w, cx);
                }
            }));
        if self.bar {
            root = root.child(self.sidebar(cx));
        }
        root = root.child(main);
        if self.menu != Menu::Closed {
            root = root.child(self.popup(cx));
        }
        root
    }
}
