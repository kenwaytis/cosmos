use super::*;
use cosmos_agent::{GitVersion, Task};

fn delivery(task: &Task, version: &GitVersion) -> String {
    let mut parts = vec![tr("Delivery version").to_string()];
    if !version.branch.is_empty() {
        parts.push(single_line(&version.branch));
    }
    if !version.commit.is_empty() {
        let short = |v: &GitVersion| v.commit.chars().take(8).collect::<String>();
        parts.push(match task.base.as_ref() {
            Some(base) if !base.commit.is_empty() && base.commit != version.commit => {
                format!("{} → {}", short(base), short(version))
            }
            _ => short(version),
        });
    }
    if version.dirty {
        parts.push(tr("Uncommitted changes").into());
    }
    parts.join(" · ")
}

pub(super) fn memory_changes(e: &Entry) -> Option<&[Value]> {
    if e.kind != "notice" {
        return None;
    }
    let changes = e.data["memory_changes"].as_array()?;
    (!changes.is_empty()
        && changes
            .iter()
            .all(|c| c["path"].is_string() && c["diff"].is_string()))
    .then_some(changes)
}

pub(in crate::view) fn task_status(state: &str, p: &Ink) -> (&'static str, Hsla) {
    match state {
        "waiting" => ("Waiting for your answer", p.status.waiting),
        "running" => ("running", p.status.running),
        "queued" => ("Queued", p.status.info),
        "idle" => ("Execution ended", p.foreground.secondary),
        "failed" => ("Failed", p.status.error),
        "interrupted" => ("interrupted", p.status.warning),
        "stopped" => ("stopped", p.status.warning),
        "cancelled" => ("Cancelled", p.foreground.muted),
        "offline" => ("Offline", p.foreground.muted),
        _ => ("Result unknown", p.foreground.muted),
    }
}

