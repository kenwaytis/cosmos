//! Quick agent selection. Installation and configuration live in Settings.
use super::*;
use cosmos_agent::AgentInfo;

#[derive(Default)]
pub(super) struct AgentMenu {
    anchor: Rc<Cell<Bounds<Pixels>>>,
    pub(super) cursor: Option<usize>,
    scroll: ScrollHandle,
}

fn action(data: &Snapshot, agent: &AgentInfo, session: Option<&Session>) -> Option<Do> {
    if agent.id == "cell" && (agent.status == "Disabled" || agent.routes.is_empty()) {
        return Some(Do::Open(Menu::Settings(Page::Models)));
    }
    if session.is_none() || agent.routes.is_empty() || agent.status.starts_with("Probe ") {
        return Some(Do::Setting(Setting::SelectAgent(agent.id.clone())));
    }
    let s = session?;
    let route = agent.routes.first()?;
    Some(if agent.routes.contains(&s.model) {
        Do::Open(Menu::Model)
    } else if data
        .route_defaults
        .as_ref()
        .is_some_and(|m| m.contains_key(&agent.id))
    {
        Do::Change("agent".into(), agent.id.clone())
    } else {
        Do::Change("model".into(), route.clone())
    })
}

impl Desk {
    pub(in crate::view) fn agent_button(
        &self,
        s: &Session,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        let anchor = self.model_menu.agents.anchor.clone();
        let name = self
            .data()
            .agent(&s.model)
            .map_or("Agent", |a| a.name.as_str());
        let tip = format!("{} · {}", tr("Agent center"), name);
        div()
            .flex_shrink_0()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(b) = bounds.first() {
                    anchor.set(*b);
                }
            })
            .child(
                self.button(
                    "agent",
                    self.data()
                        .agent(&s.model)
                        .map_or(I::Orbit, |a| agent_icon(&a.id)),
                    if compact { "" } else { name },
                    Do::Open(Menu::Agents),
                    cx,
                )
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                })
                .when(self.menu == Menu::Agents, |d| {
                    d.bg(cx.ink().interaction.hover)
                }),
            )
    }

    fn agent_cursor(&self) -> Option<usize> {
        let rows = &self.data().agents;
        let current = self.current();
        let enabled = |i: usize| {
            rows.get(i)
                .is_some_and(|a| action(self.data(), a, current).is_some())
        };
        self.model_menu
            .agents
            .cursor
            .filter(|&i| enabled(i))
            .or_else(|| {
                rows.iter()
                    .position(|a| current.is_some_and(|s| a.routes.contains(&s.model)))
                    .filter(|&i| enabled(i))
            })
            .or_else(|| (0..rows.len()).find(|&i| enabled(i)))
    }

    pub(in crate::view) fn agent_key(&mut self, key: &str, cx: &mut Context<Self>) -> Option<Do> {
        if key == "escape" {
            return Some(Do::Open(Menu::Closed));
        }
        let rows = &self.data().agents;
        let i = self.agent_cursor()?;
        let n = rows.len();
        let mut candidates = (0..n).map(|j| match key {
            "up" => (i + n - 1 - j) % n,
            "down" => (i + 1 + j) % n,
            "end" => n - 1 - j,
            _ => j,
        });
        match key {
            "enter" => return action(self.data(), &rows[i], self.current()),
            "up" | "down" | "home" | "end" => (),
            _ => return None,
        }
        let next = candidates.find(|&j| action(self.data(), &rows[j], self.current()).is_some())?;
        let menu = &mut self.model_menu.agents;
        menu.cursor = Some(next);
        menu.scroll.scroll_to_item(next);
        cx.notify();
        Some(Do::Cursor)
    }

    pub(in crate::view) fn agent_popup(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        let current = self.current();
        let menu = &self.model_menu.agents;
        let (popup, room) = placement(menu.anchor.get(), win, 350.);
        let room = if current.is_some() && !self.personal() {
            room
        } else {
            win.viewport_size().height - px(56.)
        };
        let cursor = self.agent_cursor();
        let mut list = col()
            .id("agent-list")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&menu.scroll);
        if self.data().agents.is_empty() {
            list = list.child(label(tr("No agents found"), p.foreground.secondary).p_2());
        }
        for (i, a) in self.data().agents.iter().enumerate() {
            let selected = current.is_some_and(|s| a.routes.contains(&s.model));
            let choice = action(self.data(), a, current);
            let tone = if a.routes.is_empty() || a.status == "Disabled" {
                p.foreground.muted
            } else if a.status.starts_with("Probe ") {
                p.status.warning
            } else if a.status == "Built in" || a.status.starts_with("Protocol OK") {
                p.status.success
            } else {
                p.foreground.secondary
            };
            let needs_setup =
                a.routes.is_empty() || a.status == "Disabled" || a.status.starts_with("Probe ");
            let status = if !a.progress.is_empty() && !a.progress.starts_with("Error:") {
                tr(&a.progress).to_owned()
            } else if a.id == "cell" && a.routes.is_empty() {
                tr("No models found").into()
            } else if needs_setup {
                diagnostic(&a.status)
            } else if a.status.contains("Sign-in required") {
                tr("Sign-in required").into()
            } else {
                let route = current
                    .filter(|_| selected)
                    .map(|s| s.model.as_str())
                    .or_else(|| {
                        self.data()
                            .route_defaults
                            .as_ref()?
                            .get(&a.id)
                            .map(|c| c.model.as_str())
                    })
                    .or_else(|| a.routes.first().map(String::as_str));
                route
                    .and_then(|r| self.data().catalog.metadata.get(r))
                    .map(|m| tr(&m.display).to_owned())
                    .unwrap_or_default()
            };
            let line = row()
                .w_full()
                .gap_2()
                .px_2()
                .py_1()
                .child(div().text_color(tone).child(glyph(agent_icon(&a.id), 19.)))
                .child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .child(
                            row().gap_2().child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(a.name.clone()),
                            ),
                        )
                        .child(label(status.to_owned(), p.foreground.secondary).truncate()),
                )
                .when(selected, |d| {
                    d.child(div().text_color(p.accent.text).child(glyph(I::Check, 15.)))
                })
                .when(needs_setup, |d| {
                    d.child(label(
                        tr(if a.id == "cell" {
                            "Configure"
                        } else if a.path.is_empty() && a.preference == "auto" {
                            "Install"
                        } else {
                            "Manage"
                        }),
                        p.accent.text,
                    ))
                })
                .when(current.is_none() && !needs_setup, |d| {
                    d.child(glyph(I::ChevronRight, 14.))
                });
            list = if let Some(choice) = choice {
                let tip = format!("{} · {}", a.name, diagnostic(&a.status));
                list.child(
                    click(("agent-choice", i), choice, cx)
                        .flex_shrink_0()
                        .rounded_lg()
                        .when(cursor == Some(i), |d| d.bg(p.interaction.hover))
                        .hover(move |d| d.bg(p.interaction.hover))
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                        })
                        .child(line),
                )
            } else {
                list.child(line.flex_shrink_0().text_color(p.foreground.disabled))
            };
        }
        let card = col()
            .id("agent-card")
            .occlude()
            .w(px(328.).min(win.viewport_size().width - px(16.)))
            .max_h(room)
            .overflow_y_scroll()
            .rounded(px(16.))
            .p_2()
            .gap_1()
            .bg(p.surface.elevated)
            .border_1()
            .border_color(p.border.default)
            .shadow_lg()
            .text_size(px(13.))
            .line_height(px(19.))
            .child(
                col()
                    .px_2()
                    .py_1()
                    .flex_shrink_0()
                    .child(
                        row()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("Agent center")),
                            )
                            .child(grow())
                            .child(glyph(I::Server, 13.))
                            .child(
                                label(self.hosts[self.host].name.clone(), p.foreground.secondary)
                                    .truncate(),
                            ),
                    )
                    .child(label(
                        tr(if current.is_some() {
                            "Choose the agent for the next turn"
                        } else {
                            "Manage agents"
                        }),
                        p.foreground.secondary,
                    )),
            )
            .child(list)
            .child(div().flex_shrink_0().h(px(1.)).bg(p.border.default))
            .child(
                row()
                    .justify_between()
                    .flex_shrink_0()
                    .child(self.button(
                        "probe-agents",
                        I::RefreshCw,
                        "Detect again",
                        Do::Call(Request::Discover),
                        cx,
                    ))
                    .child(self.button(
                        "manage-agents",
                        I::Settings,
                        "Manage agents",
                        Do::Open(Menu::Settings(Page::Agents)),
                        cx,
                    )),
            );
        let layer = row().absolute().inset_0().occlude().justify_center().child(
            click("agent-dismiss", Do::Open(Menu::Closed), cx)
                .absolute()
                .inset_0()
                .cursor_default(),
        );
        if current.is_some() && !self.personal() {
            layer.child(popup.child(card)).into_any_element()
        } else {
            layer.child(card).into_any_element()
        }
    }
}
