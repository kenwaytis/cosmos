//! Shared Agent conversation surface. List indices always address Timeline.rows,
//! including while a draft is being replaced by its journal record.
use super::*;

use crate::timeline::Row;
use chrono::{DateTime, Datelike, Local, NaiveDate};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};

// The transcript owns its width. Overlays can use only the space outside it.
const CONTENT_WIDTH: f32 = 676.;
const PADDING: f32 = 18.;

pub(in crate::view) fn gutter(width: Pixels) -> Pixels {
    ((width - px(CONTENT_WIDTH)) / 2.).max(px(PADDING))
}

// Frame-local: the virtual list prepaints visible rows in order before the
// overlay. Track the content start, not the spacer or timestamp above it.
#[derive(Clone, Default)]
pub(in crate::view) struct Viewport(std::rc::Rc<std::cell::Cell<Option<(usize, Pixels)>>>);

fn local(ms: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(ms)
        .filter(|_| ms > 0)
        .map(|v| v.with_timezone(&Local))
}

fn separator(prev: Option<i64>, at: i64, today: NaiveDate) -> Option<String> {
    let time = local(at)?;
    let day = time.date_naive();
    if prev.is_some_and(|ms| {
        at.abs_diff(ms) < 600_000 && local(ms).is_some_and(|p| p.date_naive() == day)
    }) {
        return None;
    }
    Some(if day == today {
        time.format("%H:%M").to_string()
    } else if today.pred_opt() == Some(day) {
        format!("{} {}", tr("Yesterday"), time.format("%H:%M"))
    } else if day.year() == today.year() {
        time.format(tr("%b %-d %H:%M")).to_string()
    } else {
        time.format(tr("%b %-d, %Y %H:%M")).to_string()
    })
}

fn quote(text: &str) -> String {
    format!("> {}\n\n", clip(&single_line(text), 180))
}

// Base exposes heading padding; the compatibility facade only changes font
// size, leaving a document-sized section break above each heading.
pub(super) fn bubble_style(cx: &App) -> gpui_base::TextViewStyle {
    let p = cx.ink();
    let mut table = StyleRefinement::default().rounded_md();
    table.overflow.x = Some(Overflow::Scroll);
    gpui_base::TextViewStyle::from_theme(cx.global::<gpui_base::Theme>())
        .with_link(p.text.link)
        .with_link_hover(p.text.link_hover)
        .with_code_background(p.code.background)
        .with_inline_code(HighlightStyle {
            background_color: Some(p.code.inline_background),
            ..Default::default()
        })
        .with_code_block(StyleRefinement::default().rounded_md())
        .with_table(table)
        .with_table_head(
            StyleRefinement::default()
                .bg(p.surface.subtle)
                .text_color(p.foreground.primary),
        )
        .with_table_row_hover(p.interaction.hover)
        .with_paragraph_gap(rems(0.5))
        .with_heading(|level| {
            StyleRefinement::default()
                .pt_0()
                .text_size(px(match level {
                    1 => 18.,
                    2 => 17.,
                    _ => 16.,
                }))
                .line_height(px(23.))
        })
}

fn wide(text: &str) -> bool {
    text.contains("```")
        || text.contains("![")
        || text.contains("~~~")
        || text
            .lines()
            .any(|line| line.contains('|') && line.contains("---"))
}

