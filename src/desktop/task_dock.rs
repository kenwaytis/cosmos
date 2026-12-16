//! A transient, read-only projection of the selected PA branch's receipts.
//! The history and per-input delivery evidence still live in the Host journal.
use super::*;
use cosmos_agent::Task as Receipt;
use std::time::Duration;

pub(super) fn execution_tip(task: &Receipt) -> String {
    let tier = match task.tier.as_str() {
        "light" => "Lightweight",
        "regular" => "Regular",
        "complex" => "Complex",
        _ => "Unknown",
    };
    let effort = match task.effort.as_str() {
        "" => tr("Unknown").to_owned(),
        "auto" => tr("Inherit").to_owned(),
        v => tr(&model_menu::effort_label(v)).to_owned(),
    };
    let value = |s: &str| {
        if s.is_empty() {
            tr("Unknown").to_owned()
        } else {
            timeline::single_line(s)
        }
    };
    let route = task
        .model
        .strip_prefix(&format!("agent:{}/", task.agent))
        .unwrap_or(&task.model);
    format!(
        "{} · {} · {}\n{}: {} · {}: {}",
        tr(tier),
        value(&task.agent),
        value(route),
        tr("Reported model"),
        value(&task.actual_model),
        tr("Reasoning parameter"),
        effort
    )
}

const ENTRY: f32 = 63.;
const WIDTH: f32 = 198.;

#[derive(Default)]
pub(crate) struct Dock {
    source: String,
    branch: i64,
    since: Option<i64>,
    rows: Vec<Slot>,
    active: usize,
    folded: bool,
    expiry: Option<gpui::Task<()>>,
    scroll: ScrollHandle,
    pub(super) inset: bool,
}

#[derive(Debug, PartialEq)]
pub(super) struct Slot {
    pub index: usize,
    pub receipts: Vec<usize>,
    number: usize,
}

// A follow-up can be queued while the original delivery needs an answer.
// Don't let that later receipt hide the question or create a second row.
fn priority(t: &Receipt) -> u8 {
    match t.state.as_str() {
        "waiting" => 0,
        "running" => 1,
        "queued" => 2,
        _ if !t.finished() => 3,
        _ => 4,
    }
}

// Keep every receipt available for inspection, including failed follow-ups.
// Equal session IDs on distinct Hosts and unrelated PA branches never merge.
pub(super) fn group_sessions(tasks: &[Receipt], mut indices: Vec<usize>) -> Vec<Slot> {
    indices.sort_by_key(|&i| (tasks[i].started, &tasks[i].id));
    let mut rows: Vec<Slot> = Vec::new();
    let mut targets = HashMap::new();
    for index in indices {
        let t = &tasks[index];
        let pos = *targets
            .entry((
                &t.source,
                t.branch,
                &t.host,
                if t.session.is_empty() {
                    &t.id
                } else {
                    &t.session
                },
            ))
            .or_insert(rows.len());
        if let Some(slot) = rows.get_mut(pos) {
            slot.receipts.push(index);
            if priority(t) <= priority(&tasks[slot.index]) {
                slot.index = index;
            }
        } else {
            rows.push(Slot {
                receipts: vec![index],
                index,
                number: pos + 1,
            });
        }
    }
    rows
}

impl Dock {
    pub(crate) fn expanded(&self) -> bool {
        !self.folded && !self.rows.is_empty()
    }
    pub(crate) fn fold(&mut self) {
        self.folded = true;
    }
    pub(crate) fn toggle(&mut self) {
        self.folded = !self.folded;
    }

