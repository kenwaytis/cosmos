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
    fn can_change_path(&self) -> bool {
        self.machines[self.host].online
            && self.current().is_some_and(|s| {
                s.head == self.tree.expected && s.state != "running" && s.queued == 0
            })
    }
    pub(crate) fn tree_action(&mut self, a: Action, win: &mut Window, cx: &mut Context<Self>) {
        // Search can preview old paths, but must never change a personal chat's head.
        if self.personal() && !a.read_only() {
            return;
        }
        if self.menu != Menu::Tree {
            if !matches!(a, Action::Locate(_)) {
                return;
            }
            self.act(Do::Open(Menu::Tree), win, cx);
        }
        if self.tree.busy
            || (self.tree.mode != Mode::Read && matches!(a, Action::Select(_) | Action::Locate(_)))
        {
            return;
        }
        let id = self.id.clone();
        match a {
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
                    Mode::Name => self
                        .tree
                        .node(e.id)
                        .map(|n| n.label.clone())
                        .unwrap_or_default(),
                    Mode::Edit => e.text.clone(),
                    _ => String::new(),
                };
                self.tree.mode = mode;
                if mode == Mode::Read {
                    self.focus.focus(win, cx)
                } else {
                    self.edit.update(cx, |f, cx| {
                        f.set_value(value, win, cx);
                        f.focus(win, cx);
                    });
                }
            }
            Action::Commit | Action::Jump => {
                let Some(node) = self.tree.selected else {
                    return;
                };
                if self.tree.preview.is_none()
                    || (!self.can_change_path() && self.tree.mode != Mode::Name)
                {
                    return;
                }
                let text = self.edit.read(cx).value().trim().to_string();
                let expected = Some(self.tree.expected);
                let request = match self.tree.mode {
                    Mode::Name => Request::Label {
                        id,
                        node,
                        label: text,
                    },
                    Mode::Read if matches!(a, Action::Jump) => Request::Jump { id, node, expected },
                    Mode::Edit if !text.is_empty() => Request::Edit {
                        id,
                        node,
                        text,
                        expected,
                    },
                    Mode::Branch if !text.is_empty() => Request::Branch {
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
        if !n.label.is_empty() {
            d = d.child(
                label(n.label.clone(), p.accent.text)
                    .max_w(relative(0.25))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD),
            );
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
    fn tree_inspector(&self, compact: bool, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let t = &self.tree;
        let mut area = col()
            .border_t_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated)
            .rounded_b(px(PAGE_RADIUS))
            .flex_shrink_0()
            .px_4()
            .py_2()
            .gap_1();
        let Some(node) = t.selected else {
            return area.child(label(
                tr("Select a node to preview without moving Head"),
                p.foreground.secondary,
            ));
        };
        let Some(e) = &t.preview else {
            return area.child(label(tr("Running…"), p.foreground.secondary));
        };
        let mut bar = row().gap_1().flex_wrap().child(
            label(
                format!("{} #{} · {}", tr("Preview"), node, tr(&e.kind)),
                p.accent.text,
            )
            .font_weight(FontWeight::SEMIBOLD),
        );
        if t.mode != Mode::Read {
            let (title, ok) = match t.mode {
                Mode::Edit => ("Edit and resend", "Send"),
                Mode::Name => ("Node name (clear to remove)", "Save"),
                _ => ("Branch from here", "Send"),
            };
            bar = bar
                .child(grow().truncate().child(tr(title)))
                .child(self.button(
                    "cancel-tree",
                    I::X,
                    "Cancel",
                    action(Action::Compose(Mode::Read)),
                    cx,
                ));
            if !t.busy && (t.mode == Mode::Name || self.can_change_path()) {
                bar = bar.child(self.primary(
                    "commit-tree",
                    I::Check,
                    ok,
                    action(Action::Commit),
                    cx,
                ));
            } else if !t.busy {
                area = area.child(label(
                    tr("Stop, resolve the queue and refresh to switch."),
                    p.foreground.secondary,
                ));
            }
            return area
                .child(bar)
                .child(Textarea::new(&self.edit).bg(p.surface.input));
        }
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
        if !self.personal() {
            bar = bar.child(grow()).child(self.button(
                "tree-name",
                I::Star,
                if compact { "" } else { "Name node" },
                action(Action::Compose(Mode::Name)),
                cx,
            ));
            if self.can_change_path() && !t.busy {
                if e.kind == "user" {
                    bar = bar.child(self.button(
                        "tree-edit",
                        I::Pencil,
                        "Edit",
                        action(Action::Compose(Mode::Edit)),
                        cx,
                    ));
                }
                if node != t.head {
                    bar = bar.child(self.button(
                        "tree-jump",
                        I::Check,
                        "Set as Head",
                        action(Action::Jump),
                        cx,
                    ));
                }
                bar = bar.child(self.primary(
                    "tree-branch",
                    I::GitFork,
                    "Branch from here",
                    action(Action::Compose(Mode::Branch)),
                    cx,
                ));
            } else if !t.busy {
                bar = bar.child(label(
                    tr("Stop, resolve the queue and refresh to switch."),
                    p.foreground.secondary,
                ));
            }
        }
        let mut body = col()
            .id(("node-body", node as usize))
            .max_h(px(128.))
            .overflow_y_scroll()
            .gap_1()
            .text_size(px(13.));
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
        body = body.child(div().child(e.text.clone()));
        area.child(bar).child(body).child(
            label(
                tr("Preview only. Missing results stay unknown. No tool replay or file rollback."),
                p.foreground.muted,
            )
            .truncate(),
        )
    }
    pub(super) fn tree_page(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let t = &self.tree;
        let compact = width < px(730.);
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
                if compact { "" } else { "Back to chat" },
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
            .child(grow())
            .child(
                div()
                    .w(px(if compact { 145. } else { 225. }))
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
        let mut page = col().flex_1().w_full().min_h_0().child(head).child(toolbar);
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
        page.child(self.tree_inspector(compact, cx))
    }
}
