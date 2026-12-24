//! The child is a read-only projection. Never send Intent::Focus for it, or
//! substitute its snapshot, draft or scroll handle for the parent's.
use super::*;
use crate::timeline::{Part, Phase, Timeline, single_line};
use cosmos_agent::subagent::{Detail, Summary as Child};
use gpui_component::scroll::{Scrollbar, ScrollbarMode};

#[derive(Clone)]
pub(crate) enum Action {
    Open(String),
    Previous,
    Next,
    Back,
    Siblings,
    Stop,
    Retry,
    Toggle(usize),
    Fold(usize, i64, bool),
    Latest,
}

pub(crate) struct Reader {
    agent: String,
    cursor: u64,
    task: String,
    data: Snapshot,
    timeline: Timeline,
    list: ListState,
    markdown: markdown_view::MarkdownRows,
    toggled: HashSet<usize>,
    error: String,
    pending: bool,
    stopping: bool,
    finish_pending: bool,
    was_running: bool,
    siblings_open: bool,
    poll: Option<Task<()>>,
}

impl Reader {
    fn new(agent: String) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(480.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            agent,
            markdown: markdown_view::MarkdownRows::new(&list),
            list,
            cursor: 0,
            data: Snapshot::default(),
            timeline: Timeline::default(),
            task: String::new(),
            toggled: HashSet::new(),
            error: String::new(),
            pending: false,
            stopping: false,
            finish_pending: false,
            was_running: false,
            siblings_open: false,
            poll: None,
        }
    }

    fn append(&mut self, detail: Detail) {
        if !detail.task.is_empty() {
            self.task = detail.task;
        }
        if self.cursor == 0
            && self.data.entries.is_empty()
            && !self.task.is_empty()
            && self.agent.starts_with("native:")
            && !detail
                .entries
                .first()
                .is_some_and(|e| e.kind == "user" && e.text == self.task)
        {
            self.data.entries.push(Entry {
                kind: "user".into(),
                text: self.task.clone(),
                ..Default::default()
            });
        }
        self.cursor = detail.cursor;
        self.data.entries.extend(detail.entries);
        self.data.live = detail.live;
        let first = self.timeline.update_detail(&self.data);
        let old = self.list.item_count();
        let new = self.timeline.rows.len();
        let common = old.min(new);
        if old != new {
            self.list.splice(common..old, new - common);
        }
        if first < common {
            self.list.remeasure_items(first..common);
        }
    }
}

impl Desk {
    fn child(&self) -> Option<&Child> {
        let agent = &self.reader.as_ref()?.agent;
        self.data().subagents.iter().find(|s| &s.id == agent)
    }