    fn update(&mut self, source: &str, branch: i64, tasks: &[Receipt], fold_new: bool) {
        if self.source != source || self.branch != branch {
            self.clear();
            self.source = source.to_owned();
            self.branch = branch;
        }
        let relevant =
            |t: &&Receipt| t.source == source && t.branch == branch && !t.session.is_empty();
        let live = tasks
            .iter()
            .filter(relevant)
            .filter(|t| !t.finished())
            .min_by_key(|t| t.started);
        if let Some(first) = live {
            if self.since.is_none() || self.active == 0 {
                self.expiry = None;
                self.folded = fold_new;
                self.scroll = ScrollHandle::default();
                // Include siblings which finished before the first sync, but
                // don't replay old completed work on attach or branch change.
                self.since = tasks
                    .iter()
                    .filter(relevant)
                    .filter(|t| t.source_node == first.source_node)
                    .map(|t| t.started)
                    .min();
            }
        } else if self.since.is_none() {
            return;
        }
        let indices: Vec<_> = tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| relevant(t) && (Some(t.started) >= self.since || !t.finished()))
            .map(|(i, _)| i)
            .collect();
        self.rows = group_sessions(tasks, indices);
        self.rows.sort_by_key(|slot| priority(&tasks[slot.index]));
        self.active = self
            .rows
            .iter()
            .take_while(|slot| !tasks[slot.index].finished())
            .count();
        if self.rows.is_empty() {
            self.clear();
        }
    }
    fn clear(&mut self) {
        self.active = 0;
        self.rows.clear();
        self.since = None;
        self.expiry = None;
    }

    // Relative to the chat viewport, not the window or the inspector.
    pub(super) fn geometry(&self, width: Pixels, height: Pixels) -> Geometry {
        let compact = width < px(1320.);
        let top = px(if compact { 14. } else { 23. });
        let right = px(if width < px(590.) { 10. } else { 24. });
        let list = if self.expanded() {
            px(ENTRY * self.rows.len() as f32 + 6.)
                .min(px(245.))
                .min(height * if height < px(520.) { 0.25 } else { 0.32 })
        } else {
            px(0.)
        };
        let reserve = top + px(38.) + list + px(14.);
        Geometry {
            top,
            right,
            list,
            reserve,
            inset: compact && self.expanded(),
            hide_face: !self.rows.is_empty() && width < px(590.),
        }
    }
}

pub(super) struct Geometry {
    top: Pixels,
    right: Pixels,
    list: Pixels,
    pub reserve: Pixels,
    pub inset: bool,
    pub hide_face: bool,
}

