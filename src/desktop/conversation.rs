use super::*;
use crate::media::Source;
use crate::timeline::{Part, Phase, Tool, single_line};
use serde_json::Value;
#[path = "chat.rs"]
pub(super) mod chat;
#[path = "question_view.rs"]
mod question_view;
#[path = "task_cards.rs"]
mod task_cards;
pub(super) use task_cards::task_status;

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
        "browse_directories" => (I::Folder, tr("Browse directories")),
        "search_directories" => (I::Search, tr("Search directories")),
        "add_workspace" => (I::Plus, tr("Add workspace")),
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
        let snap = self.data();
        let item = column().overflow_hidden();
        let content = if let Some(r) = self.timeline.rows.get(ix) {
            let open = self.expanded(ix);
            let entry = r.entry(snap);
            match &r.part {
                Part::Chat { .. } | Part::Work(_) => return div().into_any_element(),
                Part::Body(range) => {
                    let e = entry.unwrap();
                    if let Some(changes) = task_cards::memory_changes(e) {
                        self.memory_notice(item, ix, changes, cx)
                    } else {
                        self.message(item, ix, e, &e.text[range.clone()], cx)
                            .children(
                                self.timeline
                                    .tasks(snap, e)
                                    .map(|task| self.task_card(task, cx)),
                            )
                    }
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
                                .child(self.markdown(ix, "thought", thought, cx)),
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
                        .when(open, |line| line.child(self.tool_details(ix, r, tool, cx)))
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
            return div().into_any_element();
        };
        row()
            .w_full()
            .min_w_0()
            .justify_center()
            .overflow_hidden()
            .child(content)
            .into_any_element()
    }

    fn tool_details(
        &self,
        ix: usize,
        r: &timeline::Row,
        tool: Tool<'_>,
        cx: &Context<Self>,
    ) -> Div {
        if tool.name == "ask_user"
            && let Some(details) = self.question_details(ix, &tool, cx)
        {
            return details;
        }
        let mut details = self.details(cx);
        #[derive(serde::Deserialize)]
        struct DisplayArgs {
            path: Option<String>,
            command: Option<String>,
        }
        let args = tool
            .raw
            .filter(|_| matches!(tool.name, "shell" | "read" | "write" | "edit"))
            .and_then(|s| serde_json::from_str::<DisplayArgs>(s).ok());
        if let Some(cmd) = tool.command.or_else(|| args.as_ref()?.command.as_deref()) {
            details = details
                .child(self.copy_header(ix, "command", "Command", cmd, cx))
                .child(text_block(cmd));
        }
        if matches!(tool.name, "read" | "write" | "edit")
            && let Some(path) = args.and_then(|a| a.path)
            && matches!(targets::parse(&path), Some(targets::Target::Path(_)))
        {
            details = details.child(
                label(path.clone(), cx.ink().accent.text)
                    .id(("tool-path", ix))
                    .truncate()
                    .cursor_pointer()
                    .hover(|d| d.underline())
                    .on_click(cx.listener(move |d, _, _, cx| d.open_target(&path, cx))),
            );
        }
        if let Some(raw) = tool.raw {
            details = details
                .child(
                    self.copy_header(ix, "args", "Arguments", raw, cx)
                        .when_some(tool.call_node.filter(|_| !self.personal()), |d, node| {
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
                .when_some(tool.through.filter(|_| !self.personal()), |d, seq| {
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
        if let Part::Tool {
            result: Some(n), ..
        } = r.part
        {
            details = self.attachments(details, &self.data().entries[n], cx);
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
    pub(super) fn attachments(&self, mut item: Div, e: &Entry, cx: &Context<Self>) -> Div {
        item = self.history_files(item, e, cx);
        let n = e.data["images"].as_array().map_or(0, Vec::len);
        for index in 0..n {
            let src = Source::Host(
                self.host,
                self.id.clone(),
                cosmos_agent::ImageRef::Attachment { node: e.id, index },
            );
            let color = cx.ink().foreground.muted;
            item = item.child(
                img(Self::picture(Some(src.clone()), cx.weak_entity()))
                    .id(format!("attachment-{}-{index}", e.id))
                    .max_w_full()
                    .object_fit(ObjectFit::Contain)
                    .cursor_pointer()
                    .with_loading(move || label(tr("Image"), color).into_any_element())
                    .with_fallback(move || {
                        label(tr("Invalid or oversized image"), color).into_any_element()
                    })
                    .on_click(cx.listener(move |d, _, _, cx| d.zoom(&src, cx))),
            );
        }
        item
    }
    fn markdown(&self, ix: usize, key: &str, text: &str, cx: &Context<Self>) -> Div {
        let host = self.host;
        let id = self.id.clone();
        let view = cx.weak_entity();
        let desk = view.clone();
        let personal_reply = self.personal()
            && self.hosts[host].ssh.is_empty()
            && self
                .timeline
                .rows
                .get(ix)
                .is_some_and(|row| match row.part {
                    Part::Chat { .. } => true,
                    Part::Body(_) => row
                        .entry(self.data())
                        .is_some_and(|e| e.kind == "assistant"),
                    _ => false,
                });
        let doc = self.documents.get(text);
        let images = doc
            .images
            .into_iter()
            .map(|url| Source::markdown(host, &id, &url, personal_reply))
            .collect::<Vec<_>>();
        let session = id.clone();
        let row_id = format!("{key}-{host}-{id}-{ix}");
        let bubble = self.personal() && (key == "chat" || key.starts_with("chat-"));
        let style = bubble.then(|| chat::bubble_style(cx));
        let configure = move |state: &Entity<gpui_base::TextViewState>| {
            let picture = move |uri: &SharedUri| {
                Self::picture(
                    Source::markdown(host, &id, uri.as_ref(), personal_reply),
                    view.clone(),
                )
            };
            let link = |link: &gpui_base::text::Link, _: &App| {
                (link.url.starts_with("cosmos-zoom:") || targets::parse(&link.url).is_some())
                    .then(|| link.clone())
            };
            let open =
                move |url: &SharedString, event: &ClickEvent, _: &mut Window, cx: &mut App| {
                    if event.is_right_click() {
                        return;
                    }
                    let _ = desk.update(cx, |d, cx| {
                        if host != d.host || session != d.id {
                            return;
                        }
                        if let Some(i) = url
                            .strip_prefix("cosmos-zoom:")
                            .and_then(|n| n.parse::<usize>().ok())
                        {
                            if let Some(Some(src)) = images.get(i) {
                                d.zoom(src, cx);
                            }
                        } else {
                            d.open_target(url, cx);
                        }
                    });
                };
            if let Some(style) = style {
                gpui_base::TextView::new(state)
                    .style(style)
                    .image_source(picture)
                    .link(link)
                    .on_link_click(open)
                    .selectable(true)
                    .w_full()
                    .min_w_0()
                    .into_any_element()
            } else {
                gpui_component::text::TextView::new(state)
                    .image_source(picture)
                    .link(link)
                    .on_link_click(open)
                    .selectable(true)
                    .w_full()
                    .min_w_0()
                    .into_any_element()
            }
        };
        div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .child(self.markdown_rows.view(ix, row_id, doc.text, configure))
    }
    fn tool_output(
        &self,
        ix: usize,
        name: &str,
        text: &str,
        phase: Phase,
        cx: &Context<Self>,
    ) -> AnyElement {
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
                return self.markdown(ix, "fetch", text, cx).into_any_element();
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
            "wake" => ("Wake notification", p.status.info),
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
                } else if kind == "wake" {
                    I::Clock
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
                    } else if kind == "peer" && e.data["source"]["personal"] == true {
                        format!(
                            "{} · {}",
                            tr("Cosmos"),
                            e.data["source"]["agent"].as_str().unwrap_or("Agent")
                        )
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
        if kind == "wake" {
            // Runtime metadata belongs to the journal, not the conversation surface.
            let names = serde_json::from_str::<Value>(text)
                .ok()
                .and_then(|v| {
                    Some(
                        v["outcomes"]
                            .as_array()?
                            .iter()
                            .filter_map(|o| o["title"].as_str())
                            .map(single_line)
                            .collect::<Vec<_>>()
                            .join(" · "),
                    )
                })
                .unwrap_or_default();
            return item
                .py_2()
                .child(head.child(label(names, p.foreground.secondary).truncate()));
        }
        let actions = row()
            .gap_1()
            .when(!text.is_empty(), |d| {
                d.child(
                    self.button(("copy", ix), I::Copy, "", Do::Copy(text.to_owned()), cx)
                        .h(px(24.))
                        .px_1(),
                )
            })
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
            });
        let mut item = item
            .py_2()
            .gap_1()
            .child(head)
            .when(user, |d| d.items_end());
        item = self.attachments(item, e, cx);
        if matches!(kind, "assistant" | "summary")
            || kind == "partial" && e.data["blocks"].is_array()
        {
            item.child(self.markdown(ix, "body", text, cx))
                .child(actions)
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
                .child(if user && text.contains(['/', '\\', '`', ']']) {
                    self.markdown(ix, "user", text, cx).into_any_element()
                } else if matches!(kind, "error" | "notice") {
                    diagnostic(text).into_any_element()
                } else {
                    text.to_owned().into_any_element()
                });
            if user {
                item.child(
                    col()
                        .max_w(relative(0.86))
                        .min_w_0()
                        .items_end()
                        .gap_1()
                        .when(!text.is_empty(), |d| d.child(body))
                        .child(actions),
                )
            } else {
                item.child(body).child(actions)
            }
        }
    }
}
