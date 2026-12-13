use super::*;
use crate::timeline::{Part, Phase, Tool, single_line};
use serde_json::Value;
#[path = "question_view.rs"]
mod question_view;

pub(super) fn column() -> Div {
    col().w_full().min_w_0().max_w(px(858.)).px_7()
}

pub(super) fn tool_name(name: &str) -> (I, &str) {
    match name {
        "shell" | "Shell" => (I::Terminal, tr("Run command")),
        "ask_user" => (I::MessageSquare, tr("Question")),
        "read" => (I::FileText, tr("Read")),
        "edit" => (I::FilePen, tr("Edit")),
        "write" => (I::Pencil, tr("Write")),
        "web_search" => (I::Search, tr("Web search")),
        "web_fetch" => (I::Globe, tr("Web fetch")),
        "" => (I::Boxes, tr("tool")),
        _ => (I::Boxes, tr(name)),
    }
}

fn title(name: &str, preview: &str) -> String {
    let name = single_line(name);
    if preview.is_empty() {
        name
    } else {
        format!("{name}  ·  {preview}")
    }
}

fn text_block(text: &str) -> Div {
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .font_family(mono())
        .text_size(px(13.))
        .line_height(px(20.))
        .child(text.to_owned())
}

impl Desk {
    pub(super) fn timeline_item(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        let snap = self.data();
        let item = column().overflow_hidden();
        let content = if let Some(r) = self.timeline.rows.get(ix) {
            let open = self.expanded(ix);
            let entry = r.entry(snap);
            match &r.part {
                Part::Body(range) => {
                    let e = entry.unwrap();
                    self.message(item, ix, e, &e.text[range.clone()], cx)
                }
                Part::Thought(range) => {
                    let thought =
                        &entry.unwrap().data["reasoning"].as_str().unwrap()[range.clone()];
                    let preview =
                        single_line(thought.trim_start().lines().next().unwrap_or_default())
                            .replace("**", "");
                    let state = if self
                        .timeline
                        .rows
                        .get(ix + 1)
                        .is_some_and(|next| next.source == r.source)
                    {
                        Phase::Done
                    } else {
                        r.phase(snap)
                    };
                    let mut line = item.child(self.activity_row(
                        ix,
                        I::Atom,
                        title(tr("Thinking"), &preview),
                        state,
                        cx,
                    ));
                    if open {
                        line = line.child(
                            self.details(cx)
                                .child(self.copy_header(ix, "thought", "Thinking", thought, cx))
                                .child(self.markdown(ix, "thought", thought)),
                        );
                    }
                    line
                }
                Part::Tool { .. } => {
                    let running = self.current().is_some_and(|s| s.state == "running");
                    let tool = self.timeline.tool(ix, snap, running);
                    let (icon, name) = tool_name(tool.name);
                    let summary = if tool.preparing && tool.preview.is_empty() {
                        tr("Preparing…")
                    } else {
                        tool.preview
                    };
                    item.child(self.activity_row(ix, icon, title(name, summary), tool.phase, cx))
                        .when(open, |line| line.child(self.tool_details(ix, tool, cx)))
                }
                Part::Pending => {
                    let live = &snap.live;
                    let shell = live.action == "Shell";
                    let label = if shell {
                        tr("Run command")
                    } else if live.action.contains("  ") {
                        tr("Preparing tools")
                    } else {
                        tr(&live.action)
                    };
                    let mut line = item.child(self.activity_row(
                        ix,
                        if shell { I::Terminal } else { I::Atom },
                        single_line(label),
                        Phase::Active,
                        cx,
                    ));
                    if open
                        && !live.text.is_empty()
                        && !live.action.contains("  ")
                        && live.action != "Preparing tools"
                    {
                        line = line.child(self.details(cx).child(text_block(&live.text)));
                    }
                    line
                }
            }
        } else {
            item.pt(px(64.)).gap_2().child(div().text_color(p.accent.text).child(glyph(I::Orbit,26.)))
                .child(div().text_size(px(25.)).font_weight(FontWeight::MEDIUM).child(tr("A fresh session")))
                .child(label(tr("Describe a task below. Use Shift + Enter for a new line, or ! to run a command."),p.foreground.secondary).text_size(px(14.)))
                .when_some(self.current(), |d,s| d.child(label(s.path.clone(),p.foreground.muted).mt_2()))
        };
        row()
            .w_full()
            .min_w_0()
            .justify_center()
            .overflow_hidden()
            .child(content)
            .into_any_element()
    }