impl Desk {
    pub(crate) fn sync_dock(&mut self, win: &Window, cx: &mut Context<Self>) {
        if !self.personal() {
            return;
        }
        let branch = self.current().unwrap().branch;
        self.dock.update(
            &self.id,
            branch,
            &self.machines[0].data.tasks,
            self.prefs.right_open && win.viewport_size().width < px(740.),
        );
        if self.dock.active == 0 && !self.dock.rows.is_empty() && self.dock.expiry.is_none() {
            // Only dwell on a real terminal transition. Repeated snapshots
            // don't reset the timer; a new cohort cancels the old dismissal.
            self.dock.expiry = Some(cx.spawn(async move |desk, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(4200))
                    .await;
                let _ = desk.update(cx, |desk, cx| {
                    desk.dock.clear();
                    cx.notify();
                });
            }));
        }
    }

    pub(super) fn task_target(&self, task: &Receipt) -> Option<usize> {
        self.hosts
            .iter()
            .position(|h| h.name == task.host)
            .filter(|&n| {
                self.machines[n].data.sessions.iter().any(|s| {
                    !s.personal
                        && s.id == task.session
                        && (task.path.is_empty() || task.path == s.path)
                })
            })
    }

    pub(super) fn task_dock(&self, g: &Geometry, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let dock = &self.dock;
        let tasks = &self.machines[0].data.tasks;
        let side = self.prefs.right_open;
        let expanded = dock.expanded();
        let waiting = dock
            .rows
            .first()
            .is_some_and(|r| tasks[r.index].state == "waiting");
        let mut head = row().h(px(36.)).flex_shrink_0().px(px(3.)).gap(px(3.));
        if !dock.rows.is_empty() {
            let title = if dock.active > 0 {
                "Active tasks"
            } else if dock.rows.iter().all(|r| tasks[r.index].state == "idle") {
                "All completed"
            } else {
                "Needs attention"
            };
            head = head
                .child(
                    click("pa-fold-tasks", Do::FoldTasks, cx)
                        .h(px(30.))
                        .rounded_full()
                        .px(px(9.))
                        .gap(px(7.))
                        .min_w_0()
                        .when(expanded, |d| d.flex_1())
                        .hover(|d| d.bg(p.interaction.hover))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(div().min_w_0().truncate().child(tr(title)))
                        .when(dock.active > 0, |d| {
                            d.child(
                                label(dock.active.to_string(), p.accent.text)
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .rounded_full()
                                    .bg(p.accent.subtle),
                            )
                        })
                        .when(!expanded && waiting, |d| d.child(dot(p.status.warning)))
                        .when(expanded, |d| d.child(grow()))
                        .child(glyph(
                            if expanded {
                                I::ChevronUp
                            } else {
                                I::ChevronDown
                            },
                            14.,
                        )),
                )
                .child(div().w(px(1.)).h(px(16.)).bg(p.border.default));
        }
        head = head.child(
            self.button("chat-panel", I::PanelRight, "", Do::TogglePersonal, cx)
                .size(px(30.))
                .px_0()
                .rounded_full()
                .when(side, |d| d.bg(p.accent.subtle).text_color(p.accent.text)),
        );
        col()
            .absolute()
            .top(g.top)
            .right(g.right)
            .occlude()
            .rounded(px(20.))
            .shadow_md()
            .text_size(px(13.))
            .line_height(px(19.))
            .bg(p.surface.elevated)
            .border_1()
            .border_color(p.border.default)
            .child(head)
            .when(expanded, |d| {
                d.w(px(WIDTH)).child(
                    col()
                        .id("pa-dock-entries")
                        .h(g.list)
                        .px(px(6.))
                        .pb(px(6.))
                        .overflow_y_scroll()
                        .track_scroll(&dock.scroll)
                        .children(
                            dock.rows
                                .iter()
                                .enumerate()
                                .map(|(i, slot)| self.dock_row(slot, i == 0, cx)),
                        ),
                )
            })
    }

    fn dock_row(&self, slot: &Slot, first: bool, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let tasks = &self.machines[0].data.tasks;
        let task = &tasks[slot.index];
        let label = &tasks[slot.receipts[0]].title;
        let number = slot.number;
        let state = if !self.machines[0].online && !task.finished() {
            "offline"
        } else {
            &task.state
        };
        let (title, icon, color) = match state {
            "waiting" => ("Waiting for reply", I::CircleQuestionMark, p.status.warning),
            "running" => ("running", I::LoaderCircle, p.accent.text),
            "queued" => ("Queued", I::Clock, p.status.info),
            "idle" => ("Completed", I::CircleCheck, p.foreground.muted),
            "failed" => ("Failed", I::CircleX, p.status.error),
            "interrupted" => ("interrupted", I::TriangleAlert, p.status.warning),
            "stopped" => ("stopped", I::Square, p.foreground.muted),
            "cancelled" => ("Cancelled", I::Square, p.foreground.muted),
            "offline" => ("Offline", I::Unplug, p.foreground.muted),
            _ => ("Result unknown", I::CircleQuestionMark, p.foreground.muted),
        };
        let id = format!("dock-{}-{}", task.host, task.session);
        let target = self.task_target(task);
        let entry = if let Some(n) = target {
            click(id, Do::Select(n, task.session.clone()), cx)
        } else {
            row().id(id)
        };
        let project = if task.path.is_empty() {
            task.host.clone()
        } else {
            leaf(&task.path)
        };
        let tip = format!(
            "{} · {} · {} · {}\n{}",
            task.host,
            project,
            label,
            tr(title),
            execution_tip(task)
        );
        let status_icon = if state == "running" {
            gpui::svg()
                .path(icon.path())
                .size(px(13.))
                .flex_shrink_0()
                .text_color(color)
                .with_timed_transformation(gpui::TimedTransformation::rotation(
                    Duration::from_millis(1600),
                    gpui::Transformation::default(),
                ))
                .into_any_element()
        } else {
            glyph(icon, 13.).into_any_element()
        };
        entry
            .h(px(ENTRY))
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .when(!first, |d| d.border_t_1().border_color(p.border.default))
            .when(state == "waiting", |d| {
                d.bg(p.status.warning.alpha(0.09)).rounded(px(11.))
            })
            .when(target.is_some(), |d| {
                d.hover(|d| d.bg(p.interaction.hover).rounded(px(11.)))
            })
            .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(5.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .when(task.finished(), |d| d.text_color(p.foreground.secondary))
                            .child(session_title(label)),
                    )
                    .child(
                        row()
                            .gap_1()
                            .text_size(px(11.5))
                            .line_height(px(17.))
                            .text_color(p.foreground.muted)
                            .child(grow().truncate().child(format!("{project} · {number:02}")))
                            .child(
                                row()
                                    .text_color(color)
                                    .gap(px(4.))
                                    .flex_shrink_0()
                                    .child(status_icon)
                                    .child(tr(title)),
                            ),
                    ),
            )
            .when(target.is_some(), |d| {
                d.child(
                    row()
                        .text_color(p.foreground.muted)
                        .child(glyph(I::ChevronRight, 14.)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Dock, Receipt, group_sessions, px};

    fn task(n: i64, session: &str, state: &str) -> Receipt {
        Receipt {
            id: format!("t{n}"),
            source: "main".into(),
            branch: 2,
            source_node: 10,
            host: "local".into(),
            session: session.into(),
            state: state.into(),
            started: n,
            ..Default::default()
        }
    }

    #[test]
    fn waiting_outranks_later_followups_and_ids_are_host_and_branch_scoped() {
        let tasks = [
            task(1, "a", "running"),
            task(2, "b", "waiting"),
            task(3, "b", "queued"),
            Receipt {
                host: "remote".into(),
                ..task(4, "b", "running")
            },
            Receipt {
                source: "other".into(),
                ..task(5, "b", "waiting")
            },
            Receipt {
                branch: 3,
                ..task(6, "b", "idle")
            },
            task(7, "a", "idle"),
        ];
        let mut dock = Dock::default();
        dock.update("main", 2, &tasks, false);
        assert_eq!(dock.active, 3);
        assert_eq!(dock.rows.len(), 3);
        assert_eq!(dock.rows[0].index, 1);
        assert_eq!(dock.rows[0].receipts, [1, 2]);
        assert_eq!(dock.rows[0].number, 2);
        assert_eq!(dock.rows[1].index, 0);
        assert_eq!(
            group_sessions(&tasks, (0..tasks.len()).rev().collect()).len(),
            5
        );
        dock.fold();
        dock.update("main", 2, &tasks, false);
        assert!(!dock.expanded());
        dock.update("other", 2, &tasks, false);
        assert_eq!(dock.active, 1);
        assert!(dock.expanded());
        dock.update("main", 3, &tasks, false);
        assert!(dock.rows.is_empty());
    }

    #[test]
    fn completed_siblings_survive_only_for_this_batch() {
        let mut dock = Dock::default();
        let mut tasks = vec![
            Receipt {
                source_node: 1,
                ..task(1, "old", "idle")
            },
            task(2, "a", "idle"),
            task(3, "b", "running"),
        ];
        dock.update("main", 2, &tasks, true);
        assert_eq!(dock.rows.len(), 2);
        assert!(!dock.expanded());
        dock.toggle();
        tasks[2].state = "idle".into();
        dock.update("main", 2, &tasks, false);
        assert_eq!(dock.active, 0);
        assert!(dock.expanded());
        tasks.push(Receipt {
            source_node: 20,
            ..task(4, "c", "running")
        });
        dock.update("main", 2, &tasks, false);
        assert_eq!(dock.rows.len(), 1);
        assert_eq!(dock.rows[0].index, 3);
        tasks[3].state = "failed".into();
        dock.update("main", 2, &tasks, false);
        assert_eq!(dock.active, 0);
        dock.clear();
        dock.update("main", 2, &tasks, false);
        assert!(dock.rows.is_empty());
    }

    #[test]
    fn split_view_keeps_the_whole_dock_left_of_the_inspector() {
        let mut dock = Dock::default();
        let tasks = [task(1, "work", "running")];
        dock.update("main", 2, &tasks, false);
        let viewport = px(1660.);
        let divider = viewport - px(341.);
        for left in [px(0.), px(254.)] {
            let g = dock.geometry(divider - left, px(720.));
            assert_eq!(divider - g.right, px(1295.));
            assert_eq!(divider - g.right - px(super::WIDTH), px(1097.));
            assert!(g.list > px(0.));
        }
        dock.fold();
        dock.update("main", 2, &tasks, false);
        assert_eq!(dock.geometry(divider, px(720.)).list, px(0.));
    }

    #[test]
    fn dock_is_bounded_and_sidebar_button_stays_put() {
        let mut dock = Dock::default();
        let tasks: Vec<_> = (0..20)
            .map(|n| task(n, &n.to_string(), "running"))
            .collect();
        dock.update("main", 2, &tasks, false);
        for w in [320., 390., 850., 1280., 1339.] {
            let g = dock.geometry(px(w), px(796.));
            assert_eq!(g.inset, w < 1320.);
            assert_eq!(g.list, px(245.));
            assert_eq!(g.right, px(if w < 590. { 10. } else { 24. }));
            dock.fold();
            let folded = dock.geometry(px(w), px(796.));
            assert_eq!((g.top, g.right), (folded.top, folded.right));
            assert_eq!(folded.list, px(0.));
            dock.toggle();
        }
        assert_eq!(dock.geometry(px(700.), px(500.)).list, px(125.));
    }
}
