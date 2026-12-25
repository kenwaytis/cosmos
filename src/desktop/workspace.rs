use super::sidebars::{Layout, Side};
use super::*;
use gpui_component::scroll::{Scrollbar, ScrollbarMode};

const DISCUSSION_HEIGHT: f32 = 36.;

impl Desk {
    // GPUI resolves input actions (including Enter and MoveUp) before key-down
    // listeners. Intercept only registered chords, in this Desk's own window.
    pub(crate) fn install_shortcuts(win: &Window, cx: &mut Context<Self>) {
        let window = win.window_handle().window_id();
        let desk = cx.weak_entity();
        let subscription = cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle().window_id() != window
                || event.input_preference == InputPreference::CharacterInput
            {
                return;
            }
            let k = &event.keystroke;
            let _ = desk.update(cx, |s, cx| {
                if s.shortcut_key(k, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation();
                }
            });
        });
        cx.on_release(move |_, _| drop(subscription)).detach();
    }
    fn shortcut_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        use shortcuts::Scope;
        if let Some(s) = self.settings.recorder.active {
            if matches!(self.menu, Menu::Settings(_)) && self.settings.modal.is_focused(w) {
                self.record_shortcut(s, k, cx);
                return true;
            }
            self.settings.recorder = Default::default();
            cx.notify();
        }
        if self.tree.mode != tree::Mode::Read
            && self.edit.focus_handle(cx).is_focused(w)
            && !self.key_composing(cx)
        {
            let action = match k.key.as_str() {
                "escape" => Some(tree::Action::Compose(tree::Mode::Read)),
                "enter" if k.modifiers.control || k.modifiers.platform => {
                    Some(tree::Action::Commit)
                }
                _ => None,
            };
            if let Some(action) = action {
                self.act(Do::Tree(action), w, cx);
                return true;
            }
        }
        let bindings = &self.prefs.shortcuts;
        let composer = self.reader.is_none()
            && self.menu == Menu::Closed
            && self.editor.focus_handle(cx).is_focused(w);
        let action = if let Menu::Settings(page) = self.menu {
            if self.settings.sheet.is_some() || theme::current_preview(cx).is_some() {
                return false;
            }
            match bindings.resolve(k, Scope::Preferences) {
                Some(Shortcut::Search) => Do::Setting(Setting::Search),
                Some(Shortcut::Next) => Do::Open(Menu::Settings(page.adjacent(false))),
                Some(Shortcut::Previous) => Do::Open(Menu::Settings(page.adjacent(true))),
                _ => return false,
            }
        } else if matches!(self.menu, Menu::Agents | Menu::Model | Menu::Effort) {
            return false;
        } else {
            let shortcut = bindings.resolve(k, Scope::Workspace).or_else(|| {
                if composer {
                    bindings.resolve(k, Scope::Composer)
                } else {
                    None
                }
            });
            match shortcut {
                _ if composer
                    && k.key == "tab"
                    && !k.modifiers.modified()
                    && self.current().is_some_and(|s| !s.personal) =>
                {
                    Do::ToggleDiscussion
                }
                Some(Shortcut::Settings) => Do::Open(Menu::Settings(Page::Cosmos)),
                Some(Shortcut::Home) if self.menu == Menu::Closed => Do::Home,
                Some(Shortcut::New) => Do::NewHere,
                Some(Shortcut::Sidebar) => Do::ToggleBar,
                Some(Shortcut::Find) => Do::Open(Menu::Find),
                Some(Shortcut::Tree | Shortcut::Model | Shortcut::Recall)
                    if self.reader.is_some() =>
                {
                    return false;
                }
                Some(Shortcut::Tree)
                    if !self.personal() && self.blank().is_none() && self.current().is_some() =>
                {
                    Do::Open(if self.menu == Menu::Tree {
                        Menu::Closed
                    } else {
                        Menu::Tree
                    })
                }
                Some(Shortcut::Model) if self.current().is_some() => Do::Open(Menu::Model),
                Some(Shortcut::Recall)
                    if self.data().id == self.id && self.editor.read(cx).value().is_empty() =>
                {
                    let Some(id) = self
                        .data()
                        .queue
                        .iter()
                        .filter(|p| p.editable())
                        .map(|p| p.id)
                        .max()
                    else {
                        return false;
                    };
                    Do::Recall(id)
                }
                Some(s @ (Shortcut::Send | Shortcut::Alternate | Shortcut::Newline)) => {
                    if self.key_composing(cx) || self.media.zoom.is_some() {
                        return false;
                    }
                    // Reuse the textarea's submit and newline behavior, including selection and undo.
                    w.dispatch_action(
                        Box::new(gpui_component::input::Enter {
                            secondary: s == Shortcut::Alternate,
                            shift: s == Shortcut::Newline,
                        }),
                        cx,
                    );
                    return true;
                }
                // Do not let a cleared/reassigned Enter chord invoke the built-in textarea action.
                _ if composer && k.key == "enter" => return !self.key_composing(cx),
                _ => return false,
            }
        };
        if self.key_composing(cx) || self.media.zoom.is_some() {
            return false;
        }
        if !self.modal_key(k, w, cx) {
            self.act(action, w, cx);
        }
        true
    }
    fn key_composing(&self, cx: &App) -> bool {
        self.question()
            .is_some_and(|e| e.drafts[e.index].text.read(cx).is_composing())
            || ((matches!(self.menu, Menu::Settings(_)) || self.prefs.right_open)
                && self.pa_panel.is_composing(cx))
            || self.composing_commit(cx)
            || self.editor.read(cx).is_composing()
            || self.field.read(cx).is_composing()
            || self.key.read(cx).is_composing()
            || self.task.read(cx).is_composing()
            || self.edit.read(cx).is_composing()
            || self.settings.composing(cx)
    }
    fn modal_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.memory_modal_key(k, w, cx)
            || self.usage_modal_key(k, w, cx)
            || self.work_modal_key(k, w, cx)
    }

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
        let mut area = conversation::column().gap_2().pt_2().pb(px(16.));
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
        let input = col()
            .capture_action(cx.listener(Self::paste_image))
            .w_full();
        let input = input
            .rounded(px(22.))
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
            .px(px(16.))
            .py(px(12.))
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
                    .when(self.accepts_files(), |d| {
                        d.child(self.button("attach", I::Plus, "", Do::Attach, cx))
                    })
                    .child(self.child_shortcut(compact, cx))
                    .when(
                        interactive && !self.editor.read(cx).value().is_empty() && !compact,
                        |d| {
                            d.child(self.button(
                                "chat-timing",
                                I::ArrowLeftRight,
                                if self.prefs.send_timing == SendTiming::AfterRun {
                                    "After completion"
                                } else {
                                    "Next step"
                                },
                                Do::ChatTiming,
                                cx,
                            ))
                        },
                    )
                    .child(self.agent_button(s, compact, cx))
                    .child(self.model_button(s, cx))
                    .child(self.composer_action(s, cx)),
            );
        // Only the strip takes additional space. Its background extends behind
        // the existing rounded corners without changing the textarea or toolbar.
        let input = col()
            .relative()
            .w_full()
            .when(!s.personal && self.discussing(), |d| {
                let ink = p.status.info;
                let close = row()
                    .id("close-discussion")
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |d| d.bg(ink.opacity(0.10)))
                    .child(tr("Dismiss"))
                    .child(
                        div()
                            .border_1()
                            .border_color(ink.opacity(0.35))
                            .rounded(px(5.))
                            .px_1()
                            .text_size(px(11.))
                            .child("Tab"),
                    )
                    .on_click(
                        cx.listener(|desk, _, win, cx| desk.act(Do::ToggleDiscussion, win, cx)),
                    );
                d.pt(px(DISCUSSION_HEIGHT)).child(
                    col()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(DISCUSSION_HEIGHT + 22.))
                        .rounded(px(22.))
                        .bg(ink.opacity(0.10))
                        .child(
                            row()
                                .h(px(DISCUSSION_HEIGHT))
                                .pl_4()
                                .pr_2()
                                .text_color(ink)
                                .text_size(px(13.))
                                .child(tr("Discussion mode"))
                                .child(grow())
                                .child(close),
                        ),
                )
            })
            .child(input);
        area = area.child(input);
        if !blank {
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
            let hint = |title: &str, shortcut| {
                let mut tip = tr(title).to_owned();
                if let Some(key) = self.prefs.shortcuts.label(shortcut) {
                    tip.push_str(&format!(" · {key}"));
                }
                tip
            };
            let mut tip = hint("Send", Shortcut::Send);
            if !text.starts_with('!')
                && let Some(mode) = self.running_timing(s, false)
            {
                tip = hint(mode.label(), Shortcut::Send);
                if let Some(other) = self.running_timing(s, true).filter(|m| *m != mode)
                    && self.prefs.shortcuts.label(Shortcut::Alternate).is_some()
                {
                    tip.push('\n');
                    tip.push_str(&hint(other.label(), Shortcut::Alternate));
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
                content = content.child(label(
                    tr("Legacy links only authorize queued deliveries"),
                    p.foreground.secondary,
                ));
                for id in &self.data().links {
                    let title = self
                        .data()
                        .sessions
                        .iter()
                        .find(|s| s.id == *id)
                        .map_or_else(|| clip(id, 8), |s| s.title.clone());
                    choices.push((
                        I::X,
                        format!("{} · {title}", tr("Disconnect")),
                        Do::Call(Request::Link {
                            id: self.id.clone(),
                            peer: id.clone(),
                            connected: false,
                        }),
                    ));
                }
            }
            Menu::Delete(n, ref id, _) => {
                if let Some(session) = self.machines[n]
                    .data
                    .sessions
                    .iter()
                    .find(|s| !s.personal && s.id == *id)
                {
                    content = content
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(session_title(&session.title)),
                        )
                        .child(
                            label(
                                format!("{} · {}", self.hosts[n].name, session.path),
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
                    choices.extend(self.find_sessions(&value));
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
                        if !s.personal && !self.data().links.is_empty() {
                            choices.push((
                                I::MessageSquare,
                                "Session connections".into(),
                                Do::Open(Menu::Links),
                            ));
                        }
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
                    if self.main_chat() {
                        choices.retain(|(_, _, a)| {
                            !matches!(a, Do::Change(key,_) if key=="pinned")
                                && !matches!(a, Do::Open(Menu::Rename(..)))
                        });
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

fn title_bar(win: &Window, p: &Ink, leading: Div, caption: Div, trailing: Div) -> impl IntoElement {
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
        .child(leading)
        .child(
            grow().child(
                TitleBar::new()
                    .window_controls(false)
                    .bg(p.surface.base)
                    .border_b(px(0.))
                    .h(height)
                    .child(caption),
            ),
        )
        .child(trailing)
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
        for (n, link) in self.links.iter().enumerate() {
            if link.overloaded.replace(false) {
                self.error = format!("{} · Busy · request not sent", self.hosts[n].name);
                self.tree.busy = false;
            }
        }
        self.sync_model_editor(win, cx);
        self.sync_tools(win, cx);
        let personal = self.personal();
        let layout = Layout::new(win.viewport_size().width, &self.prefs, self.tools_visible());
        let full_inspector = layout.right == Some(win.viewport_size().width);
        // A background sync, inactive window or history review is not a read.
        if personal
            && self.reader.is_none()
            && !self.guide_open
            && !full_inspector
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
        let chat = personal && self.menu != Menu::Tree;
        // The composer is unmounted while the inspector owns the viewport.
        // Keep Esc and workspace shortcuts on a mounted focus path after a
        // resize, closing a popover, or returning from a project.
        if (full_inspector || self.reader.is_some())
            && self.menu == Menu::Closed
            && self.editor.focus_handle(cx).is_focused(win)
        {
            self.focus.focus(win, cx);
        }
        let width = layout.page;
        self.bar
            .update(cx, |bar, cx| bar.configure(self, width, cx));
        let popup = (!matches!(self.menu, Menu::Closed | Menu::Tree)).then(|| self.popup(win, cx));
        let panel = layout.right.map(|width| self.right_bar(width, cx));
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
        let mut caption = row()
            .min_w_0()
            .w_full()
            .pl_3()
            .gap_2()
            .text_size(px(14.))
            .text_color(p.foreground.primary);
        let mut actions = row().gap_1().flex_shrink_0();
        let mut main = col()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .rounded(px(PAGE_RADIUS))
            .overflow_hidden()
            .bg(p.surface.canvas);
        if self.resume && self.current().is_none() {
            let m = &self.machines[self.host];
            main = main.child(
                col()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(label(m.status(), p.foreground.secondary))
                    .when(!m.error.is_empty(), |d| {
                        d.child(label(clip(&diagnostic(&m.error), 220), p.status.error))
                            .child(self.button(
                                "home-retry",
                                I::RefreshCw,
                                "Retry",
                                Do::Retry(self.host),
                                cx,
                            ))
                    }),
            );
        } else if self.menu == Menu::Tree {
            caption = caption.child(tr("Conversation Tree"));
            main = main.child(self.tree_page(width, cx));
        } else if self.reader.is_some() {
            caption = caption.child(tr("Sub Agents"));
            main = main.child(self.child_page(width, cx));
        } else if let Some(s) = self.current() {
            let blank = self.blank().is_some();
            let display = if s.personal {
                self.identity.name.clone()
            } else {
                session_title(&s.title)
            };
            if blank && !s.personal {
                actions = actions.child(self.project_button(s, cx).max_w(px(162.)));
            } else {
                if !narrow && !s.personal {
                    let project = leaf(&s.path).to_string();
                    caption = caption
                        .child(
                            label(project, p.foreground.secondary)
                                .text_size(px(13.))
                                .max_w(relative(0.45))
                                .truncate(),
                        )
                        .child(glyph(I::ChevronRight, 14.));
                }
                caption = caption.child(
                    grow()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(display),
                );
            }
            if !self.machines[self.host].online {
                caption = caption.child(
                    label(
                        tr("Connection lost · reconnecting automatically"),
                        p.status.error,
                    )
                    .max_w(relative(0.5))
                    .truncate(),
                );
            }
            if let Some(id) = self.source_chat() {
                actions = actions.child(self.button(
                    "source-chat",
                    I::Undo2,
                    if narrow { "" } else { "Source chat" },
                    Do::Select(0, id),
                    cx,
                ));
            }
            actions =
                actions.child(self.button("more", I::Ellipsis, "", Do::Open(Menu::Actions), cx));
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
                // The welcome page centers the composer between two spacers.
                // Take the strip's height entirely from the upper spacer.
                let strip = if self.discussing() {
                    DISCUSSION_HEIGHT
                } else {
                    0.
                };
                body = body.child(grow().min_h_0().mt(px(-strip))).child(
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
                    let viewport = conversation::chat::Viewport::default();
                    let rows = viewport.clone();
                    let old_width = timeline.viewport_bounds().size.width;
                    messages = messages
                        .child(
                            list(
                                self.list.clone(),
                                cx.processor(move |desk, i, _, cx| {
                                    desk.chat_item(i, rows.clone(), layout.transcript_width(), cx)
                                }),
                            )
                            .flex_1()
                            .w_full()
                            .min_h_0(),
                        )
                        .child(self.chat_jump(viewport, cx))
                        .child(self.navigation(layout.transcript_width(), cx))
                        .child(Scrollbar::vertical(&self.list).mode(ScrollbarMode::Hover))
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
            main = main.child(body);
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
            caption = caption.child(tr("Overview"));
            actions = actions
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
            main = main.child(self.overview(cx));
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
                if w.default_prevented() || s.key_composing(cx) {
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
                if s.modal_key(k, w, cx) {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                if k.key == "escape" && s.bar.update(cx, |bar, cx| bar.close(cx)) {
                    cx.stop_propagation();
                    w.prevent_default();
                    return;
                }
                let action = if let Menu::Settings(_) = s.menu {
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
                    } else {
                        None
                    }
                } else if s.menu == Menu::Agents {
                    s.agent_key(&k.key, cx)
                } else if matches!(s.menu, Menu::Model | Menu::Effort) {
                    s.model_key(&k.key, cx)
                } else if k.key == "escape"
                    && matches!(s.menu, Menu::Tree | Menu::Closed)
                    && s.tree.mode != tree::Mode::Read
                {
                    Some(Do::Tree(tree::Action::Compose(tree::Mode::Read)))
                } else if k.key == "escape" && s.menu != Menu::Closed {
                    Some(Do::Open(Menu::Closed))
                } else if s.reader.is_some() && s.menu == Menu::Closed && !full_inspector {
                    match k.key.as_str() {
                        "escape" => Some(Do::Child(subagents::Action::Back)),
                        "left" if s.focus.is_focused(w) && k.modifiers == Modifiers::default() => {
                            Some(Do::Child(subagents::Action::Previous))
                        }
                        "right" if s.focus.is_focused(w) && k.modifiers == Modifiers::default() => {
                            Some(Do::Child(subagents::Action::Next))
                        }
                        _ => None,
                    }
                } else if k.key == "escape" && s.prefs.right_open {
                    Some(Do::Project(ProjectAction::Toggle))
                } else if k.key == "escape"
                    && s.menu == Menu::Closed
                    && s.current()
                        .is_some_and(|session| session.state == "running")
                {
                    Some(Do::Call(Request::Stop { id: s.id.clone() }))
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
                    .pb(px(PAGE_INSET))
                    .when(layout.right.is_none(), |d| d.pr(px(PAGE_INSET)))
                    .when(layout.left.is_none(), |d| d.pl(px(PAGE_INSET)))
                    .child(main),
            );
        }
        if let Some(left) = layout.left {
            root = root.child(self.resize_handle(Side::Left, left, cx));
        }
        if let Some(right) = layout.right {
            root = root.children(panel);
            if !full_inspector {
                root = root.child(self.resize_handle(Side::Right, right, cx));
            }
        }
        root = root.children(popup);
        if self.menu == Menu::Closed
            && self.prefs.right_open
            && !self.tools.project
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
        let leading = row()
            .gap_2()
            .pl_3()
            .pr_2()
            .w(layout.left.unwrap_or(px(54.)))
            .flex_shrink_0()
            .when(layout.left.is_some(), |d| {
                d.child(mark(23.))
                    .child(
                        div()
                            .text_color(p.foreground.primary)
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(18.))
                            .child("Cosmos"),
                    )
                    .child(grow())
            })
            .child(self.button("bar", I::PanelLeft, "", Do::ToggleBar, cx));
        let controls = if CUSTOM_TITLE_BAR { 132. } else { 0. };
        let trailing = actions.child(
            row()
                .pl_1()
                .w(
                    (layout.right.filter(|_| !full_inspector).unwrap_or_default() - px(controls))
                        .max(px(40.)),
                )
                .child(self.button(
                    "right-toggle",
                    I::PanelRight,
                    "",
                    Do::Project(ProjectAction::Toggle),
                    cx,
                )),
        );
        let mut shell = col().size_full().bg(p.surface.base);
        if CUSTOM_TITLE_BAR {
            shell = shell.child(title_bar(win, p, leading, caption, trailing));
        } else {
            shell = shell.child(
                row()
                    .flex_shrink_0()
                    .h(px(52.))
                    .child(leading)
                    .child(grow().child(caption))
                    .child(trailing),
            );
        }
        shell.child(root).when(self.sidebar_resize.is_some(), |d| {
            d.child(self.resize_overlay(layout, cx))
        })
    }
}
