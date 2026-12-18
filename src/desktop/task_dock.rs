//! Shared current activity, its branch-local dock and the on-demand history.
//! The history and per-input delivery evidence still live in the Host journal.
use super::*;
use cosmos_agent::Task as Receipt;
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::{Duration, Instant},
};

const DWELL: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(200);

pub(super) fn attention(t: &Receipt) -> bool {
    matches!(t.state.as_str(), "failed" | "interrupted")
}

struct Dwell {
    left: Duration,
    last: Instant,
    hovered: Rc<Cell<bool>>,
    heights: [Rc<Cell<Pixels>>; 2],
}
impl Dwell {
    fn wrap(&self, panel: bool, row: Stateful<Div>, reduced: bool) -> Div {
        let wrap = div().w_full().flex_shrink_0();
        let height = self.heights[panel as usize].clone();
        let hovered = self.hovered.clone();
        let opacity = (self.left.as_secs_f32() / FADE.as_secs_f32()).min(1.);
        wrap.when(!reduced && opacity < 1., |d| {
            d.opacity(opacity)
                .overflow_hidden()
                .when(height.get() > px(0.), |d| d.h(height.get() * opacity))
        })
        .on_children_prepainted(move |bounds, win, _| {
            if let Some(b) = bounds.first() {
                height.set(b.size.height);
                let mouse = win.mouse_position();
                if win.is_window_active()
                    && b.contains(&mouse)
                    && win.content_mask().bounds.contains(&mouse)
                {
                    hovered.set(true);
                }
            }
        })
        .child(row.flex_shrink_0())
    }

    fn tick(&mut self, now: Instant) {
        if !self.hovered.get() {
            self.left = self.left.saturating_sub(now.duration_since(self.last));
        }
        self.last = now;
    }
}

struct AttachedAt(i64);
impl Default for AttachedAt {
    fn default() -> Self {
        Self(chrono::Utc::now().timestamp_millis())
    }
}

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

// Leave room for a short label, a chevron and the inspector switch.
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
    attached_at: AttachedAt,
    clocks: HashMap<String, Dwell>,
    pub(super) current: Vec<Slot>,
    history: OnceCell<Vec<Slot>>,
    rows: Vec<Slot>,
    active: usize,
    folded: bool,
    expiry: Option<gpui::Task<()>>,
    scroll: ScrollHandle,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Slot {
    pub index: usize,
    pub receipts: Vec<usize>,
}

// A follow-up can be queued while the original delivery needs an answer.
// Don't let that later receipt hide the question or create a second row.
fn priority(t: &Receipt) -> u8 {
    match t.state.as_str() {
        "waiting" => 0,
        "running" => 1,
        "queued" => 2,
        _ if !t.finished() => 3,
        _ if attention(t) => 4,
        _ => 5,
    }
}

// Keep every receipt available for inspection, including failed follow-ups.
// Equal session IDs on distinct Hosts and unrelated PA branches never merge.
fn group_sessions(tasks: &[Receipt], mut indices: Vec<usize>) -> Vec<Slot> {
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
            });
        }
    }
    rows
}

// Snapshot tasks already have non-owner results redacted by the Host.
fn visible(data: &Snapshot) -> Vec<usize> {
    let owners = data
        .sessions
        .iter()
        .filter(|s| s.personal)
        .map(|s| &s.id)
        .collect::<HashSet<_>>();
    data.tasks
        .iter()
        .enumerate()
        .filter_map(|(i, t)| owners.contains(&t.source).then_some(i))
        .collect()
}

fn end(t: &Receipt) -> i64 {
    if t.ended_at == 0 {
        t.started
    } else {
        t.ended_at
    }
}