    fn tool_details(&self, ix: usize, tool: Tool<'_>, cx: &Context<Self>) -> Div {
        if tool.name == "ask_user"
            && let Some(details) = self.question_details(ix, &tool, cx)
        {
            return details;
        }
        let mut details = self.details(cx);
        let args = tool
            .raw
            .filter(|_| tool.name == "shell")
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        if let Some(cmd) = tool
            .command
            .or_else(|| args.as_ref()?.get("command")?.as_str())
        {
            details = details
                .child(self.copy_header(ix, "command", "Command", cmd, cx))
                .child(text_block(cmd));
        }
        if let Some(raw) = tool.raw {
            details = details
                .child(
                    self.copy_header(ix, "args", "Arguments", raw, cx)
                        .when_some(tool.call_node, |d, node| {
                            d.child(self.button(
                                ("preview-call", ix),
                                I::GitFork,
                                "",
                                Do::Tree(tree::Action::Locate(node)),
                                cx,
                            ))
                        }),
                )
                .child(text_block(raw));
        }
        if let Some(text) = tool.output {
            let output = self
                .copy_header(ix, "output", "OUTPUT", text, cx)
                .when_some(tool.ms, |d, ms| {
                    d.child(label(format!("{ms} ms"), cx.ink().foreground.muted))
                })
                .when_some(tool.through, |d, seq| {
                    d.child(self.button(
                        ("fork", ix),
                        I::GitFork,
                        "",
                        Do::Tree(tree::Action::Locate(seq)),
                        cx,
                    ))
                });
            details = details
                .child(output)
                .child(self.tool_output(ix, tool.name, text, tool.phase, cx));
        }
        details
    }

