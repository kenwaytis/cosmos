use super::*;

fn failure(w: &Work, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let Some((job, msg)) = &w.error else {
        return small(tr("Loading…"), p);
    };
    let text = if *job == Job::Inspect && w.view.is_some() {
        tr("Update unavailable. Showing the last data.").to_owned()
    } else {
        msg.clone()
    };
    row()
        .justify_between()
        .gap_2()
        .child(small(text, p).text_color(p.status.error).flex_1().min_w_0())
        .child(link("work-retry", "Retry", Edit::Load, cx))
}
fn timestamp(ms: i64) -> String {
    let Some(t) = chrono::DateTime::from_timestamp_millis(ms) else {
        return "—".into();
    };
    let t = t.with_timezone(&chrono::Local);
    if t.date_naive() == chrono::Local::now().date_naive() {
        format!("{} {}", tr("Today"), clock(ms))
    } else {
        t.format("%Y-%m-%d %H:%M").to_string()
    }
}
fn breakdown(data: &SnapshotUsage, p: &Ink) -> Div {
    let colors = [
        p.data.system,
        p.accent.fill,
        p.data.other,
        p.data.messages,
        p.data.tools,
    ];
    let names = [
        "System instructions and tools",
        "Long-term memory",
        "History summary",
        "Recent conversation",
        "Tool results",
    ];
    let mut rows = col().gap_1();
    let mut bar = row()
        .my(px(9.))
        .h(px(8.))
        .rounded_full()
        .overflow_hidden()
        .bg(p.surface.subtle);
    for (i, part) in data.parts.iter().enumerate() {
        if let Some(n) = part
            && *n > 0
            && data.used > 0
        {
            bar = bar.child(
                div()
                    .h_full()
                    .w(relative((*n as f32 / data.used as f32).min(1.)))
                    .bg(colors[i]),
            );
        }
        rows = rows.child(
            row()
                .gap(px(6.))
                .child(div().size(px(9.)).rounded(px(3.)).bg(colors[i]))
                .child(small(tr(names[i]), p).flex_1())
                .child(small(part.map_or_else(|| "—".into(), num), p)),
        );
    }
    col().child(bar).child(rows)
}
fn status(w: &Work, data: &SnapshotUsage, s: &Policy, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let window = data.window.filter(|&n| n > 0);
    let last = data.last.as_ref();
    let stale = matches!(w.error, Some((Job::Inspect, _)));
    let mut panel = card(p)
        .mt_0()
        .py(px(16.))
        .mb(px(22.))
        .child(
            row()
                .justify_between()
                .child(title("Current conversation", p))
                .child(small(
                    format!(
                        "{} {}",
                        tr(if stale { "Last updated" } else { "Updated" }),
                        clock(data.at)
                    ),
                    p,
                )),
        )
        .child(
            small(
                tr("Context is what Cosmos can directly reference when replying."),
                p,
            )
            .mt(px(4.)),
        )
        .child(
            row()
                .gap_1()
                .items_baseline()
                .mt(px(11.))
                .child(
                    label(
                        format!(
                            "{}{}",
                            if data.estimated { "≈ " } else { "" },
                            num(data.used)
                        ),
                        p.foreground.primary,
                    )
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(25.))
                    .line_height(px(38.)),
                )
                .child(small(
                    format!(
                        "{}Tokens",
                        window.map_or_else(String::new, |n| format!("/ {} ", num(n)))
                    ),
                    p,
                )),
        );
    let fraction = if let Some(n) = window {
        let ratio = data.used as f32 / n as f32;
        let color = if ratio > 0.9 {
            p.status.error
        } else if ratio > 0.75 {
            p.status.warning
        } else {
            p.accent.fill
        };
        panel = panel.child(
            div()
                .h(px(8.))
                .my(px(9.))
                .relative()
                .rounded_full()
                .bg(p.surface.subtle)
                .child(
                    div()
                        .w(relative(ratio.min(1.)))
                        .h_full()
                        .rounded_full()
                        .bg(color),
                )
                .when(s.auto, |bar| {
                    bar.child(
                        div()
                            .absolute()
                            .top(px(-4.))
                            .left(relative(w.drag.unwrap_or(s.soft_percent) as f32 / 100.))
                            .w(px(2.))
                            .h(px(15.))
                            .rounded_full()
                            .bg(p.accent.text),
                    )
                }),
        );
        tr("{p} of model window").replace("{p}", &percent(data.used, n))
    } else {
        panel = panel.child(small(tr("Model window size unknown"), p).my(px(4.)));
        tr("Latest request").into()
    };
    panel = panel
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap_1()
                .child(small(fraction, p))
                .child(small(
                    format!(
                        "{}   {}",
                        tr("Last organized"),
                        last.map_or_else(|| "—".into(), |l| timestamp(l.at))
                    ),
                    p,
                )),
        )
        .child(div().h(px(1.)).my(px(12.)).mx(px(5.)).bg(p.border.default));
    if matches!(
        w.error,
        Some((Job::Inspect | Job::Reset | Job::Configure, _))
    ) {
        panel = panel.child(failure(w, cx));
    } else {
        let msg = if w.busy == Some(Job::Organize) {
            tr("Organizing context…").into()
        } else if w.error.is_some() {
            tr("Organization failed. The previous context was kept.").into()
        } else if let Some(l) = last {
            tr("Input at last organization: {a} → {b} Tokens.")
                .replace("{a}", &l.before.map_or_else(|| "—".into(), num))
                .replace("{b}", &l.after.map_or_else(|| "—".into(), num))
        } else {
            tr("No organization yet.").into()
        };
        panel = panel.child(small(msg, p));
    }
    panel
        .child(
            click("context-parts", op(Edit::Reports), cx)
                .mt(px(8.))
                .gap_2()
                .text_color(p.foreground.secondary)
                .text_size(px(13.))
                .line_height(px(20.))
                .child(glyph(
                    if w.details {
                        I::ChevronDown
                    } else {
                        I::ChevronRight
                    },
                    14.,
                ))
                .child(tr("Context breakdown · estimated")),
        )
        .when(w.details, |s| s.child(breakdown(data, p)))
}
fn automatic(w: &Work, s: &Policy, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let threshold = w.drag.unwrap_or(s.soft_percent);
    let help = if s.auto {
        "Organize older turns while idle without interrupting conversation or deleting history."
    } else {
        "Automatic organization is off. Necessary organization still runs near the window limit so the conversation can continue."
    };
    let mut body = card(p).mb(px(22.)).child(
        line(true, p)
            .child(description("Automatically organize context", help, p))
            .child(switch(
                "work-auto",
                s.auto,
                Edit::Change(Policy {
                    auto: !s.auto,
                    ..s.clone()
                }),
                cx,
            )),
    );
    if s.auto {
        let value = label(format!("{threshold}%"), p.foreground.primary)
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD);
        let label = row()
            .justify_between()
            .child(subtitle("Automatic threshold", p))
            .child(value);
        let hint = tr("At {n}%, wait for the conversation to be idle before organizing.")
            .replace("{n}", &threshold.to_string());
        let threshold = col()
            .w_full()
            .child(label)
            .child(slider(threshold, cx))
            .child(small(hint, p).mt(px(4.)));
        let help = "Runs once per idle period. No new conversation means no repeat.";
        let idle = picker(Field::Idle, option_text(Field::Idle, s.idle_minutes), cx);
        body = body.child(line(false, p).child(threshold)).child(
            line(false, p)
                .child(description("Idle time", help, p))
                .child(idle),
        );
    }
    let help =
        "Keep the latest turns verbatim. Auto adapts to conversation length and available space.";
    let recent = picker(
        Field::Recent,
        option_text(Field::Recent, s.recent_turns),
        cx,
    );
    body.child(
        line(false, p)
            .child(description("Keep recent turns", help, p))
            .child(recent),
    )
}
fn manual(w: &Work, available: bool, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let mut organize = description(
        "Organize context",
        "Summarize older turns and keep chat history.",
        p,
    );
    let name = if w.busy == Some(Job::Organize) {
        "Organizing…"
    } else if let Some((Job::Organize, error)) = &w.error {
        organize = organize
            .child(small(format!("{}: {error}", tr("Failed")), p).text_color(p.status.error));
        "Retry"
    } else if w.completed {
        "✓ Organized"
    } else {
        "Organize now"
    };
    // Reserve the feedback line while idle and while a request is in flight.
    if !matches!(w.error, Some((Job::Organize, _))) {
        organize = organize.child(
            small(w.result.clone(), p)
                .min_h(px(20.))
                .text_color(p.status.success),
        );
    }
    card(p)
        .child(
            line(true, p).child(organize).child(
                command("work-organize", name, Edit::Organize, cx)
                    .when(!available || w.locked(), |s| {
                        s.opacity(0.45).cursor_default()
                    }),
            ),
        )
        .child(
            line(false, p)
                .child(description(
                    "Reset context",
                    "Start fresh while keeping chat history and long-term memory.",
                    p,
                ))
                .child(
                    command("work-reset", "Reset…", Edit::Open(FormKind::Reset), cx)
                        .text_color(p.status.error)
                        .when(!available || w.locked(), |s| {
                            s.opacity(0.45).cursor_default()
                        }),
                ),
        )
}
impl Desk {
    pub(crate) fn context_view(&self, cx: &Context<Self>) -> Div {
        let w = &self.pa_panel.memory.work;
        let p = cx.ink();
        let Some(v) = w.view.as_ref().filter(|_| w.owner == self.identity.main_id) else {
            return failure(w, cx);
        };
        // A reserved main ID has settings before its first message. There is no
        // model projection yet; do not present an empty conversation as 0%.
        let panel = if let Some(data) = v.context.as_ref().filter(|_| v.cell) {
            status(w, data, &v.book.policy, cx)
        } else {
            let available = self.machines[0]
                .data
                .sessions
                .iter()
                .any(|s| s.id == w.owner);
            let text = if available {
                "Cell only. External agents manage their own prompts, caches and retention."
            } else {
                "Context usage will appear after the first message."
            };
            card(p)
                .mt_0()
                .py(px(16.))
                .mb(px(22.))
                .child(title("Current conversation", p))
                .child(small(tr(text), p).mt(px(4.)))
                .when(w.error.is_some(), |s| s.child(failure(w, cx)))
        };
        col()
            .min_w_0()
            .flex_shrink_0()
            .text_color(p.foreground.primary)
            .child(panel)
            .child(title("Automatic organization", p))
            .child(automatic(w, &v.book.policy, cx).when(w.locked(), |s| s.opacity(0.65)))
            .child(title("Manual actions", p))
            .child(manual(w, v.cell, cx))
    }
    pub(crate) fn memory_preferences(&self, cx: &Context<Self>) -> Div {
        let w = &self.pa_panel.memory.work;
        let p = cx.ink();
        let body = col()
            .min_w_0()
            .flex_shrink_0()
            .child(title("Memory preferences", p));
        let Some(v) = w.view.as_ref().filter(|_| w.owner == self.identity.main_id) else {
            return body.child(
                card(p)
                    .min_h(px(107.))
                    .justify_center()
                    .child(failure(w, cx)),
            );
        };
        let s = &v.book.policy;
        let open = Edit::Open(FormKind::Memory);
        let change = if s.enabled {
            Edit::Change(Policy {
                enabled: false,
                ..s.clone()
            })
        } else {
            open.clone()
        };
        let mut slot = row().gap(px(7.)).min_h(px(24.));
        if s.enabled {
            let model = v
                .routes
                .iter()
                .find(|r| r.key == s.route)
                .map_or(tr("Model unavailable"), |r| {
                    r.label.split(" · ").next().unwrap_or_default()
                });
            slot = slot
                .child(
                    small(
                        format!(
                            "{} · {}",
                            model,
                            option_text(Field::Frequency, s.interval_minutes)
                        ),
                        p,
                    )
                    .truncate(),
                )
                .child(
                    link("work-settings", "Settings", open, cx).child(glyph(I::ChevronRight, 13.)),
                );
        } else {
            slot = slot.child(small(
                tr("When off, you can still say “Please remember this.”"),
                p,
            ));
        }
        let help = "Save only lasting preferences, environment, lessons and clearly scoped project facts. Most turns need no memory.";
        let heading = row()
            .gap_2()
            .text_color(p.accent.text)
            .text_size(px(17.))
            .child("✧")
            .child(subtitle("Active memory", p));
        let info = col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(heading)
            .child(small(tr(help), p))
            .when(s.enabled && !v.book.review_paths.is_empty(), |d| {
                d.child(small(
                    format!(
                        "{}: {}",
                        tr("Review suggested"),
                        v.book
                            .review_paths
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    p,
                ))
            })
            .child(slot);
        body.child(
            card(p)
                .child(
                    line(true, p).py(px(16.)).child(info).child(
                        switch("work-enable", s.enabled, change, cx)
                            .when(w.locked(), |s| s.opacity(0.5)),
                    ),
                )
                .when(
                    matches!(w.error, Some((Job::Inspect | Job::Configure, _))),
                    |s| s.child(failure(w, cx).pb_2()),
                ),
        )
    }
}
