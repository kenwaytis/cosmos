//! Local first-use controls for the main conversation. Never part of the transcript.
use super::*;

impl Desk {
    // Only native project surfaces request this hint, never assistant text.
    pub(in crate::view) fn executor_hint(&self, cx: &Context<Self>) -> Option<Div> {
        let local = &self.machines[0];
        if self.host != 0 || !local.online || !missing_executor(&local.data) {
            return None;
        }
        let hint = tr(
            "No local coding route is available. Check agents and their models before delegating.",
        );
        let agents = self.button(
            "project-agents",
            I::Boxes,
            "Agent management",
            Do::Open(Menu::Settings(Page::Agents)),
            cx,
        );
        let models = self.button(
            "project-models",
            I::Settings,
            "Model center",
            Do::Open(Menu::Settings(Page::Models)),
            cx,
        );
        Some(
            col()
                .gap_1()
                .child(label(hint, cx.ink().foreground.secondary))
                .child(row().flex_wrap().child(agents).child(models)),
        )
    }
    pub(super) fn welcome_message(&self, short: bool, cx: &Context<Self>) -> Div {
        use crate::settings::Connection;
        let body = col().flex_1().min_h_0().w_full();
        if !(self.welcome() || self.guide_open && self.main_chat()) {
            return body;
        }
        let p = cx.ink();
        let state = guide_state(self.data(), self.current().map_or("", |s| &s.model));
        let greeting = tr("Hi, I'm {name}.").replace("{name}", &self.identity.name);
        let skip = if self.guide_open { "Dismiss" } else { "Skip" };
        let header = row()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .text_size(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(greeting),
            )
            .child(self.button("skip-guide", I::X, skip, Do::Guide(false), cx));
        let intro = tr(
            "We can start right away. I can work with files, run commands as your local account and delegate project work. Topics have separate conversations but share memory. This is not a sandbox.",
        );
        let mut guide = conversation::column()
            .flex_shrink_0()
            .py_6()
            .gap_3()
            .when(short, |d| d.py_2().gap_2())
            .text_size(px(15.))
            .line_height(px(23.))
            .child(header)
            .child(intro);
        let mut card = col().rounded_xl().p_4().gap_2().bg(p.surface.subtle);
        let heading = |title| div().font_weight(FontWeight::SEMIBOLD).child(tr(title));
        let note = |text| {
            div()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(p.foreground.secondary)
                .child(tr(text))
        };
        match state {
            GuideState::Ready => {
                card = card
                    .child(heading("What should we start with?"))
                    .child(note(
                        "Pick an example to edit, then send it when you’re ready.",
                    ));
                for (i, (title, action)) in examples().enumerate() {
                    card = card.child(
                        click(("guide-example", i), action, cx)
                            .rounded_md()
                            .p_2()
                            .gap_2()
                            .bg(p.surface.input)
                            .hover(|d| d.bg(p.interaction.hover))
                            .child(glyph(I::Pencil, 14.))
                            .child(div().flex_1().child(tr(title))),
                    );
                }
                guide = guide.child(card).child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .child(note("Optional"))
                        .child(self.button(
                            "guide-project",
                            I::Boxes,
                            "Project setup",
                            Do::ProjectGuide,
                            cx,
                        ))
                        .child(self.button(
                            "guide-memory",
                            I::Settings,
                            "Memory",
                            Do::Open(Menu::Settings(Page::Memory)),
                            cx,
                        )),
                );
                if self.project_guide {
                    let access = note(
                        "You can grant directory access when asked. No need to enable full access.",
                    );
                    let agents = self.button(
                        "guide-agents",
                        I::Boxes,
                        "Agent management",
                        Do::Open(Menu::Settings(Page::Agents)),
                        cx,
                    );
                    let roots = self.button(
                        "guide-access",
                        I::FolderOpen,
                        "Project directories · SSH",
                        Do::Open(Menu::Settings(Page::Hosts)),
                        cx,
                    );
                    guide = guide
                        .child(access)
                        .child(row().flex_wrap().gap_1().child(agents).child(roots));
                }
            }
            GuideState::Agents => {
                let agents = self.primary(
                    "guide-agents",
                    I::Boxes,
                    "Agent management",
                    Do::Open(Menu::Settings(Page::Agents)),
                    cx,
                );
                guide = guide.child(
                    card.child(heading(
                        "Cell is disabled. Choose an external agent to chat.",
                    ))
                    .child(row().child(agents)),
                );
            }
            GuideState::Choose => {
                let choose =
                    self.primary("guide-model", I::Boxes, "Models", Do::Open(Menu::Model), cx);
                let hint = note(
                    "The current model isn’t available. Changing it won’t configure a Coding Agent.",
                );
                guide = guide.child(
                    card.child(heading("Choose an available model for this chat"))
                        .child(hint)
                        .child(row().child(choose)),
                );
            }
            GuideState::Connect { alternate } => {
                let hint = note(
                    "This is separate from the Coding Agent. Use settings, not chat, for credentials. API usage is billed separately from a ChatGPT plan.",
                );
                let key = self.primary(
                    "guide-key",
                    I::Settings,
                    "DeepSeek API Key",
                    Do::Connect(Connection::DeepSeek),
                    cx,
                );
                let plan = self.button(
                    "guide-openai",
                    I::ChevronRight,
                    "OpenAI · ChatGPT plan",
                    Do::Connect(Connection::OpenAI),
                    cx,
                );
                let buttons = row()
                    .flex_wrap()
                    .gap_2()
                    .child(key)
                    .child(plan)
                    .child(self.button(
                        "guide-providers",
                        I::Settings,
                        "Other providers",
                        Do::Connect(Connection::Providers),
                        cx,
                    ))
                    .when(alternate, |d| {
                        d.child(self.button(
                            "guide-native",
                            I::Boxes,
                            "Models",
                            Do::Open(Menu::Model),
                            cx,
                        ))
                    });
                guide = guide.child(
                    card.child(heading("Connect my chat model"))
                        .child(hint)
                        .child(buttons),
                );
            }
        }
        // Leave the floating main-chat header outside the scroll viewport.
        body.pt(px(if short { 76. } else { 98. })).child(
            col()
                .id("guide-scroll")
                .size_full()
                .min_h_0()
                .overflow_y_scroll()
                .items_center()
                .child(guide),
        )
    }
}

