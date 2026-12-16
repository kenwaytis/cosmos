use super::*;
use chrono::{DateTime, Local, NaiveDate};
use cosmos_agent::transport::Client;
use std::time::Duration;

// Independent, read-only IPC: slow history scans never occupy the active
// conversation's pump, and project results never enter the panel cache.
#[derive(Default)]
pub(super) struct History {
    search: Option<Task<()>>,
    hits: HashMap<String, String>,
    previews: HashMap<String, (i64, Option<String>)>,
    loading: bool,
}
fn snippets(ids: &HashSet<String>, hits: Vec<(String, Entry)>) -> HashMap<String, String> {
    let mut result = HashMap::new();
    for (id, e) in hits {
        if ids.contains(&id)
            && (matches!(e.kind.as_str(), "user" | "assistant") || e.data["chat_ordinal"].is_u64())
        {
            result
                .entry(id)
                .or_insert_with(|| timeline::single_line(&e.text));
        }
    }
    result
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
fn message(e: &Entry) -> Option<String> {
    if matches!(e.kind.as_str(), "assistant" | "user") && !e.text.trim().is_empty() {
        Some(timeline::single_line(&e.text))
    } else {
        cosmos_agent::chat_messages(e)?
            .last()
            .map(|s| timeline::single_line(s))
    }
}
fn matches_chat(query: &str, title: &str, preview: &str) -> bool {
    query.is_empty()
        || title.to_lowercase().contains(query)
        || preview.to_lowercase().contains(query)
}
impl Desk {
    pub(super) fn search_chats(&mut self, cx: &mut Context<Self>) {
        let history = &mut self.pa_panel.history;
        history.hits.clear();
        history.search = None;
        let query = self.pa_panel.query.read(cx).value().trim().to_owned();
        if query.is_empty() || !self.machines[0].online || !self.hosts[0].ssh.is_empty() {
            return;
        }
        let ids = self.machines[0]
            .data
            .sessions
            .iter()
            .filter(|s| s.personal)
            .map(|s| s.id.clone())
            .collect::<HashSet<_>>();
        if ids.is_empty() {
            return;
        }
        let runtime = self.pool.runtime.handle().clone();
        let host = self.hosts[0].clone();
        history.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let job = runtime.spawn(async move {
                let mut client = Client::connect(&host).await?;
                let reply = client.call(Request::Search { query }).await?;
                Ok::<_, anyhow::Error>(snippets(&ids, reply.hits))
            });
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                let history = &mut desk.pa_panel.history;
                if let Ok(Ok(hits)) = result {
                    history.hits = hits;
                }
                history.search = None;
                cx.notify();
            });
        }));
    }
    fn preview_chats(&mut self, heads: Vec<(String, i64)>, cx: &mut Context<Self>) {
        if self.pa_panel.history.loading
            || !self.personal()
            || !self.machines[0].online
            || !self.hosts[0].ssh.is_empty()
        {
            return;
        }
        self.pa_panel.history.loading = true;
        let host = self.hosts[0].clone();
        let job = self.pool.runtime.spawn(async move {
            let mut previews = HashMap::new();
            let mut client = Client::connect(&host).await.ok();
            for (id, node) in heads {
                let text = if let Some(client) = &mut client {
                    client
                        .call(Request::Preview {
                            id: id.clone(),
                            node,
                        })
                        .await
                        .ok()
                        .filter(|r| r.head == node)
                        .and_then(|r| message(&r.preview?))
                } else {
                    None
                };
                previews.insert(id, (node, text));
            }
            previews
        });
        cx.spawn(async move |this, cx| {
            let previews = job.await.unwrap_or_default();
            let _ = this.update(cx, |desk, cx| {
                let history = &mut desk.pa_panel.history;
                history.loading = false;
                history.previews.extend(previews);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn chat_threads(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let p = cx.ink();
        let panel = &self.pa_panel;
        let query = panel.query.read(cx).value().trim().to_lowercase();
        let tools = row()
            .gap_2()
            .mt(px(20.))
            .mb(px(16.))
            .child(
                row()
                    .min_w_0()
                    .flex_1()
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
            .child(
                self.button("pa-new", I::SquarePen, "", PA(Action::New), cx)
                    .size(px(34.))
                    .border_1()
                    .border_color(p.border.default)
                    .rounded(px(10.))
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new(tr("New chat")).build(w, cx)
                    }),
            );
        let mut body = col().child(tools);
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
        // Bound speculative reads even for profiles with thousands of chats.
        if !panel.history.loading && self.machines[0].online && query.is_empty() {
            let heads = sessions
                .iter()
                .filter(|s| s.head > 0 && s.id != self.data().id && s.state != "running")
                .take(32)
                .filter(|s| {
                    panel
                        .history
                        .previews
                        .get(&s.id)
                        .is_none_or(|(head, _)| *head != s.head)
                })
                .map(|s| (s.id.clone(), s.head))
                .collect::<Vec<_>>();
            if !heads.is_empty() {
                let desk = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = desk.update(cx, |d, cx| d.preview_chats(heads, cx));
                });
            }
        }
        let p = cx.ink();
        let mut previous = "";
        let mut any = false;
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
            let preview = panel
                .history
                .hits
                .get(&s.id)
                .cloned()
                .or_else(|| {
                    draft
                        .map(|d| d.text.as_str())
                        .or_else(|| self.drafts.get(&(0, s.id.clone())).map(String::as_str))
                        .filter(|v| !v.trim().is_empty())
                        .map(timeline::single_line)
                })
                .or_else(|| {
                    (s.id == self.data().id)
                        .then(|| self.data().entries.iter().rev().find_map(message))
                        .flatten()
                })
                .or_else(|| {
                    panel
                        .history
                        .previews
                        .get(&s.id)
                        .filter(|(head, _)| *head == s.head)
                        .and_then(|(_, text)| text.clone())
                })
                .unwrap_or_else(|| {
                    if main && draft.is_some() && self.welcome() {
                        tr("Hi, I'm {name}.").replace("{name}", &self.identity.name)
                    } else if draft.is_some() {
                        tr("No messages yet").to_owned()
                    } else if main && s.title != "New session" {
                        session_title(&s.title)
                    } else {
                        tr(status.title()).to_owned()
                    }
                });
            if !panel.history.hits.contains_key(&s.id) && !matches_chat(&query, &title, &preview) {
                continue;
            }
            any = true;
            let (heading, time) = group(s.updated, today);
            if !main && query.is_empty() && previous != heading {
                body = body.child(header(heading, p));
                previous = heading;
            }
            let selected = self.id == s.id;
            let actions = (!main || draft.is_none()) && self.machines[0].online;
            let opened = actions && panel.actions.as_ref() == Some(&s.id);
            let menu_id = s.id.clone();
            let item = click(
                format!("pa-thread-{}", s.id),
                if selected {
                    Do::Open(Menu::Closed)
                } else {
                    Do::Select(0, s.id.clone())
                },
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
                        .when(draft.is_none(), |d| {
                            d.child(
                                self.button(
                                    "pa-tree",
                                    I::GitFork,
                                    "Conversation Tree",
                                    PA(Action::Tree(s.id.clone())),
                                    cx,
                                )
                                .justify_start(),
                            )
                        })
                        .when(!main, |d| {
                            d.child(
                                self.button(
                                    "pa-pin",
                                    I::Pin,
                                    "Set as main chat",
                                    PA(Action::Main(s.id.clone())),
                                    cx,
                                )
                                .justify_start(),
                            )
                        })
                        .when(!main, |d| {
                            d.child(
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
                            )
                        }),
                )
            }
        }
        body.when(!any, |d| {
            d.child(hint(
                if panel.history.search.is_some() {
                    "Loading…"
                } else {
                    "No matching chats"
                },
                p,
            ))
        })
    }
    pub(super) fn personal_activity(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let data = &self.machines[0].data;
        let sources = data
            .sessions
            .iter()
            .filter(|s| s.personal)
            .map(|s| &s.id)
            .collect::<HashSet<_>>();
        let indices = data
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| sources.contains(&t.source))
            .map(|(i, _)| i)
            .collect();
        let mut tasks = task_dock::group_sessions(&data.tasks, indices);
        tasks.sort_by_key(|slot| {
            std::cmp::Reverse(data.tasks[*slot.receipts.last().unwrap()].started)
        });
        let mut body = col();
        if tasks.is_empty() {
            return body.child(hint("No project activity yet", p));
        }
        let mut previous = "";
        let today = Local::now().date_naive();
        for slot in tasks {
            let task = &data.tasks[slot.index];
            let key = &data.tasks[slot.receipts[0]].id;
            let show = self.pa_panel.deliveries.as_ref() == Some(key);
            let (heading, time) = group(data.tasks[*slot.receipts.last().unwrap()].started, today);
            if previous != heading {
                body = body.child(header(heading, p));
                previous = heading;
            }
            let target = self.task_target(task);
            let (state, icon, color) = match task.state.as_str() {
                "waiting" => (
                    "Waiting for your answer",
                    I::CircleQuestionMark,
                    p.status.waiting,
                ),
                "running" => ("running", I::LoaderCircle, p.status.running),
                "queued" => ("Queued", I::Clock, p.status.info),
                "idle" => ("Completed", I::CircleCheck, p.accent.text),
                "failed" => ("Failed", I::CircleX, p.status.error),
                "interrupted" => ("interrupted", I::TriangleAlert, p.status.warning),
                "stopped" => ("stopped", I::Square, p.status.warning),
                "cancelled" => ("Cancelled", I::Square, p.foreground.muted),
                "offline" => ("Offline", I::Unplug, p.foreground.muted),
                _ => ("Result unknown", I::CircleQuestionMark, p.foreground.muted),
            };
            body = body.child(
                row()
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
                            .when(!task.result.is_empty(), |d| {
                                d.child(label(
                                    timeline::single_line(&clip(&task.result, 400)),
                                    p.foreground.muted,
                                ))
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
                    ),
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Local, group, matches_chat, message};
    #[test]
    fn search_includes_only_personal_messages_and_committed_chat_snippets() {
        let hit = |id: &str, kind: &str, text: &str| {
            (
                id.to_owned(),
                Entry {
                    kind: kind.into(),
                    text: text.into(),
                    ..Default::default()
                },
            )
        };
        let mut batch = hit("a", "tool", "delivered");
        batch.1.data = serde_json::json!({"chat_ordinal":0});
        let result = super::snippets(
            &["a".to_owned(), "b".to_owned()].into(),
            vec![
                hit("project", "user", "out of scope"),
                hit("a", "tool", "hidden"),
                batch,
                hit("b", "assistant", "newest"),
                hit("b", "user", "older"),
            ],
        );
        assert_eq!(result.len(), 2);
        assert_eq!(result["a"], "delivered");
        assert_eq!(result["b"], "newest");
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
    #[test]
    fn previews_exclude_internal_calls_and_support_multilingual_search() {
        let mut e = Entry {
            kind: "call".into(),
            text: "hidden".into(),
            ..Default::default()
        };
        assert!(message(&e).is_none());
        e.kind = "assistant".into();
        e.text = "Hello\n世界".into();
        assert!(matches_chat("hello 世界", "", &message(&e).unwrap()));
        assert!(matches_chat("工作", "工作进度", ""));
    }
}