    pub(crate) fn child_action(
        &mut self,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::Open(agent) => {
                if !self.data().subagents.iter().any(|c| c.id == agent) {
                    return;
                }
                self.reader = Some(Reader::new(agent));
                let running = self.child().is_some_and(|c| c.state == "running");
                self.reader.as_mut().unwrap().was_running = running;
                self.focus.focus(win, cx);
                self.fetch_child(false);
            }
            Action::Previous | Action::Next => {
                let Some(child) = self.child() else { return };
                let group = siblings(&self.data().subagents, child.parent_run);
                if group.len() > 1
                    && let Some(index) = group.iter().position(|s| s.id == child.id)
                {
                    let offset = if matches!(action, Action::Previous) {
                        group.len() - 1
                    } else {
                        1
                    };
                    let id = group[(index + offset) % group.len()].id.clone();
                    self.child_action(Action::Open(id), win, cx);
                }
            }
            Action::Back => {
                self.reader = None;
                self.editor.update(cx, |editor, cx| editor.focus(win, cx));
            }
            Action::Siblings => {
                if let Some(r) = &mut self.reader {
                    r.siblings_open = !r.siblings_open;
                }
            }
            Action::Retry => self.fetch_child(false),
            Action::Stop => self.fetch_child(true),
            Action::Fold(ix, run, open) => {
                if ix < self.list.item_count() {
                    self.child_folds.insert(run, open);
                    self.list.pause_following_tail();
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
            Action::Latest => {
                if let Some(reader) = &self.reader {
                    reader.list.set_follow_mode(FollowMode::Tail);
                }
            }
            Action::Toggle(ix) => {
                if let Some(reader) = &mut self.reader
                    && ix < reader.list.item_count()
                {
                    if !reader.toggled.remove(&ix) {
                        reader.toggled.insert(ix);
                    }
                    reader.list.pause_following_tail();
                    reader.list.remeasure_items(ix..ix + 1);
                }
            }
        }
    }

    fn fetch_child(&mut self, stop: bool) {
        if stop && !self.child().is_some_and(can_stop) {
            return;
        }
        let Some(reader) = &mut self.reader else {
            return;
        };
        if !self.machines[self.host].online || reader.stopping || (!stop && reader.pending) {
            return;
        }
        reader.poll = None;
        let req = Request::SubAgent {
            id: self.id.clone(),
            agent: reader.agent.clone(),
            after: reader.cursor,
            stop,
        };
        if self.links[self.host].try_send(Intent::Call(req)).is_ok() {
            reader.error.clear();
            if stop {
                reader.stopping = true;
            } else {
                reader.pending = true;
            }
        } else {
            reader.error = tr("Waiting for Host…").into();
        }
    }

    pub(crate) fn child_response(
        &mut self,
        host: usize,
        req: &Request,
        result: Result<&str, &str>,
        cx: &mut Context<Self>,
    ) {
        let Request::SubAgent {
            id,
            agent,
            after,
            stop,
        } = req
        else {
            return;
        };
        let running = self.child().is_some_and(|c| c.state == "running");
        let Some(reader) = &mut self.reader else {
            return;
        };
        if self.host != host || &self.id != id || &reader.agent != agent {
            return;
        }
        if *stop {
            reader.stopping = false;
        } else {
            reader.pending = false;
        }
        // A stop can overtake the preceding poll at the same cursor. Never
        // append its overlapping page; request the final suffix instead.
        let mut more = false;
        match result
            .map_err(diagnostic)
            .and_then(|text| serde_json::from_str::<Detail>(text).map_err(|e| e.to_string()))
        {
            Ok(detail) if *after == reader.cursor => {
                more = detail.more;
                reader.append(detail)
            }
            Ok(_) => (),
            Err(e) => {
                reader.error = e;
                return;
            }
        }
        if !reader.stopping
            && !reader.pending
            && (more || std::mem::take(&mut reader.finish_pending))
        {
            self.fetch_child(false);
            return;
        }
        if !reader.stopping && (running || *stop) {
            reader.poll = Some(cx.spawn(async move |desk, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                let _ = desk.update(cx, |d, _| d.fetch_child(false));
            }));
        }
    }

    pub(crate) fn sync_child(&mut self, connected: bool, win: &mut Window, cx: &mut Context<Self>) {
        if self.reader.is_none() {
            return;
        }
        if self.child().is_none() {
            self.child_action(Action::Back, win, cx);
        } else {
            let running = self.child().is_some_and(|c| c.state == "running");
            let reader = self.reader.as_mut().unwrap();
            let finished = reader.was_running && !running;
            reader.was_running = running;
            if connected {
                reader.stopping = false;
                reader.pending = false;
                self.fetch_child(false);
            } else if finished {
                if reader.pending || reader.stopping {
                    reader.finish_pending = true;
                } else {
                    self.fetch_child(false);
                }
            }
        }
    }
}

fn status(child: &Child) -> (&'static str, Status) {
    match child.state.as_str() {
        "running" => ("running", Status::Running),
        "waiting" => ("Waiting", Status::Waiting),
        "completed" => ("Completed", Status::Completed),
        "failed" => ("Failed", Status::Failed),
        "cancelled" => ("Cancelled", Status::Stopped),
        "interrupted" => ("interrupted", Status::Interrupted),
        _ => ("Unknown", Status::Idle),
    }
}

fn can_stop(child: &Child) -> bool {
    child.state == "running" && !child.id.starts_with("native:")
}

fn tokens(n: Option<u64>, exact: bool) -> String {
    match n {
        None => formatter::UNKNOWN.into(),
        Some(n) if !exact && n >= 1000 => format!("{}k", n / 1000),
        Some(n) => n.to_string(),
    }
}

fn token_label(child: &Child, arrows: bool) -> String {
    let input = tokens(child.input_tokens, false);
    let output = tokens(child.output_tokens, false);
    if arrows {
        format!("↓ {input} · ↑ {output}")
    } else {
        format!("{} {input} · {} {output}", tr("Input"), tr("Output"))
    }
}

