//! The local Personal Agent is a single destination, not a project tree.
use super::*;
use crate::blobatar::{self, State};

impl Desk {
    pub(super) fn cosmos_avatar(&self, size: f32, cx: &Context<Self>) -> AnyElement {
        let machine = &self.machines[0];
        let current = self.current().filter(|s| self.host == 0 && s.personal);
        let mut active = machine
            .data
            .sessions
            .iter()
            .filter(|s| s.personal && s.state == "running")
            .peekable();
        let state = if !machine.online {
            State::Disconnected
        } else if active.peek().is_some() {
            if active.any(|s| s.activity == cosmos_agent::ask::WAITING) {
                State::Waiting
            } else if current
                .is_some_and(|s| s.state == "running" && machine.data.live.tools.is_empty())
            {
                State::Thinking
            } else {
                State::Working
            }
        } else if current.is_some_and(|s| matches!(s.state.as_str(), "failed" | "interrupted")) {
            State::Error
        } else if current.is_some()
            && self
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

    pub(super) fn personal_card(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let local = &self.machines[0];
        let selected = self.main_chat();
        let title = match self.identity.name.as_str() {
            "Cosmos" => "Cosmos Agent",
            name => name,
        };
        let unread = local.data.contact.iter().any(|m| {
            m.session == self.identity.main_id
                && m.incoming
                && self
                    .prefs
                    .seen
                    .get(&m.session)
                    .is_some_and(|cursor| *cursor < m.cursor)
        });
        click("personal-agent", Do::Home, cx)
            .mx(px(14.))
            .h(px(72.))
            .px_3()
            .flex_shrink_0()
            .justify_center()
            .gap(px(13.))
            .rounded(px(13.))
            .border_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated)
            .text_color(p.foreground.primary)
            .when(selected, |d| {
                d.bg(p.interaction.selected)
                    .text_color(p.interaction.selected_foreground)
            })
            .when(!selected, |d| {
                d.hover(move |d| d.bg(p.surface.elevated.blend(p.interaction.hover)))
            })
            .child(self.cosmos_avatar(40., cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_owned()),
            )
            .when(unread, |d| d.child(dot(p.accent.fill)))
    }
}
