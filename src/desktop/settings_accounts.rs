use super::*;
use crate::settings::{Connection, same_host};

// Native, local provider navigation. Never route credentials by display text.
fn provider_groups<'a>(
    target: Option<Connection>,
    providers: Group<'a>,
    openai: Group<'a>,
    deepseek: Group<'a>,
) -> [Group<'a>; 3] {
    match target {
        Some(Connection::DeepSeek) => [deepseek, openai, providers],
        Some(Connection::OpenAI) => [openai, deepseek, providers],
        None | Some(Connection::Providers) => [providers, openai, deepseek],
    }
}

const KEY_HELP: &str = "DeepSeek bills search and fetch separately. If the key is missing, rejected, out of credit or rate-limited, searches go to Exa for free and this host fetches pages directly.";

impl Desk {
    pub(super) fn models(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let n = self.settings.scope;
        let machine = &self.machines[n];
        let data = &machine.data;
        let cat = &data.catalog;
        let mut defaults = Group::new(Page::Models, "New session", q);
        let mut chat = Group::new(Page::Models, "OpenAI", q);
        let mut deep = Group::new(Page::Models, "DeepSeek", q);
        let mut usage = Group::new(Page::Models, "Last request", q);
        let host = if n == 0 {
            tr("This computer")
        } else {
            &self.hosts[n].name
        };
        let mut directory = Group::new(Page::Models, "My models", q);
        let mut channels = Group::new(Page::Models, "Providers", q);
        let search = !q.is_empty();
        let page = &self.settings.model_page;
        let connect = search || *page == ModelPage::Connect;
        let manage = match page {
            ModelPage::Manage(key) => Some(key),
            _ => None,
        };
        let show_models = search || *page == ModelPage::Defaults;
        let model_match = defaults.matches(&[
            "Defaults & behavior",
            "Channels & models",
            "Default model",
            "Host default",
            "Refresh models",
            "Providers & models",
            "Session title model",
            "Title reasoning effort",
        ]) || cat.metadata.values().any(|m| {
            defaults.matches(&[
                "Models",
                &m.display,
                &m.provider,
                &m.id,
                "Context length",
                "Profile name",
                "Output token limit",
                "Fast mode",
                "Reasoning",
                "Favorites",
            ])
        }) || data.models.iter().any(|m| defaults.matches(&[m]));
        let channels_match = channels.matches(&[
            "Connect provider",
            "Add channel",
            "Add provider",
            "Test connection",
            "Fetch catalog",
            "Add models",
            "Base URL",
            "API Key",
        ]) || cosmos_agent::CHANNEL_PRESETS
            .iter()
            .any(|&(name, _)| channels.matches(&[name]))
            || cat.channels.iter().any(|c| channels.matches(&[&c.name]));
        let chat_match = chat.matches(&[
            "Continue with OpenAI",
            "Switch",
            "Sign out",
            "Account",
            "Enable plan usage",
            "Usage & limits",
            "Providers & models",
        ]) || cat.accounts.iter().any(|g| chat.matches(&[&g.label]));
        let deep_match = deep.matches(&[
            "DeepSeek API Key",
            "Save key",
            "Remove key",
            "Providers & models",
            "Web Search",
            "Web Fetch",
            KEY_HELP,
        ]);
        let usage_match = self.host == n
            && self.current().is_some_and(|s| s.usage.is_object())
            && usage.matches(&["Input", "Output", "Cached"]);
        if !model_match
            && !channels_match
            && !chat_match
            && !deep_match
            && !usage_match
            && !defaults.matches(&["Host", host])
        {
            return vec![];
        }
        let mut scope = Group::new(Page::Models, if search { "Host" } else { "" }, q);
        let mut panels = Vec::new();
        let host_picker = picker(Picker::Host, host, p, cx);
        if search {
            scope.push(
                line()
                    .child(
                        label(
                            tr("Credentials and requests stay on this host."),
                            p.foreground.secondary,
                        )
                        .flex_1(),
                    )
                    .child(host_picker),
            );
        } else if matches!(page, ModelPage::Directory | ModelPage::Defaults) {
            let mut tabs = line().gap_4().border_b_1().border_color(p.border.default);
            for (i, (title, next)) in [
                ("Channels & models", ModelPage::Directory),
                ("Defaults & behavior", ModelPage::Defaults),
            ]
            .into_iter()
            .enumerate()
            {
                let active = *page == next;
                tabs = tabs.child(
                    click(("model-tab", i), Do::Setting(Setting::ModelPage(next)), cx)
                        .h(px(38.))
                        .border_b_2()
                        .border_color(if active {
                            p.accent.text
                        } else {
                            p.surface.elevated
                        })
                        .text_color(if active {
                            p.accent.text
                        } else {
                            p.foreground.secondary
                        })
                        .child(text(tr(title))),
                );
            }
            panels.push(tabs);
        } else {
            panels.push(line().child(self.button(
                "back-to-channels",
                I::ChevronLeft,
                "Channels & models",
                Do::Setting(Setting::ModelPage(ModelPage::Directory)),
                cx,
            )));
        }
        // A renamed or retargeted host still has its old live connection until restart.
        // Don't send credentials to that endpoint under a newly configured name.
        if n != 0
            && !self
                .settings
                .configured
                .iter()
                .any(|h| same_host(h, &self.hosts[n]))
        {
            scope.push(label(
                tr(if self.settings.host_error {
                    "Could not update hosts"
                } else {
                    "Reopen Cosmos to apply connection changes."
                }),
                p.foreground.secondary,
            ));
            panels.extend(scope.render(p));
            return panels;
        }
        if !machine.online {
            scope.push(label(
                tr("Connection lost · reconnecting automatically"),
                p.status.error,
            ));
            panels.extend(scope.render(p));
            return panels;
        }
        if !cat.profiles_supported {
            scope.push(label(
                tr("Update this Host to manage model profiles"),
                p.status.warning,
            ));
        }
        if machine.pending {
            scope.push(label(tr("Waiting for Host…"), p.status.running));
        } else if !self.settings.model_notice.is_empty() {
            scope.push(label(tr(self.settings.model_notice), p.status.success));
        }
        if !cat.status.is_empty() {
            scope.push(label(diagnostic(&cat.status), p.status.error));
        }
        panels.extend(scope.render(p));
        if !search {
            match page {
                ModelPage::Directory => {
                    panels.push(self.model_filters(cx));
                    if !self.settings.message.is_empty() {
                        panels.push(label(clip(&self.settings.message, 180), p.status.warning));
                    }
                    panels.push(self.model_directory(data, cx));
                    return panels;
                }
                ModelPage::Detail => {
                    if let Some((name, c)) = cat
                        .metadata
                        .iter()
                        .find(|(_, c)| c.route == self.settings.selected_model)
                    {
                        panels.push(self.model_editor(data, name, c, cx));
                    }
                    return panels;
                }
                ModelPage::AddBuiltin(provider) => {
                    panels.push(text(provider.clone()).font_weight(FontWeight::SEMIBOLD));
                    panels.push(label(
                        tr("Choose a model to create a new profile."),
                        p.foreground.secondary,
                    ));
                    let start = panels.len();
                    for name in &cat.directory {
                        if let Some(c) = cat
                            .metadata
                            .get(name)
                            .filter(|c| c.channel.is_empty() && &c.provider == provider)
                        {
                            panels.push(
                                line()
                                    .child(
                                        stack().flex_1().child(model_lines(data, name, p)).child(
                                            label(c.id.clone(), p.foreground.secondary).truncate(),
                                        ),
                                    )
                                    .when(cat.profiles_supported, |d| {
                                        d.child(action(
                                            format!("builtin-{}", c.route),
                                            "Copy as new profile",
                                            Do::Setting(Setting::Sheet(Sheet::CopyProfile(
                                                name.clone(),
                                            ))),
                                            p,
                                            cx,
                                        ))
                                    }),
                            );
                        }
                    }
                    if panels.len() == start {
                        panels.push(
                            line()
                                .child(text(tr("No models found")).flex_1())
                                .child(self.refresh_models(machine.pending, cx)),
                        );
                    }
                    return panels;
                }
                ModelPage::Connect | ModelPage::Manage(_) => {
                    panels.push(
                        line()
                            .child(
                                label(
                                    tr("Credentials and requests stay on this host."),
                                    p.foreground.secondary,
                                )
                                .flex_1(),
                            )
                            .child(self.refresh_models(machine.pending, cx)),
                    );
                    if cat.profiles_supported {
                        panels.push(label(tr("Connection tests and catalogs use /models only. Test a saved model to verify calls."),p.foreground.secondary));
                    }
                    if let Some(ChannelKey::Builtin(provider)) = manage
                        && !matches!(provider.as_str(), "OpenAI" | "DeepSeek")
                    {
                        panels.push(text(provider.clone()));
                        panels.push(label(
                            tr("This channel is managed in the Host configuration."),
                            p.foreground.secondary,
                        ));
                    }
                }
                ModelPage::Defaults => {}
            }
        }
        if show_models && model_match {
            if let Some(model) = data.models.first().filter(|m| cat.directory.contains(m)) {
                defaults.push(
                    line()
                        .min_h(px(46.))
                        .child(text(tr("Host default")).flex_1())
                        .child(picker(
                            Picker::Model,
                            &model_center::model_label(data, model),
                            p,
                            cx,
                        )),
                );
                defaults.push(label(tr("Only new sessions use this default. Existing sessions keep their models."),p.foreground.secondary).pb_2());
            } else if !search {
                defaults.push(
                    line()
                        .child(text(tr("No models found")).flex_1())
                        .child(action(
                            "go-models",
                            "Channels & models",
                            Do::Setting(Setting::ModelPage(ModelPage::Directory)),
                            p,
                            cx,
                        )),
                );
            }
            if !cat.directory.is_empty() {
                defaults.push(self.title_settings(data, cx).py_3());
            }
            if search {
                self.directory_rows(&mut directory, data, cx);
            }
        }
        if (connect || matches!(manage, Some(ChannelKey::Custom(_)))) && channels_match {
            self.channel_rows(&mut channels, data, cx);
        }
        if (connect || matches!(manage,Some(ChannelKey::Builtin(name)) if name=="OpenAI"))
            && chat_match
        {
            for (i, g) in cat.accounts.iter().enumerate() {
                let mut item = line()
                    .py_2()
                    .child(dot(if g.active {
                        p.status.success
                    } else {
                        p.foreground.muted
                    }))
                    .child(text(g.label.clone()).flex_1().truncate());
                if !g.active || g.needs_consent {
                    let (title, act) = if g.connected && !g.needs_consent {
                        ("Switch", Do::Manage("switch".into(), g.client.clone()))
                    } else {
                        (
                            if g.needs_consent {
                                "Enable plan usage"
                            } else {
                                "Continue with OpenAI"
                            },
                            Do::Login(g.client.clone()),
                        )
                    };
                    item = item.child(action(("account", i), title, act, p, cx));
                }
                if g.connected {
                    item = item.child(
                        action(
                            ("sign-out", i),
                            "Sign out",
                            Do::Setting(Setting::Sheet(Sheet::SignOut(
                                g.client.clone(),
                                g.label.clone(),
                            ))),
                            p,
                            cx,
                        )
                        .text_color(p.foreground.secondary),
                    );
                }
                chat.push(item);
            }
            chat.push(
                line()
                    .flex_wrap()
                    .py_2()
                    .child(command(
                        "chat-login",
                        if machine.login.is_some() {
                            "Waiting for browser…"
                        } else {
                            "Continue with OpenAI"
                        },
                        Do::Login(String::new()),
                        p,
                        cx,
                    ))
                    .when(machine.login.is_some(), |d| {
                        d.child(action("cancel-login", "Cancel", Do::CancelLogin(n), p, cx))
                    })
                    .child(grow())
                    .child(action("account-usage", "Usage & limits", Do::Usage, p, cx)),
            );
        }
        if (connect || matches!(manage,Some(ChannelKey::Builtin(name)) if name=="DeepSeek"))
            && deep_match
        {
            let state = if cat.from_env {
                "Environment"
            } else if cat.deepseek {
                "Saved on host"
            } else {
                "Not configured"
            };
            let key_field = line()
                .child(grow().child(Input::new(&self.key).bg(p.surface.input)))
                .child(command(
                    "save-api",
                    "Save key",
                    Do::Manage("save".into(), String::new()),
                    p,
                    cx,
                ));
            let mut controls = stack()
                .gap_2()
                .pt_1()
                .child(
                    line()
                        .child(text(tr("DeepSeek API Key")).flex_1())
                        .child(label(tr(state), p.foreground.secondary)),
                )
                .child(label(tr(KEY_HELP), p.foreground.secondary))
                .child(key_field);
            if cat.deepseek && !cat.from_env {
                let remove = Do::Setting(Setting::Sheet(Sheet::RemoveKey));
                controls = controls.child(
                    line().child(grow()).child(
                        action("remove-api", "Remove key", remove, p, cx)
                            .text_color(p.foreground.secondary),
                    ),
                );
            }
            deep.push(controls);
        }
        if show_models
            && usage_match
            && let Some(session) = self.current()
        {
            let u = &session.usage;
            usage.push(label(
                format!(
                    "{} {}   /   {} {}   /   {} {}",
                    tr("Input"),
                    u["input"],
                    tr("Output"),
                    u["output"],
                    tr("Cached"),
                    crate::formatter::percent(cosmos_agent::metrics::cache_rate(
                        u["input"].as_u64(),
                        u["cached"].as_u64()
                    ))
                ),
                p.foreground.secondary,
            ));
            for (k, v) in u["limits"].as_object().into_iter().flatten() {
                usage.push(label(
                    format!("{k}: {}", v.as_str().unwrap_or_default()),
                    p.foreground.secondary,
                ));
            }
        }
        // Keep the same provider controls, but put the requested one first.
        let target = self
            .settings
            .connection
            .filter(|_| !search && connect && n == 0);
        if target.is_some() {
            panels.insert(
                0,
                line().child(action(
                    "return-chat",
                    "Back to chat",
                    Do::Open(Menu::Closed),
                    p,
                    cx,
                )),
            );
        }
        let groups = [defaults, directory]
            .into_iter()
            .chain(provider_groups(target, channels, chat, deep))
            .chain([usage]);
        panels.extend(groups.filter_map(|g| g.render(p)));
        panels
    }
    pub(super) fn connections(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let cfg = &self.settings.configured;
        let mut local = Group::new(Page::Hosts, "This computer", q);
        let mut remote = Group::new(Page::Hosts, "SSH", q);
        let changed = cfg.len() != self.hosts.len()
            || cfg.iter().zip(&self.hosts).any(|(a, b)| !same_host(a, b));
        let status = |n: usize| {
            let online = self.machines[n].online;
            row()
                .gap_2()
                .child(dot(if online {
                    p.status.success
                } else {
                    p.foreground.muted
                }))
                .child(label(self.machines[n].status(), p.foreground.secondary))
        };
        if local.matches(&["Host", "Reload host", "local"]) {
            local.push(
                line()
                    .min_h(px(48.))
                    .child(status(0))
                    .child(grow())
                    .child(command(
                        "reload-local",
                        "Reload host",
                        Do::Setting(Setting::Reload(0)),
                        p,
                        cx,
                    )),
            );
        }
        if local.matches(&[
            "Project directory access",
            "Full access",
            "On demand",
            "Host",
        ]) {
            local.push(self.directory_settings(0, cx));
        }
        if self.settings.host_error {
            if remote.matches(&["Add host", "Edit host", "Remove host"]) {
                remote.push(label(tr("Could not update hosts"), p.status.error));
            }
        } else {
            if changed && remote.matches(&["Add host", "Edit host", "Remove host"]) {
                remote.push(
                    label(
                        tr("Reopen Cosmos to apply connection changes."),
                        p.foreground.secondary,
                    )
                    .pb_2(),
                );
            }
            for (i, h) in cfg.iter().enumerate().skip(1) {
                if !remote.matches(&[
                    &h.name,
                    &h.ssh,
                    "Edit host",
                    "Remove host",
                    "Reload host",
                    "Project directory access",
                    "Full access",
                    "On demand",
                    "Remote Host updates",
                    "Automatic updates",
                    "Ask first",
                    "Manual",
                    "Host",
                ]) {
                    continue;
                }
                let active = self.hosts.iter().position(|a| same_host(a, h));
                let mut controls = line().gap_1().child(
                    stack()
                        .flex_1()
                        .child(text(h.name.clone()).truncate())
                        .child(label(h.ssh.clone(), p.foreground.secondary).truncate()),
                );
                if let Some(n) = active {
                    controls = controls.child(status(n));
                    if !self.machines[n].error.is_empty() {
                        controls =
                            controls.child(action(("retry", n), "Retry", Do::Retry(n), p, cx));
                    } else if self.machines[n].online {
                        controls = controls.child(self.button(
                            ("reload-host", n),
                            I::RefreshCw,
                            "",
                            Do::Setting(Setting::Reload(n)),
                            cx,
                        ));
                    }
                } else {
                    controls = controls.child(label(tr("Pending restart"), p.foreground.secondary));
                }
                remote.push(
                    controls
                        .py_3()
                        .child(action(
                            ("edit-host", i),
                            "Edit",
                            Do::Setting(Setting::Sheet(Sheet::EditHost(Some(i)))),
                            p,
                            cx,
                        ))
                        .child(
                            action(
                                ("remove-host", i),
                                "Remove",
                                Do::Setting(Setting::Sheet(Sheet::RemoveHost(i))),
                                p,
                                cx,
                            )
                            .text_color(p.foreground.secondary),
                        ),
                );
                if let Some(n) = active {
                    remote.push(self.directory_settings(n, cx));
                    if q.is_empty() {
                        remote.push(self.remote_panel(n, cx));
                    }
                }
                if let Some(n) = active
                    && !self.machines[n].error.is_empty()
                {
                    remote.push(
                        label(
                            clip(&diagnostic(&self.machines[n].error), 360),
                            p.status.error,
                        )
                        .py_2(),
                    );
                }
            }
            if remote.matches(&["Host", "Add host", "Connect over SSH"]) {
                remote.push(line().py_3().child(command(
                    "new-host",
                    "Add host",
                    Do::Setting(Setting::Sheet(Sheet::EditHost(None))),
                    p,
                    cx,
                )));
            }
        }
        [local, remote]
            .into_iter()
            .filter_map(|g| g.render(p))
            .collect()
    }
    pub(super) fn sheet(&self, sheet: &Sheet, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let mut content = stack().gap_2();
        let n = self.settings.scope;
        let data = &self.machines[n].data;
        let supported = data.catalog.profiles_supported;
        let (title, confirm, action) = match sheet {
            Sheet::Catalog(id) => {
                content = self.catalog_form(id, cx);
                (
                    "Add models",
                    "Add models",
                    Do::Setting(Setting::AddModels(n, id.clone())),
                )
            }
            Sheet::CopyProfile(name) | Sheet::TestModel(name) | Sheet::RemoveProfile(name) => {
                let Some(c) = data.catalog.metadata.get(name) else {
                    return stack()
                        .gap_3()
                        .child(text(tr("Model unavailable")))
                        .child(command(
                            "sheet-back",
                            "Back",
                            Do::Setting(Setting::Back),
                            p,
                            cx,
                        ));
                };
                content = content.child(text(c.display.clone()).truncate()).child(
                    label(format!("{} · {}", c.provider, c.id), p.foreground.secondary).truncate(),
                );
                if matches!(sheet, Sheet::CopyProfile(_)) {
                    content = content
                        .child(label(tr("Profile name"), p.foreground.secondary))
                        .child(Input::new(&self.settings.copy_name).bg(p.surface.input))
                        .child(label(
                            tr("Copies saved settings and shares provider credentials."),
                            p.foreground.secondary,
                        ));
                    (
                        "Copy as new profile",
                        "Create",
                        Do::Setting(Setting::CopyProfile(n, name.clone())),
                    )
                } else if matches!(sheet, Sheet::TestModel(_)) {
                    content=content.child(label(tr("Makes a real request with saved settings. Charges may apply. No chat history is sent."),p.foreground.secondary));
                    (
                        "Test model",
                        "Test model",
                        self.model_request("test_model", name),
                    )
                } else {
                    let uses = self.profile_uses(data, name);
                    if !uses.is_empty() {
                        content = content.child(label(
                            format!("{}: {uses}", tr("Switch these references first")),
                            p.status.warning,
                        ));
                        ("Remove profile", "Back", Do::Setting(Setting::Back))
                    } else {
                        content=content.child(label(tr("Removes this profile only. The provider and other profiles are kept."),p.foreground.secondary));
                        (
                            "Remove profile",
                            "Remove",
                            self.model_request("remove_profile", name),
                        )
                    }
                }
            }
            Sheet::Channel(id) => {
                content = content
                    .child(label(tr("Channel name"), p.foreground.secondary))
                    .child(Input::new(&self.settings.channel_name).bg(p.surface.input))
                    .child(label("Base URL", p.foreground.secondary))
                    .child(Input::new(&self.settings.base).bg(p.surface.input))
                    .child(label(
                        tr(if !id.is_empty() {
                            "Leave blank to keep the key for the same URL"
                        } else if cosmos_agent::CHANNEL_PRESETS.iter().any(|&(_, url)| {
                            self.settings
                                .base
                                .read(cx)
                                .value()
                                .trim()
                                .trim_end_matches('/')
                                == url
                        }) {
                            "API Key"
                        } else {
                            "Optional API key"
                        }),
                        p.foreground.secondary,
                    ))
                    .child(Input::new(&self.settings.channel_key).bg(p.surface.input))
                    .child(label(
                        tr(if supported {
                            "Chat Completions · /models is optional for manual IDs"
                        } else {
                            "Requires /models and /chat/completions"
                        }),
                        p.foreground.secondary,
                    ));
                (
                    if id.is_empty() {
                        "Add provider"
                    } else {
                        "Edit channel"
                    },
                    if supported { "Save" } else { "Verify & save" },
                    Do::Setting(Setting::SaveChannel(n, id.clone())),
                )
            }
            Sheet::RemoveChannel(id, name) => {
                content = content.child(text(name.clone()).truncate()).child(label(
                    tr("Remove its profiles and switch any references first. Saved credentials will be removed."),
                    p.foreground.secondary,
                ));
                (
                    "Remove channel",
                    "Remove",
                    self.model_request("remove_channel", id),
                )
            }
            Sheet::EditHost(index) => {
                content = content
                    .child(label(tr("Name"), p.foreground.secondary))
                    .child(Input::new(&self.settings.name).bg(p.surface.input))
                    .child(label(tr("SSH alias or address"), p.foreground.secondary))
                    .child(Input::new(&self.settings.address).bg(p.surface.input))
                    .child(label(
                        tr(if index.is_some() {
                            "Reopen Cosmos to apply connection changes."
                        } else {
                            "Cosmos will connect and set up the Host automatically."
                        }),
                        p.foreground.secondary,
                    ));
                (
                    if index.is_some() {
                        "Edit host"
                    } else {
                        "Add host"
                    },
                    "Save",
                    Do::Setting(Setting::SaveHost),
                )
            }
            Sheet::RemoveHost(n) => {
                content = content
                    .child(text(self.settings.configured[*n].name.clone()).truncate())
                    .child(label(
                        tr("Remote files will not be deleted."),
                        p.foreground.secondary,
                    ));
                (
                    "Remove host",
                    "Remove",
                    Do::Setting(Setting::RemoveHost(*n)),
                )
            }
            Sheet::SignOut(id, name) => {
                content = content.child(text(name.clone()).truncate());
                (
                    "Sign out",
                    "Sign out",
                    Do::Manage("logout".into(), id.clone()),
                )
            }
            Sheet::RemoveKey => {
                content = content.child(text(tr("DeepSeek API Key")));
                (
                    "Remove key",
                    "Remove key",
                    Do::Manage("key".into(), String::new()),
                )
            }
        };
        stack()
            .gap_4()
            .child(
                line()
                    .child(self.button(
                        "sheet-back",
                        I::ChevronLeft,
                        "Back",
                        Do::Setting(Setting::Back),
                        cx,
                    ))
                    .child(text(tr(title)).font_weight(FontWeight::SEMIBOLD)),
            )
            .child(content)
            .when(!self.settings.message.is_empty(), |s| {
                s.child(label(clip(&self.settings.message, 180), p.status.error))
            })
            .child(
                line()
                    .child(grow())
                    .child(command(
                        "cancel-setting",
                        "Cancel",
                        Do::Setting(Setting::Back),
                        p,
                        cx,
                    ))
                    .child(self.primary("confirm-setting", I::Check, confirm, action, cx)),
            )
    }
}