impl Dock {
    // Index only after History is opened; keep pages as slices of the existing
    // snapshot, not copies of potentially private results.
    pub(super) fn history(&self, data: &Snapshot, limit: usize) -> (&[Slot], bool) {
        let rows = self.history.get_or_init(|| {
            let tasks = &data.tasks;
            let mut indices = visible(data);
            indices.retain(|&i| tasks[i].finished());
            let mut rows = group_sessions(tasks, indices);
            for slot in &mut rows {
                slot.receipts.sort_by_key(|&i| end(&tasks[i]));
                slot.index = *slot.receipts.last().unwrap();
            }
            rows.sort_by_key(|s| std::cmp::Reverse(end(&tasks[s.index])));
            rows
        });
        (&rows[..limit.min(rows.len())], rows.len() > limit)
    }

    // Rebuilt by the two visible surfaces at prepaint. Closing, scrolling or
    // switching away must resume the clock even without a mouse-leave event.
    pub(super) fn begin_frame(&self) {
        for clock in self.clocks.values() {
            clock.hovered.set(false);
        }
    }

    pub(crate) fn expanded(&self) -> bool {
        !self.folded && !self.rows.is_empty()
    }
    pub(crate) fn fold(&mut self) {
        self.folded = true;
    }
    pub(crate) fn toggle(&mut self) {
        self.folded = !self.folded;
    }

    // Anchor the initial remainder to the source Host (also catches short
    // jobs between snapshots), then use monotonic time across view changes.
    fn observe(&mut self, tasks: &[Receipt], wall: i64, now: Instant) {
        self.history.take();
        for t in tasks {
            if !t.finished() || attention(t) || t.ended_at <= self.attached_at.0 {
                continue;
            }
            let age = Duration::from_millis(wall.saturating_sub(t.ended_at).max(0) as u64);
            if age < DWELL {
                self.clocks.entry(t.id.clone()).or_insert_with(|| Dwell {
                    left: DWELL - age,
                    last: now,
                    hovered: Default::default(),
                    heights: Default::default(),
                });
            }
        }
    }

    fn project(
        &mut self,
        source: &str,
        branch: i64,
        tasks: &[Receipt],
        mut indices: Vec<usize>,
        acknowledged: &HashMap<String, i64>,
    ) {
        indices.retain(|&i| {
            let t = &tasks[i];
            // Receipt ids are immutable per input. Another input, even idle
            // in the same session, is not evidence of a successful retry.
            !t.finished()
                || (attention(t) && t.ended_at > 0 && acknowledged.get(&t.id) != Some(&t.ended_at))
                || self.clocks.contains_key(&t.id)
        });
        self.current = group_sessions(tasks, indices);
        self.current
            .sort_by_key(|slot| priority(&tasks[slot.index]));
        let rows: Vec<_> = self
            .current
            .iter()
            .filter(|s| {
                let t = &tasks[s.index];
                t.source == source && t.branch == branch
            })
            .cloned()
            .collect();
        if self.source != source || self.branch != branch || self.rows.is_empty() {
            self.folded = false;
            self.scroll = ScrollHandle::default();
            self.source = source.to_owned();
            self.branch = branch;
        }
        self.active = rows.iter().filter(|s| !tasks[s.index].finished()).count();
        self.rows = rows;
    }

    #[cfg(test)]
    fn update(&mut self, source: &str, branch: i64, tasks: &[Receipt]) {
        self.project(
            source,
            branch,
            tasks,
            (0..tasks.len()).collect(),
            &Default::default(),
        );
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
            // activity state and inspector toggle take precedence over the label.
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
        self.dock.observe(
            &self.machines[0].data.tasks,
            chrono::Utc::now().timestamp_millis(),
            Instant::now(),
        );
        self.project_activity();
        if !self.dock.clocks.is_empty() && self.dock.expiry.is_none() {
            self.dock.expiry = Some(cx.spawn(async move |desk, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(32))
                        .await;
                    if !desk
                        .update(cx, |desk, cx| {
                            let dock = &mut desk.dock;
                            let now = Instant::now();
                            let count = dock.clocks.len();
                            dock.clocks.retain(|_, clock| {
                                clock.tick(now);
                                !clock.left.is_zero()
                            });
                            if count != dock.clocks.len() {
                                desk.project_activity();
                                cx.notify();
                            } else if !cx.reduce_motion()
                                && dock
                                    .clocks
                                    .values()
                                    .any(|c| c.left < FADE && !c.hovered.get())
                            {
                                cx.notify();
                            }
                            if desk.dock.clocks.is_empty() {
                                desk.dock.expiry = None;
                                return false;
                            }
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            }));
        }
    }