    fn activity_row(
        &self,
        ix: usize,
        icon: I,
        text: String,
        phase: Phase,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        let open = self.expanded(ix);
        let running = phase == Phase::Active
            && self.machines[self.host].online
            && self.data().live.question.is_none();
        let pending = matches!(self.timeline.rows[ix].part, Part::Pending);
        let live = &self.data().live;
        let expandable = !pending
            || !(live.text.is_empty()
                || live.action.contains("  ")
                || live.action == "Preparing tools");
        if expandable {
            click(("activity", ix), Do::ToggleTool(ix), cx)
                .hover(move |d| d.bg(p.interaction.hover))
        } else {
            row().id(("activity", ix))
        }
        .w_full()
        .min_w_0()
        .h(px(28.))
        .flex_shrink_0()
        .overflow_hidden()
        .gap_2()
        .rounded_md()
        .px_1()
        .text_color(if phase == Phase::Failed {
            p.status.error
        } else {
            p.foreground.secondary
        })
        .child(glyph(if open { I::ChevronDown } else { icon }, 14.))
        .child(self.sweep.label(text, running))
        .when(phase == Phase::Failed, |d| {
            d.child(label(tr("Failed"), p.status.error).flex_shrink_0())
        })
        .when(phase == Phase::Cancelled, |d| {
            d.child(label(tr("Cancelled"), p.foreground.muted).flex_shrink_0())
        })
        .when(phase == Phase::Unknown, |d| {
            d.child(label(tr("Result unknown"), p.foreground.muted).flex_shrink_0())
        })
        .when(phase == Phase::Asking, |d| {
            d.child(dot(p.status.waiting))
                .child(label(tr("Waiting for your answer"), p.status.waiting).flex_shrink_0())
        })
        .when(phase == Phase::Waiting, |d| {
            d.child(label(tr("Waiting"), p.foreground.muted).flex_shrink_0())
        })
    }
    fn details(&self, cx: &App) -> Div {
        let p = cx.ink();
        col()
            .min_w_0()
            .ml(px(11.))
            .pl_4()
            .pr_1()
            .pb_2()
            .mb_1()
            .border_l_1()
            .border_color(p.border.default)
            .text_size(px(13.))
            .text_color(p.foreground.secondary)
            .overflow_hidden()
    }
    fn copy_header(
        &self,
        ix: usize,
        key: &'static str,
        name: &'static str,
        text: &str,
        cx: &Context<Self>,
    ) -> Div {
        row()
            .gap_2()
            .child(label(tr(name), cx.ink().foreground.muted))
            .child(grow())
            .child(self.button((key, ix), I::Copy, "", Do::Copy(text.to_owned()), cx))
    }
    fn markdown(&self, ix: usize, key: &str, text: &str) -> Div {
        div().w_full().min_w_0().overflow_hidden().child(
            TextView::markdown(
                format!("{key}-{}-{}-{ix}", self.host, self.id),
                text.to_owned(),
            )
            .selectable(true)
            .w_full()
            .min_w_0(),
        )
    }
    fn tool_output(&self, ix: usize, name: &str, text: &str, phase: Phase, cx: &App) -> AnyElement {
        let p = cx.ink();
        if phase == Phase::Done {
            if name == "web_search"
                && let Ok(data) = serde_json::from_str::<Value>(text)
                && let Some(results) = data["results"].as_array().filter(|r| !r.is_empty())
            {
                let mut rows = col().id(("results", ix)).gap_2().min_w_0();
                for (index, result) in results.iter().enumerate() {
                    let url = result["url"].as_str().unwrap_or_default().to_owned();
                    let valid = reqwest::Url::parse(&url).is_ok_and(|u| {
                        matches!(u.scheme(), "https" | "http")
                            && u.username().is_empty()
                            && u.password().is_none()
                    });
                    rows =
                        rows.child(
                            col()
                                .gap_1()
                                .min_w_0()
                                .child(
                                    div().font_weight(FontWeight::MEDIUM).child(
                                        result["title"].as_str().unwrap_or_default().to_owned(),
                                    ),
                                )
                                .child(label(url.clone(), p.text.link).id(("source", index)).when(
                                    valid,
                                    |d| {
                                        d.cursor_pointer()
                                            .hover(|s| s.text_color(p.text.link_hover))
                                            .on_click(move |_, _, cx| cx.open_url(&url))
                                    },
                                ))
                                .child(div().child(
                                    result["summary"].as_str().unwrap_or_default().to_owned(),
                                )),
                        );
                }
                return rows.into_any_element();
            }
            if name == "web_fetch" {
                return self.markdown(ix, "fetch", text).into_any_element();
            }
            if matches!(name, "edit" | "write") {
                return col()
                    .min_w_0()
                    .overflow_hidden()
                    .children(text.lines().map(|line| {
                        let color = match line.as_bytes().first() {
                            Some(b'+') => p.diff.added,
                            Some(b'-') => p.diff.removed,
                            Some(b'@') => p.diff.hunk,
                            _ => p.foreground.secondary,
                        };
                        text_block(line).text_color(color)
                    }))
                    .into_any_element();
            }
        }
        text_block(if text.is_empty() {
            tr("No output")
        } else {
            text
        })
        .when(phase == Phase::Failed, |d| d.text_color(p.status.error))
        .into_any_element()
    }
    fn message(&self, item: Div, ix: usize, e: &Entry, text: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let kind = e.kind.as_str();
        let user = kind == "user";
        let (name, color) = match kind {
            "peer" => ("Agent", p.status.info),
            "user" => ("You", p.foreground.primary),
            "assistant" => (e.data["model"].as_str().unwrap_or("Agent"), p.accent.text),
            "summary" => ("Context summary", p.accent.text),
            "command" => ("Command", p.status.info),
            "output" => ("Output", p.foreground.secondary),
            "partial" => ("Partial", p.foreground.secondary),
            "error" => ("Error", p.status.error),
            _ => ("Host", p.foreground.secondary),
        };
        let head = row()
            .w_full()
            .min_w_0()
            .gap_2()
            .text_color(color)
            .when(user, |d| d.justify_end())
            .child(glyph(
                if kind == "assistant" {
                    I::Orbit
                } else if user {
                    I::UserRound
                } else {
                    I::Terminal
                },
                15.,
            ))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(single_line(&if kind == "assistant" {
                        let model = e.data["actual_model"]
                            .as_str()
                            .filter(|v| !v.is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| model_title(self.data(), name));
                        if let Some(agent) = self
                            .data()
                            .agent(name)
                            .filter(|a| !model.starts_with(&a.name))
                        {
                            format!("{} · {model}", agent.name)
                        } else {
                            model
                        }
                    } else if kind == "peer" {
                        format!(
                            "{} · {}",
                            e.data["source"]["agent"].as_str().unwrap_or("Agent"),
                            clip(e.data["source"]["from"].as_str().unwrap_or_default(), 8)
                        )
                    } else {
                        tr(name).into()
                    })),
            )
            .child(label(clock(e.at), p.foreground.muted).flex_shrink_0());
        let actions = row()
            .gap_1()
            .child(
                self.button(("copy", ix), I::Copy, "", Do::Copy(text.to_owned()), cx)
                    .h(px(24.))
                    .px_1(),
            )
            .when(e.id > 0, |d| {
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
            });
        let mut item = item
            .py_2()
            .gap_1()
            .child(head)
            .when(user, |d| d.items_end());
        if let Some(n) = e.data["images"].as_array().map(Vec::len).filter(|n| *n > 0) {
            item = item.child(label(format!("{} × {n}", tr("Image")), p.accent.text));
        }
        if matches!(kind, "assistant" | "summary")
            || kind == "partial" && e.data["blocks"].is_array()
        {
            item.child(self.markdown(ix, "body", text)).child(actions)
        } else {
            let body = div()
                .min_w_0()
                .max_w_full()
                .overflow_hidden()
                .when(user, |d| d.bg(p.surface.subtle).rounded_lg().px_3().py_2())
                .when(kind == "error", |d| d.text_color(p.status.error))
                .when(matches!(kind, "command" | "output"), |d| {
                    d.font_family(mono()).text_size(px(13.))
                })
                .child(if matches!(kind, "error" | "notice") {
                    diagnostic(text)
                } else {
                    text.to_owned()
                });
            if user {
                item.child(
                    col()
                        .max_w(relative(0.86))
                        .min_w_0()
                        .items_start()
                        .gap_1()
                        .child(body)
                        .child(actions),
                )
            } else {
                item.child(body).child(actions)
            }
        }
    }
}