impl Desk {
    // Navigation always comes from a local receipt and a known destination;
    // neither tool output nor a wake preview can supply a Host or session id.
    pub(super) fn delegation_event(
        &self,
        task: &Task,
        result: Option<(&str, &str)>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        let target = self.task_target(task);
        let id = format!("delegate-{}-{}", task.id, result.is_some());
        let event = if let Some(n) = target {
            click(id, Do::Select(n, task.session.clone()), cx)
                .hover(move |d| d.bg(p.interaction.hover))
        } else {
            row().id(id)
        };
        let (icon, color, prefix, description) = if let Some((state, text)) = result {
            let (status, color) = task_status(state, p);
            if state == "idle" {
                (I::CircleCheck, p.status.success, "", single_line(text))
            } else {
                (I::CircleAlert, color, tr(status), single_line(text))
            }
        } else {
            let (status, color) = if task.follow_up_blocked {
                ("Follow-up blocked", p.status.warning)
            } else if task.session.is_empty()
                || matches!(task.state.as_str(), "waiting" | "unknown" | "offline")
            {
                task_status(&task.state, p)
            } else {
                ("Started", p.foreground.secondary)
            };
            (
                I::GitBranch,
                color,
                tr(status),
                format!("{} · {}", leaf(&task.path), single_line(&task.host)),
            )
        };
        let tip = crate::view::task_dock::execution_tip(task);
        event
            .min_w_0()
            .max_w_full()
            .rounded_md()
            .gap_2()
            .h(px(26.))
            .text_size(px(13.))
            .text_color(p.foreground.secondary)
            .child(div().text_color(color).child(glyph(icon, 13.)))
            .when(!prefix.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(prefix.to_owned()),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.foreground.primary)
                    .child(session_title(&task.title)),
            )
            .child(div().min_w_0().truncate().child(description))
            .when(target.is_some(), |d| d.child(glyph(I::ChevronRight, 12.)))
            .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
    }

    pub(in crate::view) fn task_card(&self, task: &Task, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let target = self.task_target(task);
        let (state, color) = if task.follow_up_blocked {
            ("Follow-up blocked", p.status.warning)
        } else {
            task_status(&task.state, p)
        };
        let id = format!("task-{}", task.id);
        let card = if let Some(n) = target {
            click(id, Do::Select(n, task.session.clone()), cx)
                .hover(move |d| d.bg(p.interaction.hover))
        } else {
            row().id(id)
        };
        let heading = row()
            .w_full()
            .min_w_0()
            .gap_2()
            .child(dot(color))
            .child(label(tr(state), color).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(session_title(&task.title)),
            )
            .when(target.is_some(), |d| d.child(glyph(I::ChevronRight, 14.)));
        // Resolve display names on the receipt's Host only. The tooltip retains
        // the original binding and actual model reported at execution time.
        let model = target
            .and_then(|n| self.machines[n].data.catalog.metadata.get(&task.model))
            .filter(|c| c.profile)
            .map(|c| c.display.as_str())
            .or_else(|| task.model.strip_prefix(&format!("agent:{}/", task.agent)))
            .unwrap_or(&task.model);
        let executor = [task.agent.as_str(), model]
            .into_iter()
            .filter(|v| !v.is_empty())
            .map(single_line)
            .collect::<Vec<_>>()
            .join(" · ");
        let workspace = row()
            .w_full()
            .min_w_0()
            .gap_2()
            .text_color(p.foreground.secondary)
            .child(glyph(I::Folder, 13.))
            .child(
                label(
                    format!("{} · {}", single_line(&task.host), single_line(&task.path)),
                    p.foreground.secondary,
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
            .child(
                label(executor, p.foreground.secondary)
                    .max_w(relative(0.5))
                    .min_w_0()
                    .truncate(),
            );
        let tip = crate::view::task_dock::execution_tip(task);
        card.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
            .flex_col()
            .items_start()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .mt_1()
            .px_3()
            .py_2()
            .gap_1()
            .rounded_lg()
            .border_1()
            .border_color(if task.state == "waiting" {
                color
            } else {
                p.border.default
            })
            .bg(p.surface.elevated)
            .line_height(px(19.))
            .child(heading)
            .child(workspace)
            .when(!task.result.is_empty(), |d| {
                d.child(
                    label(
                        if task.follow_up_blocked {
                            tr("Automatic follow-up depth reached").into()
                        } else {
                            single_line(&task.result)
                        },
                        p.foreground.primary,
                    )
                    .w_full()
                    .truncate(),
                )
            })
            .when_some(task.delivery.as_ref(), |d, version| {
                d.child(
                    row()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .text_color(p.foreground.secondary)
                        .child(glyph(I::GitBranch, 13.))
                        .child(
                            label(
                                delivery(task, version),
                                if version.dirty {
                                    p.status.warning
                                } else {
                                    p.foreground.secondary
                                },
                            )
                            .min_w_0()
                            .truncate(),
                        ),
                )
            })
    }

    pub(super) fn memory_notice(
        &self,
        item: Div,
        ix: usize,
        changes: &[Value],
        cx: &Context<Self>,
    ) -> Div {
        let paths = changes
            .iter()
            .filter_map(|c| c["path"].as_str())
            .collect::<Vec<_>>()
            .join(", ");
        item.child(self.activity_row(
            ix,
            I::FilePen,
            title(tr("Memory changes"), &single_line(&paths)),
            Phase::Done,
            cx,
        ))
        .when(self.expanded(ix), |d| {
            let mut details = self.details(cx);
            for (index, change) in changes.iter().enumerate() {
                let path = change["path"].as_str().unwrap_or_default();
                let diff = change["diff"].as_str().unwrap_or_default();
                let undo = change["undo"].as_str().filter(|k| !k.is_empty());
                let header = row()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(
                        label(single_line(path), cx.ink().foreground.secondary)
                            .min_w_0()
                            .flex_1()
                            .truncate(),
                    )
                    .when_some(undo, |d, key| {
                        d.child(self.button(
                            format!("undo-memory-{ix}-{index}"),
                            I::Undo2,
                            "Undo",
                            Do::Call(Request::UndoMemory {
                                id: self.id.clone(),
                                key: key.to_owned(),
                            }),
                            cx,
                        ))
                    });
                details = details.child(header).child(self.tool_output(
                    ix,
                    "edit",
                    diff,
                    Phase::Done,
                    cx,
                ));
            }
            d.child(details)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, GitVersion, Task, Value, delivery, memory_changes};

    #[test]
    fn memory_actions_require_a_structured_notice() {
        let mut entry = Entry {
            kind: "assistant".into(),
            data: serde_json::json!({"memory_changes":[{"path":"memory.md", "diff":"+ test", "undo":"key"}]}),
            ..Default::default()
        };
        assert!(memory_changes(&entry).is_none());
        entry.kind = "notice".into();
        assert_eq!(memory_changes(&entry).unwrap()[0]["undo"], "key");
        entry.text = entry.data.to_string();
        entry.data = Value::Null;
        assert!(memory_changes(&entry).is_none());
    }

    #[test]
    fn delivery_distinguishes_git_changes_from_a_dirty_tree() {
        let mut v = GitVersion {
            commit: "111111112222".into(),
            branch: "main".into(),
            dirty: false,
        };
        let task = Task {
            base: Some(v.clone()),
            ..Default::default()
        };
        assert!(!delivery(&task, &v).contains('→'));
        v.commit = "222222223333".into();
        v.dirty = true;
        let line = delivery(&task, &v);
        assert!(line.contains("main · 11111111 → 22222222 · "));
        v.dirty = false;
        assert!(delivery(&task, &v).ends_with("22222222"));
    }
}