fn token_tooltip(child: &Child, arrows: bool) -> String {
    let (down, up) = if arrows { ("↓ ", "↑ ") } else { ("", "") };
    format!(
        "{down}{}: {} · {up}{}: {}",
        tr("Input tokens"),
        tokens(child.input_tokens, true),
        tr("Output tokens"),
        tokens(child.output_tokens, true),
    )
}

fn elapsed(child: &Child, now: i64) -> SharedString {
    if child.started <= 0 || (child.ended.is_none() && child.state != "running") {
        return formatter::UNKNOWN.into();
    }
    let end = child.ended.unwrap_or(now);
    let ms = end.saturating_sub(child.started).max(0) as u64;
    formatter::execution_time(ms, child.ended.is_none())
}

fn siblings(all: &[Child], run: i64) -> Vec<&Child> {
    let mut group: Vec<_> = all.iter().filter(|s| s.parent_run == run).collect();
    group.sort_by_key(|s| (s.started, s.node, &s.id));
    group
}

fn counts(group: &[&Child], now: i64) -> String {
    let mut labels = vec![tr("{n} subagents").replace("{n}", &group.len().to_string())];
    for (kind, all) in [
        (Status::Completed, "All completed"),
        (Status::Failed, "All failed"),
        (Status::Stopped, "All cancelled"),
        (Status::Interrupted, "All interrupted"),
        (Status::Running, "All running"),
        (Status::Waiting, "All waiting"),
        (Status::Idle, ""),
    ] {
        let mut matching = group.iter().filter(|c| status(c).1 == kind);
        if let Some(c) = matching.next() {
            let n = matching.count() + 1;
            labels.push(if n == group.len() && !all.is_empty() {
                tr(all).into()
            } else {
                format!("{n} {}", tr(status(c).0))
            });
        }
    }
    if group.iter().any(|c| c.waiting) {
        labels.push(tr("Parent waiting").into());
    }
    if let Some(start) = group.iter().map(|s| s.started).min().filter(|t| *t > 0) {
        let running = group.iter().any(|c| c.state == "running");
        let end = if running {
            Some(now)
        } else {
            group.iter().filter_map(|s| s.ended).max()
        };
        if let Some(end) = end {
            labels.push(
                formatter::execution_time(end.saturating_sub(start).max(0) as u64, running)
                    .to_string(),
            );
        }
    }
    labels.join(" · ")
}

impl Desk {
    fn child_row(&self, c: &Child, width: Pixels, now: i64, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let (text, state) = status(c);
        let color = state.color(p);
        let note = if state.active() {
            &c.activity
        } else if c.state == "completed" {
            ""
        } else {
            &c.result
        };
        let subtitle = [c.model.as_str(), tr(note)]
            .into_iter()
            .filter(|t| !t.is_empty())
            .map(single_line)
            .collect::<Vec<_>>()
            .join(" · ");
        // Only the transcript width determines the flex budget. In particular,
        // do not let a longer activity, token suffix or clock resize the title.
        let compact = width < px(480.);
        let meta_width = if compact { 112. } else { 144. };
        let time = elapsed(c, now);
        let tip = token_tooltip(c, compact);
        static DIGITS: std::sync::LazyLock<FontFeatures> = std::sync::LazyLock::new(|| {
            FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
        });
        let selected = self.reader.as_ref().is_some_and(|r| r.agent == c.id);
        click(
            format!("agent-{}", c.id),
            Do::Child(if selected {
                Action::Siblings
            } else {
                Action::Open(c.id.clone())
            }),
            cx,
        )
        .w_full()
        .min_w_0()
        .h(px(50.))
        .flex_shrink_0()
        .when(selected, |d| d.bg(p.interaction.selected))
        .px_2()
        .gap_2()
        .rounded_md()
        .hover(move |d| d.bg(p.interaction.hover))
        .child(
            row()
                .w(px(16.))
                .flex_shrink_0()
                .justify_center()
                .text_color(color)
                .child(glyph(state.icon(), 15.)),
        )
        .child(
            col()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(
                    row()
                        .w_full()
                        .gap_2()
                        .min_w_0()
                        .child(
                            label(c.role.clone(), p.accent.text)
                                .flex_shrink_0()
                                .max_w(relative(0.4))
                                .truncate(),
                        )
                        .child(
                            label(
                                c.description.replace(['\r', '\n', '\t'], " "),
                                p.foreground.primary,
                            )
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                        ),
                )
                .child(label(subtitle, p.foreground.muted).w_full().truncate()),
        )
        .child(
            col()
                .min_w_0()
                .w(px(meta_width))
                .max_w(relative(0.5))
                .flex_shrink_0()
                .font_features(DIGITS.clone())
                .child(
                    row()
                        .justify_end()
                        .gap_1()
                        .when(c.waiting, |d| d.child(glyph(I::Clock, 12.)))
                        .child(label(tr(text), color).min_w_0().truncate())
                        .child(
                            label(time, p.foreground.muted)
                                .min_w_0()
                                .text_right()
                                .truncate(),
                        ),
                )
                .child(
                    label(token_label(c, compact), p.foreground.muted)
                        .text_right()
                        .truncate(),
                ),
        )
        .child(glyph(I::ChevronRight, 13.))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
    }

