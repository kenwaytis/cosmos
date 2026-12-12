use super::*;
use crate::settings::same_host;

const KEY_HELP: &str =
    "DeepSeek key for models and Web Search & Fetch. Web calls are billed separately.";

impl Desk {
    pub(super) fn models(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = self.ink();
        let n = self.settings.scope;
        let machine = &self.machines[n];
        let data = &machine.data;
        let cat = &data.catalog;
        let mut defaults = Group::new(Page::Models, "Models", q);
        let mut chat = Group::new(Page::Models, "ChatGPT", q);
        let mut deep = Group::new(Page::Models, "DeepSeek", q);
        let mut usage = Group::new(Page::Models, "Last request", q);
        let host = if n == 0 {
            tr("This computer")
        } else {
            &self.hosts[n].name
        };
        let model_match =
            defaults.matches(&["Default model", "Refresh models", "Providers & models"])
                || data.models.iter().any(|m| defaults.matches(&[m]));
        let chat_match = chat.matches(&[
            "Continue with ChatGPT",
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
            && !chat_match
            && !deep_match
            && !usage_match
            && !defaults.matches(&["Host", host])
        {
            return vec![];
        }
        let mut scope = Group::new(Page::Models, "Host", q);
        scope.push(
            line()
                .min_h(px(48.))
                .child(label(tr("Credentials and requests stay on this host."), p.dim).flex_1())
                .child(picker(Picker::Host, host, p, cx)),
        );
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
                p.dim,
            ));
            return scope.render(p).into_iter().collect();
        }
        if !machine.online {
            scope.push(label(
                tr("Connection lost · reconnecting automatically"),
                p.red,
            ));
            return scope.render(p).into_iter().collect();
        }
        if !cat.status.is_empty() {
            scope.push(label(diagnostic(&cat.status), p.red));
        }
        if model_match {
            if let Some(model) = data.models.first() {
                defaults.push(
                    line()
                        .min_h(px(54.))
                        .child(text(tr("Default model")).flex_1())
                        .child(picker(Picker::Model, model, p, cx)),
                );
            }
            defaults.push(line().py_2().child(grow()).child(action(
                "refresh-catalog",
                if machine.pending {
                    "Refreshing…"
                } else {
                    "Refresh models"
                },
                Do::Manage("refresh".into(), String::new()),
                p,
                cx,
            )));
        }
        if chat_match {
            for (i, g) in cat.accounts.iter().enumerate() {
                let mut item = line()
                    .py_2()
                    .child(dot(if g.active { p.green } else { p.soft }))
                    .child(text(g.label.clone()).flex_1().truncate());
                if !g.active || g.needs_consent {
                    let (title, act) = if g.connected && !g.needs_consent {
                        ("Switch", Do::Manage("switch".into(), g.client.clone()))
                    } else {
                        (
                            if g.needs_consent {
                                "Enable plan usage"
                            } else {
                                "Continue with ChatGPT"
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
                        .text_color(rgb(p.dim)),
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
                        if machine.logging_in {
                            "Waiting for browser…"
                        } else {
                            "Continue with ChatGPT"
                        },
                        Do::Login(String::new()),
                        p,
                        cx,
                    ))
                    .child(grow())
                    .child(action("account-usage", "Usage & limits", Do::Usage, p, cx)),
            );
        }
        if deep_match {
            let state = if cat.from_env {
                "Environment"
            } else if cat.deepseek {
                "Saved on host"
            } else {
                "Not configured"
            };
            let key_field = line()
                .child(grow().child(Input::new(&self.key)))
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
                        .child(label(tr(state), p.dim)),
                )
                .child(label(tr(KEY_HELP), p.dim))
                .child(key_field);
            if cat.deepseek && !cat.from_env {
                let remove = Do::Setting(Setting::Sheet(Sheet::RemoveKey));
                controls = controls.child(line().child(grow()).child(
                    action("remove-api", "Remove key", remove, p, cx).text_color(rgb(p.dim)),
                ));
            }
            deep.push(controls);
        }
        if usage_match && let Some(session) = self.current() {
            let u = &session.usage;
            usage.push(label(
                format!(
                    "{} {}   /   {} {}   /   {} {}",
                    tr("Input"),
                    u["input"],
                    tr("Output"),
                    u["output"],
                    tr("Cached"),
                    u["cached"].as_u64().map_or("—".into(), |v| v.to_string())
                ),
                p.dim,
            ));
            for (k, v) in u["limits"].as_object().into_iter().flatten() {
                usage.push(label(
                    format!("{k}: {}", v.as_str().unwrap_or_default()),
                    p.dim,
                ));
            }
        }
        [scope, defaults, chat, deep, usage]
            .into_iter()
            .filter_map(|g| g.render(p))
            .collect()
    }
    pub(super) fn connections(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = self.ink();
        let cfg = &self.settings.configured;
        let mut local = Group::new(Page::Hosts, "This computer", q);
        let mut remote = Group::new(Page::Hosts, "SSH", q);
        let changed = cfg.len() != self.hosts.len()
            || cfg.iter().zip(&self.hosts).any(|(a, b)| !same_host(a, b));
        let status = |n: usize| {
            let online = self.machines[n].online;
            row()
                .gap_2()
                .child(dot(if online { p.green } else { p.soft }))
                .child(label(
                    tr(if online { "online" } else { "Connecting…" }),
                    p.dim,
                ))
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
        if self.settings.host_error {
            if remote.matches(&["Add host", "Edit host", "Remove host"]) {
                remote.push(label(tr("Could not update hosts"), p.red));
            }
        } else {
            if changed && remote.matches(&["Add host", "Edit host", "Remove host"]) {
                remote.push(label(tr("Reopen Cosmos to apply connection changes."), p.dim).pb_2());
            }
            for (i, h) in cfg.iter().enumerate().skip(1) {
                if !remote.matches(&[
                    &h.name,
                    &h.ssh,
                    "Edit host",
                    "Remove host",
                    "Reload host",
                    "Host",
                ]) {
                    continue;
                }
                let active = self.hosts.iter().position(|a| same_host(a, h));
                let mut controls = line().gap_1().child(
                    stack()
                        .flex_1()
                        .child(text(h.name.clone()).truncate())
                        .child(label(h.ssh.clone(), p.dim).truncate()),
                );
                if let Some(n) = active {
                    controls = controls.child(status(n)).child(self.button(
                        ("reload-host", n),
                        I::RefreshCw,
                        "",
                        Do::Setting(Setting::Reload(n)),
                        cx,
                    ));
                } else {
                    controls = controls.child(label(tr("Pending restart"), p.dim));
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
                            .text_color(rgb(p.dim)),
                        ),
                );
                if let Some(n) = active
                    && !self.machines[n].error.is_empty()
                {
                    remote.push(label(clip(&self.machines[n].error, 180), p.red).py_2());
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
        let p = self.ink();
        let mut content = stack().gap_2();
        let (title, confirm, action) = match sheet {
            Sheet::EditHost(index) => {
                content = content
                    .child(label(tr("Name"), p.dim))
                    .child(Input::new(&self.settings.name))
                    .child(label(tr("SSH alias or address"), p.dim))
                    .child(Input::new(&self.settings.address))
                    .child(label(
                        tr("Reopen Cosmos to apply connection changes."),
                        p.dim,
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
                    .child(label(tr("Remote files will not be deleted."), p.dim));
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
        row()
            .absolute()
            .inset_0()
            .occlude()
            .justify_center()
            .bg(rgba(0x080b124d))
            .child(
                stack()
                    .w(px(418.))
                    .p_5()
                    .gap_4()
                    .bg(rgb(p.card))
                    .rounded_xl()
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(text(tr(title)).font_weight(FontWeight::SEMIBOLD))
                    .child(content)
                    .when(!self.settings.message.is_empty(), |s| {
                        s.child(label(clip(&self.settings.message, 180), p.red))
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
                    ),
            )
    }
}
