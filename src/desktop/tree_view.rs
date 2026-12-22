use super::*;
use crate::tree::{Action, Filter, Mode, Rail};

const HEIGHT: f32 = 39.;
const PITCH: f32 = 20.;
fn tracks(rail: Rail, lanes: usize, active: bool, p: &Ink) -> Div {
    let x = |lane: usize| px(12. + PITCH * lane as f32);
    let dot_x = x(rail.lane);
    let marker = div()
        .absolute()
        .left(dot_x - px(5.))
        .top(px(HEIGHT / 2. - 5.))
        .size(px(10.))
        .rounded_full()
        .border_2()
        .border_color(if active { p.graph.active } else { p.graph.line })
        .bg(if active {
            p.graph.active
        } else {
            p.surface.canvas
        });
    div()
        .relative()
        .w(px(4. + lanes as f32 * PITCH))
        .h(px(HEIGHT))
        .flex_shrink_0()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, win, cx| {
                    let p = cx.ink();
                    let mid = bounds.center().y;
                    let top = bounds.top();
                    let end = bounds.bottom();
                    let pt = |i, y| point(bounds.left() + x(i), y);
                    // Paint through-lines and branches within the row bounds so scrolling
                    // doesn't require the parent row (or its children) to be mounted.
                    for highlighted in [false, true] {
                        let mut path = PathBuilder::stroke(px(if highlighted { 2. } else { 1.25 }));
                        if rail.incoming && active == highlighted {
                            path.move_to(pt(rail.lane, top));
                            path.line_to(pt(rail.lane, mid));
                        }
                        for (i, line) in rail.through.iter().enumerate() {
                            if *line == Some(highlighted) {
                                path.move_to(pt(i, top));
                                path.line_to(pt(i, end));
                            }
                            if rail.outgoing[i] == Some(highlighted) {
                                path.move_to(pt(rail.lane, mid));
                                path.cubic_bezier_to(
                                    pt(i, end),
                                    pt(rail.lane, mid + px(12.)),
                                    pt(i, end - px(12.)),
                                );
                            }
                        }
                        if let Ok(path) = path.build() {
                            win.paint_path(
                                path,
                                if highlighted {
                                    p.graph.active
                                } else {
                                    p.graph.line
                                },
                            );
                        }
                    }
                },
            )
            .size_full(),
        )
        .child(marker)
}
fn action(a: Action) -> Do {
    Do::Tree(a)
}
impl Desk {
    pub(super) fn path_idle(&self) -> bool {
        self.machines[self.host].online
            && self
                .current()
                .is_some_and(|s| s.state != "running" && s.queued == 0)
    }
    fn can_change_path(&self) -> bool {
        self.path_idle() && self.current().is_some_and(|s| s.head == self.tree.expected)
    }
    // A chat edit borrows the tree composer, but never changes the main draft.
    pub(crate) fn remeasure_edit(&self) {
        if let Some(ix) = self.tree.inline_row
            && ix < self.list.item_count()
        {
            self.list.remeasure_items(ix..ix + 1);
        }
    }
    fn can_submit_edit(&self, text: &str) -> bool {
        let original = match self.tree.inline_row {
            Some(ix) => self
                .timeline
                .rows
                .get(ix)
                .and_then(|r| r.entry(self.data())),
            None => self.tree.preview.as_ref(),
        };
        self.tree.mode.can_submit(
            text,
            original
                .filter(|e| Some(e.id) == self.tree.selected && e.kind == "user")
                .map(|e| e.text.as_str()),
        )
    }
    fn focus_edit(&self, value: String, win: &mut Window, cx: &mut Context<Self>) {
        self.edit.update(cx, |f, cx| {
            f.set_value(value, win, cx);
            f.focus(win, cx);
        });
    }
    pub(crate) fn tree_action(&mut self, a: Action, win: &mut Window, cx: &mut Context<Self>) {
        // Search can preview old paths, but must never change a personal chat's head.
        if self.personal() && !a.read_only() {
            return;
        }
        if self.tree.busy {
            return;
        }
        if self.menu != Menu::Tree {
            match a {
                Action::Locate(_) => self.act(Do::Open(Menu::Tree), win, cx),
                Action::EditMessage { node, row }
                    if self.menu == Menu::Closed
                        && self.tree.mode == Mode::Read
                        && self.path_idle()
                        && self.data().id == self.id =>
                {
                    let Some(e) = self
                        .timeline
                        .rows
                        .get(row)
                        .and_then(|r| r.entry(self.data()))
                        .filter(|e| e.id == node && e.kind == "user")
                    else {
                        return;
                    };
                    let value = e.text.clone();
                    self.tree.expected = self.current().unwrap().head;
                    self.tree.selected = Some(node);
                    self.tree.inline_row = Some(row);
                    self.tree.mode = Mode::Edit;
                    self.list.pause_following_tail();
                    self.remeasure_edit();
                    self.focus_edit(value, win, cx);
                    cx.notify();
                    return;
                }
                Action::Compose(Mode::Read) if self.tree.inline_row.is_some() => {
                    self.remeasure_edit();
                    self.tree = Default::default();
                    self.focus.focus(win, cx);
                    cx.notify();
                    return;
                }
                Action::Commit if self.menu == Menu::Closed && self.tree.inline_row.is_some() => {}
                _ => return,
            }
        }
        if self.tree.mode != Mode::Read && matches!(a, Action::Select(_) | Action::Locate(_)) {
            return;
        }
        let id = self.id.clone();
        match a {
            Action::EditMessage { .. } => return,
            Action::Select(node) | Action::Locate(node) => {
                if matches!(a, Action::Locate(_)) {
                    self.tree.filter = Filter::All;
                    self.field.update(cx, |f, cx| f.set_value("", win, cx));
                }
                self.tree.mode = Mode::Read;
                self.tree.selected = (node > 0).then_some(node);
                self.tree.preview = None;
                self.tree.rebuild(&self.field.read(cx).value());
                if matches!(a, Action::Locate(_)) {
                    self.tree.reveal(node);
                }
                if node > 0 {
                    self.request(Request::Preview { id, node });
                }
            }
            Action::ToggleDetails | Action::Filter => {
                if matches!(a, Action::Filter) {
                    self.tree.filter = self.tree.filter.next();
                } else {
                    self.tree.details = !self.tree.details;
                    self.tree.filter = Filter::All;
                }
                self.tree.rebuild(&self.field.read(cx).value());
                self.tree
                    .reveal(self.tree.selected.unwrap_or(self.tree.head));
            }
            Action::Compose(mode) => {
                let Some(e) = &self.tree.preview else { return };
                let value = match mode {
                    Mode::Edit => e.text.clone(),
                    _ => String::new(),
                };
                self.tree.mode = mode;
                if mode == Mode::Read {
                    self.focus.focus(win, cx)
                } else {
                    self.focus_edit(value, win, cx);
                }
            }
            Action::Commit | Action::Jump => {
                let Some(node) = self.tree.selected else {
                    return;
                };
                if (self.menu == Menu::Tree && self.tree.preview.is_none())
                    || !self.can_change_path()
                {
                    return;
                }
                let text = self.edit.read(cx).value().trim().to_string();
                if matches!(a, Action::Commit) && !self.can_submit_edit(&text) {
                    return;
                }
                let expected = Some(self.tree.expected);
                let request = match (a, self.tree.mode) {
                    (Action::Jump, Mode::Read) => Request::Jump { id, node, expected },
                    (Action::Commit, Mode::Edit) => Request::Edit {
                        id,
                        node,
                        text,
                        expected,
                    },
                    (Action::Commit, Mode::Branch) => Request::Branch {
                        id,
                        node,
                        text,
                        expected,
                    },
                    _ => return,
                };
                self.tree.busy = true;
                self.request(request);
            }
        }
        cx.notify();
    }
    fn tree_row(&self, ix: usize, compact: bool, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let tree = &self.tree;
        let r = &tree.rows[ix];
        let n = &tree.nodes[r.index];
        let color = if n.failed {
            p.status.error
        } else if n.active {
            p.accent.text
        } else {
            p.foreground.secondary
        };
        let selected = tree.selected == Some(n.id);
        let mut d = click(
            ("tree-node", n.id as usize),
            action(Action::Select(n.id)),
            cx,
        )
        .h(px(HEIGHT))
        .w_full()
        .px_2()
        .rounded_md()
        .gap_2()
        .text_size(px(13.))
        .when(selected, |d| d.bg(p.interaction.selected))
        .when(!selected, |d| d.hover(move |d| d.bg(p.interaction.hover)))
        .child(tracks(r.rail.clone(), tree.lanes, n.active, p))
        .child(
            label(format!("#{}", n.id), color)
                .font_family(mono())
                .w(px(48.))
                .flex_shrink_0(),
        )
        .when(!compact, |d| {
            d.child(
                label(
                    tr(&n.kind).to_owned(),
                    if n.failed {
                        p.status.error
                    } else {
                        p.foreground.secondary
                    },
                )
                .w(px(68.))
                .truncate()
                .flex_shrink_0(),
            )
        });
        if n.parent > 0 && !r.rail.incoming {
            d = d.child(label(format!("← #{}", n.parent), p.foreground.muted));
        }
        let text = if n.preview.is_empty() {
            tr(&n.kind).to_owned()
        } else {
            timeline::single_line(&n.preview)
        };
        d.child(
            grow()
                .truncate()
                .when(n.kind == "user", |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(if n.failed {
                    p.status.error
                } else if selected {
                    p.interaction.selected_foreground
                } else if matches!(n.kind.as_str(), "call" | "tool") {
                    p.foreground.secondary
                } else {
                    p.foreground.primary
                })
                .child(text),
        )
        .when(r.forks > 1, |d| {
            d.child(
                row()
                    .gap_1()
                    .text_color(p.foreground.secondary)
                    .child(glyph(I::GitFork, 13.))
                    .child(label(r.forks.to_string(), p.foreground.secondary)),
            )
        })
        .when(n.id == tree.head, |d| {
            d.child(
                label("Head", p.accent.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .px_2()
                    .rounded_md()
                    .bg(if selected {
                        p.surface.elevated
                    } else {
                        p.interaction.selected
                    }),
            )
        })
        .when(!compact, |d| {
            d.child(
                label(clock(n.at), p.foreground.muted)
                    .font_family(mono())
                    .flex_shrink_0(),
            )
        })
    }
    pub(super) fn message_editor(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let edit = self.tree.mode == Mode::Edit;
        let mut controls = row().gap_2().justify_end().flex_wrap();
        if self.tree.busy {
            controls = controls.child(label(tr("Running…"), p.foreground.secondary));
        } else {
            controls = controls.child(self.button(
                "cancel-tree",
                I::X,
                "Cancel",
                action(Action::Compose(Mode::Read)),
                cx,
            ));
            if self.can_change_path() {
                controls = controls.child(
                    self.primary(
                        "commit-tree",
                        I::ArrowUp,
                        if edit { "Resend" } else { "Send" },
                        action(Action::Commit),
                        cx,
                    )
                    .when(!self.can_submit_edit(&self.edit.read(cx).value()), |d| {
                        d.opacity(0.45).cursor_default()
                    }),
                );
            } else {
                controls = controls.child(label(
                    tr("Stop, resolve the queue and refresh to switch."),
                    p.foreground.secondary,
                ));
            }
        }
        col()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .p_3()
            .gap_2()
            .bg(p.surface.input)
            .border_1()
            .border_color(p.accent.fill)
            .rounded(px(14.))
            .child(
                row()
                    .gap_2()
                    .text_color(p.accent.text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(glyph(if edit { I::Pencil } else { I::GitFork }, 15.))
                    .child(tr(if edit {
                        "Edit message"
                    } else {
                        "Branch from here"
                    })),
            )
            .child(
                Textarea::new(&self.edit)
                    .bg(p.surface.input)
                    .disabled(self.tree.busy)
                    .appearance(false)
                    .bordered(false),
            )
            .when(edit, |d| {
                d.child(label(
                    tr("Resending creates a new branch and keeps the original conversation."),
                    p.foreground.secondary,
                ))
            })
            .child(controls)
    }
    fn tree_inspector(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let t = &self.tree;
        let area = col()
            .min_h_0()
            .min_w_0()
            .bg(p.surface.elevated)
            .overflow_hidden();
        let Some(node) = t.selected else {
            return area
                .items_center()
                .justify_center()
                .child(label(tr("Select a node"), p.foreground.secondary));
        };
        let Some(e) = &t.preview else {
            return area
                .p_4()
                .child(label(tr("Running…"), p.foreground.secondary));
        };
        let mut bar = row()
            .gap_1()
            .flex_wrap()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border.default)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Node preview")),
            )
            .child(label(format!("#{node}"), p.foreground.secondary))
            .child(grow());
        if t.mode == Mode::Read {
            if e.parent > 0 {
                bar = bar.child(self.button(
                    "tree-parent",
                    I::ArrowUp,
                    &format!("#{}", e.parent),
                    action(Action::Locate(e.parent)),
                    cx,
                ));
            }
            if let Some((i, ids)) = t.node(node).and_then(|n| t.siblings(n)) {
                bar = bar
                    .child(self.button(
                        "tree-prev",
                        I::ChevronUp,
                        "",
                        action(Action::Locate(ids[(i + ids.len() - 1) % ids.len()])),
                        cx,
                    ))
                    .child(label(
                        format!("{} / {}", i + 1, ids.len()),
                        p.foreground.secondary,
                    ))
                    .child(self.button(
                        "tree-next",
                        I::ChevronDown,
                        "",
                        action(Action::Locate(ids[(i + 1) % ids.len()])),
                        cx,
                    ));
            }
        }
        let mut area = area.child(bar);
        let mut body = col()
            .id((
                if t.mode == Mode::Edit {
                    "node-edit"
                } else {
                    "node-body"
                },
                node as usize,
            ))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .gap_2()
            .text_size(px(14.))
            .line_height(px(23.))
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr(&e.kind).to_owned()),
                    )
                    .child(label(clock(e.at), p.foreground.muted)),
            );
        if t.mode == Mode::Edit {
            return area.child(body.child(self.message_editor(cx)));
        }
        if let Some(name) = e.data["name"].as_str() {
            body = body.child(label(name.to_owned(), p.accent.text));
        }
        if let Some(count) = e.data["images"].as_array().map(Vec::len).filter(|n| *n > 0) {
            body = body.child(label(
                format!("{} × {count}", tr("Image")),
                p.foreground.secondary,
            ));
        }
        if let Some(text) = e.data["reasoning"].as_str().filter(|s| !s.is_empty()) {
            body = body.child(
                div()
                    .text_color(p.foreground.secondary)
                    .child(text.to_owned()),
            );
        }
        if self.personal() {
            body = body.child(self.attachments(col(), e, cx));
        } else {
            body = body.child(self.history_files(col(), e, cx));
        }
        body = body.child(div().flex_shrink_0().child(e.text.clone()));
        if t.mode == Mode::Branch {
            return area.child(body).child(
                col()
                    .id("branch-editor")
                    .max_h(relative(0.75))
                    .overflow_y_scroll()
                    .p_3()
                    .child(self.message_editor(cx)),
            );
        }
        let writable = !self.personal() && self.can_change_path() && !t.busy;
        let mut tools = row().justify_end().gap_1();
        if writable && e.kind == "user" {
            tools = tools.child(self.button(
                "tree-edit",
                I::Pencil,
                "",
                action(Action::Compose(Mode::Edit)),
                cx,
            ));
        }
        if !e.text.is_empty() {
            tools =
                tools.child(self.button("tree-copy", I::Copy, "", Do::Copy(e.text.clone()), cx));
        }
        area = area.child(body.child(tools));
        if self.personal() {
            return area;
        }
        let mut footer = row()
            .p_3()
            .gap_2()
            .border_t_1()
            .border_color(p.border.default)
            .flex_shrink_0();
        if writable {
            let button = |id, icon, text, a| {
                self.primary(id, icon, text, action(a), cx)
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .gap_1()
                    .justify_center()
            };
            if node != t.head {
                footer = footer.child(button("tree-jump", I::Check, "Switch here", Action::Jump));
            }
            footer = footer.child(button(
                "tree-branch",
                I::GitFork,
                "Branch from here",
                Action::Compose(Mode::Branch),
            ));
        } else if !t.busy {
            footer = footer.child(label(
                tr("Stop, resolve the queue and refresh to switch."),
                p.foreground.secondary,
            ));
        }
        area.child(footer)
    }
    pub(super) fn tree_page(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let t = &self.tree;
        let stacked = width < px(660.);
        let preview = (width * 0.31).clamp(px(320.), px(470.));
        let tree_width = if stacked { width } else { width - preview };
        let compact = tree_width < px(660.);
        let title = self
            .current()
            .map(|s| session_title(&s.title))
            .unwrap_or_default();
        let head = row()
            .gap_2()
            .h(px(57.))
            .px_4()
            .flex_shrink_0()
            .when(!CUSTOM_TITLE_BAR, |d| {
                d.child(self.button("tree-bar", I::PanelLeft, "", Do::ToggleBar, cx))
            })
            .child(glyph(
                if self.personal() {
                    I::Clock
                } else {
                    I::GitFork
                },
                16.,
            ))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr(if self.personal() {
                        "Chat history"
                    } else {
                        "Conversation Tree"
                    })),
            )
            .child(
                grow()
                    .truncate()
                    .text_color(p.foreground.secondary)
                    .child(title),
            )
            .when(!self.personal(), |d| {
                d.child(
                    self.button(
                        "tree-head",
                        I::GitBranch,
                        &format!("Head #{}", t.head),
                        action(Action::Locate(t.head)),
                        cx,
                    )
                    .text_color(p.accent.text),
                )
            })
            .child(self.button(
                "tree-close",
                I::X,
                if width < px(620.) { "" } else { "Back to chat" },
                Do::Open(Menu::Closed),
                cx,
            ));
        let toolbar = row()
            .px_4()
            .py_2()
            .gap_2()
            .flex_shrink_0()
            .when(!compact, |d| {
                d.child(label(
                    format!(
                        "{} {}  ·  {} {}",
                        t.nodes.len(),
                        tr("nodes"),
                        t.leaves,
                        tr("paths")
                    ),
                    p.foreground.secondary,
                ))
            })
            .when(!compact, |d| d.child(grow()))
            .child(
                div()
                    .flex_1()
                    .max_w(px(225.))
                    .min_w_0()
                    .child(Input::new(&self.field).bg(p.surface.input)),
            )
            .child(
                self.button(
                    "tree-filter",
                    I::SlidersHorizontal,
                    t.filter.title(),
                    action(Action::Filter),
                    cx,
                )
                .when(t.filter != Filter::All, |d| {
                    d.bg(p.interaction.selected)
                        .text_color(p.interaction.selected_foreground)
                }),
            )
            .child(self.button(
                "tree-process",
                I::Layers,
                if t.details {
                    "Hide process"
                } else {
                    "Show process"
                },
                action(Action::ToggleDetails),
                cx,
            ));
        let mut page = col().flex_1().min_w_0().min_h_0().child(toolbar);
        if t.rows.is_empty() {
            page = page.child(grow().flex().items_center().justify_center().child(label(
                tr(if t.cursor.is_none() {
                    "Running…"
                } else {
                    "No matching nodes"
                }),
                p.foreground.secondary,
            )));
        } else {
            page = page.child(
                div().flex_1().min_h_0().px_4().child(
                    uniform_list(
                        "conversation-graph",
                        t.rows.len(),
                        cx.processor(move |desk, range: std::ops::Range<usize>, _, cx| {
                            range.map(|i| desk.tree_row(i, compact, cx)).collect()
                        }),
                    )
                    .track_scroll(&t.scroll)
                    .size_full(),
                ),
            );
        }
        let inspector = self.tree_inspector(cx).border_color(p.border.default);
        let panes = if stacked && t.mode != Mode::Read {
            inspector
        } else if stacked {
            col()
                .child(page)
                .child(inspector.border_t_1().h(relative(0.5)))
        } else {
            row()
                .items_stretch()
                .child(page)
                .child(inspector.border_l_1().w(preview).flex_shrink_0())
        };
        col()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(head.border_b_1().border_color(p.border.default))
            .child(panes.flex_1().min_h_0().min_w_0())
    }
}
