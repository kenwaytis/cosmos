//! The personal project belongs only to the local machine.
use super::*;
use crate::blobatar::{self, State};

// The project tree is keyed by (host, path). NUL cannot name a filesystem path.
pub(super) fn personal_group_key() -> (usize, String) {
    (0, "\0personal".into())
}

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
    pub(crate) fn personal_project_name(&self) -> String {
        if self.identity.name == "Cosmos" {
            tr("My Cosmos Agent").to_owned()
        } else {
            self.identity.name.clone()
        }
    }

    pub(super) fn personal_session_title(&self, item: &Session) -> String {
        if item.id == self.identity.main_id {
            tr("Global chat").to_owned()
        } else if item.title.is_empty() || item.title == "New session" {
            self.blanks
                .find(&item.id)
                .map(|d| d.text.trim())
                .filter(|t| !t.is_empty())
                .map(|t| clip(&timeline::single_line(t), 70))
                .unwrap_or_else(|| tr("New chat").to_owned())
        } else {
            session_title(&item.title)
        }
    }

    pub(super) fn global_session(&self) -> Option<&Session> {
        self.machines[0]
            .data
            .sessions
            .iter()
            .filter(|s| s.personal)
            .chain(self.personal_drafts())
            .find(|s| s.id == self.identity.main_id)
    }

    pub(super) fn personal_topics(&self) -> impl Iterator<Item = &Session> {
        topics(
            &self.identity.main_id,
            self.personal_drafts(),
            &self.machines[0].data.sessions,
        )
    }

    pub(super) fn personal_group(&self, clock: &Sweep, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let pinned = self.prefs.personal_pinned;
        let group = personal_group_key();
        let folded = self.collapsed.contains(&group);
        let machine = &self.machines[0];
        let (unread, newest) = contact(&machine.data.contact, &self.prefs.seen);
        let face = self.cosmos_avatar(26., cx);
        let header = click("personal-project", Do::ToggleGroup(0, group.1.clone()), cx)
            .h(px(35.))
            .flex_shrink_0()
            .pl_2()
            .gap_1()
            .rounded_md()
            .hover(|d| d.bg(p.interaction.hover))
            .child(face)
            .child(
                grow()
                    .pl_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(self.personal_project_name()),
            )
            .when(folded, |d| d.child(glyph(I::ChevronRight, 12.)))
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
                        .min_w(px(19.))
                        .h(px(19.))
                        .px_1()
                        .justify_center()
                        .bg(p.accent.fill)
                        .text_color(p.accent.on_fill)
                        .text_size(px(11.))
                        .child(unread.to_string())
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                        }),
                )
            })
            .child(
                self.button("pin-personal", I::Pin, "", Do::PinPersonal, cx)
                    .px_1()
                    .when(pinned, |d| d.text_color(p.accent.text)),
            )
            .child(
                self.button("new-personal", I::Plus, "", Do::NewPersonal, cx)
                    .px_1(),
            );
        let mut panel = col()
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border.default)
            .pb_3()
            .child(header);
        if folded {
            return panel;
        }
        panel = if let Some(global) = self.global_session() {
            panel.child(self.session_row(0, global, clock, cx))
        } else {
            panel.child(
                self.button("global-pending", I::Sparkles, "Global chat", Do::Home, cx)
                    .justify_start()
                    .h(px(46.)),
            )
        };
        let mut topics = self.personal_topics();
        let mut list = col()
            .id("personal-topics")
            .when(pinned, |d| d.min_h_0().overflow_y_scroll());
        for item in topics.by_ref().take(self.project_pages.limit(&group)) {
            list = list.child(self.session_row(0, item, clock, cx));
        }
        if topics.next().is_some() {
            list = list.child(
                self.button(
                    "more-personal",
                    I::ChevronDown,
                    "Show more",
                    Do::ShowMore(0, group.1),
                    cx,
                )
                .ml_2()
                .justify_start()
                .text_size(px(12.))
                .text_color(p.foreground.muted),
            );
        }
        panel.child(list)
    }
}

// A draft can still be present while its first published snapshot arrives.
// Neither that overlap nor the global row should consume a second page slot.
fn topics<'a>(
    global: &'a str,
    drafts: impl Iterator<Item = &'a Session>,
    sessions: &'a [Session],
) -> impl Iterator<Item = &'a Session> {
    let mut ids = HashSet::new();
    drafts
        .chain(sessions.iter().filter(|s| s.personal))
        .filter(move |s| s.id != global && ids.insert(&s.id))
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
    use super::{ContactMessage, HashMap, Session, contact, topics};

    #[test]
    fn personal_topics_exclude_global_projects_and_publishing_duplicates() {
        let chat = |id: &str| Session {
            id: id.into(),
            personal: true,
            ..Default::default()
        };
        let drafts = [chat("new"), chat("sending"), chat("global")];
        let snapshot = [
            chat("sending"),
            chat("global"),
            Session::default(),
            chat("published"),
        ];
        let visible = topics("global", drafts.iter(), &snapshot)
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(visible, ["new", "sending", "published"]);
    }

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
