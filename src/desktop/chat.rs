//! Personal conversation surface. List indices always address Timeline.rows,
//! including while a draft is being replaced by its journal record.
use super::*;
use crate::timeline::Row;
use chrono::{DateTime, Datelike, Local, NaiveDate};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};

// The transcript owns its width. Overlays can use only the space outside it.
const CONTENT_WIDTH: f32 = 720.;
const PADDING: f32 = 18.;
// Clearance belongs to row zero, so history can scroll under the floating header.
const HEADER_CLEARANCE: f32 = 84.;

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
                            .is_some_and(|b| b.bottom() <= bounds.bottom() + px(1.)))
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
                        bounds.center().x - size.width / 2.,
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
            HEADER_CLEARANCE + if stamp.is_some() { 22. } else { 12. }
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
                    row().justify_center().mb(px(32.)).child(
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
                    // Only Host receipts for this exact input are actionable.
                    // Keep them in the same list row so neither read counts nor
                    // persisted message anchors change when a task arrives.
                    item.child(self.bubble(ix, e, text, cx)).children(
                        self.timeline.tasks(s, e).map(|task| {
                            div()
                                .id(format!("inline-{}", task.id))
                                .w_full()
                                .max_w(px(420.))
                                .mt_2()
                                .child(self.task_card(task, cx))
                        }),
                    )
                } else {
                    // Preserve source attribution, errors, and wake/task notices.
                    self.message(item, ix, e, text, cx)
                }
            }
            Part::Chat { text, .. } => item.child(self.bubble(ix, e.unwrap(), text, cx)),
            Part::Work(group) => self.work(item, ix, group, cx),
            Part::Tool { .. } => {
                let tool = self.timeline.tool(ix, s, self.running_chat());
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
            Part::Pending => item.child(self.typing(cx)),
            Part::Thought(_) => unreachable!("personal thought is projected as work"),
        };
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

    fn typing(&self, cx: &Context<Self>) -> Div {
        let sweep = self.sweep.clone();
        let active = self.running_chat();
        let dots = canvas(
            |_, _, _| (),
            move |bounds, _, win, cx| {
                if bounds.is_empty() || !win.content_mask().bounds.intersects(&bounds) {
                    return;
                }
                let t = if active && !cx.reduce_motion() {
                    sweep.phase(win, cx)
                } else {
                    0.
                };
                for i in 0..3 {
                    let phase = (t - i as f32 * 0.18) * std::f32::consts::TAU;
                    let strength = 0.65 + 0.35 * phase.cos();
                    let color = cx.ink().foreground.muted.opacity(strength);
                    let dot = Bounds::new(
                        bounds.origin + point(px(i as f32 * 10.), px(0.)),
                        size(px(6.), px(6.)),
                    );
                    win.paint_quad(fill(dot, color).corner_radii(px(3.)));
                }
            },
        )
        .w(px(26.))
        .h(px(6.));
        row()
            .gap_2()
            .child(
                row()
                    .rounded_full()
                    .px(px(17.))
                    .py(px(14.))
                    .bg(cx.ink().surface.subtle)
                    .child(dots),
            )
            .child(label(tr("Typing…"), cx.ink().foreground.muted))
    }

    fn disclosure(&self, ix: usize, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        click(("work", ix), Do::ToggleTool(ix), cx)
            .min_w_0()
            .max_w_full()
            .gap_2()
            .rounded_full()
            .px(px(13.))
            .py(px(7.))
            .border_1()
            .border_color(p.border.default)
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
        let pill = self
            .disclosure(ix, cx)
            .text_color(p.foreground.secondary)
            .hover(move |d| d.bg(p.interaction.hover))
            .child(glyph(I::Clock, 15.))
            .child(div().flex_shrink_0().child(tr("Task report")))
            .child(label(tr(state), color).flex_shrink_0())
            .child(div().min_w_0().truncate().child(report.title))
            .child(label(time, p.foreground.muted).flex_shrink_0())
            .child(glyph(
                if open {
                    I::ChevronDown
                } else {
                    I::ChevronRight
                },
                14.,
            ));
        let mut item = item.child(row().min_w_0().child(pill));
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
        let phase = |r: &Row| match r.part {
            Part::Tool { .. } => self.timeline.row_tool(r, s, running).phase,
            Part::Thought(_)
                if self
                    .timeline
                    .rows
                    .get(ix + 1)
                    .is_some_and(|next| next.source == r.source) =>
            {
                Phase::Done
            }
            _ => r.phase(s),
        };
        let active = running
            && s.live.question.is_none()
            && group
                .iter()
                .any(|r| matches!(phase(r), Phase::Active | Phase::Waiting));
        if active
            && group.iter().all(|r| {
                matches!(r.part, Part::Tool { result: None, .. })
                    && self.timeline.row_tool(r, s, running).name == "emit_chat"
            })
        {
            return item.child(self.typing(cx));
        }
        // Pair an exceptional status with the actual failing call, not
        // an unrelated later success in the same disclosure.
        let focus = group
            .iter()
            .filter(|r| matches!(r.part, Part::Tool { .. }))
            .max_by_key(|r| match phase(r) {
                Phase::Active if active => 5,
                Phase::Waiting if active => 4,
                Phase::Failed => 3,
                Phase::Cancelled => 2,
                Phase::Done => 0,
                _ => 1,
            });
        let purpose = focus
            .map(|r| {
                let tool = self.timeline.row_tool(r, s, running);
                if !tool.preview.is_empty() {
                    tool.preview
                } else {
                    match tool.name {
                        "discover" | "list_sessions" => tr("Check workspaces"),
                        "read_session" => tr("Read session"),
                        "start_session" => tr("Delegate work"),
                        "send_message" => tr("Coordinate work"),
                        "emit_chat" => tr("Send"),
                        name => tool_name(name).1,
                    }
                }
            })
            .unwrap_or_else(|| {
                tr(if group.iter().any(|r| matches!(r.part, Part::Body(_))) {
                    "Context summary"
                } else {
                    "Thinking"
                })
            });
        let (icon, color, status) = if active {
            (I::Orbit, p.accent.text, "")
        } else if group.iter().any(|r| phase(r) == Phase::Failed) {
            (I::CircleAlert, p.status.error, "Failed")
        } else if group.iter().any(|r| phase(r) == Phase::Cancelled) {
            (I::Square, p.foreground.muted, "Cancelled")
        } else if group.iter().any(|r| phase(r) != Phase::Done) {
            (I::CircleQuestionMark, p.foreground.muted, "Result unknown")
        } else {
            // A successful peer call only means that the request was delivered.
            // The target can still be waiting for the user or even fail later.
            match focus.map(|r| self.timeline.row_tool(r, s, running).name) {
                Some("start_session") => (I::ArrowUpRight, p.foreground.secondary, "Delegate work"),
                Some("send_message") => {
                    (I::ArrowUpRight, p.foreground.secondary, "Coordinate work")
                }
                _ => (I::CircleCheck, p.foreground.secondary, "Completed"),
            }
        };
        let pill = self
            .disclosure(ix, cx)
            .text_color(color)
            .hover(move |d| d.bg(p.interaction.hover))
            .child(glyph(icon, 15.))
            .when_else(
                active,
                |d| d.child(self.sweep.purpose(purpose.to_owned())),
                |d| d.child(div().min_w_0().truncate().child(title(tr(status), purpose))),
            )
            .child(glyph(
                if open {
                    I::ChevronDown
                } else {
                    I::ChevronRight
                },
                14.,
            ));
        let mut item = item.child(row().child(pill));
        if !open {
            return item;
        }
        for (sub, r) in group.iter().enumerate() {
            let details = match &r.part {
                Part::Body(range) => {
                    let e = r.entry(s).unwrap();
                    self.message(col().min_w_0(), ix, e, &e.text[range.clone()], cx)
                }
                Part::Thought(range) => {
                    let text =
                        &r.entry(s).unwrap().data["reasoning"].as_str().unwrap()[range.clone()];
                    self.details(cx)
                        .child(self.copy_header(ix, "thought", "Thinking", text, cx))
                        .child(self.markdown(ix, &format!("work-thought-{sub}"), text, cx))
                }
                Part::Tool { .. } => {
                    let tool = self.timeline.row_tool(r, s, running);
                    let (_, name) = tool_name(tool.name);
                    col()
                        .min_w_0()
                        .child(
                            label(
                                title(
                                    tr(match tool.phase {
                                        Phase::Done => "Completed",
                                        Phase::Cancelled => "Cancelled",
                                        Phase::Failed => "Failed",
                                        Phase::Active => "running",
                                        Phase::Waiting => "Waiting",
                                        Phase::Asking => "Awaiting reply",
                                        Phase::Unknown => "Result unknown",
                                    }),
                                    &title(name, tool.preview),
                                ),
                                if tool.phase == Phase::Failed {
                                    p.status.error
                                } else {
                                    p.foreground.secondary
                                },
                            )
                            .truncate(),
                        )
                        .child(self.tool_details(ix, r, tool, cx))
                }
                _ => unreachable!(),
            };
            item = item.child(details.id(format!("work-body-{ix}-{sub}")).mt_2());
        }
        item
    }

    fn bubble(&self, ix: usize, e: &Entry, text: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let user = e.kind == "user";
        let full = wide(text);
        let image = matches!(&self.timeline.rows[ix].part, Part::Body(range) if range.start == 0)
            && ["images", "attachments"]
                .iter()
                .any(|k| e.data[*k].as_array().is_some_and(|v| !v.is_empty()));
        let picture = image && text.is_empty();
        let mut bubble = col()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(20.))
            .when(!full, |d| d.max_w(relative(if user { 0.8 } else { 0.85 })))
            .when(full, |d| d.w_full())
            .when(!picture, |d| {
                d.px(px(15.)).py(px(11.)).bg(if user {
                    p.accent.subtle
                } else {
                    p.surface.subtle
                })
            })
            .text_size(px(15.))
            .line_height(px(22.))
            .gap(px(8.));
        if image {
            bubble = self.attachments(bubble, e, cx);
        }
        if !text.is_empty() {
            let key = match self.timeline.rows[ix].part {
                Part::Chat { ordinal, .. } => format!("chat-{}-{ordinal}", e.id),
                _ => "chat".into(),
            };
            bubble = bubble.child(self.markdown(ix, &key, text, cx));
        }
        let row = row().min_w_0().w_full().when(user, |d| d.justify_end());
        if text.is_empty() {
            return row.child(bubble);
        }
        // Capture the displayed slice, not a virtual list index that can be reused.
        let text = text.to_owned();
        let session = self.id.clone();
        let view = cx.weak_entity();
        row.child(
            bubble
                .id(format!("bubble-{session}-{}-{ix}", e.id))
                .context_menu(move |menu, _, _| {
                    let copy = text.clone();
                    let reply = quote(&text);
                    let session = session.clone();
                    let view = view.clone();
                    menu.item(PopupMenuItem::new(tr("Copy")).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                    }))
                    .item(PopupMenuItem::new(tr("Quote")).on_click(move |_, win, cx| {
                        let _ = view.update(cx, |desk, cx| {
                            if desk.id != session
                                || !desk.personal()
                                || desk.editor.read(cx).is_composing()
                                || desk.sending()
                            {
                                return;
                            }
                            desk.editor.update(cx, |editor, cx| {
                                editor.set_selected_range(0..0, cx);
                                editor.insert(reply.clone(), win, cx);
                                editor.focus(win, cx);
                            });
                            desk.capture_reply(cx);
                            cx.notify();
                        });
                    }))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Local, quote, separator, wide};
    use chrono::TimeZone;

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