fn examples() -> impl Iterator<Item = (&'static str, Do)> {
    let dinner = "Plan a vegetarian dinner for two in 30 minutes. Give me a shopping list and a cooking timeline.";
    let project = "Ask which project to inspect first. Read only: don’t change files or run commands. Explain how to get started, list the key files and tell me what each one does.";
    [
        ("Plan a quick dinner", Do::Suggest(dinner)),
        (
            "Explore an unfamiliar project · read only",
            Do::Suggest(project),
        ),
    ]
    .into_iter()
}

#[derive(Debug, PartialEq)]
enum GuideState {
    Agents,
    Connect { alternate: bool },
    Choose,
    Ready,
}
fn available(data: &Snapshot, model: &str) -> bool {
    !data.catalog.routing_blocked.contains(model)
        && data
            .catalog
            .metadata
            .get(model)
            .is_some_and(|c| c.visible() && !c.route.is_empty())
}
fn usable_agent(agent: &cosmos_agent::AgentInfo) -> bool {
    !matches!(agent.status.as_str(), "Disabled" | "Sign-in required")
        && !agent.status.starts_with("Probe ")
}
fn missing_executor(data: &Snapshot) -> bool {
    !data.agents.is_empty()
        && !data.agents.iter().any(|agent| {
            usable_agent(agent) && agent.routes.iter().any(|route| available(data, route))
        })
}
fn guide_state(data: &Snapshot, selected: &str) -> GuideState {
    let usable = |name: &str| available(data, name) && data.agent(name).is_none_or(usable_agent);
    if usable(selected) {
        return GuideState::Ready;
    }
    let alternate = data.models.iter().any(|m| usable(m));
    if let Some(cell) = data.agents.iter().find(|a| a.id == "cell") {
        if cell.status == "Disabled" {
            return if alternate {
                GuideState::Choose
            } else {
                GuideState::Agents
            };
        }
        // An installed CLI does not imply that the user has connected a provider.
        if !cell.routes.iter().any(|m| available(data, m)) {
            return GuideState::Connect { alternate };
        }
    }
    if alternate {
        GuideState::Choose
    } else {
        GuideState::Connect { alternate }
    }
}

#[cfg(test)]
mod tests {
    use super::{Do, GuideState, Snapshot, examples, guide_state};

    #[test]
    fn guide_follows_the_selected_route_not_catalog_presence() {
        use GuideState::*;
        let mut data = Snapshot::default();
        assert_eq!(guide_state(&data, ""), Connect { alternate: false });
        let key = "DeepSeek";
        data.models.push(key.into());
        data.catalog.metadata.insert(
            key.into(),
            cosmos_agent::Capability {
                route: "local/key".into(),
                ..Default::default()
            },
        );
        data.catalog.routing_blocked.insert(key.into());
        assert_eq!(guide_state(&data, key), Connect { alternate: false });
        data.catalog.routing_blocked.clear();
        assert_eq!(guide_state(&data, key), Ready);
        assert_eq!(guide_state(&data, "removed"), Choose);
        data.catalog
            .metadata
            .get_mut(key)
            .unwrap()
            .preferences
            .disabled = true;
        assert_eq!(guide_state(&data, key), Connect { alternate: false });
        data.agents.push(cosmos_agent::AgentInfo {
            id: "cell".into(),
            status: "Disabled".into(),
            ..Default::default()
        });
        assert_eq!(guide_state(&data, key), Agents);
    }

    #[test]
    fn installed_cli_does_not_hide_auth_or_count_as_signed_in() {
        let mut data = Snapshot::default();
        data.agents.push(cosmos_agent::AgentInfo {
            id: "cell".into(),
            ..Default::default()
        });
        let model = "agent:codex/";
        data.models.push(model.into());
        data.catalog.metadata.insert(
            model.into(),
            cosmos_agent::Capability {
                route: model.into(),
                ..Default::default()
            },
        );
        data.agents.push(cosmos_agent::AgentInfo {
            id: "codex".into(),
            routes: vec![model.into()],
            status: "Sign-in required".into(),
            ..Default::default()
        });
        assert!(super::missing_executor(&data));
        assert_eq!(
            guide_state(&data, model),
            GuideState::Connect { alternate: false }
        );
        data.agents[1].status = "Native account present".into();
        assert!(!super::missing_executor(&data));
        assert_eq!(
            guide_state(&data, "DeepSeek"),
            GuideState::Connect { alternate: true }
        );
        assert_eq!(guide_state(&data, model), GuideState::Ready);
    }

    #[test]
    fn guide_examples_are_editable_suggestions_not_send_actions() {
        let prompts = examples()
            .map(|(_, action)| match action {
                Do::Suggest(prompt) => prompt,
                _ => panic!("only draft insertion is allowed"),
            })
            .collect::<Vec<_>>();
        assert_eq!(prompts.len(), 2);
        assert!(prompts[0].contains("dinner") && !prompts[0].contains("project"));
        assert!(prompts[1].contains("Read only") && prompts[1].contains("key files"));
    }
}
