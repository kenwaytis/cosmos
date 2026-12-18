use super::sidebars::{Layout, Side};
use super::*;
use gpui_component::scroll::{Scrollbar, ScrollbarMode};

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
                let selected = n == self.host && current.is_some_and(|cur| cur.path == *s);
                let path = s.clone();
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
        let mut area = conversation::column()
            .when(s.personal, |d| d.max_w(px(828.)).pb(px(24.)).pt_2())
            .gap_2()
            .when(blank && !s.personal, |d| d.max_w(px(796.)))
            .when(!blank, |d| d.pt_2());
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
        let interactive = busy && self.data().id == s.id && self.data().can_steer;
        for q in queue {
            if s.personal && q.mode == "wake" {
                queued = queued.child(label(
                    tr("Checking project results…"),
                    p.foreground.secondary,
                ));
                continue;
            }
            let mut text = q.text.clone();
            for a in &q.attachments {
                text.push_str(&format!(" · {} ({} B)", a.name, a.size));
            }
            let timing = if q.delivering {
                "Delivering"
            } else if !q.editable() && !q.peer() {
                &q.mode
            } else if q.steering() && (!busy || interactive) {
                "Next step"
            } else {
                "After completion"
            };
            let actions = row()
                .invisible()
                .group_hover("pending-row", |d| d.visible())
                .when(q.editable(), |d| {
                    d.child(self.button(
                        format!("recall-{}", q.id),
                        I::Undo2,
                        "",
                        Do::Recall(q.id),
                        cx,
                    ))
                })
                .when(q.editable() && (interactive || q.steering()), |d| {
                    d.child(self.button(
                        format!("retime-{}", q.id),
                        I::ArrowLeftRight,
                        "",
                        Do::Call(Request::Retime {
                            id: s.id.clone(),
                            key: q.id,
                            steer: !q.steering(),
                        }),
                        cx,
                    ))
                })
                .child(self.button(
                    format!("remove-{}", q.id),
                    I::X,
                    "",
                    Do::Call(Request::Dequeue {
                        id: s.id.clone(),
                        key: q.id,
                    }),
                    cx,
                ));
            queued = queued.child(
                row()
                    .group("pending-row")
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .min_h(px(30.))
                    .bg(p.surface.subtle)
                    .rounded_md()
                    .child(label(tr(timing).to_owned(), p.accent.text))
                    .when(q.peer(), |d| d.child(label(tr("peer"), p.foreground.muted)))
                    .child(
                        grow()
                            .id(format!("pending-{}", q.id))
                            .truncate()
                            .text_size(px(13.))
                            .child(timeline::single_line(&text))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(text.clone()).build(w, cx)
                            }),
                    )
                    .when(q.image_count > 0, |d| {
                        d.child(label(
                            format!("{} × {}", tr("Image"), q.image_count),
                            p.foreground.secondary,
                        ))
                    })
                    .when(!q.delivering, |d| d.child(actions)),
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
        if self.attaching() {
            area = area.child(label(tr("Checking attachments…"), p.foreground.muted));
        }
        area = self.file_strip(area, cx);
        if !self.attached().is_empty() {
            let mut strip = row()
                .id("draft-images")
                .w_full()
                .gap_2()
                .overflow_x_scroll();
            for index in 0..self.attached().len() {
                let src = crate::media::Source::Draft(
                    self.host,
                    self.id.clone(),
                    self.attachments.revision,
                    index,
                );
                let muted = p.foreground.muted;
                strip = strip.child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .size(px(80.))
                        .rounded_lg()
                        .overflow_hidden()
                        .bg(p.surface.input)
                        .child(
                            img(Self::picture(Some(src.clone()), cx.weak_entity()))
                                .id(("draft-image", index))
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                                .cursor_pointer()
                                .with_loading(move || label(tr("Image"), muted).into_any_element())
                                .with_fallback(move || {
                                    label(tr("Invalid or oversized image"), muted)
                                        .into_any_element()
                                })
                                .on_click(cx.listener(move |d, _, _, cx| d.zoom(&src, cx))),
                        )
                        .child(
                            self.button(
                                ("remove-image", index),
                                I::X,
                                "",
                                Do::RemoveImage(index),
                                cx,
                            )
                            .absolute()
                            .top_0()
                            .right_0()
                            .size(px(24.))
                            .px_0()
                            .bg(p.surface.canvas)
                            .rounded_full(),
                        ),
                );
            }
            area = area.child(strip);
        }
        let input = col()
            .capture_action(cx.listener(Self::paste_image))
            // Textarea consumes ↑ as MoveUp before key-down bubbles to the desk.
            .capture_action(cx.listener(|s, _: &gpui_component::input::MoveUp, w, cx| {
                if s.menu == Menu::Closed
                    && s.media.zoom.is_none()
                    && s.data().id == s.id
                    && s.editor.focus_handle(cx).is_focused(w)
                    && !s.editor.read(cx).is_composing()
                    && s.editor.read(cx).value().is_empty()
                    && let Some(key) = s
                        .data()
                        .queue
                        .iter()
                        .filter(|p| p.editable())
                        .map(|p| p.id)
                        .max()
                {
                    cx.stop_propagation();
                    s.act(Do::Recall(key), w, cx);
                }
            }))
            .w_full();
        if s.personal {
            // The plus menu includes Attach files when supported as well as
            // the session commands formerly reached via the header ellipsis.
            let add = Do::Open(Menu::Actions);
            let capsule = input
                .flex_row()
                .items_center()
                .min_h(px(56.))
                .rounded(px(28.))
                .border_1()
                .border_color(p.border.default.alpha(0.68))
                .shadow_md()
                .bg(p.surface.input)
                .px(px(10.))
                .py(px(8.))
                .gap_2()
                .child(
                    self.button("chat-add", I::Plus, "", add, cx)
                        .size(px(36.))
                        .px_0()
                        .rounded_full(),
                )
                .child(
                    grow().text_size(px(15.)).line_height(px(24.)).child(
                        Textarea::new(&self.editor)
                            .bg(p.surface.input)
                            .disabled(self.sending())
                            .appearance(false)
                            .bordered(false),
                    ),
                )
                .when(
                    interactive && !self.editor.read(cx).value().is_empty() && !compact,
                    |d| {
                        let after = self.prefs.send_timing == SendTiming::AfterRun;
                        d.child(
                            self.button(
                                "chat-timing",
                                I::ArrowLeftRight,
                                if after {
                                    "After completion"
                                } else {
                                    "Next step"
                                },
                                Do::ChatTiming,
                                cx,
                            )
                            .rounded_full(),
                        )
                    },
                )
                .child(self.composer_action(s, cx).size(px(36.)));
            return row()
                .w_full()
                .min_w_0()
                .justify_center()
                .flex_shrink_0()
                .child(area.children(self.receipt_hint(cx)).child(capsule))
                .into_any_element();
        }
        let input = input
            .rounded(px(if blank { PAGE_RADIUS } else { 16. }))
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
            .when(blank, |d| d.p(px(14.)).gap_4())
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
                    .when(self.accepts_files(), |d| {
                        d.child(self.button("attach", I::Plus, "", Do::Attach, cx))
                    })
                    .when(!blank && !s.personal, |d| {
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
                    .child(self.agent_button(s, compact, cx))
                    .child(self.model_button(s, cx))
                    .child(self.composer_action(s, cx)),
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
            if a.id == "codex" {
                line = line.child(self.bar.clone());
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
    fn composer_action(&self, s: &Session, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let value = self.editor.read(cx).value();
        let text = value.trim();
        let empty = text.is_empty() && self.attached().is_empty() && self.files().is_empty();
        let button = if empty && !self.attaching() && s.state == "running" {
            click("stop", Do::Call(Request::Stop { id: s.id.clone() }), cx)
                .bg(p.status.error)
                .hover(|d| d.opacity(0.88))
                .tooltip(|w, cx| {
                    gpui_component::tooltip::Tooltip::new(tr("Cancel turn")).build(w, cx)
                })
                .child(div().size(px(12.)).rounded_sm().bg(p.on_error()))
        } else if empty
            || self.attaching()
            || text == "!"
            || self.sending()
            || !self.machines[self.host].online
        {
            row()
                .id("send-disabled")
                .bg(p.surface.subtle)
                .text_color(p.foreground.disabled)
                .child(glyph(I::ArrowUp, 16.))
        } else {
            let mut tip = format!("{} · Enter", tr("Send"));
            if !text.starts_with('!')
                && let Some(mode) = self.running_timing(s, false)
            {
                tip = format!("{} · Enter", tr(mode.label()));
                if let Some(other) = self.running_timing(s, true).filter(|m| *m != mode) {
                    let key = if cfg!(target_os = "macos") {
                        "⌘"
                    } else {
                        "Ctrl"
                    };
                    tip.push_str(&format!("\n{} · {key} + Enter", tr(other.label())));
                }
            }
            self.primary("send", I::ArrowUp, "", Do::Send(false), cx)
                .px_0()
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                })
        };
        button
            .size(px(32.))
            .flex_shrink_0()
            .justify_center()
            .rounded_full()
    }
    fn popup(&self, win: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.ink();
        let title = match &self.menu {
            Menu::Drawer => {
                let width = (win.viewport_size().width - px(44.)).min(px(320.));
                return div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(
                        dismiss_layer("drawer-dismiss", Do::Open(Menu::Closed), cx)
                            .bg(p.overlay.scrim),
                    )
                    .child(
                        div()
                            .w(width)
                            .h_full()
                            .occlude()
                            .bg(p.surface.base)
                            .shadow_lg()
                            .child(self.sidebar_view.clone()),
                    )
                    .into_any_element();
            }
            Menu::Workbench | Menu::AllProjects => return self.workbench(win, cx),
            Menu::Agents => return self.agent_popup(win, cx),
            Menu::Links => "Session connections",
            Menu::New => "New session",
            Menu::Projects => return self.project_popup(win, cx),
            Menu::Dispatch => "Run across projects",
            Menu::Rename(..) => "Rename session",
            Menu::Delete(..) => "Delete session",
            Menu::Find => "Find a session",
            Menu::Tree => unreachable!("tree is a workspace page"),
            Menu::Actions => "Session actions",
            Menu::Settings(page) => return self.settings_window(*page, win, cx),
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
            Menu::Links => {
                let q = self.field.read(cx).value().trim().to_lowercase();
                content = content
                    .child(label(
                        tr("Linked agents can read and message each other"),
                        p.foreground.secondary,
                    ))
                    .child(Input::new(&self.field));
                for peer in self.data().sessions.iter().filter(|s| {
                    !s.personal
                        && s.id != self.id
                        && format!("{} {}", s.title, s.id).to_lowercase().contains(&q)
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
            Menu::Delete(n, ref id, _) => {
                if let Some(session) = self.machines[n]
                    .data
                    .sessions
                    .iter()
                    .find(|s| s.id == *id)
                    .or_else(|| {
                        self.blanks
                            .find(id)
                            .filter(|d| n == 0 && d.session.personal && d.on(&self.hosts[n]))
                            .map(|d| &d.session)
                    })
                {
                    content = content
                        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(
                            if session.personal && session.title == "New session" {
                                tr("New chat").to_owned()
                            } else {
                                session_title(&session.title)
                            },
                        ))
                        .child(
                            label(
                                format!(
                                    "{} · {}",
                                    self.hosts[n].name,
                                    if session.personal {
                                        tr("Cosmos")
                                    } else {
                                        &session.path
                                    }
                                ),
                                p.foreground.muted,
                            )
                            .truncate(),
                        )
                        .child(label(
                            tr("This permanently deletes the conversation, not the project files."),
                            p.foreground.secondary,
                        ))
                        .child(
                            row()
                                .mt_2()
                                .justify_end()
                                .gap_2()
                                .child(self.button(
                                    "cancel-delete",
                                    I::X,
                                    "Cancel",
                                    Do::Open(Menu::Closed),
                                    cx,
                                ))
                                .child(
                                    self.button(
                                        "confirm-delete",
                                        I::Trash,
                                        "Delete",
                                        Do::ConfirmDelete,
                                        cx,
                                    )
                                    .text_color(p.status.error)
                                    .bg(p.status.error_background),
                                ),
                        );
                } else {
                    content = content.child(label(tr("unknown session"), p.status.error));
                }
            }
            Menu::New | Menu::Rename(..) | Menu::Find => {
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
                    if self.personal() && self.blank().is_none() && value.is_empty() {
                        choices.push((I::Clock, tr("Chat history").into(), Do::Open(Menu::Tree)));
                    }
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
                                format!(
                                    "{} {}",
                                    if s.personal { tr("Cosmos") } else { &s.path },
                                    s.title
                                )
                                .to_lowercase()
                                .contains(&value.to_lowercase())
                            })
                            .take(30)
                        {
                            choices.push((
                                I::MessageSquare,
                                format!(
                                    "{}   /   {}",
                                    if s.personal {
                                        tr("Cosmos").to_owned()
                                    } else {
                                        leaf(&s.path)
                                    },
                                    session_title(&s.title)
                                ),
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
                                if matches!(self.menu, Menu::Rename(..)) {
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
                    for s in m.data.sessions.iter().filter(|s| !s.personal) {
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
                if self.main_chat() && !self.welcome() && !self.guide_open {
                    choices.push((I::Orbit, "Getting started".into(), Do::Guide(true)));
                }
                choices.push((I::Orbit, "Agent center".into(), Do::Open(Menu::Agents)));
                if self.personal() {
                    choices.push((
                        I::Settings,
                        "Settings".into(),
                        Do::Upgrade(updates::Action::Open),
                    ));
                }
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
                            (
                                I::Pencil,
                                "Rename".into(),
                                Do::Open(Menu::Rename(self.host, s.id.clone())),
                            ),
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
                    if s.personal {
                        if self.accepts_files() {
                            choices.insert(
                                0,
                                (I::Plus, tr("Attach files by reference").into(), Do::Attach),
                            );
                        }
                        choices.retain(|(_, _, action)| {
                            !matches!(action, Do::Copy(_) | Do::Open(Menu::Tree))
                        });
                        if self.host == 0 {
                            choices.push((
                                I::FolderOpen,
                                "Open Cosmos folder".into(),
                                Do::Call(Request::PersonalFolder),
                            ));
                        }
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
            Menu::Closed
            | Menu::Drawer
            | Menu::Workbench
            | Menu::AllProjects
            | Menu::Agents
            | Menu::Projects
            | Menu::Settings(_)
            | Menu::Model
            | Menu::Effort => {}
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
            let notice =
                matches!(action, Do::Upgrade(updates::Action::Open)) && self.update_notice();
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
                    }))
                    .when(notice, |d| d.child(dot(p.status.success))),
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

fn title_bar(win: &Window, p: &Ink, navigation: Option<Div>) -> impl IntoElement {
    use gpui_component::TitleBar;
    let height = px(52.);

    // GNOME's system layout may only include Close. Keep all three controls
    // outside the draggable caption, with native hit testing on Windows.
    let control = |id, icon, area| {
        let close = matches!(area, WindowControlArea::Close);
        row()
            .id(id)
            .w(px(44.))
            .h_full()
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
        .relative()
        .h(height)
        .flex_shrink_0()
        .bg(p.surface.base)
        .child(
            grow().child(
                TitleBar::new()
                    .window_controls(false)
                    .bg(p.surface.base)
                    .border_b(px(0.))
                    .h(height)
                    .pl(px(20.)),
            ),
        )
        // Keep compact navigation outside the native caption's drag hit area.
        .when_some(navigation, |d, nav| {
            d.child(nav.absolute().top(px(5.)).left(px(12.)).occlude())
        })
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
        self.dock.begin_frame();
        if let Some(chat) = &self.temporary {
            let mut shell = col().size_full().bg(cx.ink().surface.canvas);
            if CUSTOM_TITLE_BAR {
                shell = shell.child(title_bar(win, cx.ink(), None));
            }
            return shell.child(self.temporary_view(chat, cx));
        }
        self.sync_model_editor(win, cx);
        self.sync_tools(win, cx);
        let personal = self.personal();
        let phone = win.viewport_size().width < px(740.);
        // A background sync, inactive window or history review is not a read.
        if personal
            && !self.guide_open
            && !(phone && self.prefs.right_open)
            && self.menu == Menu::Closed
            && win.is_visible()
            && win.is_window_active()
            && self.data().id == self.id
            && self.list.item_count() > 0
            && (self.list.is_following_tail() || self.list.is_scrolled_to_end() == Some(true))
            && let Some((last, head)) = self.current().map(|s| (s.last, s.head))
        {
            self.prefs.seen.insert(self.id.clone(), last);
            self.prefs.seen_heads.insert(self.id.clone(), head);
        }
        let pending = self.awaiting_home();
        let chat = pending || (personal && self.menu != Menu::Tree);
        let mut layout = Layout::new(
            win.viewport_size().width,
            &self.prefs,
            self.tools_visible() || (chat && self.prefs.right_open),
        );
        if pending {
            layout.left = None;
            layout.right = None;
            layout.page = win.viewport_size().width;
        }
        let compact_brand = (!chat && layout.left.is_none()).then(|| {
            let width = DEFAULT_LEFT_WIDTH - if CUSTOM_TITLE_BAR { 64. } else { 28. };
            self.cosmos_brand(cx)
                .w(px(width).min(win.viewport_size().width - px(184.)))
        });
        let full_inspector = layout.right == Some(win.viewport_size().width);
        // The composer is unmounted while the inspector owns the viewport.
        // Keep Esc and workspace shortcuts on a mounted focus path after a
        // resize, closing a popover, or returning from a project.
        if full_inspector
            && self.menu == Menu::Closed
            && self.editor.focus_handle(cx).is_focused(win)
        {
            self.focus.focus(win, cx);
        }
        let chat_width = win.viewport_size().width
            - layout.left.unwrap_or_default()
            - if full_inspector {
                px(0.)
            } else {
                layout.right.unwrap_or_default()
            };
        let dock = self.dock.geometry(chat_width, win.viewport_size().height);
        let tasks_expanded = dock.list > px(0.);
        let face = (chat && chat_width >= px(600.) && !dock.hide_face)
            .then(|| self.cosmos_avatar(54., cx));
        let panel = layout
            .right
            .filter(|_| chat)
            .map(|w| self.personal_panel(w, cx));
        let width = layout.page;
        self.bar
            .update(cx, |bar, cx| bar.configure(self, width, cx));
        let popup = (!matches!(self.menu, Menu::Closed | Menu::Tree)).then(|| self.popup(win, cx));
        let p = cx.ink();
        let narrow = width < px(640.);
        let mut remaining = 0.;
        if !personal && let Some(start) = self.promoted {
            let elapsed = start.elapsed().as_secs_f32() / 0.2;
            if elapsed < 1. {
                remaining = (1. - elapsed).powi(3);
                win.request_animation_frame();
            } else {
                self.promoted = None;
            }
        }
        let toggle = || self.button("bar", I::PanelLeft, "", Do::ToggleBar, cx);
        let mut header = row()
            .h(px(57.))
            .px_4()
            .flex_shrink_0()
            .gap_2()
            .when(!CUSTOM_TITLE_BAR, |d| d.child(toggle()));
        let mut main = col()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .when(!chat, |d| d.rounded(px(PAGE_RADIUS)))
            .overflow_hidden()
            .bg(p.surface.canvas);
        if layout.left.is_none() && width >= px(490.) {
            header = header
                .child(self.settings_button(true, cx))
                .child(self.button("activity-mini", I::LayoutGrid, "", Do::Overview, cx));
        }
        if pending {
            let local = &self.machines[0];
            main = main
                .child(
                    row()
                        .pt(px(14.))
                        .pl(px(18.))
                        .child(self.workbench_button(width, cx)),
                )
                .child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .p_4()
                        .gap_2()
                        .child(label(local.status(), p.foreground.secondary))
                        .when(!local.error.is_empty(), |d| {
                            d.child(label(clip(&diagnostic(&local.error), 220), p.status.error))
                                .child(self.button(
                                    "home-retry",
                                    I::RefreshCw,
                                    "Retry",
                                    Do::Retry(0),
                                    cx,
                                ))
                        }),
                );
        } else if self.menu == Menu::Tree {
            main = main.child(self.tree_page(width, cx));
        } else if let Some(s) = self.current() {
            let blank = self.blank().is_some();
            header = header
                .when_some(
                    self.source_chat()
                        .filter(|id| *id != self.prefs.personal_session),
                    |d, id| {
                        d.child(self.button(
                            "source-chat",
                            I::Undo2,
                            if narrow { "" } else { "Source chat" },
                            Do::Select(0, id),
                            cx,
                        ))
                    },
                )
                .when(blank && !s.personal, |d| {
                    d.child(self.project_button(s, cx).max_w(relative(0.45)))
                })
                .when(!blank && !s.personal && !narrow, |d| {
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
                .when(!blank && !s.personal, |d| {
                    d.child(self.button("tree-page", I::GitFork, "", Do::Open(Menu::Tree), cx))
                        .child(self.button("tail", I::ArrowDown, "", Do::Bottom, cx))
                })
                .child(self.button("more", I::Ellipsis, "", Do::Open(Menu::Actions), cx))
                .when(!s.personal && self.hosts[self.host].ssh.is_empty(), |d| {
                    d.child(self.button(
                        "right-toggle",
                        I::PanelRight,
                        "",
                        Do::Project(ProjectAction::Toggle),
                        cx,
                    ))
                });
            let short = win.viewport_size().height < px(620.);
            let compact = width < px(580.);
            let brand_height = if short { 66. } else { 174. };
            let suggestions_height = if short || compact { 0. } else { 54. };
            // Balance the page header above the welcome group. Release the space
            // gradually as the first message moves the editor to the bottom.
            let offset = if short { 0. } else { 84. };
            let mut body = col().flex_1().min_h_0().w_full();
            // Keep the editor mounted when a local draft becomes a live session.
            if chat && (blank || (self.main_chat() && self.guide_open)) {
                body = body.child(self.welcome_message(short, cx));
            } else if blank {
                let size = if compact { 19. } else { 30. };
                body = body.child(grow().min_h_0()).child(
                    col()
                        .h(px(brand_height))
                        .min_h_0()
                        .overflow_hidden()
                        .items_center()
                        .gap_3()
                        .when(!short, |d| {
                            d.child(
                                svg()
                                    .data(include_bytes!("../../assets/workspace-planet.svg"))
                                    .w(px(144.))
                                    .h(px(94.))
                                    .text_color(p.accent.fill),
                            )
                        })
                        .child(
                            div()
                                .line_height(px(40.))
                                .text_size(px(size))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("What would you like to build?")),
                        ),
                );
                remaining = 1.;
            } else {
                let mut messages = col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex_basis(px((brand_height + 40. - suggestions_height) * remaining));
                if self.data().id == self.id {
                    let timeline = self.list.clone();
                    let viewport = chat.then(conversation::chat::Viewport::default);
                    let rows = viewport.clone();
                    let old_width = timeline.viewport_bounds().size.width;
                    messages = messages
                        .child(
                            list(
                                self.list.clone(),
                                cx.processor(move |desk, i, _, cx| match &rows {
                                    Some(viewport) => desk.chat_item(i, viewport.clone(), cx),
                                    None => desk.timeline_item(i, cx),
                                }),
                            )
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .when(!chat, |d| d.px(navigation::RAIL_INSET)),
                        )
                        .when_some(viewport, |d, viewport| {
                            d.child(self.chat_jump(viewport, cx))
                        })
                        .child(self.navigation(cx))
                        .child(Scrollbar::vertical(&self.list).mode(ScrollbarMode::Scrolling))
                        .on_children_prepainted(move |_, window, _| {
                            // GPUI drops all height hints on first layout and width changes.
                            if timeline.viewport_bounds().size.width != old_width {
                                timeline.clone().with_uniform_item_height(TIMELINE_ROW_HINT);
                                window.request_animation_frame();
                            }
                        })
                        .capture_any_mouse_down(cx.listener(
                            |desk, event: &MouseDownEvent, _, _| {
                                // Scrollbar clicks and drags bypass the list's wheel handler.
                                let bounds = desk.list.viewport_bounds();
                                if bounds.contains(&event.position)
                                    && event.position.x >= bounds.right() - Scrollbar::width()
                                {
                                    desk.rail_jump = None;
                                }
                            },
                        ));
                }
                body = body.child(messages);
            }
            if personal
                && self.data().id == self.id
                && let Some(prompt) = &self.data().live.directory_prompt
            {
                body = body.child(self.directory_card(prompt, cx));
            }
            if !chat
                && blank
                && let Some(hint) = self.executor_hint(cx)
            {
                body = body.child(
                    row()
                        .justify_center()
                        .child(conversation::column().child(hint)),
                );
            }
            body = body.child(self.composer(s, width < px(690.), cx));
            if blank && !chat && suggestions_height > 0. {
                let mut suggestions = row()
                    .h(px(suggestions_height))
                    .min_h_0()
                    .overflow_hidden()
                    .justify_center()
                    .gap_2()
                    .pt_3();
                for (id, icon, title, prompt) in [
                    (
                        "explain",
                        I::CodeXml,
                        "Explore codebase",
                        "Explain the structure and main modules of this codebase.",
                    ),
                    (
                        "debug",
                        I::Bug,
                        "Debug an issue",
                        "Help me debug this issue:",
                    ),
                    (
                        "review",
                        I::ClipboardCheck,
                        "Review changes",
                        "Review my uncommitted changes and point out potential risks.",
                    ),
                ] {
                    suggestions = suggestions.child(
                        self.button(id, icon, title, Do::Suggest(prompt), cx)
                            .rounded_full()
                            .border_1()
                            .border_color(p.border.default)
                            .h(px(36.))
                            .px_3(),
                    );
                }
                body = body.child(suggestions);
            }
            if remaining > 0. {
                body = body
                    .child(grow().min_h_0().flex_grow(remaining))
                    .child(div().h(px(offset * remaining)).min_h_0());
            }
            main = if chat {
                main.relative().child(body).when(!full_inspector, |d| {
                    d.child(self.chat_header(s, face, width, dock.title_width, cx))
                        .child(self.task_dock(&dock, cx))
                })
            } else {
                main.child(header).child(body)
            };
            if self.accepts_files() && self.menu == Menu::Closed && self.media.zoom.is_none() {
                main = main
                    .relative()
                    .on_drop(cx.listener(|desk, paths: &ExternalPaths, _, cx| {
                        desk.attach(
                            (desk.host, desk.id.clone()),
                            crate::attachments::Input::Paths(paths.0.to_vec()),
                            cx,
                        );
                    }))
                    .child(
                        col()
                            .absolute()
                            .inset_0()
                            .items_center()
                            .justify_center()
                            .opacity(0.)
                            .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(1.))
                            .bg(p.surface.canvas.opacity(0.88))
                            .border_2()
                            .border_color(p.accent.fill)
                            .rounded(px(PAGE_RADIUS))
                            .child(label(tr("Drop to reference original files"), p.accent.text)),
                    );
            }
        } else {
            header = header
                .child(grow().child(tr("Overview")))
                .child(self.button(
                    "header-agents",
                    I::Orbit,
                    if narrow { "" } else { "Agent center" },
                    Do::Open(Menu::Agents),
                    cx,
                ))
                .child(self.button(
                    "header-providers",
                    I::Boxes,
                    if narrow { "" } else { "Model center" },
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
                    .rounded_b(px(PAGE_RADIUS))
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
            .bg(p.surface.base)
            .text_color(p.foreground.primary)
            .text_size(px(14.))
            .line_height(px(22.))
            .font_family(cx.global::<Theme>().font_family.clone())
            .capture_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if s.question()
                    .is_some_and(|e| e.drafts[e.index].text.read(cx).is_composing())
                    || ((matches!(s.menu, Menu::Settings(_))
                        || (s.personal() && s.prefs.right_open))
                        && s.pa_panel.is_composing(cx))
                    || s.composing_commit(cx)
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
                if s.media.zoom.is_some() {
                    if k.key == "escape" {
                        s.close_zoom(cx);
                    }
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if s.memory_modal_key(k, w, cx)
                    || s.usage_modal_key(k, w, cx)
                    || s.work_modal_key(k, w, cx)
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if k.key == "escape" && s.bar.update(cx, |bar, cx| bar.close(cx)) {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                let action = if matches!(s.menu, Menu::Workbench | Menu::AllProjects) {
                    s.workbench_key(k, cx)
                } else if let Menu::Settings(page) = s.menu {
                    if k.key == "tab" && !k.modifiers.control {
                        // A modal must never tab into the hidden composer or another pane.
                        cx.stop_propagation();
                        w.prevent_default();
                        if s.settings.picker.is_none() {
                            if k.modifiers.shift {
                                w.focus_prev(cx);
                            } else {
                                w.focus_next(cx);
                            }
                            if !s.settings.modal.contains_focused(w, cx) {
                                s.settings.modal.focus(w, cx);
                            }
                        }
                        return;
                    }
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
                        Some(Do::Setting(Setting::Escape))
                    } else if k.modifiers.control && k.key == "tab" && s.settings.sheet.is_none() {
                        Some(Do::Open(Menu::Settings(page.adjacent(k.modifiers.shift))))
                    } else if (k.modifiers.control || k.modifiers.platform)
                        && k.key == "f"
                        && s.settings.sheet.is_none()
                    {
                        Some(Do::Setting(Setting::Search))
                    } else {
                        None
                    }
                } else if s.menu == Menu::Agents {
                    s.agent_key(&k.key, cx)
                } else if matches!(s.menu, Menu::Model | Menu::Effort) {
                    s.model_key(&k.key, cx)
                } else if k.key == "escape"
                    && s.menu == Menu::Tree
                    && s.tree.mode != tree::Mode::Read
                {
                    Some(Do::Tree(tree::Action::Compose(tree::Mode::Read)))
                } else if k.key == "escape" && s.menu != Menu::Closed {
                    Some(Do::Open(Menu::Closed))
                } else if k.key == "escape" && s.personal() && tasks_expanded {
                    Some(Do::FoldTasks)
                } else if k.key == "escape" && s.personal() && s.prefs.right_open {
                    Some(Do::TogglePersonal)
                } else if k.key == "escape"
                    && s.menu == Menu::Closed
                    && s.current()
                        .is_some_and(|session| session.state == "running")
                {
                    Some(Do::Call(Request::Stop { id: s.id.clone() }))
                } else if k.modifiers.control || k.modifiers.platform {
                    match k.key.as_str() {
                        "," => Some(Do::Open(Menu::Settings(Page::Cosmos))),
                        "e" if k.modifiers.shift && s.menu == Menu::Closed => {
                            Some(if s.personal() {
                                Do::Engineering
                            } else {
                                Do::Home
                            })
                        }
                        "n" => Some(Do::NewHere),
                        "b" => Some(Do::ToggleBar),
                        "k" => Some(Do::Open(Menu::Find)),
                        "t" if !s.personal() && s.blank().is_none() && s.current().is_some() => {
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
        if let Some(left) = layout.left
            && self.menu != Menu::Drawer
        {
            root = root.child(
                self.sidebar_view
                    .clone()
                    .cached(StyleRefinement::default().w(left).h_full().flex_shrink_0()),
            );
        }
        // Keep overlays on the full workspace, outside the clipped page.
        if !full_inspector {
            root = root.child(
                grow()
                    .h_full()
                    .when(!chat, |d| {
                        d.pr(px(PAGE_INSET))
                            .pb(px(PAGE_INSET))
                            .when(layout.left.is_none(), |d| d.pl(px(PAGE_INSET)))
                            .when(!CUSTOM_TITLE_BAR, |d| d.pt(px(PAGE_INSET)))
                    })
                    .child(main),
            );
        }
        if let Some(left) = layout.left {
            root = root.child(self.resize_handle(Side::Left, left, cx));
        }
        if let Some(right) = layout.right {
            if full_inspector && !chat {
                root = root.child(self.right_bar(right, cx));
            } else if full_inspector {
                // There is no adjacent chat column at phone widths. Keep the
                // chat controls in a separate strip above the full-width pane.
                let strip = div()
                    .relative()
                    .min_h(px(78.))
                    .flex_shrink_0()
                    .when_some(self.current(), |d, s| {
                        d.child(self.chat_header(s, None, width, dock.title_width, cx))
                    })
                    .child(self.task_dock(&dock, cx));
                root = root.child(
                    col()
                        .size_full()
                        .occlude()
                        .bg(p.surface.canvas)
                        .child(strip)
                        .child(grow().min_h_0().child(panel.unwrap())),
                );
            } else {
                root = root
                    .child(panel.unwrap_or_else(|| self.right_bar(right, cx)))
                    .child(self.resize_handle(Side::Right, right, cx));
            }
        }
        root = root.children(popup);
        if self.menu == Menu::Closed
            && self.personal()
            && self.prefs.right_open
            && self.prefs.personal_tab == 2
        {
            root = root.children(self.memory_dialog(cx));
        }
        if self.copied.is_some() {
            root = root.child(
                div()
                    .absolute()
                    .bottom_4()
                    .right_4()
                    .rounded_lg()
                    .shadow_lg()
                    .px_4()
                    .py_2()
                    .bg(p.surface.elevated)
                    .child(tr("Remote path copied")),
            );
        }
        if let Some(image) = self.media.zoom.clone() {
            root = root.child(
                div()
                    .id("large-image")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .overflow_hidden()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(p.surface.canvas.opacity(0.96))
                    .p_6()
                    .cursor_pointer()
                    .child(
                        img(image)
                            .size_full()
                            .min_w_0()
                            .min_h_0()
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(div().absolute().top_2().right_2().child(glyph(I::X, 20.)))
                    .on_click(cx.listener(|d, _, _, cx| d.close_zoom(cx))),
            );
        }
        let mut shell = col().size_full();
        if CUSTOM_TITLE_BAR {
            let navigation = compact_brand.map(|brand| row().gap_1().child(brand).child(toggle()));
            shell = shell.child(title_bar(win, p, navigation));
        } else if let Some(brand) = compact_brand {
            shell = shell.child(row().bg(p.surface.base).h(px(44.)).pl_3().child(brand));
        }
        shell.child(root).when(self.sidebar_resize.is_some(), |d| {
            d.child(self.resize_overlay(layout, cx))
        })
    }
}