impl Desk {
    fn directory_settings(&self, n: usize, cx: &Context<Self>) -> Div {
        use cosmos_agent::DirectoryChange::*;
        let p = cx.ink();
        let mut panel = stack()
            .gap_2()
            .py_2()
            .child(heading("Project directory access", p));
        let m = &self.machines[n];
        if !m.online {
            return panel.child(label(m.status(), p.foreground.muted));
        }
        let Some(policy) = &m.data.directory_policy else {
            return panel.child(label(
                tr("Update Host to manage directory access"),
                p.foreground.muted,
            ));
        };
        let change = |change| {
            Do::Directory(
                n,
                Request::DirectoryUpdate {
                    revision: policy.revision.clone(),
                    change,
                },
            )
        };
        let mut modes = line();
        for (id, title, on) in [
            ("on-demand", "On demand", false),
            ("all-projects", "Full access", true),
        ] {
            modes = modes.child(command((id, n), title, change(Full(on)), p, cx).when(
                policy.full == on,
                |d| {
                    d.bg(p.interaction.selected)
                        .text_color(p.interaction.selected_foreground)
                },
            ));
        }
        let explanation = tr(
            "Full access skips directory prompts for browsing, searching, creating and connecting projects. OS and execution rules still apply.",
        );
        panel = panel
            .child(modes)
            .child(label(explanation, p.foreground.secondary));
        if let Some(path) = &policy.default {
            panel = panel.child(
                line()
                    .child(
                        grow().child(text(format!("{}: {path}", tr("Default project directory")))),
                    )
                    .child(action(
                        ("clear-default", n),
                        "Clear",
                        change(Default(None)),
                        p,
                        cx,
                    )),
            );
        }
        for (i, path) in policy.roots.iter().enumerate() {
            let mut entry = line().child(grow().child(text(path.clone())));
            if policy.default.as_ref() != Some(path) {
                entry = entry.child(action(
                    format!("prefer-{n}-{i}"),
                    "Use as default directory",
                    change(Default(Some(path.clone()))),
                    p,
                    cx,
                ));
            }
            panel = panel.child(entry.child(action(
                format!("revoke-{n}-{i}"),
                "Revoke",
                change(Revoke(path.clone())),
                p,
                cx,
            )));
        }
        panel
    }
    pub(crate) fn directory_card(
        &self,
        prompt: &cosmos_agent::DirectoryPrompt,
        cx: &Context<Self>,
    ) -> Div {
        use cosmos_agent::DirectoryChoice::*;
        let p = cx.ink();
        let mut buttons = line().flex_wrap();
        for (id, title, choice) in [
            ("deny-dir", "Cancel", Cancel),
            (
                "allow-dir-default",
                "Allow and set as default directory",
                AllowDefault,
            ),
            ("allow-dir", "Allow access", Allow),
        ] {
            buttons = buttons.child(command(
                id,
                title,
                Do::Directory(
                    self.host,
                    Request::DirectoryAnswer {
                        id: self.id.clone(),
                        nonce: prompt.nonce.clone(),
                        host: prompt.host.clone(),
                        choice,
                    },
                ),
                p,
                cx,
            ));
        }
        let paths = div()
            .id(prompt.nonce.clone())
            .max_h(px(90.))
            .overflow_y_scroll()
            .child(text(prompt.path.clone()))
            .when(prompt.path != prompt.target, |d| {
                d.child(text(format!("{}: {}", tr("Target"), prompt.target)))
            });
        let scope = tr(
            "Allow browsing, searching, creating and connecting projects in this directory and its subdirectories until revoked.",
        );
        stack()
            .mx_3()
            .p_3()
            .gap_2()
            .rounded_lg()
            .border_1()
            .border_color(p.accent.text)
            .bg(p.surface.elevated)
            .child(
                text(format!(
                    "{} · Host: {}",
                    tr("Project directory access"),
                    prompt.host
                ))
                .text_color(p.accent.text),
            )
            .child(paths)
            .child(label(scope, p.foreground.secondary))
            .when(prompt.host == self.hosts[0].name, |d| {
                d.children(self.executor_hint(cx))
            })
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::{Connection, Group, Page, provider_groups};

    #[test]
    fn provider_links_put_the_requested_controls_first() {
        let group = |title| Group::new(Page::Models, title, "");
        let order = |target| {
            provider_groups(
                target,
                group("Providers"),
                group("OpenAI"),
                group("DeepSeek"),
            )
            .map(|g| g.title)
        };
        assert_eq!(
            order(Some(Connection::DeepSeek)),
            ["DeepSeek", "OpenAI", "Providers"]
        );
        assert_eq!(
            order(Some(Connection::OpenAI)),
            ["OpenAI", "DeepSeek", "Providers"]
        );
        assert_eq!(order(None), ["Providers", "OpenAI", "DeepSeek"]);
        assert_eq!(order(Some(Connection::Providers)), order(None));
    }
}
