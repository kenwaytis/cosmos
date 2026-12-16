use super::*;
use chrono::{DateTime, Local, NaiveDate};
use cosmos_agent::transport::Client;
use std::time::Duration;

// Never display (or act on) hits from a previous session, branch or query.
#[derive(Clone, PartialEq)]
struct Scope {
    id: String,
    branch: i64,
    revision: (i64, Vec<i64>),
    query: String,
    before: i64,
}
impl Scope {
    fn new(s: &cosmos_agent::Session, data: &Snapshot, query: &str, before: i64) -> Self {
        Self {
            id: s.id.clone(),
            branch: s.branch,
            revision: cosmos_agent::history::revision(data, query, before),
            query: query.to_owned(),
            before,
        }
    }
}
#[derive(Default)]
pub(super) struct History {
    scope: Option<Scope>,
    search: Option<Task<()>>,
    hits: Vec<Entry>,
    pages: Vec<i64>,
    failed: bool,
    generation: u64,
    others: bool,
}
#[derive(Clone)]
pub(crate) enum Operation {
    Others,
    Retry,
    Newer,
    Older,
    Locate(usize),
    Quote(usize),
    Topic(usize),
}
use Operation as Op;

impl History {
    fn action(&self, op: Op) -> Do {
        PA(Action::History(self.generation, op))
    }
    fn change_scope(&mut self, scope: Option<Scope>) -> bool {
        if self.scope == scope {
            return false;
        }
        self.invalidate();
        self.scope = scope;
        true
    }
    pub(super) fn invalidate(&mut self) {
        self.scope = None;
        self.search = None;
        self.hits.clear();
        self.failed = false;
        self.generation = self.generation.wrapping_add(1);
    }
    pub(super) fn reset(&mut self) {
        self.invalidate();
        self.pages.clear();
        self.others = false;
    }
}

