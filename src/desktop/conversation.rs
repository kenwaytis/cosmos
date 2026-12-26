use super::*;
use crate::media::Source;
use crate::timeline::{Part, Phase, Tool, single_line};
use serde_json::Value;
#[path = "activity.rs"]
pub(super) mod activity;
#[path = "activity_code.rs"]
mod activity_code;
#[path = "activity_detail.rs"]
mod activity_detail;
#[path = "chat.rs"]
pub(super) mod chat;
#[path = "question_view.rs"]
mod question_view;
#[path = "task_cards.rs"]
mod task_cards;

pub(super) fn column() -> Div {
    col().w_full().min_w_0().max_w(px(712.)).px(px(18.))
}

pub(super) fn tool_name(name: &str) -> (I, &str) {
    match name {
        "shell" | "Shell" | "bash" | "Bash" | "commandExecution" => {
            (I::Terminal, tr("Run command"))
        }
        "ask_user" => (I::MessageSquare, tr("Question")),
        "spawn_agent" => (I::Boxes, tr("Delegate work")),
        "send_agent_message" => (I::MessageSquare, tr("Coordinate work")),
        "wait_agent" => (I::Clock, tr("Waiting for tasks")),
        "close_agent" => (I::Square, tr("Stop")),
        "read_evidence" => (I::FileText, tr("Read evidence")),
        "read_attachment" => (I::FileText, tr("Read attachment")),
        "search_attachment" => (I::Search, tr("Search attachment")),
        "search_personal_history" => (I::Search, tr("Search chats")),
        "search" | "grep" | "Grep" | "Glob" => (I::Search, tr("Search")),
        "discover" | "list_sessions" => (I::Boxes, tr("Check workspaces")),
        "read_session" => (I::MessageSquare, tr("Read session")),
        "start_session" | "Agent" | "Task" | "subagent" => (I::Boxes, tr("Delegate work")),
        "send_message" | "collabAgentToolCall" => (I::MessageSquare, tr("Coordinate work")),
        "emit_chat" => (I::MessageSquare, tr("Send")),
        "mcpToolCall" | "dynamicToolCall" => (I::Boxes, "MCP"),
        "read" | "Read" => (I::FileText, tr("Read")),
        "edit" | "Edit" | "fileChange" => (I::FilePen, tr("Modify")),
        "write" | "Write" => (I::Pencil, tr("Write")),
        "browse_directories" => (I::Folder, tr("Browse directories")),
        "search_directories" => (I::Search, tr("Search directories")),
        "add_workspace" => (I::Plus, tr("Add workspace")),
        "web_search" | "webSearch" | "WebSearch" => (I::Search, tr("Web search")),
        "web_fetch" | "WebFetch" => (I::Globe, tr("Web fetch")),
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
        .when(!pending || expandable, |d| {
            d.child(glyph(
                if open {
                    I::ChevronDown
                } else if pending {
                    I::ChevronRight
                } else {
                    icon
                },
                14.,
            ))
        })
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
        let bubble = key == "chat" || key.starts_with("chat-");
        let style = bubble.then(|| {
            let style = chat::bubble_style(cx);
            if self.timeline.rows[ix]
                .entry(self.data())
                .is_some_and(|e| e.kind == "user")
            {
                let p = cx.ink();
                style
                    .with_foreground(p.accent.on_message)
                    .with_link(p.message_link(p.text.link))
                    .with_link_hover(p.message_link(p.text.link_hover))
            } else {
                style
            }
        });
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
    fn message(&self, item: Div, ix: usize, e: &Entry, text: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let kind = e.kind.as_str();
        let (name, color) = match kind {
            "peer" => ("Agent", p.status.info),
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
            .child(glyph(
                if kind == "peer" {
                    I::Orbit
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
                    .child(single_line(
                        &if kind == "peer" && e.data["source"]["personal"] == true {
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
                        },
                    )),
            )
            .child(label(clock(e.at), p.foreground.muted).flex_shrink_0());
        let head = if kind == "peer"
            && e.data["source"]["personal"] == true
            && let Some(source) = e.data["source"]["from"].as_str()
            && self.machines[0].data.tasks.iter().any(|t| {
                t.source == source
                    && e.data["source"]["message_id"] == t.id
                    && self.task_target(t) == Some(self.host)
                    && t.session == self.id
            })
            && self.machines[0]
                .data
                .sessions
                .iter()
                .any(|s| s.personal && s.id == source)
        {
            head.child(self.button(
                ("task-origin", ix),
                I::Undo2,
                "Source chat",
                Do::Select(0, source.to_owned()),
                cx,
            ))
        } else {
            head
        };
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
        let item = self.attachments(item.py_2().gap_1().child(head), e, cx);
        if kind == "summary" || kind == "partial" && e.data["blocks"].is_array() {
            item.child(self.markdown(ix, "body", text, cx))
                .child(actions)
        } else {
            let body = div()
                .min_w_0()
                .max_w_full()
                .overflow_hidden()
                .when(kind == "error", |d| d.text_color(p.status.error))
                .when(matches!(kind, "command" | "output"), |d| {
                    d.font_family(mono()).text_size(px(13.))
                })
                .child(if matches!(kind, "error" | "notice") {
                    diagnostic(text).into_any_element()
                } else {
                    text.to_owned().into_any_element()
                });
            item.child(body).child(actions)
        }
    }
}

fn activity_head(icon: I, action: &str, subject: &str, live: bool, open: bool, cx: &App) -> Div {
    let p = cx.ink();
    row()
        .min_w_0()
        .w_full()
        .h(px(30.))
        .flex_shrink_0()
        .gap(px(7.))
        .px_1()
        .rounded_md()
        .overflow_hidden()
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(if live {
            p.accent.text
        } else {
            p.foreground.secondary
        })
        .child(glyph(icon, 14.))
        .child(
            div()
                .max_w(px(174.))
                .flex_shrink_0()
                .truncate()
                .child(single_line(action)),
        )
        .when(!subject.is_empty(), |d| {
            d.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(if live {
                        p.accent.text
                    } else {
                        p.foreground.primary
                    })
                    .font_weight(FontWeight::MEDIUM)
                    .child(subject.to_owned()),
            )
        })
        .child(div().text_color(p.foreground.muted).child(glyph(
            if open {
                I::ChevronDown
            } else {
                I::ChevronRight
            },
            11.,
        )))
        .child(grow())
}

pub(super) fn tool_head(t: Tool<'_>, f: &activity::Fact, live: bool, open: bool, cx: &App) -> Div {
    let p = cx.ink();
    let (icon, action) = f.action(t.name);
    let action = if t.preparing && t.name.is_empty() {
        tr("Preparing…")
    } else {
        action
    };
    let meta = f.meta();
    activity_head(icon, action, f.label(), live, open, cx)
        .when(
            f.description.is_empty()
                && f.category == activity::Category::Command
                && f.command != Some(crate::shell_facts::Kind::Run),
            |d| d.font_family(mono()),
        )
        .when(!meta.is_empty(), |d| {
            d.child(label(meta, p.foreground.secondary).min_w_0().truncate())
        })
        .when_some(f.changes, |d, (add, remove)| {
            d.child(label(format!("+{add}"), p.diff.added).flex_shrink_0())
                .child(label(format!("−{remove}"), p.diff.removed).flex_shrink_0())
        })
}
