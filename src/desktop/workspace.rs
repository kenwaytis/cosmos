use super::*;
impl Desk {
    fn project_button(&self, s: &Session, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let anchor = self.project_anchor.clone();
        let tip = format!("{} · {}", self.hosts[self.host].name, s.path);
        row()
            .min_w_0()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.first() {
                    anchor.set(*b);
                }
            })
            .child(
                click("project", Do::Open(Menu::Projects), cx)
                    .min_w_0()
                    .h(px(32.))
                    .px_3()
                    .gap_2()
                    .rounded_lg()
                    .hover(move |d| d.bg(p.interaction.hover))
                    .when(self.menu == Menu::Projects, |d| d.bg(p.interaction.hover))
                    .when(self.menu != Menu::Projects, |d| {
                        d.tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                        })
                    })
                    .child(glyph(I::FolderOpen, 16.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(leaf(&s.path)),
                    )
                    .child(glyph(I::ChevronDown, 13.)),
            )
    }

    fn project_popup(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        let anchor = self.project_anchor.get();
        let room = anchor
            .top()
            .max(win.viewport_size().height - anchor.bottom());
        let current = self.current();
        let mut card = col()
            .id("projects")
            .w(px(360.))
            .max_h((room - px(24.)).min(px(360.)))
            .overflow_y_scroll()
            .p_1()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated)
            .occlude();
        for (n, host) in self.hosts.iter().enumerate() {
            let name = if n == 0 {
                tr("This computer")
            } else {
                &host.name
            };
            card = card.child(
                row()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .text_color(p.foreground.secondary)
                    .child(glyph(if n == 0 { I::Monitor } else { I::Server }, 14.))
                    .child(
                        grow()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.to_owned()),
                    )
                    .child(self.button(("new-project", n), I::Plus, "", Do::HostNew(n), cx)),
            );
            for s in self.projects(n) {
                let selected = n == self.host && current.is_some_and(|cur| cur.path == s.path);
                let path = s.path.clone();
                card = card.child(
                    click(
                        format!("project-{n}-{path}"),
                        Do::Create(n, path.clone()),
                        cx,
                    )
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .rounded_md()
                    .when(selected, |d| {
                        d.bg(p.interaction.selected)
                            .text_color(p.interaction.selected_foreground)
                    })
                    .when(!selected, |d| d.hover(move |d| d.bg(p.interaction.hover)))
                    .child(glyph(I::Folder, 15.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(leaf(&path)))
                            .child(
                                label(
                                    path.clone(),
                                    if selected {
                                        p.interaction.selected_foreground
                                    } else {
                                        p.foreground.secondary
                                    },
                                )
                                .text_size(px(12.))
                                .truncate(),
                            ),
                    )
                    .when(selected, |d| d.child(glyph(I::Check, 14.)))
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(path.clone()).build(w, cx)
                    }),
                );
            }
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(
                click("dismiss-projects", Do::Open(Menu::Closed), cx)
                    .absolute()
                    .inset_0()
                    .cursor_default(),
            )
            .child(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .attach(anchor, Anchor::BottomLeft)
                    .offset(point(px(0.), px(6.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .into_any_element()
    }
    pub(super) fn composer(&self, s: &Session, compact: bool, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        let busy = s.state == "running";
        let blank = self.blank().is_some();
        let mut area = conversation::column().gap_2().when(!blank, |d| d.pt_2());
        let queue = if self.data().id == s.id {
            self.data().queue.as_slice()
        } else {
            &[]
        };
        let mut queued = col()
            .id("pending-queue")
            .max_h(px(112.))
            .overflow_y_scroll()
            .gap_1();
        if !busy && !queue.is_empty() {
            queued = queued.child(self.button(
                "resume",
                I::Play,
                "Resume paused queue",
                Do::Call(Request::Resume { id: s.id.clone() }),
                cx,
            ));
        }
        for q in queue {
            queued = queued.child(
                row()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .bg(p.surface.subtle)
                    .rounded_md()
                    .child(label(tr(&q.mode).to_owned(), p.accent.text))
                    .child(
                        grow()
                            .truncate()
                            .text_size(px(13.))
                            .child(timeline::single_line(&q.text)),
                    )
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
        if !queue.is_empty() {
            area = area.child(queued);
        }
        if let Some(e) = self.question() {
            area = area.child(
                row()
                    .child(
                        self.button(
                            "reveal-question",
                            I::MessageSquare,
                            "Waiting for your answer",
                            Do::Question(e.node, questions::Action::Reveal),
                            cx,
                        )
                        .text_color(p.status.waiting),
                    )
                    .child(grow()),
            );
        }
        let count = self
            .blank()
            .map(|d| &d.images)
            .or_else(|| self.images.get(&(self.host, self.id.clone())))
            .map_or(0, Vec::len);
        if blank || count > 0 {
            let mut tools = row().gap_2();
            if blank {
                tools = tools.mb_1().child(self.project_button(s, cx)).child(grow());
            }
            if count > 0 {
                tools = tools
                    .child(
                        label(format!("{} × {count}", tr("Image")), p.accent.text).flex_shrink_0(),
                    )
                    .child(self.button("clear-images", I::X, "Remove", Do::ClearImages, cx));
            }
            area = area.child(tools);
        }
        let input = col()
            .w_full()
            .rounded(px(16.))
            .border_1()
            .border_color(if self.question().is_some() {
                p.status.waiting
            } else if busy {
                p.status.running
            } else if blank {
                p.border.strong
            } else {
                p.border.default
            })
            .bg(p.surface.input)
            .shadow_sm()
            .p(px(10.))
            .gap_2()
            .child(
                Textarea::new(&self.editor)
                    .bg(p.surface.input)
                    .disabled(self.sending())
                    .appearance(false)
                    .bordered(false),
            )
            .child(
                row()
                    .gap_1()
                    .min_w_0()
                    .when(
                        self.data().agent(&s.model).is_none_or(|a| a.id == "cell"),
                        |d| d.child(self.button("attach", I::Plus, "", Do::Attach, cx)),
                    )
                    .when(!blank, |d| {
                        d.child(self.button(
                            "links",
                            I::MessageSquare,
                            "@",
                            Do::Open(Menu::Links),
                            cx,
                        ))
                    })
                    .child(self.button("action", I::Command, "", Do::Open(Menu::Actions), cx))
                    .child(grow())
                    .when(busy, |d| {
                        d.child(
                            self.button(
                                "stop",
                                I::Square,
                                if compact { "" } else { "Stop" },
                                Do::Call(Request::Stop { id: s.id.clone() }),
                                cx,
                            )
                            .text_color(p.status.error),
                        )
                        .when(
                            self.data()
                                .agent(&s.model)
                                .is_some_and(|a| a.features.iter().any(|f| f == "steer")),
                            |d| {
                                d.child(self.button(
                                    "steer",
                                    I::Zap,
                                    if compact { "" } else { "Steer" },
                                    Do::Send(true),
                                    cx,
                                ))
                            },
                        )
                    })
                    .child(self.button(
                        "agent",
                        I::Orbit,
                        if compact {
                            ""
                        } else {
                            self.data()
                                .agent(&s.model)
                                .map_or("Agent", |a| a.name.as_str())
                        },
                        Do::Open(Menu::Agents),
                        cx,
                    ))
                    .child(self.model_button(s, cx))
                    .child(self.primary(
                        "send",
                        I::ArrowUp,
                        if busy { "Queue" } else { "Send" },
                        Do::Send(false),
                        cx,
                    )),
            );
        area = area.child(input);
        if !blank && let Some(a) = self.data().agent(&s.model).filter(|a| a.id != "cell") {
            let u = &s.usage;
            let mut line = row()
                .w_full()
                .justify_center()
                .gap_3()
                .child(label(a.name.clone(), p.foreground.secondary));
            if let Some(scope) = u["scope"].as_str() {
                line = line.child(label(tr(scope).to_owned(), p.foreground.muted));
            }
            for (key, title) in [
                ("input", "Input"),
                ("output", "Output"),
                ("cache", "Cache read"),
            ] {
                if let Some(n) = u[key].as_u64() {
                    line = line.child(label(format!("{} {n}", tr(title)), p.foreground.secondary));
                }
            }
            area = area.child(line.pb_2());
        } else if !blank {
            area = area.child(self.bar.clone());
        }
        row()
            .w_full()
            .min_w_0()
            .justify_center()
            .flex_shrink_0()
            .child(area)
            .into_any_element()
    }
    fn popup(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        let title = match &self.menu {
            Menu::Agents => "Agent center",
            Menu::Links => "Session connections",
            Menu::New => "New session",
            Menu::Projects => return self.project_popup(win, cx),
            Menu::Dispatch => "Run across projects",
            Menu::Rename => "Rename session",
            Menu::Find => "Find a session",
            Menu::Tree => unreachable!("tree is a workspace page"),
            Menu::Actions => "Session actions",
            Menu::Settings(page) => return self.settings_window(*page, cx),
            Menu::Model | Menu::Effort => return self.model_popup(win, cx),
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
            Menu::Agents => {
                let data = self.data();
                content = content
                    .child(
                        row()
                            .gap_2()
                            .child(glyph(I::Server, 16.))
                            .child(grow().truncate().child(self.hosts[self.host].name.clone()))
                            .child(self.button(
                                "probe-agents",
                                I::RefreshCw,
                                "Detect models",
                                Do::Call(Request::Discover),
                                cx,
                            )),
                    )
                    .child(label(
                        tr(if self.current().is_some() {
                            "Choose the agent for the next turn"
                        } else {
                            "Select an installed agent to copy its path"
                        }),
                        p.foreground.secondary,
                    ));
                for (i, a) in data.agents.iter().enumerate() {
                    let selected = self.current().is_some_and(|s| a.routes.contains(&s.model));
                    let cell = col()
                        .w_full()
                        .min_w_0()
                        .gap_1()
                        .p_3()
                        .rounded_lg()
                        .border_1()
                        .border_color(if selected {
                            p.accent.text
                        } else {
                            p.border.default
                        })
                        .child(
                            row()
                                .gap_2()
                                .child(glyph(if selected { I::Check } else { I::Orbit }, 16.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(a.name.clone()),
                                )
                                .child(label(a.version.clone(), p.foreground.secondary).truncate())
                                .child(grow())
                                .when(a.setup.starts_with("https://"), |d| {
                                    let url = a.setup.clone();
                                    d.child(
                                        div()
                                            .id(("setup-agent", i))
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .text_color(p.accent.text)
                                            .child(tr("Install / update guide"))
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                cx.open_url(&url)
                                            }),
                                    )
                                }),
                        )
                        .child(label(tr(&a.status).to_owned(), p.foreground.secondary).truncate())
                        .child(label(a.features.join(" · "), p.foreground.muted).truncate())
                        .when(!a.path.is_empty(), |d| {
                            let path = if data.root.is_empty() {
                                a.path.clone()
                            } else {
                                a.path
                                    .strip_prefix(&data.root)
                                    .map_or_else(|| a.path.clone(), |suffix| format!("~{suffix}"))
                            };
                            d.child(label(path, p.foreground.muted).truncate())
                        });
                    if let Some(route) = a.routes.first() {
                        let action = if self.current().is_none() {
                            Do::Copy(a.path.clone())
                        } else if selected {
                            Do::Open(Menu::Model)
                        } else {
                            Do::Change("model".into(), route.clone())
                        };
                        content = content.child(
                            click(("agent-choice", i), action, cx)
                                .w_full()
                                .flex_shrink_0()
                                .rounded_lg()
                                .hover(move |d| d.bg(p.interaction.hover))
                                .child(cell),
                        );
                    } else {
                        content = content.child(cell.flex_shrink_0());
                    }
                }
            }
            Menu::Links => {
                let q = self.field.read(cx).value().trim().to_lowercase();
                content = content
                    .child(label(
                        tr("Linked agents can read and message each other"),
                        p.foreground.secondary,
                    ))
                    .child(Input::new(&self.field));
                for peer in self.data().sessions.iter().filter(|s| {
                    s.id != self.id && format!("{} {}", s.title, s.id).to_lowercase().contains(&q)
                }) {
                    let linked = self.data().links.contains(&peer.id);
                    choices.push((
                        if linked { I::X } else { I::Plus },
                        format!(
                            "{} · {} · {}",
                            if linked {
                                tr("Disconnect")
                            } else {
                                tr("Connect")
                            },
                            peer.title,
                            clip(&peer.id, 8)
                        ),
                        Do::Call(Request::Link {
                            id: self.id.clone(),
                            peer: peer.id.clone(),
                            connected: !linked,
                        }),
                    ));
                }
            }
            Menu::New | Menu::Rename | Menu::Find => {
                let value = self.field.read(cx).value().to_string();
                if self.menu == Menu::New {
                    content = content.child(label(tr("HOST"), p.foreground.muted));
                    let mut hosts = row().gap_2().flex_wrap();
                    for (n, h) in self.hosts.iter().enumerate() {
                        hosts = hosts.child(
                            self.button(
                                ("host", n),
                                if n == 0 { I::Monitor } else { I::Server },
                                if n == 0 { tr("This computer") } else { &h.name },
                                Do::HostNew(n),
                                cx,
                            )
                            .when(n == self.host, |d| {
                                d.bg(p.interaction.selected)
                                    .text_color(p.interaction.selected_foreground)
                            }),
                        );
                    }
                    content = content
                        .child(hosts)
                        .child(label(tr("PROJECT DIRECTORY"), p.foreground.muted).mt_3());
                }
                content = content.child(Input::new(&self.field).bg(p.surface.input));
                if self.menu == Menu::Find {
                    content = content.child(label(
                        tr("Filter titles and paths, or press Enter to search messages on this host."),
                        p.foreground.secondary,
                    ));
                    for (id, e) in &self.hits {
                        choices.push((
                            I::Search,
                            e.text.replace('\n', " "),
                            Do::InspectHit(id.clone(), e.id),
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
                                format!("{}   /   {}", leaf(&s.path), session_title(&s.title)),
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
                        tr("A separate session per project. Each uses the model shown below."),
                        p.foreground.secondary,
                    ))
                    .child(Textarea::new(&self.task).bg(p.surface.input));
                let mut seen = HashSet::new();
                for (n, m) in self.machines.iter().enumerate() {
                    for s in &m.data.sessions {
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
                                .when(checked, |d| {
                                    d.bg(p.interaction.selected)
                                        .text_color(p.interaction.selected_foreground)
                                })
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
                                        .child(
                                            label(s.path.clone(), p.foreground.secondary)
                                                .truncate(),
                                        ),
                                )
                                .child(
                                    label(
                                        model_title(
                                            &m.data,
                                            if m.data.models.contains(&s.model) {
                                                &s.model
                                            } else {
                                                m.data.models.first().unwrap_or(&s.model)
                                            },
                                        ),
                                        p.foreground.secondary,
                                    )
                                    .truncate(),
                                ),
                        );
                    }
                }
                if !self.error.is_empty() {
                    content = content.child(label(clip(&self.error, 170), p.status.error));
                }
                content = content.child(row().child(grow()).child(self.primary(
                    "dispatch",
                    I::Play,
                    &format!("{} {}", tr("Start"), self.marked.len()),
                    Do::Dispatch,
                    cx,
                )));
            }
            Menu::Actions => {
                choices.push((I::Orbit, "Agent center".into(), Do::Open(Menu::Agents)));
                if let Some(s) = self.current() {
                    choices.push((
                        I::Boxes,
                        "Model center".into(),
                        Do::Open(Menu::Settings(Page::Models)),
                    ));
                    if s.custom_parameters {
                        choices.push((
                            I::RefreshCw,
                            "Reset model parameters".into(),
                            Do::Change("parameters".into(), "default".into()),
                        ));
                    }
                    if self.blank().is_none() {
                        choices.extend([
                            (I::Pencil, "Rename".into(), Do::Open(Menu::Rename)),
                            (
                                I::Pin,
                                if s.pinned { "Unpin" } else { "Pin" }.into(),
                                Do::Change("pinned".into(), (!s.pinned).to_string()),
                            ),
                            (I::GitFork, "Conversation Tree".into(), Do::Open(Menu::Tree)),
                            (
                                I::Layers,
                                "Summarize context".into(),
                                Do::Call(Request::Submit {
                                    branch: Some(s.branch),
                                    images: vec![],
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
                        ]);
                    }
                    if self
                        .data()
                        .agent(&s.model)
                        .is_some_and(|a| !a.features.iter().any(|f| f == "compact"))
                    {
                        choices.retain(|(_,_,action)|!matches!(action,Do::Call(Request::Submit{mode,..}) if mode=="compact"));
                    }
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
            Menu::Tree => unreachable!(),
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
            Menu::Closed | Menu::Projects | Menu::Settings(_) | Menu::Model | Menu::Effort => {}
        }
        if self.menu == Menu::New
            && let Some(dir) = &self.directory
        {
            if let Some(parent) = &dir.parent {
                choices.push((
                    I::ArrowUp,
                    tr("Parent directory").into(),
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
                    .hover(move |d| d.bg(p.interaction.hover))
                    .child(glyph(icon, 15.))
                    .child(grow().truncate().child(if self.menu == Menu::Actions {
                        tr(&text).to_string()
                    } else {
                        text
                    })),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .bg(p.overlay.scrim)
            .occlude()
            .child(
                col()
                    .w(px(500.))
                    .max_w(relative(0.95))
                    .max_h(relative(0.84))
                    .rounded_xl()
                    .bg(p.surface.elevated)
                    .shadow_lg()
                    .border_1()
                    .border_color(p.border.default)
                    .child(
                        row()
                            .pl_5()
                            .pr_3()
                            .py_3()
                            .border_b_1()
                            .border_color(p.border.default)
                            .child(
                                grow()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr(title).to_string()),
                            )
                            .child(self.button("close", I::X, "", Do::Open(Menu::Closed), cx)),
                    )
                    .child(content),
            )
            .into_any_element()
    }
}

fn title_bar(win: &Window, p: &Ink) -> impl IntoElement {
    use gpui_component::{TITLE_BAR_HEIGHT, TitleBar};

    // GNOME's system layout may only include Close. Keep all three controls
    // outside the draggable caption, with native hit testing on Windows.
    let control = |id, icon, area| {
        let close = matches!(area, WindowControlArea::Close);
        row()
            .id(id)
            .w(px(44.))
            .h_full()
            .border_b_1()
            .border_color(p.border.default)
            .justify_center()
            .text_color(p.foreground.primary)
            .hover(|d| {
                if close {
                    d.bg(p.status.error_background).text_color(p.status.error)
                } else {
                    d.bg(p.interaction.hover)
                }
            })
            .active(|d| d.bg(p.interaction.pressed))
            .when(cfg!(windows), |d| d.window_control_area(area))
            .when(cfg!(target_os = "linux"), |d| {
                d.on_mouse_down(MouseButton::Left, |_, win, cx| {
                    win.prevent_default();
                    cx.stop_propagation();
                })
                .on_click(move |_, win, cx| {
                    cx.stop_propagation();
                    match area {
                        WindowControlArea::Min => win.minimize_window(),
                        WindowControlArea::Max => win.zoom_window(),
                        WindowControlArea::Close => win.remove_window(),
                        WindowControlArea::Drag => unreachable!(),
                    }
                })
            })
            .child(glyph(icon, 16.))
    };
    let zoom = if win.is_maximized() {
        I::WindowRestore
    } else {
        I::WindowMaximize
    };
    row()
        .h(TITLE_BAR_HEIGHT)
        .flex_shrink_0()
        .bg(p.surface.base)
        .child(
            grow().child(
                TitleBar::new()
                    .window_controls(false)
                    .bg(p.surface.base)
                    .border_color(p.border.default)
                    .child(
                        row()
                            .gap_2()
                            .child(mark(16.))
                            .child(label(WINDOW_TITLE, p.foreground.secondary)),
                    ),
            ),
        )
        .child(control(
            "window-minimize",
            I::WindowMinimize,
            WindowControlArea::Min,
        ))
        .child(control("window-zoom", zoom, WindowControlArea::Max))
        .child(control(
            "window-close",
            I::WindowClose,
            WindowControlArea::Close,
        ))
}

impl Render for Desk {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_model_editor(win, cx);
        self.bar.update(cx, |bar, _| bar.configure(self));
        let p = cx.ink();
        let narrow = win.viewport_size().width < px(900.);
        let mut remaining = 0.;
        if let Some(start) = self.promoted {
            let elapsed = start.elapsed().as_secs_f32() / 0.2;
            if elapsed < 1. {
                remaining = (1. - elapsed).powi(3);
                win.request_animation_frame();
            } else {
                self.promoted = None;
            }
        }
        let mut header = row()
            .h(px(57.))
            .px_4()
            .flex_shrink_0()
            .gap_2()
            .border_b_1()
            .border_color(p.border.default)
            .child(self.button("bar", I::PanelLeft, "", Do::ToggleBar, cx));
        let mut main = col().flex_1().h_full().min_w_0();
        if self.prefs.hide_sidebar {
            header = header
                .child(self.button(
                    "settings-mini",
                    I::Settings,
                    "",
                    Do::Open(Menu::Settings(Page::General)),
                    cx,
                ))
                .child(self.button("new-mini", I::Plus, "", Do::NewHere, cx))
                .child(self.button("home-mini", I::LayoutGrid, "", Do::Home, cx));
        }
        if self.menu == Menu::Tree {
            main = main.child(self.tree_page(win, cx));
        } else if let Some(s) = self.current() {
            let blank = self.blank().is_some();
            header = header
                .when(!blank && !narrow, |d| {
                    d.child(
                        label(leaf(&s.path), p.foreground.secondary)
                            .text_size(px(14.))
                            .max_w(relative(0.25))
                            .truncate(),
                    )
                    .child(
                        div()
                            .text_color(p.foreground.muted)
                            .child(glyph(I::ChevronRight, 14.)),
                    )
                })
                .child(
                    grow()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .when(!blank, |d| d.child(session_title(&s.title))),
                )
                .when(!self.machines[self.host].online, |d| {
                    d.child(
                        label(
                            tr("Connection lost · reconnecting automatically"),
                            p.status.error,
                        )
                        .max_w(relative(0.5))
                        .truncate(),
                    )
                })
                .when(!blank, |d| {
                    d.child(self.button("tree-page", I::GitFork, "", Do::Open(Menu::Tree), cx))
                        .child(self.button("tail", I::ArrowDown, "", Do::Bottom, cx))
                })
                .child(self.button("more", I::Ellipsis, "", Do::Open(Menu::Actions), cx));
            let width =
                win.viewport_size().width - px(if !self.prefs.hide_sidebar { 254. } else { 0. });
            let short = win.viewport_size().height < px(620.);
            let brand_height = if short { 68. } else { 120. };
            let mut body = col().flex_1().min_h_0().w_full();
            // Equal flexible space above and below the start group. On publication
            // give that space to the timeline without replacing the editor.
            if blank {
                let size = if short { 38. } else { 54. };
                body = body
                    .bg(linear_gradient(
                        145.,
                        linear_color_stop(p.accent.fill.opacity(0.055), 0.),
                        linear_color_stop(p.accent.fill.opacity(0.), 0.72),
                    ))
                    .child(grow().min_h_0())
                    .child(
                        col()
                            .h(px(brand_height))
                            .min_h_0()
                            .overflow_hidden()
                            .items_center()
                            .child(
                                row()
                                    .gap(px(14.))
                                    .line_height(px(size))
                                    .text_size(px(size * 0.78))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(mark(size))
                                    .child("Cosmos"),
                            ),
                    );
                remaining = 1.;
            } else {
                // Compensate for the removed brand and selector and the new
                // metrics row at the start of the slide (two 40px rows).
                let mut messages = col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex_basis(px((brand_height + 80.) * remaining));
                if self.data().id == self.id {
                    messages = messages
                        .child(
                            list(
                                self.list.clone(),
                                cx.processor(|desk, i, _, cx| desk.timeline_item(i, cx)),
                            )
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .px(px(10.)),
                        )
                        .child(self.navigation(cx));
                }
                body = body.child(messages);
            }
            body = body.child(self.composer(s, width < px(690.), cx));
            if remaining > 0. {
                body = body.child(grow().min_h_0().flex_grow(remaining));
            }
            main = main.child(header).child(body);
        } else {
            header = header
                .child(grow().child(tr("Overview")))
                .child(self.button(
                    "header-agents",
                    I::Orbit,
                    "Agent center",
                    Do::Open(Menu::Agents),
                    cx,
                ))
                .child(self.button(
                    "header-providers",
                    I::Boxes,
                    "Model center",
                    Do::Open(Menu::Settings(Page::Models)),
                    cx,
                ))
                .child(self.button("refresh", I::RefreshCw, "", Do::Reload, cx));
            main = main.child(header).child(self.overview(cx));
        }
        if !self.error.is_empty() && !matches!(self.menu, Menu::Settings(_)) {
            main = main.child(
                row()
                    .px_4()
                    .py_2()
                    .bg(p.status.error_background)
                    .child(
                        grow()
                            .text_color(p.status.error)
                            .child(clip(&self.error, 450)),
                    )
                    .child(self.button("dismiss", I::X, "", Do::CloseError, cx)),
            );
        }
        let mut root = row()
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .bg(p.surface.canvas)
            .text_color(p.foreground.primary)
            .text_size(px(14.))
            .line_height(px(22.))
            .font_family(cx.global::<Theme>().font_family.clone())
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.question()
                    .is_some_and(|e| e.drafts[e.index].text.read(cx).is_composing())
                    || s.editor.read(cx).is_composing()
                    || s.field.read(cx).is_composing()
                    || s.key.read(cx).is_composing()
                    || s.task.read(cx).is_composing()
                    || s.edit.read(cx).is_composing()
                    || s.settings.composing(cx)
                {
                    return;
                }
                let k = &e.keystroke;
                if k.key == "escape" && s.bar.update(cx, |bar, cx| bar.close(cx)) {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                let action = if matches!(s.menu, Menu::Settings(_)) {
                    if let Some(preview) = theme::current_preview(cx) {
                        match k.key.as_str() {
                            "escape" => Some(Do::Colors(ColorAction::Cancel)),
                            "enter" => Some(Do::Colors(ColorAction::Save { use_now: false })),
                            "up" | "down" => {
                                let reg = cx.global::<theme::Registry>();
                                let mut choices = reg
                                    .entries
                                    .iter()
                                    .filter(|e| e.spec.appearance == preview.side)
                                    .collect::<Vec<_>>();
                                if k.key == "up" {
                                    choices.reverse();
                                }
                                let i = choices
                                    .iter()
                                    .position(|e| e.spec.id == preview.choice.id)
                                    .map_or(0, |i| (i + 1) % choices.len());
                                choices
                                    .get(i)
                                    .map(|e| Do::Colors(ColorAction::Select(e.spec.id.clone())))
                            }
                            _ => None,
                        }
                    } else if k.key == "escape" {
                        Some(
                            if s.settings.picker.is_some() || s.settings.sheet.is_some() {
                                Do::Setting(Setting::Back)
                            } else if !s.settings.query.read(cx).value().is_empty() {
                                Do::Setting(Setting::Clear)
                            } else {
                                Do::Open(Menu::Closed)
                            },
                        )
                    } else if (k.modifiers.control || k.modifiers.platform)
                        && k.key == "f"
                        && s.settings.sheet.is_none()
                    {
                        Some(Do::Setting(Setting::Search))
                    } else {
                        None
                    }
                } else if matches!(s.menu, Menu::Model | Menu::Effort) {
                    s.model_key(&k.key, cx)
                } else if k.key == "escape"
                    && s.menu == Menu::Tree
                    && s.tree.mode != tree::Mode::Read
                {
                    Some(Do::Tree(tree::Action::Compose(tree::Mode::Read)))
                } else if k.key == "escape" && s.menu != Menu::Closed {
                    Some(Do::Open(Menu::Closed))
                } else if k.modifiers.control || k.modifiers.platform {
                    match k.key.as_str() {
                        "," => Some(Do::Open(Menu::Settings(Page::General))),
                        "n" => Some(Do::NewHere),
                        "b" => Some(Do::ToggleBar),
                        "k" => Some(Do::Open(Menu::Find)),
                        "t" if s.blank().is_none() && s.current().is_some() => {
                            Some(Do::Open(if s.menu == Menu::Tree {
                                Menu::Closed
                            } else {
                                Menu::Tree
                            }))
                        }
                        "m" if s.current().is_some() => Some(Do::Open(Menu::Model)),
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
        if !self.prefs.hide_sidebar {
            root = root.child(
                self.sidebar_view.clone().cached(
                    StyleRefinement::default()
                        .w(px(254.))
                        .h_full()
                        .flex_shrink_0(),
                ),
            );
        }
        root = root.child(main);
        if !matches!(self.menu, Menu::Closed | Menu::Tree) {
            root = root.child(self.popup(win, cx));
        }
        col()
            .size_full()
            .when(CUSTOM_TITLE_BAR, |d| d.child(title_bar(win, p)))
            .child(root)
    }
}
