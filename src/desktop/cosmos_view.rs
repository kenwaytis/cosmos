//! The personal surface shares the native editor and list, not the project toolbar.
use super::*;
use crate::blobatar::{self, State};

impl Desk {
    pub(super) fn cosmos_avatar(&self, size: f32, cx: &Context<Self>) -> AnyElement {
        let s = self.current();
        let state = if !self.machines[0].online {
            State::Disconnected
        } else if self.question().is_some() {
            State::Waiting
        } else if s.is_some_and(|s| s.state == "running") {
            if self.data().live.tools.is_empty() {
                State::Thinking
            } else {
                State::Working
            }
        } else if s.is_some_and(|s| matches!(s.state.as_str(), "failed" | "interrupted")) {
            State::Error
        } else if self
            .completed_at
            .as_ref()
            .is_some_and(|(id, t)| id == &self.id && t.elapsed().as_millis() < 800)
        {
            State::Completed
        } else {
            State::Idle
        };
        blobatar::avatar(
            &self.identity.seed,
            self.identity.preset as u8,
            size,
            state,
            self.identity.motion,
            cx,
        )
        .into_any_element()
    }
    pub(super) fn cosmos_brand(&self, cx: &Context<Self>) -> Stateful<Div> {
        let machine = &self.machines[0];
        let (unread, newest) = contact(&machine.data.contact, &self.prefs.seen);
        let state = if !machine.online {
            State::Disconnected
        } else if machine
            .data
            .sessions
            .iter()
            .any(|s| s.personal && s.state == "running")
        {
            State::Working
        } else {
            State::Idle
        };
        let face = blobatar::avatar(
            &self.identity.seed,
            self.identity.preset as u8,
            36.,
            state,
            self.identity.motion,
            cx,
        )
        .into_any_element();
        let p = cx.ink();
        // Unread is a separate target. A report in a different conversation must
        // never redirect the main Back button away from the user's draft.
        click("cosmos-brand", Do::Home, cx)
            .min_w_0()
            .gap_1()
            .rounded_lg()
            .px_1()
            .h(px(42.))
            .bg(p.surface.elevated)
            .border_1()
            .border_color(p.border.default)
            .text_color(p.foreground.primary)
            .hover(|d| d.bg(p.interaction.hover))
            .child(face)
            .child(
                grow()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Back to Cosmos")),
            )
            .when_some(newest, |d, m| {
                let tip = format!(
                    "{} · {}",
                    tr("Unread conversations"),
                    crate::timeline::single_line(&m.text)
                );
                d.child(
                    click("cosmos-unread", Do::Select(0, m.session.clone()), cx)
                        .rounded_full()
                        .flex_shrink_0()
                        .min_w(px(22.))
                        .h(px(22.))
                        .px_1()
                        .justify_center()
                        .bg(p.accent.fill)
                        .text_color(p.accent.on_fill)
                        .text_size(px(12.))
                        .child(unread.to_string())
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                        }),
                )
            })
    }
    pub(super) fn workbench_button(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let avatar = self.cosmos_avatar(32., cx);
        let waiting = self.waiting_count();
        let p = cx.ink();
        let floating = || {
            row()
                .h(px(36.))
                .p(px(2.))
                .rounded_full()
                .bg(p.surface.elevated)
                .border_1()
                .border_color(p.border.default.alpha(0.55))
                .shadow_md()
                .occlude()
        };
        let limit = task_dock::switcher_width(width);
        let tip = format!(
            "{} · {}",
            tr("Open workbench"),
            if cfg!(target_os = "macos") {
                "⌘ B"
            } else {
                "Ctrl+B"
            }
        );
        floating().h(px(46.)).max_w(limit).child(
            click("workbench", Do::Open(Menu::Workbench), cx)
                .min_w_0()
                .h_full()
                .px_2()
                .gap_1()
                .rounded_full()
                .hover(|d| d.bg(p.interaction.hover))
                .child(avatar)
                .when(waiting == 0 || limit >= px(165.), |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.identity.name.clone()),
                    )
                })
                .child(glyph(I::ChevronDown, 14.))
                .when(waiting > 0, |d| {
                    let text = if limit >= px(245.) {
                        format!("{} {waiting}", tr("Pending review"))
                    } else {
                        waiting.to_string()
                    };
                    d.child(
                        label(text, p.status.warning)
                            .flex_shrink_0()
                            .rounded_full()
                            .px_2()
                            .bg(p.status.warning.alpha(0.12)),
                    )
                })
                .when(self.menu == Menu::Closed, |d| {
                    d.tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    })
                }),
        )
    }
    pub(super) fn chat_header(
        &self,
        s: &Session,
        face: Option<AnyElement>,
        width: Pixels,
        title_width: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let p = cx.ink();
        let title = if self.identity.main_id == s.id {
            tr("Main conversation").to_owned()
        } else if s.title.is_empty() || s.title == "New session" {
            tr("New chat").to_owned()
        } else {
            session_title(&s.title)
        };
        let left = self.workbench_button(width, cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(76.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(p.surface.canvas, 0.),
                        linear_color_stop(p.surface.canvas.opacity(0.), 1.),
                    )),
            )
            .child(
                row()
                    .absolute()
                    .top(px(14.))
                    .left(px(18.))
                    .right(px(18.))
                    .justify_between()
                    .child(left),
            )
            .when(title_width >= px(68.), |d| {
                d.child(
                    row()
                        .absolute()
                        .top(px(if face.is_some() { 5. } else { 24. }))
                        .left_0()
                        .right_0()
                        .justify_center()
                        .child(
                            click("chats", Do::PersonalChats, cx)
                                .flex_col()
                                .items_center()
                                .rounded_full()
                                .occlude()
                                .children(face)
                                .child(
                                    row()
                                        .h(px(24.))
                                        .max_w(title_width)
                                        .gap_1()
                                        .px(px(6.))
                                        .rounded_full()
                                        .shadow_sm()
                                        .bg(p.surface.elevated)
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(title),
                                        )
                                        .child(glyph(I::ChevronDown, 12.)),
                                )
                                .hover(|d| d.bg(p.interaction.hover)),
                        ),
                )
            })
    }
    pub(super) fn welcome_message(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let bubble = |text: String| {
            row().w_full().child(
                div()
                    .max_w(relative(0.8))
                    .rounded(px(20.))
                    .px_4()
                    .py(px(11.))
                    .bg(p.surface.subtle)
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .child(text),
            )
        };
        let welcome = self.welcome();
        row().flex_1().min_h_0().items_start().justify_center().pt(px(112.)).overflow_hidden().child(
            conversation::column().gap(px(5.)).when(welcome,|d|d
                .child(bubble(tr("Hi, I'm {name}.").replace("{name}",&self.identity.name)))
                .child(bubble(tr("Tell me what's on your mind. I can also bring in the agents in your projects to help make things happen.").to_owned()))))
    }
}