    fn project_activity(&mut self) {
        let data = &self.machines[0].data;
        let branch = self.current().map_or(0, |s| s.branch);
        self.dock.project(
            &self.id,
            branch,
            &data.tasks,
            visible(data),
            &self.prefs.acknowledged_tasks,
        );
    }

    pub(super) fn transient_receipt(
        &self,
        task: &Receipt,
        panel: bool,
        row: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Div {
        let Some(clock) = self.dock.clocks.get(&task.id) else {
            return div().w_full().flex_shrink_0().child(row);
        };
        clock.wrap(
            panel,
            row.on_hover(cx.listener(|_, _, _, cx| cx.notify())),
            cx.reduce_motion(),
        )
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
            } else if dock.rows.iter().any(|r| attention(&tasks[r.index])) {
                "Needs attention"
            } else {
                "Execution ended"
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
                        .when(compact, |d| {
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
                        .rounded_full()
                        .relative()
                        .when(self.update_notice(), |d| {
                            d.child(dot(p.status.success).absolute().top(px(3.)).right(px(3.)))
                        }),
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
                        .children(dock.rows.iter().map(|slot| {
                            self.transient_receipt(
                                &tasks[slot.index],
                                false,
                                self.dock_row(slot, cx),
                                cx,
                            )
                        })),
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
        if task.follow_up_blocked {
            return ("Follow-up blocked", p.status.warning);
        }
        let state = if !self.machines[0].online && !task.finished() && task.state != "waiting" {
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
        let (title, color) = self.dock_status(task, p);
        let id = format!("dock-{}", task.id);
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
                            .child(if task.follow_up_blocked {
                                tr("Automatic follow-up depth reached").to_owned()
                            } else {
                                short_title(label)
                            }),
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
                    .child(grow().truncate().child(project))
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
    fn parallel_clocks_pause_individually_and_never_replay() {
        use super::*;
        let mut dock = Dock::default();
        dock.attached_at.0 = 1000;
        let now = Instant::now();
        let mut tasks = vec![
            task(1, "long", "running"),
            task(2, "a", "idle"),
            task(3, "b", "stopped"),
            task(4, "old", "idle"),
        ];
        tasks[1].ended_at = 1100;
        tasks[2].ended_at = 1300;
        tasks[3].ended_at = 900;
        dock.observe(&tasks, 1300, now);
        dock.update("main", 2, &tasks);
        assert_eq!(dock.rows.len(), 3);
        dock.clocks["t3"].hovered.set(true);
        tasks.push(task(5, "new", "queued"));
        dock.observe(&tasks, 6100, now + Duration::from_millis(4800));
        dock.clocks.retain(|_, c| {
            c.tick(now + Duration::from_millis(4800));
            !c.left.is_zero()
        });
        dock.update("other", 2, &tasks);
        dock.update("main", 2, &tasks);
        assert_eq!(
            dock.rows.iter().map(|r| r.index).collect::<Vec<_>>(),
            [0, 4, 2]
        );
        assert_eq!(dock.clocks["t3"].left, DWELL);
        dock.begin_frame();
        let clock = dock.clocks.get_mut("t3").unwrap();
        clock.tick(now + Duration::from_millis(9800));
        assert!(clock.left.is_zero());
        let mut reopened = Dock::default();
        reopened.attached_at.0 = 1400;
        reopened.observe(&tasks, 1500, now);
        assert!(reopened.clocks.is_empty());
    }

    #[test]
    fn acknowledgement_survives_restart_but_not_a_new_failure() {
        use super::*;
        let mut tasks = vec![
            task(1, "same", "failed"),
            task(2, "same", "idle"),
            task(3, "old", "failed"),
            task(4, "a", "offline"),
            task(5, "b", "unknown"),
        ];
        tasks[0].ended_at = 100;
        tasks[1].ended_at = 200;
        let mut dock = Dock::default();
        dock.update("main", 2, &tasks);
        assert_eq!(
            dock.rows.iter().map(|s| s.index).collect::<Vec<_>>(),
            [3, 4, 0]
        );
        let mut prefs: Prefs = serde_json::from_str("{}").unwrap();
        prefs.acknowledged_tasks.insert(tasks[0].id.clone(), 100);
        let loaded: Prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        let mut reopened = Dock::default();
        let mut refresh = |tasks: &[Receipt]| {
            reopened.project(
                "main",
                2,
                tasks,
                (0..tasks.len()).collect(),
                &loaded.acknowledged_tasks,
            );
            reopened.rows.iter().map(|s| s.index).collect::<Vec<_>>()
        };
        assert_eq!(refresh(&tasks), [3, 4]);
        assert_eq!(tasks[0].state, "failed");
        tasks.push(Receipt {
            ended_at: 300,
            ..task(6, "same", "interrupted")
        });
        assert_eq!(refresh(&tasks), [3, 4, 5]);
    }

    #[test]
    fn history_is_lazy_scoped_and_sorted_by_last_terminal_edge() {
        use super::*;
        let mut data = Snapshot::default();
        for id in ["main", "other"] {
            data.sessions.push(Session {
                id: id.into(),
                personal: true,
                ..Default::default()
            });
        }
        data.tasks = vec![
            Receipt {
                ended_at: 500,
                ..task(1, "a", "idle")
            },
            Receipt {
                ended_at: 300,
                ..task(2, "a", "cancelled")
            },
            Receipt {
                ended_at: 400,
                source: "other".into(),
                ..task(3, "a", "stopped")
            },
            task(4, "legacy", "failed"),
            task(5, "running", "waiting"),
            Receipt {
                ended_at: 600,
                source: "private".into(),
                ..task(6, "x", "idle")
            },
        ];
        let mut dock = Dock::default();
        dock.project("main", 2, &data.tasks, visible(&data), &HashMap::new());
        assert!(dock.history.get().is_none());
        assert_eq!(dock.current.len(), 1);
        let (first, more) = dock.history(&data, 1);
        assert!(more);
        assert_eq!(first[0].receipts, [1, 0]);
        let (all, more) = dock.history(&data, 3);
        assert!(!more);
        assert_eq!(all.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 2, 3]);
        data.tasks[4].state = "idle".into();
        data.tasks[4].ended_at = 700;
        dock.observe(&data.tasks, 700, Instant::now());
        assert_eq!(dock.history(&data, 1).0[0].index, 4);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows desktop"]
    fn native_activity_shrinks_only_with_motion() {
        use super::*;
        struct Probe(Rc<Cell<Option<[Pixels; 2]>>>);
        impl Render for Probe {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let clock = Dwell {
                    left: FADE / 2,
                    last: Instant::now(),
                    hovered: Default::default(),
                    heights: Default::default(),
                };
                clock.heights[0].set(px(80.));
                clock.heights[1].set(px(80.));
                let sizes = self.0.clone();
                col()
                    .child(clock.wrap(false, div().id("animate").h(px(80.)), false))
                    .child(clock.wrap(true, div().id("reduce").h(px(80.)), true))
                    .on_children_prepainted(move |bounds, _, _| {
                        sizes.set(Some([bounds[0].size.height, bounds[1].size.height]))
                    })
            }
        }
        let result = Rc::new(Cell::new(None));
        let report = result.clone();
        gpui_platform::application().run(move |cx| {
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let window = cx.open_window(WindowOptions::default(), move |_, cx| {
                cx.new(|_| Probe(report))
            });
            cx.spawn(async move |cx| {
                let window = window.await.unwrap();
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                window.update(cx, |_, w, _| w.remove_window()).unwrap();
            })
            .detach();
        });
        assert_eq!(result.get(), Some([px(40.), px(80.)]));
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