    pub(in crate::view) fn child_card(
        &self,
        ix: usize,
        run: i64,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let group = siblings(&self.data().subagents, run);
        let now = chrono::Utc::now().timestamp_millis();
        let p = cx.ink();
        if let [child] = group.as_slice() {
            return col()
                .min_w_0()
                .text_size(px(13.))
                .line_height(px(20.))
                .child(self.child_row(child, width, now, cx));
        }
        let active = group.iter().any(|c| c.state == "running");
        let open = self.child_folds.get(&run).copied().unwrap_or(active);
        col()
            .min_w_0()
            .mt_2()
            .p_1()
            .rounded_lg()
            .border_1()
            .border_color(p.border.default)
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(p.foreground.secondary)
            .child(
                click(
                    format!("subagents-{run}"),
                    Do::Child(Action::Fold(ix, run, !open)),
                    cx,
                )
                .min_w_0()
                .gap_2()
                .px_2()
                .h(px(32.))
                .rounded_md()
                .hover(move |d| d.bg(p.interaction.hover))
                .child(glyph(I::Boxes, 15.))
                .child(grow().truncate().child(counts(&group, now)))
                .child(glyph(
                    if open {
                        I::ChevronDown
                    } else {
                        I::ChevronRight
                    },
                    14.,
                )),
            )
            .when(open, |card| {
                card.children(group.into_iter().map(|c| self.child_row(c, width, now, cx)))
            })
    }

    pub(super) fn child_shortcut(&self, compact: bool, cx: &Context<Self>) -> Div {
        let mut running = self
            .data()
            .subagents
            .iter()
            .filter(|c| c.state == "running")
            .peekable();
        let Some(&first) = running.peek() else {
            return grow();
        };
        let count = running.clone().count();
        let waiting = running.any(|s| s.waiting);
        let title = if compact {
            count.to_string()
        } else {
            format!(
                "{count} · {}",
                tr(if waiting {
                    "Parent waiting"
                } else {
                    "Sub Agents"
                })
            )
        };
        let p = cx.ink();
        grow().min_w_0().child(
            click(
                "running-agents",
                Do::Child(Action::Open(first.id.clone())),
                cx,
            )
            .min_w_0()
            .max_w_full()
            .gap_1()
            .px_1()
            .h(px(26.))
            .rounded_md()
            .text_size(px(13.))
            .text_color(p.foreground.secondary)
            .hover(move |d| d.bg(p.interaction.hover))
            .child(glyph(I::Boxes, 14.))
            .child(label(title, p.foreground.secondary).truncate()),
        )
    }
}