use cosmos_agent::ContactMessage;
fn contact<'a>(
    messages: &'a [ContactMessage],
    seen: &HashMap<String, i64>,
) -> (usize, Option<&'a ContactMessage>) {
    let unread = messages.iter().filter(|m| {
        m.incoming
            && seen
                .get(&m.session)
                .is_some_and(|cursor| *cursor < m.cursor)
    });
    (unread.clone().count(), unread.max_by_key(|m| m.at))
}

#[cfg(test)]
mod tests {
    use super::{ContactMessage, HashMap, contact};
    #[test]
    fn contact_tracks_incoming_messages_across_chats() {
        let mut seen = HashMap::from([("a".into(), 2), ("b".into(), 0)]);
        let mut messages = vec![ContactMessage {
            session: "a".into(),
            cursor: 2,
            at: 100,
            incoming: true,
            ..Default::default()
        }];
        assert!(contact(&messages, &seen).1.is_none());
        messages.push(ContactMessage {
            session: "b".into(),
            cursor: 1,
            at: 200,
            incoming: true,
            ..Default::default()
        });
        assert_eq!(contact(&messages, &seen).1.unwrap().session, "b");
        messages[0].cursor = 3;
        messages[0].at = 300;
        assert_eq!(contact(&messages, &seen).0, 2);
        assert_eq!(contact(&messages, &seen).1.unwrap().session, "a");
        seen.insert("a".into(), 3);
        assert_eq!(contact(&messages, &seen).1.unwrap().session, "b");
        seen.insert("b".into(), 1);
        assert!(contact(&messages, &seen).1.is_none());
        messages[1].incoming = false;
        messages[1].cursor = 4;
        assert!(contact(&messages, &seen).1.is_none());
    }
}