fn side(row: &Row, s: &Snapshot) -> Option<bool> {
    match row.part {
        Part::Chat { .. } => Some(false),
        Part::Body(_) => match row.entry(s)?.kind.as_str() {
            "user" => Some(true),
            "assistant" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Default)]
struct Report {
    state: String,
    title: String,
}

// Summarize recorded outcomes, never the current (possibly newer) session state.
fn report_summary<'a>(texts: impl Iterator<Item = &'a str>) -> Report {
    let mut sessions = std::collections::HashSet::new();
    let mut report = Report::default();
    let mut missing = 0;
    for text in texts {
        let v = serde_json::from_str::<Value>(text).unwrap_or_default();
        let Some(outcomes) = v["outcomes"].as_array().filter(|a| !a.is_empty()) else {
            missing += 1;
            continue;
        };
        // The host includes at most twelve previews per batch.
        missing += v["tasks"]
            .as_array()
            .map_or(0, Vec::len)
            .saturating_sub(outcomes.len());
        for o in outcomes {
            let state = o["state"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown");
            if report.state.is_empty() {
                report.state = state.into()
            } else if report.state != state {
                report.state = "mixed".into()
            }
            let session = o["session"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| o["task"].as_str());
            if let Some(id) = session {
                sessions.insert((
                    o["host"].as_str().unwrap_or_default().to_owned(),
                    id.to_owned(),
                ));
            } else {
                missing += 1;
            }
            if report.title.is_empty() {
                report.title = clip(&single_line(o["title"].as_str().unwrap_or_default()), 66);
            }
        }
    }
    if missing > 0 {
        report.state.clear();
    }
    if sessions.len() + missing > 1 {
        report.title = format!("{} · {}", sessions.len() + missing, report.title);
    }
    report
}

// Work belongs to the assistant, including the first capsule after a user turn.
fn spacing(previous: &Row, current: &Row, s: &Snapshot) -> f32 {
    let a = side(previous, s);
    let b = side(current, s);
    if (a == Some(true)) != (b == Some(true)) {
        16.
    } else if a.is_none() || b.is_none() {
        6.
    } else {
        5.
    }
}

fn thought_preview(text: &str) -> String {
    let text = text.trim_start();
    // Reasoning summaries may stream a bold heading before its closing **.
    let heading = text.strip_prefix("**").and_then(|rest| {
        let first = rest.lines().next().unwrap_or_default().trim_end();
        match first.split_once("**") {
            Some((title, "")) => Some(title),
            None => Some(first.strip_suffix('*').unwrap_or(first)),
            _ => None,
        }
    });
    let mut line = single_line(heading.unwrap_or(text));
    if let Some((end, _)) = line.char_indices().nth(24) {
        line.truncate(end);
        line.push('…');
    }
    line
}

fn waiting_label(s: &Snapshot) -> String {
    let action = &s.live.action;
    single_line(tr(if action.is_empty() {
        "Thinking"
    } else if action.contains("  ") {
        "Preparing tools"
    } else {
        action
    }))
}

// The response timestamp is the request start. Only infer an interval for
// a leading thought when its following call has a measured execution time.
fn thought_duration(group: &[Row], sub: usize, s: &Snapshot) -> Option<u64> {
    let r = &group[sub];
    let next = group.get(sub + 1)?;
    let Part::Tool {
        result: Some(result),
        ..
    } = next.part
    else {
        return None;
    };
    if next.source != r.source || sub > 0 && group[sub - 1].source == r.source {
        return None;
    }
    let start = s.entries.get(r.source)?.at;
    let end = &s.entries[result];
    let ms = end
        .at
        .checked_sub(end.data["ms"].as_i64()?)?
        .checked_sub(start)?;
    (start > 0 && ms > 0).then_some(ms as u64)
}

// Use journal time and measured tool latency, not the wall clock at replay.
fn work_duration(group: &[Row], s: &Snapshot, live_now: Option<i64>) -> Option<u64> {
    let mut start = i64::MAX;
    let mut end = live_now.unwrap_or_default();
    let mut longest = None;
    for row in group {
        if let Some(e) = row.entry(s).filter(|e| e.at > 0) {
            start = start.min(e.at);
            end = end.max(e.at);
        }
        if let Part::Tool {
            result: Some(n), ..
        } = row.part
        {
            let result = &s.entries[n];
            end = end.max(result.at);
            longest = longest.max(result.data["ms"].as_u64());
        }
    }
    let span = (start != i64::MAX && (end > start || live_now.is_some()))
        .then(|| end.saturating_sub(start).max(0) as u64);
    longest.max(span)
}

impl Desk {
    pub(in crate::view) fn chat_jump(
        &self,
        viewport: Viewport,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        canvas(
            cx.processor(move |desk, bounds: Bounds<Pixels>, win, cx| {
                let (last, top) = viewport.0.get()?;
                if desk.list.is_following_tail()
                    || bounds.size.height < px(48.)
                    || (last + 1 == desk.timeline.rows.len()
                        && desk
                            .list
                            .bounds_for_item(last)
                            .is_some_and(|b| b.bottom() <= bounds.bottom() + px(21.)))
                {
                    return None;
                }
                let count = desk
                    .timeline
                    .messages_from(last + usize::from(top < bounds.bottom()));
                let p = cx.ink();
                let mut button = action_row("chat-bottom", Do::Bottom, cx)
                    .cursor_pointer()
                    .justify_center()
                    .h(px(32.))
                    .min_w(px(32.))
                    .rounded_full()
                    .bg(p.accent.fill)
                    .text_color(p.accent.on_fill)
                    .when(count > 0, |d| {
                        let text = if count == 1 {
                            tr("1 message").to_owned()
                        } else {
                            tr("{count} messages").replace("{count}", &count.to_string())
                        };
                        d.px(px(13.)).gap(px(4.)).text_size(px(12.)).child(text)
                    })
                    .child(glyph(I::ArrowDown, 14.))
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new(tr("Jump to latest")).build(w, cx)
                    })
                    .into_any_element();
                let size = button.layout_as_root(
                    size(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
                    win,
                    cx,
                );
                button.prepaint_at(
                    point(
                        // Keep the jump action off code when there is room beside the column.
                        if bounds.size.width > px(CONTENT_WIDTH + 40.) + size.width * 2. {
                            bounds.center().x + px(CONTENT_WIDTH / 2. + 10.)
                        } else {
                            bounds.center().x - size.width / 2.
                        },
                        bounds.bottom() - px(16.) - size.height,
                    ),
                    win,
                    cx,
                );
                Some(button)
            }),
            |_, button, win, cx| {
                if let Some(mut button) = button {
                    button.paint(win, cx);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(in crate::view) fn chat_item(
        &self,
        ix: usize,
        viewport: Viewport,
        width: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let s = self.data();
        let rows = &self.timeline.rows;
        let Some(r) = rows.get(ix) else {
            return div().into_any_element();
        };
        let p = cx.ink();
        let e = r.entry(s);
        let stamp = self
            .timeline
            .message_times(ix)
            .and_then(|(prev, at)| separator(prev, at, Local::now().date_naive()));
        let gap = if ix == 0 {
            26.
        } else if stamp.is_some() {
            22.
        } else {
            spacing(&rows[ix - 1], r, s)
        };
        let mut item = col()
            .min_w_0()
            .w_full()
            .max_w(px(CONTENT_WIDTH + 2. * PADDING))
            .px(px(PADDING))
            .overflow_hidden()
            .pt(px(gap))
            .when(ix + 1 == rows.len(), |d| d.pb(px(20.)))
            .when_some(stamp, |d, time| {
                d.child(
                    row().justify_center().mb(px(20.)).child(
                        label(time, p.foreground.secondary)
                            .line_height(px(16.))
                            .font_weight(FontWeight::NORMAL),
                    ),
                )
            })
            .when(self.timeline.unread == Some(ix), |d| {
                let rule = || grow().h(px(1.)).bg(p.border.default);
                d.child(
                    row()
                        .mb_3()
                        .gap_3()
                        .child(rule())
                        .child(label(tr("Unread messages"), p.accent.text))
                        .child(rule()),
                )
            });
        item = match &r.part {
            Part::Body(range) => {
                let e = e.unwrap();
                let text = &e.text[range.clone()];
                if let Some(changes) = task_cards::memory_changes(e) {
                    self.memory_notice(item, ix, changes, cx)
                } else if side(r, s).is_some() {
                    item.child(self.bubble(ix, e, text, cx))
                } else {
                    // Preserve source attribution, errors, and wake/task notices.
                    self.message(item, ix, e, text, cx)
                }
            }
            Part::Chat { text, .. } => item.child(self.bubble(ix, e.unwrap(), text, cx)),
            Part::Work(group) => self.work(item, ix, group, cx),
            Part::Tool { .. } => {
                let tool = self.timeline.tool(ix, s, self.running_chat());
                if tool.name != "ask_user" {
                    let fact = self.timeline.activities.get(r, tool);
                    let open = self.expanded(ix);
                    item.child(
                        tool_head(tool, &fact, tool.phase == Phase::Active, open, cx)
                            .id(("manual-command", ix))
                            .hover(move |d| d.bg(p.interaction.hover))
                            .on_click(cx.listener(move |d, _, _, cx| {
                                d.toggled.insert(ix, !open);
                                d.list.pause_following_tail();
                                d.list.remeasure_items(ix..ix + 1);
                                cx.notify();
                            })),
                    )
                    .when(open, |d| d.child(self.tool_details(ix, r, tool, cx)))
                } else {
                    let card = col()
                        .min_w_0()
                        .max_w_full()
                        .rounded(px(20.))
                        .p_3()
                        .bg(p.surface.subtle)
                        .child(self.activity_row(
                            ix,
                            I::MessageSquare,
                            title(
                                tr("Question"),
                                if self.expanded(ix) { "" } else { tool.preview },
                            ),
                            tool.phase,
                            cx,
                        ))
                        .when(self.expanded(ix), |d| {
                            d.child(self.tool_details(ix, r, tool, cx))
                        });
                    item.child(card)
                }
            }
            Part::Pending => item
                .child(
                    row()
                        .min_w_0()
                        .px(px(3.))
                        .child(self.work_avatar(self.running_chat(), cx))
                        .child(grow().child(self.activity_row(
                            ix,
                            I::Orbit,
                            waiting_label(s),
                            Phase::Active,
                            cx,
                        ))),
                )
                .when(self.expanded(ix) && !s.live.text.is_empty(), |d| {
                    d.child(self.details(cx).child(text_block(&s.live.text)))
                }),
            Part::Thought(_) => unreachable!("thought is projected as work"),
        };
        if let Some(runs) = self.timeline.child_runs.get(&ix) {
            for &run in runs {
                item = item.child(self.child_card(ix, run, width, cx));
            }
        }
        // Place the launch after its input's first work disclosure when available.
        // Keep receipts within an existing row to preserve journal anchors.
        if self.personal() {
            let work = |row: &Row| matches!(&row.part, Part::Work(g) if !matches!(g[0].part, Part::Body(_)));
            let anchor = if work(r) {
                ix.checked_sub(1).and_then(|i| rows.get(i))
            } else if rows.get(ix + 1).is_some_and(work) {
                None
            } else {
                Some(r)
            };
            let inputs = anchor.into_iter().flat_map(|row| match &row.part {
                Part::Work(group) => group.as_slice(),
                _ => std::slice::from_ref(row),
            });
            for input in inputs.filter_map(|r| r.entry(s)) {
                for task in self.timeline.tasks(s, input) {
                    item = item.child(row().mt_2().child(self.delegation_event(task, None, cx)));
                    if task.finished() && !task.notified && !task.follow_up_blocked {
                        item = item.child(row().mt_1().child(self.delegation_event(
                            task,
                            Some((&task.state, &task.result)),
                            cx,
                        )));
                    }
                }
            }
        }
        row()
            .w_full()
            .min_w_0()
            .justify_center()
            .overflow_hidden()
            .child(item.on_children_prepainted(move |children, _, _| {
                if let Some(content) = children.last() {
                    viewport.0.set(Some((ix, content.top())));
                }
            }))
            .into_any_element()
    }

    fn running_chat(&self) -> bool {
        self.current().is_some_and(|v| v.state == "running") && self.machines[self.host].online
    }

    fn work_avatar(&self, active: bool, cx: &Context<Self>) -> AnyElement {
        use crate::blobatar::{self, State};
        blobatar::avatar(
            &self.identity.seed,
            self.identity.preset as u8,
            18.,
            if active { State::Working } else { State::Idle },
            active && self.identity.motion,
            cx,
        )
        .into_any_element()
    }

    fn disclosure(&self, ix: usize, cx: &Context<Self>) -> Stateful<Div> {
        click(("work", ix), Do::ToggleTool(ix), cx)
            .min_w_0()
            .max_w_full()
            .gap_2()
            .rounded_md()
            .px(px(3.))
            .py(px(3.))
            .text_size(px(13.))
            .line_height(px(20.))
            .font_weight(FontWeight::MEDIUM)
    }

    fn report(&self, item: Div, ix: usize, group: &[Row], cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let open = self.expanded(ix);
        let entries = group.iter().filter_map(|r| r.entry(self.data()));
        let report = report_summary(entries.clone().map(|e| e.text.as_str()));
        // A wake reports the earlier inputs, not the fate of the next
        // delegation. Surface a refused follow-up even with details collapsed.
        let blocked = entries.clone().any(|e| {
            self.timeline
                .tasks(self.data(), e)
                .any(|t| t.follow_up_blocked)
        });
        let (state, color) = if blocked {
            ("Follow-up blocked", p.status.warning)
        } else if report.state == "mixed" {
            ("Mixed outcomes", p.status.warning)
        } else {
            task_cards::task_status(&report.state, p)
        };
        let time = entries
            .clone()
            .last()
            .map(|e| clock(e.at))
            .unwrap_or_default();
        let mut item = item;
        let mut linked = Vec::new();
        if self.personal() {
            for e in entries.clone() {
                let data = serde_json::from_str::<Value>(&e.text).unwrap_or_default();
                for o in data["outcomes"].as_array().into_iter().flatten() {
                    if let Some(id) = o["task"].as_str()
                        && let Some(task) = self
                            .data()
                            .tasks
                            .iter()
                            .find(|t| t.id == id && t.source == self.id)
                    {
                        let result = (
                            o["state"].as_str().unwrap_or_default(),
                            o["result"].as_str().unwrap_or_default(),
                        );
                        linked.push(self.delegation_event(task, Some(result), cx));
                    }
                }
            }
        }
        let summary =
            linked.is_empty() || blocked || report.state.is_empty() || report.state == "mixed";
        let pill = self
            .disclosure(ix, cx)
            .text_color(p.foreground.secondary)
            .hover(move |d| d.bg(p.interaction.hover))
            .when(summary, |d| {
                d.child(glyph(I::Clock, 14.))
                    .child(div().flex_shrink_0().child(tr("Task report")))
                    .child(label(tr(state), color).flex_shrink_0())
                    .child(div().min_w_0().truncate().child(report.title))
                    .child(label(time, p.foreground.muted).flex_shrink_0())
            })
            .child(glyph(
                if open {
                    I::ChevronDown
                } else {
                    I::ChevronRight
                },
                12.,
            ));
        let mut actions = Some(pill);
        for event in linked {
            item = item.child(
                row()
                    .min_w_0()
                    .child(event)
                    .when(!summary, |d| d.children(actions.take())),
            );
        }
        if let Some(pill) = actions {
            item = item.child(row().min_w_0().child(pill));
        }
        if open {
            if blocked {
                item = item.child(
                    div()
                        .text_color(p.status.warning)
                        .child(tr("Automatic follow-up depth reached")),
                );
            }
            for e in entries {
                let mut detail = self
                    .details(cx)
                    .child(self.copy_header(e.id as usize, "report", "Task report", &e.text, cx))
                    .child(clock(e.at));
                let data = serde_json::from_str::<Value>(&e.text).unwrap_or_default();
                if let Some(outcomes) = data["outcomes"].as_array().filter(|v| !v.is_empty()) {
                    for o in outcomes {
                        let (state, color) =
                            task_cards::task_status(o["state"].as_str().unwrap_or_default(), p);
                        detail = detail.child(label(tr(state), color).mt_2());
                        for key in ["title", "result"] {
                            if let Some(text) = o[key].as_str() {
                                detail = detail.child(div().min_w_0().child(text.to_owned()));
                            }
                        }
                    }
                } else {
                    detail = detail.child(e.text.clone());
                }
                item = item.child(detail);
            }
        }
        item
    }

    fn work(&self, item: Div, ix: usize, group: &[Row], cx: &Context<Self>) -> Div {
        let s = self.data();
        let p = cx.ink();
        let open = self.expanded(ix);
        if group[0].entry(s).is_some_and(|e| e.kind == "wake") {
            return self.report(item, ix, group, cx);
        }
        let running = self.running_chat();
        if !open
            && self.timeline.child_runs.contains_key(&ix)
            && group.iter().all(|r| {
                matches!(r.part, Part::Tool { .. })
                    && cosmos_agent::subagent::is_tool(self.timeline.row_tool(r, s, running).name)
                    && self.timeline.step_phase(r, s, running) != Phase::Failed
            })
        {
            // Keep an explicit route to the original tool journal, without
            // announcing each successful scheduling call a second time.
            return item.child(
                self.disclosure(ix, cx)
                    .text_color(p.foreground.muted)
                    .child(glyph(I::ChevronRight, 12.))
                    .child(tr("Tool log")),
            );
        }
        let active = self.timeline.work_active(ix, s, running);
        let phase = |r: &Row| self.timeline.step_phase(r, s, running);
        let facts = if open || !active {
            group
                .iter()
                .map(|r| {
                    matches!(r.part, Part::Tool { .. }).then(|| {
                        self.timeline
                            .activities
                            .get(r, self.timeline.row_tool(r, s, running))
                    })
                })
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        let duration = work_duration(
            group,
            s,
            active.then(|| chrono::Utc::now().timestamp_millis()),
        )
        .map(|ms| activity::elapsed(ms, active));
        let status = if active {
            let focus = group
                .iter()
                .rev()
                .find(|r| phase(r) == Phase::Active)
                .or_else(|| group.iter().rev().find(|r| phase(r) == Phase::Waiting));
            match focus.map(|r| &r.part) {
                Some(Part::Tool { .. }) if !open => {
                    let t = self.timeline.row_tool(focus.unwrap(), s, running);
                    if t.preview.is_empty() {
                        tool_name(t.name).1.to_owned()
                    } else {
                        t.preview.to_owned()
                    }
                }
                Some(Part::Thought(_)) if !open => tr("Thinking").to_owned(),
                Some(Part::Pending) if !open => waiting_label(s),
                _ => tr("Working on it").to_owned(),
            }
        } else if matches!(group[0].part, Part::Body(_)) {
            tr("Context summary").into()
        } else {
            let summary = activity::summary(facts.iter().filter_map(Option::as_deref));
            let mut parts = vec![];
            if let Some(time) = &duration {
                parts.push(tr("Worked for {time}").replace("{time}", time))
            }
            if !summary.is_empty() {
                parts.push(summary)
            }
            if parts.is_empty() {
                tr(
                    if group.iter().all(|r| matches!(r.part, Part::Thought(_))) {
                        "Thinking"
                    } else {
                        "Activity"
                    },
                )
                .to_owned()
            } else {
                parts.join(" · ")
            }
        };
        let pill = self
            .disclosure(ix, cx)
            .h(px(28.))
            .text_color(p.foreground.secondary)
            .hover(move |d| d.bg(p.interaction.hover))
            .when(active, |d| d.child(self.work_avatar(true, cx)))
            .child(if active {
                self.sweep.purpose(status)
            } else {
                div().min_w_0().truncate().child(status)
            })
            .when_some(duration.filter(|_| active), |d, time| {
                d.child(label(time, p.foreground.muted).flex_shrink_0())
            })
            .child(glyph(
                if open {
                    I::ChevronDown
                } else {
                    I::ChevronRight
                },
                12.,
            ));
        let mut item = item.child(row().min_w_0().child(pill));
        if !open {
            return item;
        }

        // Keep the virtual list's journal index stable. Only build the visible
        // suffix of exceptionally long runs, unless the user opened a step.
        let page_key = (group[0].source, ix, "steps");
        let pages = self
            .timeline
            .pages
            .get(&page_key)
            .copied()
            .unwrap_or_default();
        let limit = if self.prefs.expand_tools { 8 } else { 48 };
        let mut start = group.len().saturating_sub(limit * (pages + 1));
        for (i, r) in group[..start].iter().enumerate() {
            let inspected = match &r.part {
                Part::Tool { slot, .. } => {
                    self.timeline.tool_choices.contains_key(&(r.source, *slot))
                        || self.timeline.groups.contains_key(&(r.source, *slot))
                }
                Part::Thought(range) => self
                    .timeline
                    .thought_choices
                    .contains_key(&(r.source, range.start)),
                _ => false,
            };
            if inspected {
                start = i;
                break;
            }
        }
        if start > 0 {
            item = item.child(
                label(
                    tr("Show earlier activity ({n})").replace("{n}", &start.to_string()),
                    p.accent.text,
                )
                .ml_2()
                .py_1()
                .id(("earlier", ix))
                .cursor_pointer()
                .on_click(cx.listener(move |d, _, _, cx| {
                    d.timeline.pages.insert(page_key, pages + 1);
                    d.inspect_step(ix, cx);
                })),
            );
        }
        let mut sub = start;
        let mut end = 0;
        while sub < group.len() {
            let r = &group[sub];
            let index = sub;
            sub += 1;
            if let Part::Body(range) = &r.part {
                let e = r.entry(s).unwrap();
                item = item.child(
                    self.message(col().min_w_0(), ix, e, &e.text[range.clone()], cx)
                        .id(format!("work-body-{ix}-{index}"))
                        .mt_2(),
                );
                continue;
            }
            let live = active && matches!(phase(r), Phase::Waiting | Phase::Active);
            let mut step = col()
                .min_w_0()
                .ml(px(if index < end { 25. } else { 2. }))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(p.foreground.secondary);
            match &r.part {
                Part::Tool { slot, .. } => {
                    let t = self.timeline.row_tool(r, s, running);
                    let f = facts[index].as_deref().unwrap();
                    let key = (r.source, *slot);
                    let n = if index >= end {
                        activity::run_len(&facts[index..])
                    } else {
                        1
                    };
                    if n > 1 {
                        end = index + n;
                        let members = &group[index..end];
                        let expanded =
                            self.timeline.groups.get(&key).copied().unwrap_or_else(|| {
                                members.iter().any(|m| {
                                    let Part::Tool { slot, .. } = m.part else {
                                        return false;
                                    };
                                    self.timeline
                                        .tool_choices
                                        .get(&(m.source, slot))
                                        .copied()
                                        .unwrap_or(self.prefs.expand_tools)
                                })
                            });
                        let mut name = activity::summary(
                            facts[index..end].iter().filter_map(Option::as_deref),
                        );
                        if name.is_empty() {
                            name = activity::count(n, "1 read", "{n} reads")
                        }
                        item = item.child(
                            activity_head(f.action(t.name).0, &name, "", false, expanded, cx)
                                .id(format!("batch-{ix}-{index}"))
                                .hover(move |d| d.bg(p.interaction.hover))
                                .on_click(cx.listener(move |d, _, _, cx| {
                                    d.timeline.groups.insert(key, !expanded);
                                    d.inspect_step(ix, cx);
                                })),
                        );
                        if !expanded {
                            sub = end;
                            continue;
                        }
                        step = step.ml(px(25.));
                    }
                    let expanded = self
                        .timeline
                        .tool_choices
                        .get(&key)
                        .copied()
                        .unwrap_or(self.prefs.expand_tools);
                    // The personal surface auto-opens while running. Do not expose paths,
                    // URLs, or shell arguments there without an explicit disclosure.
                    let head = if self.personal() && !expanded && !self.toggled.contains_key(&ix) {
                        let (icon, name) = f.action(t.name);
                        activity_head(icon, name, t.preview, live, false, cx)
                    } else {
                        tool_head(t, f, live, expanded, cx)
                    };
                    step = step.child(
                        head.id("step")
                            .hover(move |d| d.bg(p.interaction.hover))
                            .on_click(cx.listener(move |d, _, _, cx| {
                                d.timeline.tool_choices.insert(key, !expanded);
                                d.inspect_step(ix, cx);
                            })),
                    );
                    if expanded {
                        step = step.child(self.tool_details(ix, r, t, cx))
                    }
                }
                Part::Thought(range) => {
                    let text =
                        &r.entry(s).unwrap().data["reasoning"].as_str().unwrap()[range.clone()];
                    let key = (r.source, range.start);
                    let expanded = self
                        .timeline
                        .thought_choices
                        .get(&key)
                        .copied()
                        .unwrap_or_default();
                    step = step.child(
                        activity_head(
                            I::Brain,
                            tr("Thinking"),
                            &thought_preview(text),
                            live,
                            expanded,
                            cx,
                        )
                        .when_some(thought_duration(group, index, s), |d, ms| {
                            d.child(label(activity::elapsed(ms, false), p.foreground.muted))
                        })
                        .id("step")
                        .hover(move |d| d.bg(p.interaction.hover))
                        .on_click(cx.listener(move |d, _, _, cx| {
                            d.timeline.thought_choices.insert(key, !expanded);
                            d.inspect_step(ix, cx);
                        })),
                    );
                    if expanded {
                        step = step.child(
                            col()
                                .min_w_0()
                                .ml(px(26.))
                                .child(self.markdown(
                                    ix,
                                    &format!("work-thought-{index}"),
                                    text,
                                    cx,
                                ))
                                .child(self.copy_header(ix, "thought", "Thinking", text, cx)),
                        );
                    }
                }
                Part::Pending => {
                    step = step.child(
                        row()
                            .h(px(30.))
                            .gap_2()
                            .px_1()
                            .text_color(p.accent.text)
                            .child(glyph(I::Orbit, 14.))
                            .child(waiting_label(s)),
                    )
                }
                _ => unreachable!(),
            }
            item = item.child(step.id(format!("work-body-{ix}-{index}")));
        }
        item
    }

    fn inspect_step(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.toggled.insert(ix, true);
        self.list.pause_following_tail();
        self.list.remeasure_items(ix..ix + 1);
        cx.notify();
    }

    fn bubble(&self, ix: usize, e: &Entry, text: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let user = e.kind == "user";
        let intermediate = self.timeline.intermediate(ix, self.data());
        let foldable = intermediate && self.prefs.fold_intermediate;
        let open = !foldable || self.expanded(ix);
        let mut body = col().w_full().min_w_0();
        if foldable {
            let preview = if open {
                tr("Progress update").to_owned()
            } else {
                single_line(text)
            };
            body = body.child(
                row().min_w_0().child(
                    self.disclosure(ix, cx)
                        .text_color(p.foreground.secondary)
                        .hover(move |d| d.bg(p.interaction.hover))
                        .child(glyph(
                            if open {
                                I::ChevronDown
                            } else {
                                I::ChevronRight
                            },
                            13.,
                        ))
                        .child(div().min_w_0().truncate().child(preview)),
                ),
            );
            if !open {
                return body;
            }
        }
        if user && self.tree.inline_row == Some(ix) && self.tree.selected == Some(e.id) {
            return body.child(
                row()
                    .justify_end()
                    .child(div().w(relative(0.9)).child(self.message_editor(cx))),
            );
        }
        let image = matches!(&self.timeline.rows[ix].part, Part::Body(range) if range.start == 0)
            && ["images", "attachments"]
                .iter()
                .any(|k| e.data[*k].as_array().is_some_and(|v| !v.is_empty()));
        let mut bubble = col()
            .min_w_0()
            .overflow_hidden()
            .when_else(
                user && !wide(text),
                |d| d.max_w(relative(0.84)),
                |d| d.w_full(),
            )
            .when(user, |d| {
                d.rounded(px(15.))
                    .px(px(18.))
                    .py(px(13.))
                    .bg(p.surface.subtle)
            })
            .text_size(px(15.))
            .line_height(px(25.))
            .gap(px(8.));
        if !text.is_empty() {
            let key = match self.timeline.rows[ix].part {
                Part::Chat { ordinal, .. } => format!("chat-{}-{ordinal}", e.id),
                _ => "chat".into(),
            };
            bubble = bubble.child(self.markdown(ix, &key, text, cx));
        }
        if image {
            bubble = self.attachments(bubble, e, cx);
        }
        let line = row().min_w_0().w_full().when(user, |d| d.justify_end());
        let node = (!self.personal() && e.id > 0).then_some(e.id);
        if text.is_empty() && node.is_none() {
            return body.child(line.child(bubble));
        }
        if !user && !intermediate && self.timeline.rows[ix].source < self.data().entries.len() {
            let reply = quote(text);
            bubble = bubble.child(
                row()
                    .gap_1()
                    .text_color(p.foreground.muted)
                    .child(
                        self.button(("copy", ix), I::Copy, "", Do::Copy(text.to_owned()), cx)
                            .h(px(24.))
                            .px_1(),
                    )
                    .child(
                        row()
                            .id(("quote", ix))
                            .h(px(24.))
                            .px_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |d| d.bg(p.interaction.hover))
                            .child(glyph(I::Undo2, 14.))
                            .tooltip(|w, cx| {
                                gpui_component::tooltip::Tooltip::new(tr("Quote")).build(w, cx)
                            })
                            .on_click(cx.listener(move |desk, _, win, cx| {
                                desk.insert_quote(&reply, win, cx)
                            })),
                    )
                    .when(!self.personal() && e.id > 0, |d| {
                        d.child(
                            self.button(
                                ("fork", ix),
                                I::GitFork,
                                "",
                                Do::Tree(tree::Action::Locate(e.id)),
                                cx,
                            )
                            .h(px(24.))
                            .px_1(),
                        )
                    })
                    .when(e.at > 0, |d| {
                        d.child(label(clock(e.at), p.foreground.muted).ml_1())
                    }),
            );
        }
        // Capture the displayed slice, not a virtual list index that can be reused.
        let text = text.to_owned();
        let session = self.id.clone();
        let view = cx.weak_entity();
        let host = self.host;
        let mut body = body.child(
            line.child(
                bubble
                    .id(format!("bubble-{session}-{}-{ix}", e.id))
                    .context_menu(move |menu, _, _| {
                        let copy = text.clone();
                        let reply = quote(&text);
                        let session = session.clone();
                        let view = view.clone();
                        let menu = if let Some(node) = node {
                            let view = view.clone();
                            let session = session.clone();
                            menu.item(PopupMenuItem::new(tr("Conversation Tree")).on_click(
                                move |_, win, cx| {
                                    let _ = view.update(cx, |desk, cx| {
                                        if desk.host == host && desk.id == session {
                                            desk.act(Do::Tree(tree::Action::Locate(node)), win, cx);
                                        }
                                    });
                                },
                            ))
                        } else {
                            menu
                        };
                        if text.is_empty() {
                            return menu;
                        }
                        menu.item(PopupMenuItem::new(tr("Copy")).on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        }))
                        .item(PopupMenuItem::new(tr("Quote")).on_click(move |_, win, cx| {
                            let _ = view.update(cx, |desk, cx| {
                                if desk.host == host && desk.id == session {
                                    desk.insert_quote(&reply, win, cx);
                                }
                            });
                        }))
                    }),
            ),
        );
        if user {
            let mut actions = row().justify_end().gap_1().mt_1();
            if let Some(node) = node
                && self.path_idle()
                && self.tree.mode == tree::Mode::Read
            {
                actions = actions.child(
                    self.button(
                        ("edit-user", ix),
                        I::Pencil,
                        "",
                        Do::Tree(tree::Action::EditMessage { node, row: ix }),
                        cx,
                    )
                    .h(px(24.))
                    .px_1(),
                );
            }
            if !e.text.is_empty() {
                actions = actions.child(
                    self.button(("copy-user", ix), I::Copy, "", Do::Copy(e.text.clone()), cx)
                        .h(px(24.))
                        .px_1(),
                );
            }
            if let Some(node) = node {
                actions = actions.child(
                    self.button(
                        ("tree-user", ix),
                        I::GitFork,
                        "",
                        Do::Tree(tree::Action::Locate(node)),
                        cx,
                    )
                    .h(px(24.))
                    .px_1(),
                );
            }
            body = body.child(actions);
        }
        body
    }

    fn insert_quote(&mut self, reply: &str, win: &mut Window, cx: &mut Context<Self>) {
        if self.editor.read(cx).is_composing() || self.sending() {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(0..0, cx);
            editor.insert(reply.to_owned(), win, cx);
            editor.focus(win, cx);
        });
        self.capture_reply(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Local, quote, separator, wide};
    use chrono::TimeZone;

    #[test]
    fn timeline_preview_counts_unicode_characters_and_stays_single_line() {
        use super::thought_preview;
        let first = "想🌱".repeat(12);
        assert_eq!(thought_preview(&first), first);
        assert_eq!(thought_preview(&format!("{first}a")), format!("{first}…"));
        assert_eq!(thought_preview(" \n 一  \t二 \n"), "一 二");
    }

    #[test]
    fn thought_preview_strips_bold_headings_before_clipping() {
        use super::thought_preview;
        assert_eq!(
            thought_preview(" **Checking schema tests**"),
            "Checking schema tests"
        );
        assert_eq!(thought_preview("**核对配置**\n\n正文"), "核对配置");
        assert_eq!(thought_preview("**正在检查*"), "正在检查");
        assert_eq!(thought_preview("**"), "");
        assert_eq!(thought_preview("**标题** 和正文"), "**标题** 和正文");
        assert_eq!(
            thought_preview(&format!("**{}**", "界".repeat(24))),
            "界".repeat(24)
        );
    }

    #[test]
    fn thought_time_excludes_tool_latency_and_skips_waits() {
        use super::{Entry, Part, Row, Snapshot, thought_duration};
        let tool = |source, result| Row {
            source,
            part: Part::Tool {
                slot: 0,
                result,
                preview: String::new(),
            },
        };
        let thought = |source| Row {
            source,
            part: Part::Thought(0..1),
        };
        let mut g = [thought(0), tool(0, Some(1)), thought(2), tool(2, None)];
        let s = Snapshot {
            entries: vec![
                Entry {
                    at: 1000,
                    ..Default::default()
                },
                Entry {
                    at: 8000,
                    data: serde_json::json!({"ms":3000}),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert_eq!(thought_duration(&g, 0, &s), Some(4000));
        assert_eq!(thought_duration(&g, 2, &s), None);
        g[3].part = Part::Pending;
        assert_eq!(thought_duration(&g, 2, &s), None);
    }

    #[test]
    fn work_time_uses_journal_span_or_measured_latency_without_double_counting() {
        use super::{Entry, Part, Row, Snapshot, work_duration};
        let mut s = Snapshot {
            entries: vec![
                Entry {
                    at: 1_000,
                    ..Default::default()
                },
                Entry {
                    at: 1_500,
                    data: serde_json::json!({"ms": 600}),
                    ..Default::default()
                },
                Entry {
                    at: 2_000,
                    data: serde_json::json!({"ms": 800}),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let group = [1, 2].map(|n| Row {
            source: 0,
            part: Part::Tool {
                slot: n - 1,
                result: Some(n),
                preview: String::new(),
            },
        });
        assert_eq!(work_duration(&group, &s, None), Some(1_000));
        assert_eq!(work_duration(&group, &s, Some(10_999)), Some(9_999));
        s.entries[0].at = 0;
        assert_eq!(work_duration(&group, &s, None), Some(800));
        assert_eq!(work_duration(&[], &s, None), None);
    }

    #[test]
    fn role_and_activity_gaps() {
        use super::{Entry, Part, Row, Snapshot, spacing};
        let s = Snapshot {
            entries: ["user", "assistant"]
                .map(|kind| Entry {
                    kind: kind.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let user = Row {
            source: 0,
            part: Part::Body(0..1),
        };
        let reply = Row {
            source: 1,
            part: Part::Body(0..1),
        };
        let work = Row {
            source: 1,
            part: Part::Work(vec![]),
        };
        for row in [&reply, &work] {
            assert_eq!(spacing(&user, row, &s), 16.);
            assert_eq!(spacing(row, &user, &s), 16.);
        }
        assert_eq!(spacing(&reply, &reply, &s), 5.);
        assert_eq!(spacing(&work, &reply, &s), 6.);
        assert!(!super::wide(&"中文".repeat(500)));
    }

    #[test]
    fn reports_keep_mixed_and_incomplete_results_honest() {
        let a = r#"{"outcomes":[{"session":"x","title":"first","state":"idle"},{"session":"x","title":"second","state":"failed"}]}"#;
        let r = super::report_summary([a, a].into_iter());
        assert_eq!((r.title.as_str(), r.state.as_str()), ("first", "mixed"));
        let b = r#"{"tasks":[1,2],"outcomes":[{"session":"y","state":"idle"}]}"#;
        for v in [b, "bad json"] {
            assert!(super::report_summary([v].into_iter()).state.is_empty());
        }
    }

    #[test]
    fn date_and_time_breaks_use_local_calendar_and_real_intervals() {
        let t = Local
            .with_ymd_and_hms(2026, 2, 1, 23, 30, 0)
            .unwrap()
            .timestamp_millis();
        let day = super::local(t).unwrap().date_naive();
        assert_eq!(separator(None, t, day).as_deref(), Some("23:30"));
        assert_eq!(separator(Some(t), t + 599_999, day), None);
        assert_eq!(
            separator(Some(t), t + 600_000, day).as_deref(),
            Some("23:40")
        );
        assert_eq!(
            separator(Some(t + 1_799_999), t + 1_800_000, day.succ_opt().unwrap()).as_deref(),
            Some("00:00")
        );
        assert_eq!(separator(None, 0, day), None);
        let dec = Local.with_ymd_and_hms(2025, 12, 31, 11, 26, 0).unwrap();
        let jan = dec.date_naive().succ_opt().unwrap();
        assert_eq!(
            separator(None, dec.timestamp_millis(), jan).unwrap(),
            format!("{} 11:26", super::tr("Yesterday"))
        );
        assert_eq!(
            separator(None, dec.timestamp_millis(), day).unwrap(),
            dec.format(super::tr("%b %-d, %Y %H:%M")).to_string()
        );
        assert_eq!(
            separator(None, t, day.succ_opt().unwrap().succ_opt().unwrap()).unwrap(),
            super::local(t)
                .unwrap()
                .format(super::tr("%b %-d %H:%M"))
                .to_string()
        );
    }

    #[test]
    fn quote_is_editable_markdown_and_complex_content_can_use_the_full_column() {
        assert_eq!(quote("hi\n!command"), "> hi !command\n\n");
        assert!(quote(&"字".repeat(500)).len() < 200);
        assert!(wide("a|b\n---|---\nx|y"));
        assert!(wide("```rs\ncode\n```"));
        assert!(!wide("hi `code`"));
    }
}
