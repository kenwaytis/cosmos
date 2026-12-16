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

// Enough for a count, a short label, a chevron and the inspector switch.
const MIN_TASK_WIDTH: f32 = 154.;

// Leave room for the chat switcher even when its title fills the pill.
pub(super) fn switcher_width(width: Pixels) -> Pixels {
    (width * 0.35)
        .clamp(px(132.), px(270.))
        .min((width - px(176.)).max(px(110.)))
}

// Without an explicit title the Host stores a byte-clipped first line of
// the delegation. Prefer its first meaningful clause over a cut-off prompt.
fn short_title(raw: &str) -> String {
    let text = timeline::single_line(raw);
    if !text.ends_with('…') && text.chars().count() <= 56 {
        return text;
    }
    let summary = text.strip_prefix('请').unwrap_or(&text).trim();
    let clause = summary
        .split(['。', '；', ';', '！', '？', '，', ','])
        .next()
        .unwrap_or_default();
    if (6..=42).contains(&clause.chars().count()) {
        return clause.to_owned();
    }
    let prefix = summary.chars().take(40).collect::<String>();
    let end = prefix
        .rsplit_once(' ')
        .map(|(head, _)| head)
        .filter(|s| s.len() >= 24)
        .unwrap_or(&prefix);
    format!("{}…", end.trim_end_matches('…').trim_end())
}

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

    fn update(&mut self, source: &str, branch: i64, tasks: &[Receipt]) {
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
                self.folded = false;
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
        // Keep the outer edge clear of the scrollbar and the shadow off bubbles.
        let right = px(if width < px(590.) { 10. } else { 24. });
        let room = conversation::chat::gutter(width) - right - px(12.);
        let summary = room < px(MIN_TASK_WIDTH);
        let toolbar = width - right - px(28.) - switcher_width(width);
        let sheet = if summary {
            // Leave a center slot for the conversation selector. On phones the
            // active count and inspector toggle take precedence over the label.
            toolbar.min((width / 2. - right - px(54.)).clamp(px(118.), px(264.)))
        } else {
            room
        };
        let occupied = right
            + if self.rows.is_empty() {
                px(130.)
            } else {
                sheet
            };
        let margin = occupied.max(switcher_width(width) + px(18.));
        Geometry {
            right,
            width: sheet,
            title_width: (width - margin * 2. - px(8.)).clamp(px(0.), px(134.)),
            summary,
            list: if !summary && self.expanded() {
                (height * 0.38).min(px(370.))
            } else {
                px(0.)
            },
            hide_face: !self.rows.is_empty() && width < px(810.),
        }
    }
}

pub(super) struct Geometry {
    right: Pixels,
    width: Pixels,
    pub list: Pixels,
    summary: bool,
    pub hide_face: bool,
    pub title_width: Pixels,
}

