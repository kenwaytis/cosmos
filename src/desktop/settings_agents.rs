//! Agent management uses the settings host, never the active conversation's host.
use super::*;
use cosmos_agent::AgentInfo;

impl Desk {
    pub(super) fn agents(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let n = self.settings.scope;
        let machine = &self.machines[n];
        let agents = &machine.data.agents;
        let host = if n == 0 {
            tr("This computer")
        } else {
            &self.hosts[n].name
        };
        let selected = agents.iter().find(|a| a.id == self.settings.selected_agent);
        let mut list = Group::new(Page::Agents, "Agent", q);
        if !q.is_empty() || selected.is_none() {
            for (index, a) in agents.iter().enumerate() {
                if !list.matches(&[
                    &a.id,
                    &a.name,
                    host,
                    "Agent source",
                    "Diagnostics",
                    "Install",
                    "Check for updates",
                    "Uninstall",
                    "Roll back",
                    "Automatic updates",
                ]) {
                    continue;
                }
                let state = if !a.progress.is_empty() {
                    diagnostic(&a.progress)
                } else if a.status.starts_with("Probe ") {
                    diagnostic(&a.status)
                } else if let Some(source) = a.sources.iter().find(|s| s.path == a.path) {
                    let mut label = tr(&source.name).to_owned();
                    if newer(&a.latest, &a.managed) {
                        label.push_str(&format!(" · {} {}", tr("Latest version"), a.latest));
                    }
                    label
                } else {
                    diagnostic(&a.status)
                };
                list.push(
                    click(
                        ("manage-agent", index),
                        Do::Setting(Setting::SelectAgent(a.id.clone())),
                        cx,
                    )
                    .w_full()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .hover(move |s| s.bg(p.interaction.hover))
                    .child(glyph(agent_icon(&a.id), 18.))
                    .child(
                        stack()
                            .flex_1()
                            .gap_1()
                            .child(
                                line()
                                    .child(text(a.name.clone()).font_weight(FontWeight::SEMIBOLD))
                                    .child(
                                        label(a.version.clone(), p.foreground.secondary).truncate(),
                                    ),
                            )
                            .child(label(state, p.foreground.secondary).truncate()),
                    )
                    .when(
                        a.path.is_empty() && a.id != "cell" && a.preference == "auto",
                        |d| d.child(label(tr("Install"), p.accent.text)),
                    )
                    .child(glyph(I::ChevronRight, 16.)),
                );
            }
        }
        if !q.is_empty() {
            // The model search results already own Picker::Host. Open the full page
            // before showing a second picker or any changes to the host.
            return list
                .render(p)
                .into_iter()
                .map(|d| {
                    stack()
                        .gap_2()
                        .child(label(host.to_owned(), p.foreground.secondary))
                        .child(d)
                })
                .collect();
        }
        let mut header =
            line()
                .child(text(tr("Host")).flex_1())
                .child(picker(Picker::Host, host, p, cx));
        if machine.online {
            header = header.child(action(
                "detect-agents",
                "Detect again",
                Do::Setting(Setting::Agent(
                    n,
                    self.settings.selected_agent.clone(),
                    "discover",
                    String::new(),
                )),
                p,
                cx,
            ));
        } else {
            header = header.child(label(tr("Offline"), p.status.error));
        }
        let mut panels = vec![header];
        if !machine.error.is_empty() {
            panels.push(label(
                clip(&diagnostic(&machine.error), 360),
                p.status.error,
            ));
        }
        let Some(a) = selected else {
            if let Some(group) = list.render(p) {
                panels.push(group);
            } else if machine.online {
                panels.push(label(
                    tr("No agent information available"),
                    p.foreground.secondary,
                ));
            }
            return panels;
        };
        panels.push(
            line()
                .child(action(
                    "agent-list",
                    "All agents",
                    Do::Setting(Setting::SelectAgent(String::new())),
                    p,
                    cx,
                ))
                .child(glyph(I::ChevronRight, 14.))
                .child(
                    text(a.name.clone())
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(label(a.version.clone(), p.foreground.secondary).truncate()),
        );
        if machine.online {
            panels.push(self.default_settings(n, &a.id, cx));
            if self.route_picker_open() {
                return panels;
            }
        }
        let mut diagnostics = stack()
            .gap_1()
            .p_3()
            .rounded_lg()
            .bg(p.surface.subtle)
            .child(heading("Diagnostics", p))
            .child(text(diagnostic(&a.status)))
            .child(label(a.features.join(" · "), p.foreground.secondary));
        if !a.path.is_empty() {
            diagnostics = diagnostics.child(
                line()
                    .child(
                        label(a.path.clone(), p.foreground.secondary)
                            .min_w_0()
                            .flex_1(),
                    )
                    .child(self.button(
                        "copy-agent-path",
                        I::Copy,
                        "",
                        Do::Copy(a.path.clone()),
                        cx,
                    )),
            );
        }
        if !a.progress.is_empty() {
            diagnostics =
                diagnostics.child(text(diagnostic(&a.progress)).text_color(p.accent.text));
        }
        panels.push(diagnostics);
        if a.id != "cell" && machine.online {
            panels.push(self.agent_sources(a, cx));
            if a.progress.is_empty() || a.progress.starts_with("Error:") {
                panels.push(self.agent_installation(a, host, cx));
            }
            if a.setup.starts_with("https://") {
                let url = a.setup.clone();
                panels.push(
                    line().child(
                        text(tr("Install / update guide"))
                            .id("agent-guide")
                            .cursor_pointer()
                            .text_color(p.accent.text)
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    ),
                );
            }
        }
        panels
    }

    fn agent_sources(&self, a: &AgentInfo, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let n = self.settings.scope;
        let select =
            |value: &str| Do::Setting(Setting::Agent(n, a.id.clone(), "select", value.into()));
        let mut panel = stack().gap_1().child(heading("Agent source", p));
        let mut seen = std::collections::HashSet::new();
        let choices = std::iter::once(("auto", tr("Auto-detect"), "")).chain(
            a.sources
                .iter()
                .filter(|s| s.id != "custom" && s.id != "auto" && seen.insert(&s.id))
                .map(|s| (s.id.as_str(), tr(&s.name), s.path.as_str())),
        );
        for (i, (id, name, path)) in choices.enumerate() {
            let selected = a.preference == id || (a.preference.is_empty() && id == "auto");
            panel = panel.child(
                click(("agent-source", i), select(id), cx)
                    .w_full()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .rounded_md()
                    .when(selected, |s| s.bg(p.surface.subtle))
                    .hover(move |s| s.bg(p.interaction.hover))
                    .child(
                        stack()
                            .flex_1()
                            .child(text(name.to_owned()))
                            .when(!path.is_empty(), |s| {
                                s.child(label(path.to_owned(), p.foreground.secondary))
                            }),
                    )
                    .when(selected, |s| {
                        s.child(div().text_color(p.accent.text).child(glyph(I::Check, 15.)))
                    }),
            );
        }
        panel.child(
            line()
                .mt_1()
                .when(a.preference == "custom", |s| {
                    s.child(div().text_color(p.accent.text).child(glyph(I::Check, 15.)))
                })
                .child(grow().child(Input::new(&self.settings.agent_path).bg(p.surface.input)))
                .child(command("use-agent-path", "Use path", select(""), p, cx)),
        )
    }

    fn agent_installation(&self, a: &AgentInfo, host: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let n = self.settings.scope;
        let setting = |action, value| Setting::Agent(n, a.id.clone(), action, value);
        let run = |action| Do::Setting(setting(action, String::new()));
        let installed = !a.managed.is_empty();
        let mut panel = stack()
            .gap_2()
            .border_t_1()
            .border_color(p.border.default)
            .pt_3()
            .child(heading("Managed by Cosmos", p))
            .child(text(format!(
                "{host} · {} · {}",
                a.name,
                if installed {
                    &a.managed
                } else {
                    tr("Not installed")
                }
            )))
            .when(!a.latest.is_empty(), |s| {
                s.child(label(
                    format!("{}: {}", tr("Latest version"), a.latest),
                    p.foreground.secondary,
                ))
            });
        if !installed && self.settings.confirm_install {
            let prompt = tr(
                "Install and use the latest stable release on this host? Existing installations are not changed.",
            );
            let cancel = command(
                "cancel-agent-install",
                "Cancel",
                Do::Setting(Setting::ConfirmInstall(false)),
                p,
                cx,
            );
            let install = command("confirm-agent-install", "Install", run("install"), p, cx)
                .text_color(p.accent.text);
            return panel
                .child(text(prompt))
                .child(line().child(cancel).child(install));
        }
        if installed && self.settings.uninstall_version == a.managed {
            return panel
                .child(text(tr("Uninstall the Cosmos-managed copy only?")))
                .child(
                    line()
                        .child(command(
                            "cancel-agent-remove",
                            "Cancel",
                            Do::Setting(Setting::ConfirmUninstall(String::new())),
                            p,
                            cx,
                        ))
                        .child(
                            command("confirm-agent-remove", "Uninstall", run("uninstall"), p, cx)
                                .text_color(p.status.error),
                        ),
                );
        }
        let mut buttons = line().flex_wrap().child(command(
            "agent-check",
            "Check for updates",
            run("check"),
            p,
            cx,
        ));
        if !installed || newer(&a.latest, &a.managed) {
            buttons = buttons.child(
                command(
                    "agent-install",
                    if installed { "Update now" } else { "Install" },
                    if installed {
                        run("install")
                    } else {
                        Do::Setting(Setting::ConfirmInstall(true))
                    },
                    p,
                    cx,
                )
                .text_color(p.accent.text),
            );
        }
        if installed {
            buttons = buttons.child(
                action(
                    "agent-remove",
                    "Uninstall",
                    Do::Setting(Setting::ConfirmUninstall(a.managed.clone())),
                    p,
                    cx,
                )
                .text_color(p.status.error),
            );
            panel = panel.child(line().child(text(tr("Automatic updates")).flex_1()).child(
                toggle(
                    "agent-auto-update",
                    a.auto_update,
                    setting("auto_update", (!a.auto_update).to_string()),
                    p,
                    cx,
                ),
            ));
            if !a.previous.is_empty() {
                panel = panel.child(
                    line()
                        .child(text(a.previous.clone()).flex_1())
                        .child(action(
                            "agent-rollback",
                            "Roll back",
                            run("rollback"),
                            p,
                            cx,
                        )),
                );
            }
        }
        panel.child(buttons)
    }
}

fn newer(latest: &str, current: &str) -> bool {
    matches!((semver::Version::parse(latest),semver::Version::parse(current)),(Ok(l),Ok(c)) if l>c)
}
