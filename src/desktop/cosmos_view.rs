//! The personal surface shares the native editor and list, not the project toolbar.
use super::*;
use crate::blobatar::{self, State};

impl Desk {
    pub(super) fn cosmos_avatar(&self, size: f32, cx: &mut Context<Self>) -> AnyElement {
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
    pub(super) fn cosmos_brand(&self, width: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let machine = &self.machines[0];
        let (last, unread) = contact(&machine.data.contact, &self.prefs.seen);
        let action = unread.map_or(Do::Home, |m| Do::Select(0, m.session.clone()));
        let preview = last.map_or_else(
            || tr("Main conversation").to_string(),
            |m| {
                if m.text.is_empty() {
                    tr("Image").into()
                } else {
                    crate::timeline::single_line(&m.text)
                }
            },
        );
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
        click("cosmos-brand", action, cx)
            .w(width)
            .min_w_0()
            .gap_2()
            .rounded_lg()
            .px_1()
            .h(px(42.))
            .text_color(p.foreground.primary)
            .hover(|d| d.bg(p.interaction.hover))
            .child(
                row()
                    .relative()
                    .flex_shrink_0()
                    .child(face)
                    .when(unread.is_some(), |d| {
                        d.child(dot(p.accent.fill).absolute().top_0().right_0())
                    }),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.identity.name.clone()),
                    )
                    .child(
                        label(preview, p.foreground.secondary)
                            .line_height(px(16.))
                            .truncate(),
                    ),
            )
    }
    pub(super) fn chat_header(
        &self,
        s: &Session,
        face: Option<AnyElement>,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Div {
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
        let title = if self.identity.main_id == s.id {
            tr("Main conversation").to_owned()
        } else if s.title.is_empty() || s.title == "New session" {
            tr("New chat").to_owned()
        } else {
            session_title(&s.title)
        };
        let mut left = floating()
            .max_w((width * 0.35).min((width - px(226.)).max(px(44.))))
            .child(
                click("chats", Do::PersonalChats, cx)
                    .min_w_0()
                    .h_full()
                    .px_3()
                    .gap_2()
                    .rounded_full()
                    .hover(|d| d.bg(p.interaction.hover))
                    .child(glyph(I::Menu, 16.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(13.))
                            .child(title),
                    ),
            );
        if !CUSTOM_TITLE_BAR {
            left = left.child(self.button("bar", I::PanelLeft, "", Do::ToggleBar, cx));
        }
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
                    .h(px(if self.dock.inset {
                        0.
                    } else if face.is_some() {
                        96.
                    } else {
                        64.
                    }))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(p.surface.canvas, 0.12),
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
            .when_some(face, |d, face| {
                d.child(
                    row()
                        .absolute()
                        .top(px(5.))
                        .left_0()
                        .right_0()
                        .justify_center()
                        .child(
                            click("cosmos-profile", Do::TogglePersonal, cx)
                                .flex_col()
                                .items_center()
                                .rounded_full()
                                .occlude()
                                .child(face)
                                .child(
                                    row()
                                        .h(px(24.))
                                        .max_w(px(134.))
                                        .gap_1()
                                        .px(px(10.))
                                        .rounded_full()
                                        .shadow_sm()
                                        .bg(p.surface.elevated)
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(self.identity.name.clone()),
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
        row().flex_1().min_h_0().items_start().justify_center().pt(px(if self.dock.inset {8.} else {112.})).overflow_hidden().child(
            conversation::column().gap(px(5.)).when(welcome,|d|d
                .child(bubble(tr("Hi, I'm {name}.").replace("{name}",&self.identity.name)))
                .child(bubble(tr("Tell me what's on your mind. I can also bring in the agents in your projects to help make things happen.").to_owned()))))
    }
}

use cosmos_agent::ContactMessage;
fn contact<'a>(
    messages: &'a [ContactMessage],
    seen: &HashMap<String, i64>,
) -> (Option<&'a ContactMessage>, Option<&'a ContactMessage>) {
    let latest = messages.iter().max_by_key(|m| m.at);
    let unread = messages
        .iter()
        .filter(|m| {
            m.incoming
                && seen
                    .get(&m.session)
                    .is_some_and(|cursor| *cursor < m.cursor)
        })
        .max_by_key(|m| m.at);
    (latest, unread)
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
        assert_eq!(contact(&messages, &seen).0.unwrap().session, "a");
        seen.insert("a".into(), 3);
        assert_eq!(contact(&messages, &seen).1.unwrap().session, "b");
        seen.insert("b".into(), 1);
        assert!(contact(&messages, &seen).1.is_none());
        messages[1].incoming = false;
        messages[1].cursor = 4;
        assert!(contact(&messages, &seen).1.is_none());
    }
}
