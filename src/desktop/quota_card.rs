use super::*;
use chrono::{DateTime, Local};
use cosmos_agent::quota::{Status, View};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Card {
    host: Option<(usize, Host)>,
    view: Option<View>,
    busy: Option<&'static str>,
    error: Option<&'static str>,
    browser: Option<String>,
    task: Option<Task<()>>,
    pub(super) confirm: bool,
}
impl Card {
    pub(super) fn configure(&mut self, desk: &Desk) -> bool {
        if self.host.as_ref().is_none_or(|(i, _)| *i != desk.host) {
            *self = Self {
                host: Some((desk.host, desk.hosts[desk.host].clone())),
                ..Default::default()
            };
        }
        self.view.is_none() && self.busy.is_none() && self.error.is_none()
    }
    fn fresh_for(&self) -> Duration {
        self.view
            .as_ref()
            .filter(|v| self.error.is_none() && v.status == Status::Ready)
            .and_then(|v| v.reading.as_ref())
            .map_or(Duration::ZERO, |r| {
                r.fresh_for(Local::now().timestamp(), 300)
            })
    }
    pub(super) fn summary(&self, narrow: bool) -> String {
        if narrow {
            return String::new();
        }
        // The shortest reported window is the primary balance. The card keeps all windows.
        let Some(w) = self
            .view
            .as_ref()
            .and_then(|v| v.reading.as_ref())
            .and_then(|r| r.windows.iter().min_by_key(|w| w.seconds))
        else {
            return String::new();
        };
        let mut text = fmt::percent(Some(w.remaining));
        if self.fresh_for().is_zero() {
            text.push_str(" *");
        }
        text
    }
}
fn window_title(seconds: u64) -> String {
    match seconds {
        18000 => tr("5 hours").into(),
        604800 => tr("Weekly").into(),
        n if n.is_multiple_of(86400) => format!("{}d", n / 86400),
        n if n.is_multiple_of(3600) => format!("{}h", n / 3600),
        n if n.is_multiple_of(60) => format!("{}m", n / 60),
        n => format!("{n}s"),
    }
}
fn local_time(at: i64) -> Option<String> {
    DateTime::from_timestamp(at, 0)
        .map(|t| t.with_timezone(&Local).format("%m/%d %H:%M").to_string())
}
impl Bar {
    pub(super) fn request_quota(&mut self, op: &'static str, cx: &mut Context<Self>) {
        let card = &mut self.quota;
        if card.busy.is_some() {
            return;
        }
        let Some((_, host)) = &card.host else {
            return;
        };
        card.busy = Some(op);
        card.confirm = false;
        let rx = login::quota(host.clone(), op);
        cx.notify();
        // Dropping this task on cancel or Host switch closes the OAuth listener.
        card.task = Some(cx.spawn(async move |this, cx| {
            let mut fresh = Duration::ZERO;
            while let Ok(event) = rx.recv().await {
                if this
                    .update(cx, |bar, cx| {
                        let card = &mut bar.quota;
                        match event {
                            login::Event::Browser(url) => {
                                cx.open_url(&url);
                                card.browser = Some(url);
                            }
                            login::Event::Finished(result) => {
                                card.busy = None;
                                card.browser = None;
                                match result {
                                    Ok(view) => {
                                        card.view = Some(view);
                                        card.error = None;
                                    }
                                    Err(_) => {
                                        card.error = Some(if op == "login" {
                                            "Quota authorization failed. Check port 1455 and retry."
                                        } else {
                                            "Quota unavailable. Try again later."
                                        })
                                    }
                                }
                            }
                        }
                        fresh = card.fresh_for();
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            // Invalidate the label even if an idle session receives no metric updates.
            if !fresh.is_zero() {
                cx.background_executor().timer(fresh).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        }));
    }
    pub(super) fn quota_card(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let card = &self.quota;
        let status = card.view.as_ref().map(|v| v.status);
        let reading = card.view.as_ref().and_then(|v| v.reading.as_ref());
        let connected = status.is_some_and(|s| s != Status::Disconnected);
        let action = |op: &'static str, icon: I, title: &'static str| {
            let browser = card.browser.clone();
            row()
                .id(op)
                .gap_1()
                .rounded_md()
                .px_1()
                .py_1()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(p.foreground.secondary)
                .hover(|d| d.bg(p.interaction.hover).text_color(p.foreground.primary))
                .active(|d| d.bg(p.interaction.pressed))
                .child(glyph(icon, 14.))
                .child(tr(title))
                .on_click(cx.listener(move |bar, _, _, cx| {
                    cx.stop_propagation();
                    match op {
                        "cancel" => {
                            if bar.quota.busy == Some("login") {
                                bar.quota.task = None;
                            }
                            bar.quota.busy = None;
                            bar.quota.browser = None;
                            bar.quota.confirm = false;
                            cx.notify();
                        }
                        "confirm" => {
                            bar.quota.confirm = true;
                            cx.notify();
                        }
                        "usage" => cx.open_url("https://chatgpt.com/settings/usage"),
                        "browser" => {
                            if let Some(url) = &browser {
                                cx.open_url(url)
                            }
                        }
                        _ => bar.request_quota(op, cx),
                    }
                }))
        };
        let mut header = row()
            .gap_2()
            .child(div().text_color(p.accent.text).child(glyph(I::Layers, 16.)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("ChatGPT"))
            .child(label(tr("Subscription quota"), p.foreground.secondary))
            .child(grow());
        if card.busy.is_none() && status != Some(Status::Disconnected) {
            header = header.child(action("refresh", I::RefreshCw, "Refresh"));
        }
        let mut body = col().gap_3().child(header);
        if let Some(r) = reading {
            for w in &r.windows {
                let color = if w.remaining <= 0. {
                    p.status.error
                } else if w.remaining <= 15. {
                    p.status.warning
                } else {
                    p.accent.fill
                };
                let mut section = col()
                    .gap_1()
                    .child(
                        row()
                            .child(window_title(w.seconds))
                            .child(grow())
                            .child(label(tr("Remaining"), p.foreground.secondary).mr_1())
                            .child(
                                number(fmt::percent(Some(w.remaining)))
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(
                        row()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .overflow_hidden()
                            .bg(p.border.default)
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(relative((w.remaining / 100.).clamp(0., 1.) as f32))
                                    .bg(color),
                            ),
                    );
                if let Some(t) = w.reset_at.and_then(local_time) {
                    section =
                        section.child(label(format!("{}  {t}", tr("Resets")), p.foreground.muted));
                }
                body = body.child(section);
            }
            if card.fresh_for().is_zero() {
                body = body.child(label(tr("May be outdated"), p.status.warning));
            }
        }
        if let Some(op) = card.busy {
            body = body.child(label(
                tr(if op == "login" {
                    "Waiting for browser…"
                } else {
                    "Refreshing…"
                }),
                p.foreground.secondary,
            ));
            if card.browser.is_some() {
                body = body.child(
                    row()
                        .child(action("browser", I::Globe, "Open authorization page"))
                        .child(grow())
                        .child(action("cancel", I::X, "Cancel")),
                );
            }
        } else {
            let error = card.error.or(match status {
                Some(Status::Reauthorize) => Some("Sign in with OpenAI again"),
                Some(Status::Throttled) => Some("Too many requests. Try again later."),
                Some(Status::Unavailable) => Some("Quota unavailable. Try again later."),
                _ => None,
            });
            if let Some(message) = error {
                body = body.child(label(tr(message), p.status.warning));
            }
            if matches!(status, Some(Status::Disconnected | Status::Reauthorize)) {
                let hint = tr(
                    "Authorize separately on this host. Choose the same ChatGPT account and workspace you use for chat.",
                );
                body = body.child(label(hint, p.foreground.secondary)).child(
                    action("login", I::UserRound, "Authorize quota access")
                        .justify_center()
                        .bg(p.accent.subtle)
                        .text_color(p.accent.text),
                );
            }
        }
        if card.confirm {
            return body
                .child(label(
                    tr("Remove quota access on this host? Chat sign-in won’t change."),
                    p.foreground.secondary,
                ))
                .child(
                    row()
                        .child(action("cancel", I::X, "Cancel"))
                        .child(grow())
                        .child(
                            action("disconnect", I::Unplug, "Disconnect quota")
                                .text_color(p.status.error),
                        ),
                );
        }
        let footer = row()
            .border_t_1()
            .border_color(p.border.default)
            .pt_2()
            .child(action("usage", I::Globe, "Usage & limits"))
            .child(grow())
            .when(connected && card.busy.is_none(), |d| {
                d.child(action("confirm", I::Unplug, "Disconnect quota"))
            });
        body.child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::{Card, Local, Status, View, window_title};
    use cosmos_agent::quota::{Reading, Window};

    #[test]
    fn quota_summary_follows_reported_windows_and_staleness() {
        let mut card = Card {
            view: Some(View {
                status: Status::Ready,
                reading: Some(Reading {
                    observed: Local::now().timestamp(),
                    windows: vec![Window {
                        seconds: 604800,
                        remaining: 72.5,
                        reset_at: None,
                    }],
                }),
            }),
            ..Default::default()
        };
        assert_eq!(card.summary(false), "72.5%");
        assert!(card.summary(true).is_empty());
        let view = card.view.as_mut().unwrap();
        view.reading.as_mut().unwrap().windows.insert(
            0,
            Window {
                seconds: 18000,
                remaining: 0.,
                reset_at: None,
            },
        );
        view.status = Status::Unavailable;
        assert_eq!(card.summary(false), "0% *");
        assert_eq!(window_title(5400), "90m");
    }
}