fn group(ms: i64, today: NaiveDate) -> (&'static str, String) {
    let Some(at) = DateTime::from_timestamp_millis(ms).filter(|_| ms > 0) else {
        return ("Today", String::new());
    };
    let at = at.with_timezone(&Local);
    match (today - at.date_naive()).num_days() {
        ..=0 => ("Today", clock(ms)),
        1 => ("Yesterday", clock(ms)),
        _ => ("Earlier", at.format("%m/%d").to_string()),
    }
}
fn reference(hit: &Entry) -> String {
    match hit.data["ordinal"].as_u64() {
        Some(n) => format!("#{}.{}", hit.id, n + 1),
        None => format!("#{}", hit.id),
    }
}
fn anchor(rows: &[timeline::Row], snapshot: &Snapshot, hit: &Entry) -> Option<usize> {
    let ordinal = hit.data["ordinal"].as_u64();
    let offset = hit.data["offset"].as_u64().unwrap_or_default() as usize;
    let mut first = None;
    for (ix, row) in rows.iter().enumerate() {
        if row.entry(snapshot).is_none_or(|e| e.id != hit.id) {
            continue;
        }
        match &row.part {
            timeline::Part::Chat { ordinal: n, .. } if ordinal == Some(*n as u64) => {
                return Some(ix);
            }
            timeline::Part::Body(range) if ordinal.is_none() => {
                if range.contains(&offset) {
                    return Some(ix);
                }
                first.get_or_insert(ix);
            }
            _ => {}
        }
    }
    first
}
impl Desk {
    fn history_scope(&self, cx: &App) -> Option<Scope> {
        let s = self.current()?;
        if !self.personal()
            || self.prefs.personal_tab != 0
            || self.pa_panel.history.others
            || !self.hosts[0].ssh.is_empty()
            || self.id != self.identity.main_id
            || self.id != self.data().id
            || !self.machines[0].online
            || self.identity.needs_review()
            || self.blank().is_some()
            || s.head <= 0
        {
            return None;
        }
        let panel = &self.pa_panel;
        Some(Scope::new(
            s,
            self.data(),
            panel.query.read(cx).value().trim(),
            panel.history.pages.last().copied().unwrap_or_default(),
        ))
    }
    fn fetch_history(&mut self, cx: &mut Context<Self>) {
        let scope = self.history_scope(cx);
        let history = &mut self.pa_panel.history;
        if !history.change_scope(scope.clone()) {
            return;
        }
        cx.notify();
        let Some(scope) = scope else { return };
        let generation = history.generation;
        let runtime = self.pool.runtime.handle().clone();
        let host = self.hosts[0].clone();
        // Read-only IPC on a separate connection, never the active reply pump.
        history.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(260))
                .await;
            let job = runtime.spawn(async move {
                let mut client = Client::connect(&host).await?;
                let reply = client
                    .call(Request::Timeline {
                        id: scope.id,
                        query: scope.query,
                        before: scope.before,
                    })
                    .await?;
                Ok::<_, anyhow::Error>(reply.entries)
            });
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                let current = desk.history_scope(cx);
                let h = &mut desk.pa_panel.history;
                if generation != h.generation {
                    return;
                }
                if current != h.scope {
                    h.invalidate();
                } else {
                    h.search = None;
                    match result {
                        Ok(Ok(hits)) => h.hits = hits,
                        _ => h.failed = true,
                    }
                }
                cx.notify();
            });
        }));
    }
    pub(super) fn history_action(
        &mut self,
        generation: u64,
        op: Op,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.history_scope(cx);
        let h = &mut self.pa_panel.history;
        if generation != h.generation {
            return;
        }
        if matches!(op, Op::Others) {
            h.others = !h.others;
            h.invalidate();
            self.pa_panel.actions = None;
            return;
        }
        if current.is_none() || h.scope != current {
            return;
        }
        match op {
            Op::Others => unreachable!(),
            Op::Newer => {
                h.pages.pop();
            }
            Op::Older => {
                if let Some(last) = h.hits.last().filter(|e| e.data["more"] == true) {
                    h.pages.push(last.id);
                }
            }
            Op::Retry => {}
            Op::Topic(i) | Op::Locate(i) | Op::Quote(i) => {
                let Some(hit) = h.hits.get(i) else {
                    return;
                };
                if matches!(op, Op::Topic(_)) {
                    if let Some(id) = hit.data["topic_id"].as_i64() {
                        self.pa_panel.query.update(cx, |input, cx| {
                            input.set_value(format!("topic:{id}"), win, cx)
                        });
                    }
                    return;
                }
                let Some(ix) = anchor(&self.timeline.rows, &self.machines[0].data, hit) else {
                    return;
                };
                if matches!(op, Op::Quote(_)) {
                    let quote = format!(
                        "> {} · {}\n\n",
                        reference(hit),
                        clip(&timeline::single_line(&hit.text), 180)
                    );
                    if self.editor.read(cx).is_composing() || self.sending() {
                        return;
                    }
                    self.editor.update(cx, |editor, cx| {
                        editor.set_selected_range(0..0, cx);
                        editor.insert(quote, win, cx);
                        editor.focus(win, cx);
                    });
                    self.capture_reply(cx);
                } else if ix < self.list.item_count() {
                    self.rail_jump = None;
                    self.list.pause_following_tail();
                    self.list.scroll_to(ListOffset {
                        item_ix: ix,
                        offset_in_item: px(0.),
                    });
                }
                return;
            }
        }
        h.invalidate();
        self.pa_panel.scroll[0].set_offset(point(px(0.), px(0.)));
    }
    fn topic_index(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.ink();
        let panel = &self.pa_panel;
        let h = &panel.history;
        let scope = self.history_scope(cx);
        let mut body = col()
            .child(
                row()
                    .mt_2()
                    .h(px(35.))
                    .px(px(11.))
                    .gap(px(7.))
                    .rounded(px(10.))
                    .bg(p.surface.subtle)
                    .text_color(p.foreground.secondary)
                    .child(glyph(I::Search, 16.))
                    .child(
                        grow().child(
                            Input::new(&panel.query)
                                .bg(p.surface.subtle)
                                .cleanable(true)
                                .appearance(false)
                                .bordered(false),
                        ),
                    ),
            )
            .child(hint(
                "Search by keyword, date:YYYY-MM, project:name, task:ID or #ID",
                p,
            ));
        if scope.is_none() {
            return body.child(hint(
                if self.blank().is_some() || self.current().is_some_and(|s| s.head == 0) {
                    "No messages yet"
                } else if !self.machines[0].online {
                    "Offline"
                } else {
                    "Loading…"
                },
                p,
            ));
        }
        if h.scope != scope || h.search.is_some() {
            return body.child(hint("Loading…", p));
        }
        if h.failed {
            return body.child(self.button(
                "history-retry",
                I::RefreshCw,
                "Retry",
                h.action(Op::Retry),
                cx,
            ));
        }
        let topics = panel.query.read(cx).value().trim().is_empty();
        if topics {
            body = body.child(header("Topics", p));
        }
        if !h.pages.is_empty() {
            body = body.child(self.button(
                "history-newer",
                I::ChevronLeft,
                "Newer messages",
                h.action(Op::Newer),
                cx,
            ));
        }
        if h.hits.is_empty() {
            return body.child(hint(
                if topics {
                    "No messages yet"
                } else {
                    "No matching messages"
                },
                p,
            ));
        }
        let today = Local::now().date_naive();
        for (i, hit) in h.hits.iter().enumerate() {
            let (heading, time) = group(hit.at, today);
            let stamp = if heading == "Earlier" {
                DateTime::from_timestamp_millis(hit.at)
                    .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_default()
            } else {
                format!("{} {time}", tr(heading))
            };
            let speaker = if hit.kind == "user" {
                tr("You")
            } else {
                &self.identity.name
            };
            let reference = reference(hit);
            let key = format!("history-{reference}");
            let info = format!("{stamp}  ·  {speaker}  {reference}");
            body = body.child(
                col()
                    .py_1()
                    .border_b_1()
                    .border_color(p.border.default)
                    .child(
                        click(key.clone(), h.action(Op::Locate(i)), cx)
                            .flex_col()
                            .items_start()
                            .rounded_md()
                            .p_2()
                            .gap_1()
                            .hover(|d| d.bg(p.interaction.hover))
                            .child(label(info, p.foreground.muted).max_w_full().truncate())
                            .child(
                                label(timeline::single_line(&hit.text), p.foreground.primary)
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .max_w_full()
                                    .line_clamp(2),
                            ),
                    )
                    .child(
                        row()
                            .child(self.button(
                                format!("{key}-topic"),
                                I::MessageCircle,
                                "Topic",
                                h.action(Op::Topic(i)),
                                cx,
                            ))
                            .child(self.button(
                                format!("{key}-quote"),
                                I::SquarePen,
                                "Quote",
                                h.action(Op::Quote(i)),
                                cx,
                            )),
                    ),
            );
        }
        if h.hits.last().is_some_and(|e| e.data["more"] == true) {
            body = body.child(self.button(
                "history-older",
                I::ChevronRight,
                "Older messages",
                h.action(Op::Older),
                cx,
            ));
        }
        body
    }
    pub(super) fn chat_threads(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let panel = &self.pa_panel;
        let h = &panel.history;
        let main = self.id == self.identity.main_id && !self.identity.needs_review();
        if h.scope != self.history_scope(cx) {
            let desk = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = desk.update(cx, |desk, cx| desk.fetch_history(cx));
            });
        }
        let p = cx.ink();
        let mut body = col().mt_3().child(
            row()
                .justify_between()
                .child(self.button(
                    "pa-temp",
                    I::SquarePen,
                    "Temporary chat",
                    PA(Action::Temporary),
                    cx,
                ))
                .when(main, |d| {
                    d.child(self.button("pa-live", I::ArrowDown, "", Do::Bottom, cx))
                }),
        );
        if main {
            body = body.child(
                self.button(
                    "pa-others",
                    if h.others {
                        I::ChevronDown
                    } else {
                        I::ChevronRight
                    },
                    "Other chats",
                    h.action(Op::Others),
                    cx,
                )
                .justify_start(),
            );
            if !h.others {
                return body.child(self.topic_index(cx));
            }
        }
        body = body.child(
            self.button("pa-new", I::SquarePen, "New chat", PA(Action::New), cx)
                .justify_start(),
        );
        if self.identity.needs_review() {
            body = body.child(hint("Choose another main conversation first", p));
        }
        let today = Local::now().date_naive();
        let mut sessions = self.machines[0]
            .data
            .sessions
            .iter()
            .filter(|s| s.personal)
            .chain(self.personal_drafts())
            .collect::<Vec<_>>();
        sessions.sort_by_key(|s| {
            (
                s.id != self.identity.main_id,
                s.updated != 0,
                std::cmp::Reverse(s.updated),
            )
        });
        // No cross-session search, cached hits or speculative preview reads.
        let mut previous = "";
        let mut ids = HashSet::new();
        for s in sessions {
            if !ids.insert(&s.id) {
                continue;
            }
            let draft = self.blanks.find(&s.id);
            let main = s.id == self.identity.main_id;
            let title = if main {
                tr("Main conversation").to_owned()
            } else if s.title == "New session" {
                tr("New chat").to_owned()
            } else {
                session_title(&s.title)
            };
            let status = self.status(0, s);
            let preview = draft
                .map(|d| d.text.as_str())
                .or_else(|| self.drafts.get(&(0, s.id.clone())).map(String::as_str))
                .filter(|v| !v.trim().is_empty())
                .map(timeline::single_line)
                .unwrap_or_else(|| {
                    if draft.is_some() {
                        tr("No messages yet").to_owned()
                    } else {
                        tr(status.title()).to_owned()
                    }
                });
            let (heading, time) = group(s.updated, today);
            if !main && previous != heading {
                body = body.child(header(heading, p));
                previous = heading;
            }
            let selected = self.id == s.id;
            let actions = !main && self.machines[0].online;
            let opened = actions && panel.actions.as_ref() == Some(&s.id);
            let menu_id = s.id.clone();
            let item = click(
                format!("pa-thread-{}", s.id),
                PA(Action::OpenChat(s.id.clone())),
                cx,
            )
            .relative()
            .group("pa-thread")
            .rounded(px(12.))
            .px(px(11.))
            .py(px(13.))
            .gap(px(11.))
            .when(actions, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |desk, _, win, cx| {
                        cx.stop_propagation();
                        desk.act(PA(Action::Menu(menu_id.clone())), win, cx);
                    }),
                )
            })
            .when(selected, |d| {
                d.bg(p.interaction.selected)
                    .text_color(p.interaction.selected_foreground)
            })
            .when(!selected, |d| d.hover(|d| d.bg(p.interaction.hover)))
            .child(
                row()
                    .size(px(36.))
                    .justify_center()
                    .rounded(px(11.))
                    .flex_shrink_0()
                    .bg(if selected {
                        p.surface.canvas
                    } else {
                        p.surface.subtle
                    })
                    .text_color(if selected {
                        p.accent.text
                    } else {
                        p.foreground.secondary
                    })
                    .child(glyph(
                        if main {
                            I::MessageCircleMore
                        } else {
                            I::MessageSquare
                        },
                        18.,
                    )),
            )
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(4.))
                    .child(
                        row()
                            .gap(px(7.))
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().min_w_0().truncate().child(title))
                            .when(main, |d| d.child(glyph(I::Pin, 13.)))
                            .when(!selected && status.tinted(), |d| {
                                d.child(dot(status.color(p)))
                            }),
                    )
                    .child(
                        label(preview, p.foreground.secondary)
                            .truncate()
                            .line_height(px(17.)),
                    ),
            )
            .when(width > px(265.), |d| {
                d.child(
                    label(time, p.foreground.muted)
                        .text_size(px(11.))
                        .flex_shrink_0()
                        .line_height(px(16.))
                        .mb(px(20.))
                        .when(actions, |d| d.group_hover("pa-thread", |d| d.invisible())),
                )
            })
            .when(actions, |d| {
                d.child(
                    self.button(
                        format!("pa-options-{}", s.id),
                        I::Ellipsis,
                        "",
                        PA(Action::Menu(s.id.clone())),
                        cx,
                    )
                    .absolute()
                    .right(px(6.))
                    .bg(p.surface.canvas)
                    .invisible()
                    .group_hover("pa-thread", |d| d.visible()),
                )
            });
            body = body.child(item);
            if opened {
                body = body.child(
                    col()
                        .p_1()
                        .bg(p.surface.elevated)
                        .rounded_lg()
                        .shadow_sm()
                        .id("pa-actions")
                        .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                            s.pa_panel.actions = None;
                            cx.notify();
                        }))
                        .child(
                            self.button(
                                "pa-pin",
                                I::Pin,
                                "Set as main chat",
                                PA(Action::Main(s.id.clone())),
                                cx,
                            )
                            .justify_start(),
                        )
                        .child(
                            self.button(
                                "pa-rename",
                                I::Pencil,
                                "Rename",
                                PA(Action::Manage(Menu::Rename(0, s.id.clone()))),
                                cx,
                            )
                            .justify_start(),
                        )
                        .child(
                            self.button(
                                "pa-delete",
                                I::Trash,
                                "Delete",
                                PA(Action::Manage(Menu::Delete(0, s.id.clone(), s.last))),
                                cx,
                            )
                            .justify_start()
                            .text_color(p.status.error),
                        ),
                )
            }
        }
        body
    }
    pub(super) fn personal_activity(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let data = &self.machines[0].data;
        let limit = self.pa_panel.activity_limit;
        let history = limit > 0;
        let (tasks, more) = if history {
            self.dock.history(data, limit)
        } else {
            (self.dock.current.as_slice(), false)
        };
        let mut body = col().child(
            row().py_2().gap_2().children(
                [(false, "Current"), (true, "Activity history")]
                    .into_iter()
                    .map(|(past, title)| {
                        click(title, PA(Action::Activity(past)), cx)
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .text_size(px(13.))
                            .when(history == past, |d| {
                                d.bg(p.accent.subtle).text_color(p.accent.text)
                            })
                            .when(history != past, |d| d.hover(|d| d.bg(p.interaction.hover)))
                            .child(tr(title))
                    }),
            ),
        );
        if tasks.is_empty() {
            return if history {
                body.child(hint("No project activity yet", p))
            } else {
                body.child(hint("No current activity", p)).child(
                    click("view-activity-history", PA(Action::Activity(true)), cx)
                        .px_2()
                        .py_1()
                        .text_color(p.accent.text)
                        .child(tr("View activity history")),
                )
            };
        }
        let today = Local::now().date_naive();
        for slot in tasks {
            let task = &data.tasks[slot.index];
            let key = &data.tasks[slot.receipts[0]].id;
            let show = self.pa_panel.deliveries.as_ref() == Some(key);
            let (_, time) = group(
                if task.ended_at > 0 {
                    task.ended_at
                } else {
                    task.started
                },
                today,
            );
            let target = self.task_target(task);
            let (state, icon, color) = match task.state.as_str() {
                "waiting" => (
                    "Waiting for your answer",
                    I::CircleQuestionMark,
                    p.status.waiting,
                ),
                "running" => ("running", I::LoaderCircle, p.status.running),
                "queued" => ("Queued", I::Clock, p.status.info),
                "idle" => ("Execution ended", I::Clock, p.foreground.secondary),
                _ if task.follow_up_blocked => {
                    ("Follow-up blocked", I::TriangleAlert, p.status.warning)
                }
                "failed" => ("Failed", I::CircleX, p.status.error),
                "interrupted" => ("interrupted", I::TriangleAlert, p.status.warning),
                "stopped" => ("stopped", I::Square, p.status.warning),
                "cancelled" => ("Cancelled", I::Square, p.foreground.muted),
                "offline" => ("Offline", I::Unplug, p.foreground.muted),
                _ => ("Result unknown", I::CircleQuestionMark, p.foreground.muted),
            };
            let row_id = format!("activity-{key}");
            let card = if let Some(n) = target {
                click(row_id, Do::Select(n, task.session.clone()), cx)
                    .rounded_lg()
                    .hover(|d| d.bg(p.interaction.hover))
            } else {
                row().id(row_id)
            };
            let card = card
                .items_start()
                .gap(px(14.))
                .px(px(6.))
                .py(px(14.))
                .text_size(px(13.))
                .line_height(px(20.))
                .child(div().text_color(color).pt(px(2.)).child(glyph(icon, 17.)))
                .child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .gap(px(6.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(session_title(&data.tasks[slot.receipts[0]].title)),
                        )
                        .child(
                            label(
                                format!(
                                    "{} · {} / {} · {}",
                                    tr(state),
                                    task.host,
                                    leaf(&task.path),
                                    time
                                ),
                                p.foreground.secondary,
                            )
                            .text_size(px(13.)),
                        )
                        .when(task.follow_up_blocked, |d| {
                            d.child(
                                div()
                                    .text_color(p.status.warning)
                                    .child(tr("Automatic follow-up depth reached")),
                            )
                        })
                        .when(!task.follow_up_blocked && !task.result.is_empty(), |d| {
                            d.child(label(
                                timeline::single_line(&clip(&task.result, 400)),
                                p.foreground.muted,
                            ))
                        })
                        .when(!history, |d| {
                            d.children(
                                slot.receipts
                                    .iter()
                                    .map(|&i| &data.tasks[i])
                                    .filter(|t| task_dock::attention(t))
                                    .map(|t| {
                                        click(
                                            format!("ack-{}", t.id),
                                            PA(Action::Acknowledge(t.id.clone(), t.ended_at)),
                                            cx,
                                        )
                                        .text_color(p.status.warning)
                                        .gap_1()
                                        .child(glyph(I::TriangleAlert, 13.))
                                        .when(t.id != task.id, |d| {
                                            d.child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .child(session_title(&t.title)),
                                            )
                                        })
                                        .child(div().flex_shrink_0().child(tr("Acknowledge")))
                                    }),
                            )
                        })
                        .child(
                            click(
                                format!("delivery-{key}"),
                                PA(Action::Receipts(key.clone())),
                                cx,
                            )
                            .gap_1()
                            .text_color(p.foreground.secondary)
                            .child(glyph(
                                if show {
                                    I::ChevronDown
                                } else {
                                    I::ChevronRight
                                },
                                13.,
                            ))
                            .child(tr("Delivery details")),
                        )
                        .when(show, |d| {
                            d.children(
                                slot.receipts
                                    .iter()
                                    .map(|&i| self.task_card(&data.tasks[i], cx)),
                            )
                        })
                        .when_some(target, |d, n| {
                            d.child(
                                click(
                                    format!("pa-task-{}", task.id),
                                    Do::Select(n, task.session.clone()),
                                    cx,
                                )
                                .mt(px(3.))
                                .gap_1()
                                .text_color(p.accent.text)
                                .hover(|d| d.text_color(p.text.link_hover))
                                .child(tr("View execution"))
                                .child(glyph(I::ArrowUpRight, 14.)),
                            )
                        }),
                );
            body = if history {
                body.child(card)
            } else {
                body.child(self.transient_receipt(task, true, card, cx))
            };
        }
        body.when(more, |d| {
            d.child(
                click("more-activity", PA(Action::MoreActivity), cx)
                    .p_2()
                    .text_color(p.accent.text)
                    .child(tr("Show more")),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Entry, History, Local, Scope, Snapshot, anchor, group,
        timeline::{Part, Row},
    };
    use cosmos_agent::{Session, Task, history::search};

    fn entry(id: i64, kind: &str, text: &str) -> Entry {
        Entry {
            id,
            at: 1000 + id,
            kind: kind.into(),
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn tools_and_receipts_keep_the_topic_list_mounted() {
        let mut session = Session {
            id: "main".into(),
            head: 1,
            ..Default::default()
        };
        let mut data = Snapshot {
            id: session.id.clone(),
            entries: vec![entry(1, "user", "first topic")],
            ..Default::default()
        };
        let mut history = History {
            scope: Some(Scope::new(&session, &data, "", 0)),
            hits: search(&data.entries, "", 0),
            ..Default::default()
        };
        for name in ["read", "shell", "web_search", "write"] {
            data.live.draft = Some(entry(0, "assistant", "streaming"));
            assert!(history.scope == Some(Scope::new(&session, &data, "", 0)));
            data.live.draft = None;
            for kind in ["assistant", "call", "tool", "wake"] {
                session.head += 1;
                let mut e = entry(
                    session.head,
                    kind,
                    if kind == "assistant" { "progress" } else { "" },
                );
                e.data = serde_json::json!({"name":name});
                data.entries.push(e);
                if kind == "wake" {
                    data.tasks.push(Task {
                        source: session.id.clone(),
                        source_node: 1,
                        ..Default::default()
                    });
                }
                let scope = Some(Scope::new(&session, &data, "", 0));
                let hits = search(&data.entries, "", 0);
                assert_eq!(hits.len(), 1);
                assert_eq!(hits[0].text, "first topic");
                if history.change_scope(scope) {
                    history.hits = hits;
                }
            }
        }
        assert_eq!(history.generation, 0, "unnecessary loading transitions");
        session.head += 1;
        data.entries.push(entry(session.head, "user", "new topic"));
        assert!(history.change_scope(Some(Scope::new(&session, &data, "", 0))));
        assert!(history.hits.is_empty());
        assert_eq!(search(&data.entries, "", 0)[0].text, "new topic");
    }

    #[test]
    fn returning_to_a_scope_never_revives_its_pending_generation() {
        let data = Snapshot::default();
        let original = Scope::new(&Session::default(), &data, "", 0);
        let mut history = History::default();
        history.change_scope(Some(original.clone()));
        for other in [
            Some(Scope {
                id: "other".into(),
                ..original.clone()
            }),
            Some(Scope {
                branch: 2,
                ..original.clone()
            }),
            Some(Scope {
                query: "text".into(),
                ..original.clone()
            }),
            Some(Scope {
                before: 5,
                ..original.clone()
            }),
            None,
        ] {
            let pending = history.generation;
            history.hits.push(entry(1, "user", "old"));
            assert!(history.change_scope(other));
            assert!(history.hits.is_empty());
            assert!(history.change_scope(Some(original.clone())));
            assert_ne!(history.generation, pending);
        }
    }

    #[test]
    fn locate_uses_the_original_message_and_committed_bubble_ordinal() {
        let mut hit = Entry {
            id: 3,
            data: serde_json::json!({"ordinal":1}),
            ..Default::default()
        };
        let s = Snapshot {
            entries: vec![hit.clone()],
            ..Default::default()
        };
        let rows = [0, 1].map(|ordinal| Row {
            source: 0,
            part: Part::Chat {
                result: 0,
                ordinal,
                text: String::new(),
            },
        });
        assert_eq!(anchor(&rows, &s, &hit), Some(1));
        hit.id = 4;
        assert_eq!(anchor(&rows, &s, &hit), None);
        hit.id = 3;
        hit.data = serde_json::json!({"offset":9});
        let rows = [0..5, 5..10].map(|r| Row {
            source: 0,
            part: Part::Body(r),
        });
        assert_eq!(anchor(&rows, &s, &hit), Some(1));
    }
    #[test]
    fn groups_follow_local_calendar_not_a_24_hour_window() {
        let now = Local::now();
        let ms = now.timestamp_millis();
        let day = now.date_naive();
        assert_eq!(group(ms, day).0, "Today");
        assert_eq!(group(ms, day.succ_opt().unwrap()).0, "Yesterday");
        assert_eq!(
            group(ms, day.succ_opt().unwrap().succ_opt().unwrap()).0,
            "Earlier"
        );
    }
}
