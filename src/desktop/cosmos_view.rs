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
    pub(super) fn cosmos_brand(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let summary: Summary = self.machines[0]
            .data
            .sessions
            .iter()
            .filter(|s| s.personal)
            .map(|s| self.status(0, s))
            .collect();
        let state = if self.machines[0].online {
            State::Idle
        } else {
            State::Disconnected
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
        click("cosmos-brand", Do::Home, cx)
            .gap_2()
            .rounded_lg()
            .px_1()
            .h(px(42.))
            .text_color(p.foreground.primary)
            .hover(|d| d.bg(p.interaction.hover))
            .child(
                row()
                    .relative()
                    .child(face)
                    .when_some(summary.badge(), |d, (status, _, _)| {
                        d.child(dot(status.color(p)).absolute().top(px(1.)).right_0())
                    }),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child("Cosmos"),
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
        let mut left = floating().max_w(relative(0.35)).child(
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
        let tool = |id, icon, action| {
            self.button(id, icon, "", action, cx)
                .size(px(30.))
                .px_0()
                .rounded_full()
        };
        let tools = floating()
            .when(width > px(580.), |d| {
                d.child(tool("chat-search", I::Search, Do::Open(Menu::Find)))
            })
            .when(self.blank().is_none(), |d| {
                d.child(tool("tree-page", I::GitFork, Do::Open(Menu::Tree)))
            })
            .child(tool("chat-actions", I::Ellipsis, Do::Open(Menu::Actions)))
            .child(tool("chat-panel", I::PanelRight, Do::TogglePersonal));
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
                    .h(px(if face.is_some() { 96. } else { 64. }))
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
                    .child(left)
                    .child(tools),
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
        row().flex_1().min_h_0().items_start().justify_center().pt(px(112.)).overflow_hidden().child(
            conversation::column().gap(px(5.)).when(welcome,|d|d
                .child(bubble(tr("Hi, I'm {name}.").replace("{name}",&self.identity.name)))
                .child(bubble(tr("Tell me what's on your mind. I can also bring in the agents in your projects to help make things happen.").to_owned()))))
    }
}