impl Desk {
    pub(super) fn child_page(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let narrow = width < px(640.);
        let now = chrono::Utc::now().timestamp_millis();
        let (Some(reader), Some(child)) = (&self.reader, self.child()) else {
            return div();
        };
        let p = cx.ink();
        let online = self.machines[self.host].online;
        let (text, state) = status(child);
        let group = siblings(&self.data().subagents, child.parent_run);
        let index = group.iter().position(|s| s.id == child.id).unwrap();
        let mut header = row()
            .w_full()
            .px_3()
            .gap_1()
            .h(px(42.))
            .flex_shrink_0()
            .child(self.button(
                "child-back",
                I::ChevronLeft,
                if narrow { "Back" } else { "Back to chat" },
                Do::Child(Action::Back),
                cx,
            ))
            .child(
                grow()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(single_line(&child.description)),
            );
        if group.len() > 1 {
            header = header
                .child(self.button(
                    "child-prev",
                    I::ChevronLeft,
                    "",
                    Do::Child(Action::Previous),
                    cx,
                ))
                .child(
                    click("child-picker", Do::Child(Action::Siblings), cx)
                        .gap_1()
                        .px_1()
                        .rounded_md()
                        .hover(move |d| d.bg(p.interaction.hover))
                        .flex_shrink_0()
                        .child(label(
                            format!("{} / {}", index + 1, group.len()),
                            p.foreground.secondary,
                        ))
                        .child(glyph(I::ChevronDown, 12.)),
                )
                .child(self.button(
                    "child-next",
                    I::ChevronRight,
                    "",
                    Do::Child(Action::Next),
                    cx,
                ));
        }
        if online && can_stop(child) && !reader.stopping {
            header = header.child(
                self.button(
                    "child-stop",
                    I::Square,
                    if narrow { "" } else { "Stop" },
                    Do::Child(Action::Stop),
                    cx,
                )
                .text_color(p.status.error),
            );
        }
        let summary = row()
            .min_w_0()
            .gap_2()
            .child(
                row()
                    .gap_1()
                    .flex_shrink_0()
                    .text_color(state.color(p))
                    .child(glyph(state.icon(), 14.))
                    .child(tr(text)),
            )
            .child(
                label(child.role.clone(), p.accent.text)
                    .max_w(relative(0.3))
                    .truncate(),
            )
            .child(
                grow()
                    .truncate()
                    .text_color(p.foreground.secondary)
                    .child(child.model.clone()),
            )
            .child(label(elapsed(child, now), p.foreground.secondary).flex_shrink_0());
        let tip = token_tooltip(child, false);
        let usage = label(token_label(child, false), p.foreground.secondary)
            .id("child-token-usage")
            .min_w_0()
            .text_right()
            .truncate()
            .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx));
        let metadata = col()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .gap_1()
            .px_5()
            .pb_2()
            .text_size(px(13.))
            .border_b_1()
            .border_color(p.border.default);
        let metadata = if width < px(480.) {
            metadata.child(summary).child(usage)
        } else {
            metadata.child(summary.child(usage.max_w(relative(0.55))))
        };
        let mut page = col().size_full().min_h_0().child(header).child(metadata);
        if reader.siblings_open {
            page = page.child(
                col()
                    .id("child-siblings")
                    .overflow_y_scroll()
                    .max_h(px(212.))
                    .px_4()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .children(group.iter().map(|s| self.child_row(s, width, now, cx))),
            );
        }
        if !online {
            page = page.child(
                label(
                    tr("Connection lost · reconnecting automatically"),
                    p.status.warning,
                )
                .px_5()
                .py_2(),
            );
        } else if !reader.error.is_empty() {
            page = page.child(
                row()
                    .px_5()
                    .py_2()
                    .child(grow().child(label(clip(&reader.error, 300), p.status.error)))
                    .child(self.button(
                        "child-retry",
                        I::RefreshCw,
                        "Retry",
                        Do::Child(Action::Retry),
                        cx,
                    )),
            );
        }
        if reader.list.item_count() == 0 {
            let empty = if reader.pending {
                tr("Loading…")
            } else if !child.result.is_empty() {
                &child.result
            } else {
                &reader.task
            };
            page = page.child(label(empty.to_owned(), p.foreground.secondary).p_5());
        } else {
            page = page.child(
                col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        list(
                            reader.list.clone(),
                            cx.processor(|desk, ix, _, cx| {
                                desk.child_item(ix, cx).into_any_element()
                            }),
                        )
                        .flex_1()
                        .w_full()
                        .min_h_0(),
                    )
                    .child(Scrollbar::vertical(&reader.list).mode(ScrollbarMode::Hover)),
            );
        }
        let activity = if child.waiting {
            tr("Parent waiting")
        } else if state.active() {
            tr(&child.activity)
        } else if state == Status::Completed || child.result.is_empty() {
            tr(text)
        } else {
            tr(&child.result)
        };
        page.child(
            row()
                .gap_2()
                .px_4()
                .py_2()
                .border_t_1()
                .border_color(p.border.default)
                .flex_shrink_0()
                .child(
                    grow()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(p.foreground.secondary)
                        .child(single_line(activity)),
                )
                .child(self.button(
                    "child-tail",
                    I::ArrowDown,
                    "",
                    Do::Child(Action::Latest),
                    cx,
                )),
        )
    }

    fn child_item(&self, ix: usize, cx: &Context<Self>) -> Div {
        let Some(reader) = &self.reader else {
            return div();
        };
        let Some(r) = reader.timeline.rows.get(ix) else {
            return div();
        };
        let p = cx.ink();
        let data = &reader.data;
        let mut block = conversation::column().gap_1().py_2();
        let copy = |key: &'static str, text: &str| {
            self.button((key, ix), I::Copy, "", Do::Copy(text.to_owned()), cx)
        };
        let text = |s: &str| {
            div()
                .min_w_0()
                .w_full()
                .overflow_hidden()
                .font_family(mono())
                .text_size(px(13.))
                .line_height(px(20.))
                .child(s.to_owned())
        };
        let heading = |icon, title: String, color, open| {
            click(("child-step", ix), Do::Child(Action::Toggle(ix)), cx)
                .w_full()
                .min_w_0()
                .gap_2()
                .rounded_md()
                .px_2()
                .h(px(30.))
                .text_size(px(13.))
                .text_color(color)
                .hover(move |d| d.bg(p.interaction.hover))
                .child(glyph(icon, 14.))
                .child(grow().truncate().child(title))
                .child(glyph(
                    if open {
                        I::ChevronDown
                    } else {
                        I::ChevronRight
                    },
                    13.,
                ))
        };
        match &r.part {
            Part::Body(range) => {
                let e = r.entry(data).unwrap();
                let body = &e.text[range.clone()];
                let desk = cx.weak_entity();
                let (name, color) = match e.kind.as_str() {
                    "user" => ("Assignment", p.foreground.secondary),
                    "error" | "partial" => ("Failed", p.status.error),
                    _ => ("Agent", p.accent.text),
                };
                block = block
                    .child(
                        row()
                            .gap_2()
                            .child(label(tr(name), color))
                            .when(e.at > 0, |d| {
                                d.child(label(clock(e.at), p.foreground.muted))
                            })
                            .child(grow())
                            .child(copy("child-copy", body)),
                    )
                    .child(reader.markdown.view(
                        ix,
                        format!("child-md-{}-{ix}", reader.agent),
                        body.to_string(),
                        move |state| {
                            // Traces are not sessions. Never let a relative path resolve
                            // against the client or borrow the parent's image grants.
                            gpui_component::text::TextView::new(state)
                                .image_source(move |_| Self::picture(None, desk.clone()))
                                .link(|_, _| None)
                                .selectable(true)
                                .w_full()
                                .min_w_0()
                                .into_any_element()
                        },
                    ));
            }
            Part::Thought(range) => {
                let thought =
                    &r.entry(data).unwrap().data["reasoning"].as_str().unwrap()[range.clone()];
                let open = reader.toggled.contains(&ix);
                block = block
                    .child(heading(
                        I::Brain,
                        format!("{} · {}", tr("Thinking"), single_line(thought)),
                        p.foreground.secondary,
                        open,
                    ))
                    .when(open, |d| {
                        d.child(label(thought.to_owned(), p.foreground.secondary).px_2())
                            .child(copy("child-thought", thought))
                    });
            }
            Part::Tool { .. } => {
                let running = self.child().is_some_and(|c| c.state == "running");
                let tool = reader.timeline.tool(ix, data, running);
                let (icon, name) = conversation::tool_name(tool.name);
                let (state, color) = match tool.phase {
                    Phase::Done => ("Completed", p.foreground.secondary),
                    Phase::Failed => ("Failed", p.status.error),
                    Phase::Cancelled => ("Cancelled", p.status.warning),
                    Phase::Active => ("running", p.status.running),
                    Phase::Waiting => ("Waiting", p.foreground.muted),
                    _ => ("Result unknown", p.foreground.muted),
                };
                let open = reader.toggled.contains(&ix);
                let mut title = format!("{name} · {}", tr(state));
                if let Some(ms) = tool.ms.and_then(|ms| u64::try_from(ms).ok()) {
                    title.push_str(" · ");
                    title.push_str(&formatter::execution_time(ms, false));
                }
                if !tool.preview.is_empty() {
                    title.push_str(&format!(" · {}", tool.preview));
                }
                block = block.child(heading(icon, title, color, open));
                if open {
                    for (key, title, value) in [
                        ("child-args", "Arguments", tool.raw),
                        ("child-output", "OUTPUT", tool.output),
                    ] {
                        if let Some(value) = value {
                            block = block
                                .child(
                                    row()
                                        .px_2()
                                        .child(label(tr(title), p.foreground.muted))
                                        .child(grow())
                                        .child(copy(key, value)),
                                )
                                .child(text(value).p_2().rounded_md().bg(p.code.background));
                        }
                    }
                } else if tool.phase == Phase::Active
                    && let Some(out) = tool.output
                {
                    block = block.child(
                        label(
                            single_line(out.lines().next_back().unwrap_or_default()),
                            p.foreground.muted,
                        )
                        .truncate(),
                    );
                }
            }
            Part::Pending => {
                block = block.child(label(
                    single_line(tr(&data.live.action)),
                    p.foreground.muted,
                ))
            }
            _ => unreachable!("unfolded child timeline"),
        }
        row()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .justify_center()
            .child(block)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Child, Detail, Entry, Reader, Snapshot, Timeline, can_stop, counts, elapsed, formatter,
        siblings, token_label, token_tooltip, tokens, tr,
    };
    use cosmos_agent::Live;
    use gpui::{ListAlignment, ListOffset, ListState, px};
    use serde_json::json;
    use std::collections::HashMap;

    fn child(run: i64, node: i64, state: &str) -> Child {
        Child {
            parent_run: run,
            node,
            id: node.to_string(),
            state: state.into(),
            ..Default::default()
        }
    }

    #[test]
    fn group_time_uses_one_clock_and_freezes_at_last_completion() {
        let mut all = [1, 2, 3].map(|node| Child {
            started: 1000,
            ..child(1, node, "running")
        });
        let title = |all: &[Child], now| counts(&siblings(all, 1), now);
        let prefix = tr("{n} subagents").replace("{n}", "3");
        assert_eq!(elapsed(&all[0], 1999), "0s");
        assert_eq!(
            title(&all, 10999),
            format!("{prefix} · {} · 9s", tr("All running"))
        );
        assert_eq!(title(&all, 10000), title(&all, 10999));
        for c in &mut all[..2] {
            c.state = "completed".into();
            c.ended = Some(1999);
        }
        assert_eq!(elapsed(&all[0], 33000), "<1s");
        assert_eq!(
            title(&all, 33000),
            format!(
                "{prefix} · 2 {} · 1 {} · 32s",
                tr("Completed"),
                tr("running")
            )
        );
        all[2].state = "completed".into();
        all[2].ended = Some(73000);
        assert_eq!(
            title(&all, 99999),
            format!("{prefix} · {} · 1m 12s", tr("All completed"))
        );
        for (state, key) in [
            ("failed", "Failed"),
            ("cancelled", "Cancelled"),
            ("interrupted", "interrupted"),
            ("waiting", "Waiting"),
        ] {
            all[2].state = state.into();
            assert!(title(&all, 99999).contains(&format!("1 {}", tr(key))));
        }
    }

    #[test]
    fn siblings_stay_in_spawn_order_and_native_observations_are_read_only() {
        let mut all = vec![
            child(1, 7, "failed"),
            child(10, 11, "running"),
            child(1, 3, "running"),
        ];
        assert_eq!(
            siblings(&all, 1).iter().map(|c| c.node).collect::<Vec<_>>(),
            vec![3, 7]
        );
        assert!(!can_stop(&all[0]));
        assert!(can_stop(&all[1]));
        all[1].id = "native:codex:10:11:0".into();
        assert!(!can_stop(&all[1]));
        assert_eq!(elapsed(&all[0], 0), formatter::UNKNOWN);
        all[2].waiting = true;
        assert!(counts(&siblings(&all, 1), 0).contains(tr("Parent waiting")));
    }

    #[test]
    fn token_display_floors_thousands_without_hiding_zero_or_missing_counts() {
        for (count, compact, exact) in [
            (None, "—", "—"),
            (Some(0), "0", "0"),
            (Some(999), "999", "999"),
            (Some(1000), "1k", "1000"),
            (Some(1999), "1k", "1999"),
            (Some(999999), "999k", "999999"),
            (Some(1000000), "1000k", "1000000"),
            (Some(u64::MAX), "18446744073709551k", "18446744073709551615"),
        ] {
            assert_eq!(tokens(count, false), compact);
            assert_eq!(tokens(count, true), exact);
        }
    }

    #[test]
    fn token_labels_separate_input_and_output_and_explain_compact_arrows() {
        let mut c = Child {
            input_tokens: Some(1999),
            output_tokens: Some(300),
            ..Default::default()
        };
        assert_eq!(
            token_label(&c, false),
            format!("{} 1k · {} 300", tr("Input"), tr("Output"))
        );
        assert_eq!(token_label(&c, true), "↓ 1k · ↑ 300");
        assert_eq!(
            token_tooltip(&c, true),
            format!(
                "↓ {}: 1999 · ↑ {}: 300",
                tr("Input tokens"),
                tr("Output tokens")
            )
        );
        c.input_tokens = None;
        c.output_tokens = Some(0);
        assert_eq!(token_label(&c, true), "↓ — · ↑ 0");
        assert_eq!(
            token_tooltip(&c, false),
            format!("{}: — · {}: 0", tr("Input tokens"), tr("Output tokens"))
        );
    }

    #[test]
    fn one_disclosure_per_run_keeps_inline_anchor_through_draft_and_terminal_changes() {
        let mut s = Snapshot::default();
        let input = Entry {
            id: 1,
            kind: "user".into(),
            text: "parent".into(),
            ..Default::default()
        };
        let calls = Entry {
            id: 2,
            kind: "assistant".into(),
            data: json!({"calls":[{"name":"spawn_agent","nodeId":3},{"name":"spawn_agent","nodeId":4}],"blocks":[{"call":0},{"call":1}]}),
            ..Default::default()
        };
        s.entries = vec![
            input,
            calls,
            Entry {
                id: 5,
                kind: "assistant".into(),
                text: "progress".into(),
                ..Default::default()
            },
        ];
        s.subagents = vec![child(1, 3, "running"), child(1, 4, "completed")];
        let mut parent = Timeline::default();
        parent.update(&s);
        assert_eq!(parent.child_runs, HashMap::from([(1, vec![1])]));
        s.live.draft = Some(Entry {
            kind: "assistant".into(),
            text: "later".into(),
            ..Default::default()
        });
        parent.update_live(&s);
        s.subagents[0].input_tokens = Some(1200);
        s.subagents[0].output_tokens = Some(200);
        assert!(parent.update(&s) > 1, "token changes do not resize the row");
        s.subagents[0].state = "cancelled".into();
        assert_eq!(parent.update(&s), 1, "terminal group can fold");
        assert_eq!(parent.child_runs[&1], vec![1]);
        s.subagents.clear();
        assert_eq!(parent.update(&s), 1);
        assert!(parent.child_runs.is_empty());
    }

    #[test]
    fn trace_pairs_redacted_calls_and_replaces_provisional_output_without_touching_parent() {
        let parent = ListState::new(12, ListAlignment::Top, px(100.));
        parent.scroll_to(ListOffset {
            item_ix: 4,
            offset_in_item: px(9.),
        });
        let mut reader = Reader::new("abc".into());
        let call = Entry {
            id: 2,
            kind: "assistant".into(),
            data: json!({"calls":[{"name":"read","id":"a","arguments":"{}"}]}),
            ..Default::default()
        };
        reader.append(Detail {
            task: "inspect".into(),
            entries: vec![call],
            cursor: 71,
            more: false,
            live: Live {
                tools: [("a".into(), "partial".into())].into(),
                ..Default::default()
            },
        });
        assert_eq!(
            reader.timeline.tool(0, &reader.data, true).output,
            Some("partial")
        );
        reader.list.pause_following_tail();
        let answer = Entry {
            id: 4,
            kind: "assistant".into(),
            text: "done".into(),
            ..Default::default()
        };
        reader.append(Detail {
            entries: vec![Entry {
                id: 3,
                kind: "tool".into(),
                text: "final".into(),
                data: json!({"id":"a"}),
                ..Default::default()
            }],
            live: Live {
                draft: Some(answer.clone()),
                ..Default::default()
            },
            cursor: 120,
            ..Default::default()
        });
        assert_eq!(
            reader.timeline.tool(0, &reader.data, true).output,
            Some("final")
        );
        assert_eq!(reader.list.item_count(), 2);
        reader.append(Detail {
            entries: vec![answer],
            cursor: 150,
            ..Default::default()
        });
        assert_eq!(reader.list.item_count(), 2);
        assert!(!reader.list.is_following_tail());
        assert_eq!(reader.task, "inspect");
        assert_eq!(reader.cursor, 150);
        assert_eq!(parent.logical_scroll_top().item_ix, 4);
    }
}