impl Desk {
    pub(crate) fn sync_dock(&mut self, cx: &mut Context<Self>) {
        if !self.personal() {
            return;
        }
        let branch = self.current().unwrap().branch;
        self.dock
            .update(&self.id, branch, &self.machines[0].data.tasks);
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
        let expanded = g.list > px(0.);
        let compact = (!expanded || g.width < px(196.)) && dock.active > 0;
        let status_only = compact && (g.width < px(244.) || tr("Active tasks").chars().count() > 6);
        let action = if g.summary {
            if side && self.prefs.personal_tab == 1 {
                Do::TogglePersonal
            } else {
                Do::TaskActivity
            }
        } else {
            Do::FoldTasks
        };
        let mut head = row().h(px(52.)).flex_shrink_0().px(px(6.)).gap(px(5.));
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
                    click("pa-fold-tasks", action, cx)
                        .h(px(38.))
                        .rounded_full()
                        .px(px(9.))
                        .gap(px(7.))
                        .when(status_only, |d| d.px(px(3.)).gap(px(3.)))
                        .min_w_0()
                        .flex_1()
                        .hover(|d| d.bg(p.interaction.hover))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(!status_only, |d| {
                            d.child(div().min_w_0().truncate().child(tr(title)))
                        })
                        .when(dock.active > 0, |d| {
                            d.child(
                                label(dock.active.to_string(), p.accent.text)
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .rounded_full()
                                    .bg(p.accent.subtle),
                            )
                        })
                        .when(compact && g.width >= px(154.), |d| {
                            let (state, color) = self.dock_status(&tasks[dock.rows[0].index], p);
                            d.child(dot(color)).child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(color)
                                    .child(tr(state)),
                            )
                        })
                        .child(div().flex_grow_1())
                        .child(glyph(
                            if expanded || (g.summary && side && self.prefs.personal_tab == 1) {
                                I::ChevronUp
                            } else {
                                I::ChevronDown
                            },
                            14.,
                        )),
                )
                .child(div().w(px(1.)).h(px(16.)).bg(p.border.default));
        }
        if dock.rows.is_empty() {
            head = head
                .child(
                    self.button("search-chats", I::Search, "", Do::SearchChats, cx)
                        .size(px(32.))
                        .rounded_full(),
                )
                .child(
                    self.button("chat-actions", I::Ellipsis, "", Do::Open(Menu::Actions), cx)
                        .size(px(32.))
                        .rounded_full(),
                );
        }
        head = head.child(
            self.button("chat-panel", I::PanelRight, "", Do::TogglePersonal, cx)
                .size(px(38.))
                .px_0()
                .rounded_full()
                .when(side, |d| d.bg(p.accent.subtle).text_color(p.accent.text)),
        );
        let sheet = col()
            .flex_shrink_0()
            .when(!dock.rows.is_empty(), |d| {
                d.w(if expanded {
                    g.width
                } else {
                    g.width.min(px(264.))
                })
            })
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
                d.child(
                    col()
                        .id("pa-dock-entries")
                        .max_h(g.list)
                        .px(px(6.))
                        .pb(px(6.))
                        .overflow_y_scroll()
                        .track_scroll(&dock.scroll)
                        .children(dock.rows.iter().map(|slot| self.dock_row(slot, cx))),
                )
            });
        col()
            .w_full()
            .items_end()
            .flex_shrink_0()
            .pt(px(14.))
            .pr(g.right)
            .pb(px(10.))
            .absolute()
            .top_0()
            .right_0()
            .child(sheet)
    }

    fn dock_status(&self, task: &Receipt, p: &Ink) -> (&'static str, Hsla) {
        let state = if !self.machines[0].online && !task.finished() {
            "offline"
        } else {
            &task.state
        };
        match state {
            "waiting" => ("Waiting for reply", p.status.warning),
            "running" => ("running", p.status.info),
            _ => conversation::task_status(state, p),
        }
    }

    fn dock_row(&self, slot: &Slot, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let tasks = &self.machines[0].data.tasks;
        let task = &tasks[slot.index];
        let number = slot.number;
        let (title, color) = self.dock_status(task, p);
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
        let label = slot
            .receipts
            .iter()
            .map(|&i| tasks[i].title.as_str())
            .chain(
                target
                    .and_then(|n| {
                        self.machines[n]
                            .data
                            .sessions
                            .iter()
                            .find(|s| s.id == task.session)
                    })
                    .map(|s| s.title.as_str()),
            )
            .map(str::trim)
            .find(|s| {
                !s.is_empty()
                    && *s != task.session
                    && *s != "New session"
                    && !s.starts_with("Cosmos Personal Agent delegation")
            })
            .unwrap_or(&project);
        let tip = format!(
            "{} · {} · {} · {}\n{}",
            task.host,
            project,
            label,
            tr(title),
            execution_tip(task)
        );
        entry
            .flex_col()
            .w_full()
            .flex_shrink_0()
            .px(px(12.))
            .py(px(15.))
            .gap(px(8.))
            .border_t_1()
            .border_color(p.border.default)
            .when(target.is_some(), |d| {
                d.hover(|d| d.bg(p.interaction.hover).rounded(px(11.)))
            })
            .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .child(
                row()
                    .w_full()
                    .items_start()
                    .gap_2()
                    .child(
                        grow()
                            .text_size(px(16.))
                            .line_height(px(25.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_clamp(3)
                            .when(task.finished(), |d| d.text_color(p.foreground.secondary))
                            .child(short_title(label)),
                    )
                    .when(target.is_some(), |d| {
                        d.child(
                            row()
                                .h(px(25.))
                                .text_color(p.foreground.muted)
                                .child(glyph(I::ChevronRight, 14.)),
                        )
                    }),
            )
            .child(
                row()
                    .w_full()
                    .gap_2()
                    .text_color(p.foreground.muted)
                    .child(grow().truncate().child(format!("{project} · {number:02}")))
                    .child(
                        row()
                            .text_color(color)
                            .gap(px(6.))
                            .flex_shrink_0()
                            .child(dot(color))
                            .child(tr(title)),
                    ),
            )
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
    fn preserve_titles_and_summarize_clipped_requests() {
        assert_eq!(
            super::short_title("检查窄窗口下长任务标题与右侧栏同时显示时的换行效果"),
            "检查窄窗口下长任务标题与右侧栏同时显示时的换行效果"
        );
        assert_eq!(
            super::short_title("请添加回到底部按钮，完成后检查窄屏和滚动状态…"),
            "添加回到底部按钮"
        );
    }

    #[test]
    fn waiting_refresh_keeps_manual_fold() {
        let mut dock = Dock::default();
        let mut tasks = [task(1, "a", "running"), task(2, "b", "queued")];
        dock.update("main", 2, &tasks);
        dock.toggle();
        tasks[1].state = "waiting".into();
        dock.update("main", 2, &tasks);
        assert!(!dock.expanded());
        assert_eq!(dock.rows[0].index, 1);
        assert_eq!(dock.active, 2);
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
        dock.update("main", 2, &tasks);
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
        dock.update("main", 2, &tasks);
        assert!(!dock.expanded());
        dock.update("other", 2, &tasks);
        assert_eq!(dock.active, 1);
        assert!(dock.expanded());
        dock.update("main", 3, &tasks);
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
        dock.update("main", 2, &tasks);
        assert_eq!(dock.rows.len(), 2);
        assert!(dock.expanded());
        dock.fold();
        tasks[2].state = "idle".into();
        dock.update("main", 2, &tasks);
        assert_eq!(dock.active, 0);
        assert!(!dock.expanded());
        tasks.push(Receipt {
            source_node: 20,
            ..task(4, "c", "running")
        });
        dock.update("main", 2, &tasks);
        assert_eq!(dock.rows.len(), 1);
        assert_eq!(dock.rows[0].index, 3);
        assert!(dock.expanded());
        tasks[3].state = "failed".into();
        dock.update("main", 2, &tasks);
        assert_eq!(dock.active, 0);
        dock.clear();
        dock.update("main", 2, &tasks);
        assert!(dock.rows.is_empty());
    }

    #[test]
    fn activity_uses_the_transcript_gutter_after_both_sidebars() {
        let mut dock = Dock::default();
        dock.update("main", 2, &[task(1, "work", "running")]);
        for (window, left, right, expected) in [
            (1508., 254., 0., 231.), // 1254px chat, 267px margin
            (1508., 0., 0., 358.),
            (1508., 0., 344., 186.),
            (1840., 280., 344., 212.),
        ] {
            let width = px(window - left - right);
            let g = dock.geometry(width, px(720.));
            assert_eq!(g.width, px(expected));
            assert_eq!(width - g.right - g.width, width / 2. + px(360. + 12.));
            assert!(g.list > px(0.));
        }
    }

    #[test]
    fn narrow_summary_does_not_change_manual_fold_or_cover_scrolled_messages() {
        let mut dock = Dock::default();
        let tasks: Vec<_> = (0..20)
            .map(|n| task(n, &n.to_string(), "running"))
            .collect();
        dock.update("main", 2, &tasks);
        for w in 320..2200 {
            let width = px(w as f32);
            let g = dock.geometry(width, px(796.));
            assert!(g.width + g.right + super::switcher_width(width) + px(28.) <= width);
            if g.summary {
                assert_eq!(g.list, px(0.));
                assert!(width < px(1100.));
            } else {
                assert!(width - g.width - g.right >= width / 2. + px(372.));
                assert_eq!(g.list, px(796. * 0.38));
            }
        }
        dock.fold();
        for w in [1254., 390., 1700.] {
            assert_eq!(dock.geometry(px(w), px(720.)).list, px(0.));
        }
        dock.toggle();
        assert_eq!(dock.geometry(px(1254.), px(500.)).list, px(190.));
    }
}
