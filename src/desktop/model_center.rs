use super::super::model_menu::effort_label;
use super::*;

fn capacity(n: Option<u64>) -> String {
    n.map_or_else(|| tr("Unknown").into(), crate::formatter::tokens)
}
fn model_uses(
    data: &Snapshot,
    delegated: &HashSet<String>,
) -> std::collections::HashMap<String, Vec<&'static str>> {
    let mut uses: std::collections::HashMap<String, Vec<&'static str>> = Default::default();
    if let Some(name) = data.models.first() {
        uses.entry(name.clone()).or_default().push("Default");
    }
    if let Some((name, _)) = data
        .catalog
        .title_models()
        .find(|(_, c)| c.route == data.catalog.title_route)
    {
        uses.entry(name.into()).or_default().push("Session title");
    }
    if let Some(name) = data
        .subagent_settings
        .as_ref()
        .and_then(|s| s.model.as_ref())
    {
        uses.entry(name.clone()).or_default().push("Sub Agents");
    }
    for name in delegated {
        uses.entry(name.clone())
            .or_default()
            .push("Delegation policy");
    }
    if let Some(defaults) = &data.route_defaults {
        for (scope, choice) in defaults {
            let labels = uses.entry(choice.model.clone()).or_default();
            let tag = if scope == "cosmos" {
                "Cosmos"
            } else {
                "Agent default"
            };
            if !labels.contains(&tag) {
                labels.push(tag);
            }
        }
    }
    for session in &data.sessions {
        let labels = uses.entry(session.model.clone()).or_default();
        let tag = if session.personal {
            "Personal chats"
        } else {
            "Sessions"
        };
        if !labels.contains(&tag) {
            labels.push(tag);
        }
    }
    uses
}

struct ChannelGroup<'a> {
    provider: &'a str,
    total: usize,
    rows: Vec<(&'a String, &'a cosmos_agent::Capability)>,
}
impl<'a> ChannelGroup<'a> {
    fn new(provider: &'a str) -> Self {
        Self {
            provider,
            total: 0,
            rows: Vec::new(),
        }
    }
}
fn channel_groups<'a>(
    data: &'a Snapshot,
    query: &str,
    visibility: usize,
) -> std::collections::BTreeMap<ChannelKey, ChannelGroup<'a>> {
    let cat = &data.catalog;
    let mut groups = std::collections::BTreeMap::new();
    for ch in &cat.channels {
        groups.insert(
            ChannelKey::Custom(ch.id.clone()),
            ChannelGroup::new(&ch.name),
        );
    }
    // Built-in credentials can outlive a failed model discovery. Keep management reachable.
    if cat.deepseek {
        groups.insert(
            ChannelKey::Builtin("DeepSeek".into()),
            ChannelGroup::new("DeepSeek"),
        );
    }
    if cat.accounts.iter().any(|a| a.connected) {
        groups.insert(
            ChannelKey::Builtin("OpenAI".into()),
            ChannelGroup::new("OpenAI"),
        );
    }
    for name in &cat.directory {
        let Some(c) = cat.metadata.get(name) else {
            continue;
        };
        let group = groups
            .entry(ChannelKey::for_model(c))
            .or_insert_with(|| ChannelGroup::new(&c.provider));
        group.total += 1;
        let matches = match visibility {
            1 => c.preferences.favorite,
            2 => c.visible(),
            3 => c.preferences.hidden,
            4 => c.preferences.disabled,
            _ => true,
        };
        if matches
            && query.split_whitespace().all(|word| {
                [group.provider, &c.display, &c.id]
                    .iter()
                    .any(|s| s.to_lowercase().contains(word))
            })
        {
            group.rows.push((name, c));
        }
    }
    groups.retain(|_, group| {
        !group.rows.is_empty() || (visibility == 0 && group.provider.to_lowercase().contains(query))
    });
    groups
}

pub(super) fn model_label(data: &Snapshot, name: &str) -> String {
    let Some(c) = data.catalog.metadata.get(name) else {
        return name.to_owned();
    };
    let title = model_title(data, name);
    if c.display != c.id {
        format!("{title} · {}", c.id)
    } else {
        title
    }
}

impl Desk {
    pub(super) fn model_request(&self, action: &'static str, value: &str) -> Do {
        Do::Setting(Setting::ModelRequest(
            self.settings.scope,
            action,
            value.into(),
        ))
    }

    pub(crate) fn profile_uses(&self, data: &Snapshot, name: &str) -> String {
        model_uses(data, &self.settings.delegated)
            .remove(name)
            .unwrap_or_default()
            .into_iter()
            .map(tr)
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub(super) fn refresh_models(&self, pending: bool, cx: &Context<Self>) -> Stateful<Div> {
        self.button(
            "refresh-models",
            I::RefreshCw,
            if pending {
                "Refreshing…"
            } else {
                "Refresh models"
            },
            Do::Manage("refresh".into(), String::new()),
            cx,
        )
    }
    pub(super) fn title_settings(&self, data: &Snapshot, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let cat = &data.catalog;
        let model = match cat.title_route.as_str() {
            "" => tr("Same as session").to_owned(),
            "off" => tr("Off").to_owned(),
            route => cat
                .title_models()
                .find(|(_, c)| c.route == route)
                .map_or_else(
                    || tr("Model unavailable").into(),
                    |(name, _)| model_label(data, name),
                ),
        };
        let levels = cat.title_levels();
        let effort = if levels.contains(&cat.title_effort.as_str()) {
            effort_label(&cat.title_effort)
        } else {
            "Off or lowest".into()
        };
        let mut settings = stack().gap_2().child(
            line()
                .child(text(tr("Session title model")).flex_1())
                .child(picker(Picker::TitleModel, &model, p, cx)),
        );
        if cat.title_route != "off" {
            settings = settings
                .when(!levels.is_empty(), |s| {
                    s.child(
                        line()
                            .child(text(tr("Title reasoning effort")).flex_1())
                            .child(picker(Picker::TitleEffort, tr(&effort), p, cx)),
                    )
                })
                .child(label(
                    tr("Sends the first message text to the title model in a separate request."),
                    p.foreground.secondary,
                ));
        }
        settings
    }
    pub(super) fn model_filters(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        line()
            .gap_2()
            .flex_wrap()
            .child(
                line()
                    .gap_1()
                    .flex_1()
                    .min_w(px(174.))
                    .bg(p.surface.input)
                    .rounded_md()
                    .px_2()
                    .child(glyph(I::Search, 15.))
                    .child(
                        grow().child(
                            Input::new(&self.settings.model_search)
                                .appearance(false)
                                .bordered(false)
                                .cleanable(true),
                        ),
                    ),
            )
            .child(picker(
                Picker::Visibility,
                tr(MODEL_FILTERS[self.settings.visibility]),
                p,
                cx,
            ))
            .child(self.primary(
                "go-providers",
                I::Plus,
                "Connect provider",
                Do::Setting(Setting::ModelPage(ModelPage::Connect)),
                cx,
            ))
    }
    pub(super) fn model_directory(&self, data: &Snapshot, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let cat = &data.catalog;
        let query = self
            .settings
            .model_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let uses = model_uses(data, &self.settings.delegated);
        let groups = channel_groups(data, &query, self.settings.visibility);
        let mut list = stack().gap_3().child(
            line()
                .gap_1()
                .child(label(
                    format!("{} · {}", tr("Channels"), groups.len()),
                    p.foreground.secondary,
                ))
                .child(grow())
                .child(
                    label(
                        tr("Credentials and requests stay on this host."),
                        p.foreground.secondary,
                    )
                    .truncate(),
                )
                .child(
                    click(
                        "refresh-model-list",
                        Do::Manage("refresh".into(), String::new()),
                        cx,
                    )
                    .size(px(30.))
                    .justify_center()
                    .rounded_md()
                    .text_color(p.foreground.secondary)
                    .hover(move |s| s.bg(p.interaction.hover))
                    .child(glyph(I::RefreshCw, 15.))
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new(tr("Refresh models")).build(w, cx)
                    }),
                ),
        );
        if groups.is_empty() {
            return list.child(
                label(tr("No models found"), p.foreground.secondary)
                    .py_4()
                    .text_center(),
            );
        }
        for (
            key,
            ChannelGroup {
                provider,
                total,
                rows,
            },
        ) in groups
        {
            let folded = if query.is_empty() && self.settings.visibility == 0 {
                self.settings.folded.contains(&key)
            } else {
                self.settings.filtered_folds.contains(&key)
            };
            let id = format!("{key:?}");
            let add = match &key {
                ChannelKey::Custom(id) => Setting::Sheet(Sheet::Catalog(id.clone())),
                ChannelKey::Builtin(name) => {
                    Setting::ModelPage(ModelPage::AddBuiltin(name.clone()))
                }
            };
            let mut card = stack()
                .rounded_xl()
                .border_1()
                .border_color(p.border.default)
                .px_3()
                .py_1()
                .child(
                    line()
                        .min_h(px(52.))
                        .gap_1()
                        .child(
                            click(
                                format!("fold-{id}"),
                                Do::Setting(Setting::FoldProvider(key.clone())),
                                cx,
                            )
                            .min_w_0()
                            .flex_1()
                            .gap_2()
                            .rounded_md()
                            .py_1()
                            .hover(move |s| s.bg(p.interaction.hover))
                            .child(glyph(
                                if folded {
                                    I::ChevronRight
                                } else {
                                    I::ChevronDown
                                },
                                14.,
                            ))
                            .child(
                                row()
                                    .size(px(32.))
                                    .flex_shrink_0()
                                    .justify_center()
                                    .rounded_lg()
                                    .bg(p.accent.subtle)
                                    .text_color(p.accent.text)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(
                                        provider
                                            .chars()
                                            .next()
                                            .unwrap_or('?')
                                            .to_uppercase()
                                            .to_string(),
                                    ),
                            )
                            .child(
                                text(provider.to_owned())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                label(
                                    format!("· {total} {}", tr("Models")),
                                    p.foreground.secondary,
                                )
                                .flex_shrink_0(),
                            ),
                        )
                        .when(cat.profiles_supported, |s| {
                            s.child(
                                self.button(
                                    format!("add-{id}"),
                                    I::Plus,
                                    "Add models",
                                    Do::Setting(add),
                                    cx,
                                )
                                .text_color(p.accent.text),
                            )
                        })
                        .child(
                            self.button(
                                format!("manage-{id}"),
                                I::SlidersHorizontal,
                                "",
                                Do::Setting(Setting::ModelPage(ModelPage::Manage(key))),
                                cx,
                            )
                            .tooltip(|w, cx| {
                                gpui_component::tooltip::Tooltip::new(tr("Manage channel"))
                                    .build(w, cx)
                            }),
                        ),
                );
            if !folded {
                let mut body = stack().border_t_1().border_color(p.border.default).py_1();
                if rows.is_empty() {
                    body = body.child(
                        label(tr("No models found"), p.foreground.secondary)
                            .py_2()
                            .pl_5(),
                    );
                }
                for (name, c) in rows {
                    let mut badges: Vec<_> = uses
                        .get(name)
                        .into_iter()
                        .flatten()
                        .map(|t| tr(t))
                        .collect();
                    if !c.visible() {
                        badges.push(tr(if c.preferences.disabled {
                            "Disabled"
                        } else {
                            "Hidden"
                        }));
                    }
                    let tags = badges.join(" · ");
                    let tip = format!(
                        "{} · {} · {} · {}  {}",
                        provider, c.display, c.id, name, tags
                    );
                    let route = c.route.clone();
                    let quick =
                        |change| Setting::QuickModel(self.settings.scope, c.route.clone(), change);
                    body = body.child(
                        line()
                            .gap_1()
                            .min_h(px(44.))
                            .pl_4()
                            .rounded_md()
                            .hover(move |s| s.bg(p.interaction.hover))
                            .child(
                                click(
                                    format!("model-{}", c.route),
                                    Do::Setting(Setting::SelectModel(c.route.clone())),
                                    cx,
                                )
                                .flex_1()
                                .min_w_0()
                                .gap_2()
                                .py_2()
                                .child(
                                    text(c.display.clone())
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate(),
                                )
                                .when(!tags.is_empty(), |s| {
                                    s.child(
                                        label(tags, p.accent.text)
                                            .text_size(px(11.))
                                            .px_1()
                                            .rounded_md()
                                            .bg(p.accent.subtle)
                                            .max_w(relative(0.48))
                                            .truncate(),
                                    )
                                })
                                .tooltip(move |w, cx| {
                                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                                }),
                            )
                            .child(
                                label(capacity(c.window()), p.foreground.secondary)
                                    .text_size(px(12.))
                                    .mr_1(),
                            )
                            .child(
                                self.button(
                                    format!("fav-{}", c.route),
                                    I::Star,
                                    "",
                                    Do::Setting(quick(QuickChange::Favorite)),
                                    cx,
                                )
                                .text_color(if c.preferences.favorite {
                                    p.accent.text
                                } else {
                                    p.foreground.muted
                                })
                                .when(c.preferences.favorite, |s| s.bg(p.accent.subtle))
                                .tooltip(|w, cx| {
                                    gpui_component::tooltip::Tooltip::new(tr("Favorites"))
                                        .build(w, cx)
                                }),
                            )
                            .child(
                                toggle(
                                    format!("visible-{}", c.route),
                                    c.visible(),
                                    quick(QuickChange::Visibility),
                                    p,
                                    cx,
                                )
                                .tooltip(|w, cx| {
                                    gpui_component::tooltip::Tooltip::new(tr(
                                        "Show in model picker",
                                    ))
                                    .build(w, cx)
                                }),
                            )
                            .child(
                                row()
                                    .id(format!("more-{}", c.route))
                                    .cursor_pointer()
                                    .on_click(cx.listener(
                                        move |desk, event: &ClickEvent, w, cx| {
                                            desk.settings.action_route.clone_from(&route);
                                            desk.settings.picker = Some((
                                                Picker::ModelActions,
                                                Bounds::new(event.position(), Default::default()),
                                            ));
                                            desk.focus.focus(w, cx);
                                            cx.stop_propagation();
                                            cx.notify();
                                        },
                                    ))
                                    .size(px(30.))
                                    .justify_center()
                                    .rounded_md()
                                    .text_color(p.foreground.secondary)
                                    .hover(move |s| s.bg(p.interaction.hover))
                                    .child(glyph(I::Ellipsis, 15.))
                                    .tooltip(|w, cx| {
                                        gpui_component::tooltip::Tooltip::new(tr("Manage"))
                                            .build(w, cx)
                                    }),
                            ),
                    );
                }
                card = card.child(body);
            }
            list = list.child(card);
        }
        list
    }
    pub(super) fn model_actions(&self) -> Vec<(String, bool, Do)> {
        let data = &self.machines[self.settings.scope].data;
        let cat = &data.catalog;
        let Some((name, c)) = cat
            .metadata
            .iter()
            .find(|(_, c)| c.route == self.settings.action_route)
        else {
            return Vec::new();
        };
        let mut options = Vec::new();
        let mut push = |title: &str, action| options.push((tr(title).to_owned(), false, action));
        push(
            "Model settings",
            Do::Setting(Setting::SelectModel(c.route.clone())),
        );
        if c.visible() && data.models.first() != Some(name) {
            push("Set as Host default", self.model_request("default", name));
        }
        if cat.profiles_supported {
            push(
                "Test model",
                Do::Setting(Setting::Sheet(Sheet::TestModel(name.clone()))),
            );
            push(
                "Copy as new profile",
                Do::Setting(Setting::Sheet(Sheet::CopyProfile(name.clone()))),
            );
        }
        push(
            "Manage channel",
            Do::Setting(Setting::ModelPage(ModelPage::Manage(
                ChannelKey::for_model(c),
            ))),
        );
        if cat.profiles_supported && c.profile {
            push(
                "Remove profile",
                Do::Setting(Setting::Sheet(Sheet::RemoveProfile(name.clone()))),
            );
        }
        options
    }
    pub(super) fn directory_rows(&self, g: &mut Group<'_>, data: &Snapshot, cx: &Context<Self>) {
        let p = cx.ink();
        let cat = &data.catalog;
        let mut names = cat
            .directory
            .iter()
            .filter_map(|name| cat.metadata.get(name))
            .filter(|c| {
                g.matches(&[&c.provider, &c.display, &c.id, "Context length"])
                    || c.profile && g.matches(&["Profile name"])
                    || c.supports_max_tokens && g.matches(&["Output token limit"])
                    || c.priority && g.matches(&["Fast mode"])
                    || !c.levels.is_empty() && g.matches(&["Reasoning"])
                    || c.preferences.favorite && g.matches(&["Favorites"])
            })
            .collect::<Vec<_>>();
        names.sort_by_key(|c| (!c.preferences.favorite, &c.provider));
        for (i, c) in names.into_iter().enumerate() {
            let mode = if c.preferences.disabled {
                "Disabled"
            } else if c.preferences.hidden {
                "Hidden"
            } else {
                ""
            };
            let mut summary = vec![capacity(c.window())];
            if !c.levels.is_empty() {
                summary.push(tr(&effort_label(c.level(""))).to_string())
            }
            if c.priority && c.preferences.fast {
                summary.push("Fast".into())
            }
            g.push(
                click(
                    ("configure-model", i),
                    Do::Setting(Setting::SelectModel(c.route.clone())),
                    cx,
                )
                .py_2()
                .px_1()
                .gap_2()
                .rounded_md()
                .hover(move |s| s.bg(p.interaction.hover))
                .when(c.preferences.favorite, |s| {
                    s.child(div().text_color(p.accent.text).child(glyph(I::Star, 14.)))
                })
                .child(
                    stack()
                        .flex_1()
                        .child(text(c.display.clone()).truncate())
                        .child(
                            label(format!("{} · {}", c.provider, c.id), p.foreground.secondary)
                                .truncate(),
                        ),
                )
                .child(label(tr(mode), p.accent.text))
                .child(label(summary.join(" · "), p.foreground.secondary))
                .child(glyph(I::ChevronRight, 14.)),
            );
        }
    }
    pub(super) fn channel_rows(&self, g: &mut Group<'_>, data: &Snapshot, cx: &Context<Self>) {
        let p = cx.ink();
        let cat = &data.catalog;
        let manage = if g.query.is_empty() {
            match &self.settings.model_page {
                ModelPage::Manage(ChannelKey::Custom(id)) => Some(id),
                _ => None,
            }
        } else {
            None
        };
        if manage.is_none() {
            g.push(
                line()
                    .py_2()
                    .flex_wrap()
                    .child(self.primary(
                        "add-channel",
                        I::Plus,
                        "Add provider",
                        Do::Setting(Setting::Sheet(Sheet::Channel(String::new()))),
                        cx,
                    ))
                    .children(cosmos_agent::CHANNEL_PRESETS.into_iter().enumerate().map(
                        |(i, (name, url))| {
                            action(
                                ("mimo-preset", i),
                                name,
                                Do::Setting(Setting::PresetChannel(name, url)),
                                p,
                                cx,
                            )
                        },
                    ))
                    .child(label(
                        tr("Compatible API or local server"),
                        p.foreground.secondary,
                    )),
            );
        }
        if g.query.is_empty() && manage.is_none() {
            return;
        }
        for (i, ch) in cat.channels.iter().enumerate() {
            if manage.is_some_and(|id| id != &ch.id)
                || !g.matches(&[
                    &ch.name,
                    "Base URL",
                    "API Key",
                    "Fetch catalog",
                    "Test connection",
                    "Add models",
                ])
            {
                continue;
            }
            let count = cat
                .directory
                .iter()
                .filter_map(|key| cat.metadata.get(key))
                .filter(|c| c.channel == ch.id)
                .count();
            let mut card = stack()
                .py_3()
                .gap_1()
                .child(
                    line()
                        .gap_1()
                        .child(
                            text(ch.name.clone())
                                .font_weight(FontWeight::SEMIBOLD)
                                .flex_1()
                                .truncate(),
                        )
                        .child(label(
                            if ch.authenticated {
                                "API Key"
                            } else {
                                tr("No key")
                            },
                            p.foreground.secondary,
                        ))
                        .child(action(
                            ("edit-channel", i),
                            "Edit",
                            Do::Setting(Setting::Sheet(Sheet::Channel(ch.id.clone()))),
                            p,
                            cx,
                        ))
                        .child(
                            action(
                                ("remove-channel", i),
                                "Remove",
                                Do::Setting(Setting::Sheet(Sheet::RemoveChannel(
                                    ch.id.clone(),
                                    ch.name.clone(),
                                ))),
                                p,
                                cx,
                            )
                            .text_color(p.status.error),
                        ),
                )
                .child(
                    label(
                        format!("Chat Completions · {}", ch.url),
                        p.foreground.secondary,
                    )
                    .truncate(),
                );
            if ch.legacy && cat.profiles_supported {
                card = card.child(label(
                    tr("Legacy provider · refresh updates its built-in models"),
                    p.status.warning,
                ));
            }
            let controls = line()
                .gap_1()
                .flex_wrap()
                .child(label(
                    format!(
                        "{} {}",
                        if cat.profiles_supported {
                            count
                        } else {
                            ch.count
                        },
                        tr("Models")
                    ),
                    p.foreground.secondary,
                ))
                .child(grow())
                .when(cat.profiles_supported, |d| {
                    d.child(action(
                        ("test-channel", i),
                        "Test connection",
                        self.model_request("test_channel", &ch.id),
                        p,
                        cx,
                    ))
                })
                .child(action(
                    ("refresh-channel", i),
                    "Fetch catalog",
                    self.model_request("refresh_channel", &ch.id),
                    p,
                    cx,
                ))
                .when(cat.profiles_supported, |d| {
                    d.child(command(
                        ("add-models", i),
                        &format!("{} ({})", tr("Add models"), ch.directory.len()),
                        Do::Setting(Setting::Sheet(Sheet::Catalog(ch.id.clone()))),
                        p,
                        cx,
                    ))
                });
            g.push(card.child(controls));
        }
    }

    pub(super) fn catalog_form(&self, id: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let cat = &self.machines[self.settings.scope].data.catalog;
        let Some(ch) = cat.channels.iter().find(|ch| ch.id == id) else {
            return text(tr("Invalid channel"));
        };
        let search = self
            .settings
            .catalog_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let added = cat
            .metadata
            .values()
            .filter(|c| c.channel == id)
            .map(|c| c.id.as_str())
            .collect::<HashSet<_>>();
        let mut form = stack()
            .gap_2()
            .child(
                line()
                    .child(
                        text(ch.name.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .flex_1(),
                    )
                    .child(action(
                        "fetch-in-catalog",
                        "Fetch catalog",
                        self.model_request("refresh_channel", id),
                        p,
                        cx,
                    )),
            )
            .when(self.machines[self.settings.scope].pending, |s| {
                s.child(label(tr("Waiting for Host…"), p.status.running))
            })
            .child(label(tr("Manual model ID"), p.foreground.secondary))
            .child(Input::new(&self.settings.manual_id).bg(p.surface.input));
        if ch.directory.is_empty() {
            return form.child(label(
                tr("Enter a model ID or fetch the catalog."),
                p.foreground.secondary,
            ));
        }
        form = form
            .child(label(
                format!(
                    "{} · {} / {}",
                    tr("Search models"),
                    self.settings.catalog_ids.len(),
                    ch.directory.len()
                ),
                p.foreground.secondary,
            ))
            .child(
                Input::new(&self.settings.catalog_search)
                    .bg(p.surface.input)
                    .cleanable(true),
            );
        let choices = ch
            .directory
            .iter()
            .filter(|c| {
                search.is_empty()
                    || c.id.to_lowercase().contains(&search)
                    || c.display.to_lowercase().contains(&search)
            })
            .map(|c| (c.id.clone(), added.contains(c.id.as_str())))
            .collect::<Vec<_>>();
        if choices.is_empty() {
            return form.child(label(tr("No models found"), p.foreground.secondary));
        }
        let count = choices.len();
        form.child(
            gpui::uniform_list(
                "provider-catalog",
                count,
                cx.processor(move |desk, range: std::ops::Range<usize>, _, cx| {
                    let p = cx.ink();
                    range
                        .map(|index| {
                            let (id, added) = &choices[index];
                            let selected = desk.settings.catalog_ids.contains(id);
                            click(
                                ("catalog-choice", index),
                                Do::Setting(Setting::PickCatalog(id.clone())),
                                cx,
                            )
                            .w_full()
                            .h(px(36.))
                            .gap_2()
                            .px_2()
                            .rounded_md()
                            .hover(move |d| d.bg(p.interaction.hover))
                            .when(selected, |d| d.bg(p.interaction.selected))
                            .child(
                                div()
                                    .size(px(17.))
                                    .flex_shrink_0()
                                    .border_1()
                                    .border_color(p.border.strong)
                                    .rounded_sm()
                                    .when(selected, |d| {
                                        d.text_color(p.accent.text).child(glyph(I::Check, 14.))
                                    }),
                            )
                            .child(text(id.clone()).truncate().flex_1())
                            .when(*added, |d| {
                                d.child(
                                    label(tr("Added · create another profile"), p.accent.text)
                                        .max_w(relative(0.55))
                                        .truncate(),
                                )
                            })
                        })
                        .collect()
                }),
            )
            .w_full()
            .h(px(36. * count.min(7) as f32)),
        )
    }
    pub(super) fn model_editor(
        &self,
        data: &Snapshot,
        name: &str,
        c: &cosmos_agent::Capability,
        cx: &Context<Self>,
    ) -> Div {
        let p = cx.ink();
        let draft = &self.settings.model;
        let default = data.models.first().is_some_and(|n| n == name);
        let favorite = if draft.favorite {
            p.accent.text
        } else {
            p.foreground.muted
        };
        let mut body = stack()
            .w_full()
            .max_w_full()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(p.border.default)
            .gap_2()
            .child(
                line()
                    .gap_1()
                    .pb_2()
                    .border_b_1()
                    .border_color(p.border.default)
                    .child(
                        stack()
                            .flex_1()
                            .child(
                                text(c.display.clone())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                label(
                                    format!("{} · {} · {}", c.provider, c.id, name),
                                    p.foreground.secondary,
                                )
                                .truncate(),
                            ),
                    )
                    .child(
                        self.button("favorite", I::Star, "", Do::Setting(Setting::Favorite), cx)
                            .text_color(favorite)
                            .when(draft.favorite, |s| s.bg(p.accent.subtle))
                            .tooltip(|w, cx| {
                                gpui_component::tooltip::Tooltip::new(tr("Favorites")).build(w, cx)
                            }),
                    ),
            );
        if data.catalog.profiles_supported {
            body = body.child(
                line()
                    .gap_1()
                    .flex_wrap()
                    .child(action(
                        "copy-profile",
                        "Copy as new profile",
                        Do::Setting(Setting::Sheet(Sheet::CopyProfile(name.into()))),
                        p,
                        cx,
                    ))
                    .child(action(
                        "test-profile",
                        "Test model",
                        Do::Setting(Setting::Sheet(Sheet::TestModel(name.into()))),
                        p,
                        cx,
                    ))
                    .when(c.profile, |d| {
                        d.child(
                            action(
                                "remove-profile",
                                "Remove",
                                Do::Setting(Setting::Sheet(Sheet::RemoveProfile(name.into()))),
                                p,
                                cx,
                            )
                            .text_color(p.status.error),
                        )
                    }),
            );
            if c.profile {
                body = body.child(
                    stack()
                        .gap_1()
                        .child(label(tr("Profile name"), p.foreground.primary))
                        .child(Input::new(&self.settings.profile_name).bg(p.surface.input)),
                );
            }
        }
        if default {
            body = body.child(
                line()
                    .gap_2()
                    .rounded_md()
                    .px_2()
                    .h(px(28.))
                    .bg(p.accent.subtle)
                    .text_color(p.accent.text)
                    .child(glyph(I::Check, 14.))
                    .child(label(tr("Host default"), p.accent.text)),
            );
        } else if c.visible() {
            body = body.child(
                self.button(
                    "set-default",
                    I::Plus,
                    "Set as Host default",
                    self.model_request("default", name),
                    cx,
                )
                .justify_start()
                .bg(p.surface.subtle),
            );
        }
        let state = if draft.disabled {
            2
        } else if draft.hidden {
            1
        } else {
            0
        };
        let mut modes = line()
            .gap_0p5()
            .p_0p5()
            .rounded_lg()
            .bg(p.surface.subtle)
            .flex_wrap();
        for (i, title) in ["Enabled", "Hidden", "Disabled"].into_iter().enumerate() {
            modes = modes.child(
                action(
                    ("model-state", i),
                    title,
                    Do::Setting(Setting::ModelState(i as u8)),
                    p,
                    cx,
                )
                .justify_center()
                .text_size(px(12.))
                .flex_grow(1.)
                .when(state == i, |s| s.bg(p.surface.elevated).shadow_sm())
                .when(state != i, |s| s.text_color(p.foreground.secondary)),
            );
        }
        let raw = self.settings.tokens.read(cx).value();
        let preview = if raw.trim().is_empty() {
            Some(c.automatic_window())
        } else {
            crate::settings::tokens(&raw)
                .filter(|n| c.valid_window(*n))
                .map(Some)
        };
        let max = c.maximum.filter(|_| c.reported_maximum);
        let hint = format!(
            "{} {} · {} {} · {} {}\n{}",
            tr("Recommended"),
            capacity(c.recommended),
            tr("Known maximum"),
            capacity(max),
            tr("In use"),
            capacity(c.window()),
            tr("Blank follows discovery. Verify larger windows with your provider.")
        );
        body = body.child(modes).child(
            stack()
                .gap_1()
                .child(
                    line()
                        .gap_1()
                        .child(label(tr("Context length"), p.foreground.primary).flex_1())
                        .child(label(
                            format!("{} {}", tr("In use"), capacity(c.window())),
                            p.foreground.secondary,
                        )),
                )
                .child(
                    div()
                        .id("context-input")
                        .child(Input::new(&self.settings.tokens).bg(p.surface.input))
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                        }),
                )
                .when_some(preview, |s, window| {
                    s.child(
                        label(
                            format!(
                                "{} {} · {} {}",
                                tr("After saving"),
                                capacity(window),
                                tr("Compression budget"),
                                capacity(Some(c.budget_for(window)))
                            ),
                            p.foreground.secondary,
                        )
                        .text_size(px(11.)),
                    )
                }),
        );
        if c.supports_max_tokens {
            body = body.child(
                stack()
                    .gap_1()
                    .child(label(
                        format!(
                            "{} · {} {}",
                            tr("Output token limit"),
                            tr("Known maximum"),
                            capacity(c.output)
                        ),
                        p.foreground.primary,
                    ))
                    .child(Input::new(&self.settings.output_tokens).bg(p.surface.input)),
            );
        }
        if !c.levels.is_empty() {
            let mut options = line()
                .flex_wrap()
                .gap_0p5()
                .rounded_lg()
                .p_0p5()
                .bg(p.surface.subtle);
            for (i, id) in std::iter::once(None)
                .chain(c.levels.iter().map(Some))
                .enumerate()
            {
                let title = id.map_or_else(|| tr("Default").to_string(), |s| effort_label(s));
                let selected = draft.effort.as_ref() == id;
                options = options.child(
                    action(
                        ("default-effort", i),
                        &title,
                        Do::Setting(Setting::DefaultEffort(id.cloned())),
                        p,
                        cx,
                    )
                    .text_size(px(12.))
                    .px_1()
                    .justify_center()
                    .flex_grow(1.)
                    .when(selected, |s| s.bg(p.surface.elevated).shadow_sm())
                    .when(!selected, |s| s.text_color(p.foreground.secondary)),
                );
            }
            body = body.child(
                stack()
                    .gap_1()
                    .child(label(
                        format!(
                            "{} · {}",
                            tr("Default effort"),
                            tr(&effort_label(&c.default_level))
                        ),
                        p.foreground.primary,
                    ))
                    .child(options),
            );
        }
        if c.priority {
            body = body.child(
                line()
                    .child(label(tr("Fast mode"), p.foreground.primary).flex_1())
                    .child(toggle("default-fast", draft.fast, Setting::Fast, p, cx)),
            );
        }
        if !self.settings.message.is_empty() {
            body = body.child(label(clip(&self.settings.message, 180), p.status.error));
        } else if preview.is_none() {
            body = body.child(label(tr("Invalid context length"), p.status.error));
        }
        body.child(
            line()
                .gap_1()
                .flex_wrap()
                .pt_2()
                .border_t_1()
                .border_color(p.border.default)
                .child(
                    action(
                        "auto-model",
                        "Restore auto",
                        Do::Setting(Setting::Auto),
                        p,
                        cx,
                    )
                    .text_color(p.foreground.secondary),
                )
                .child(grow())
                .child(self.primary(
                    "save-model",
                    I::Check,
                    "Save",
                    Do::Setting(Setting::SaveModel(self.settings.scope, c.route.clone())),
                    cx,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ChannelKey, HashSet, Snapshot, channel_groups, model_uses};
    #[test]
    fn channel_search_preserves_identity_and_empty_connections() {
        let mut data = Snapshot::default();
        data.catalog.deepseek = true;
        for key in ["first", "second"] {
            data.catalog.directory.push(key.into());
            let mut c = cosmos_agent::Capability {
                channel: key.into(),
                id: "raw-id".into(),
                display: "Daily".into(),
                provider: "Studio".into(),
                route: key.into(),
                ..Default::default()
            };
            c.preferences.favorite = key == "second";
            c.preferences.hidden = key == "first";
            data.catalog.metadata.insert(key.into(), c);
        }
        let all = channel_groups(&data, "", 0);
        assert_eq!(all.len(), 3);
        assert!(all[&ChannelKey::Builtin("DeepSeek".into())].rows.is_empty());
        assert_eq!(channel_groups(&data, "studio raw-id", 0).len(), 2);
        let favorites = channel_groups(&data, "daily", 1);
        assert_eq!(favorites.len(), 1);
        assert_eq!(
            favorites[&ChannelKey::Custom("second".into())].rows[0].0,
            "second"
        );
        assert_eq!(channel_groups(&data, "", 3).len(), 1);
        assert!(channel_groups(&data, "", 4).is_empty());
    }
    #[test]
    fn purposes_are_bound_to_profiles_not_shared_model_ids() {
        let mut data = Snapshot::default();
        for key in ["profile:daily", "profile:deep"] {
            data.catalog.directory.push(key.into());
            data.catalog.metadata.insert(
                key.into(),
                cosmos_agent::Capability {
                    profile: true,
                    id: "same-model".into(),
                    provider: "same-provider".into(),
                    route: key.into(),
                    ..Default::default()
                },
            );
        }
        data.models.push("profile:daily".into());
        data.catalog.title_route = "profile:deep".into();
        let uses = model_uses(&data, &HashSet::from(["profile:daily".into()]));
        assert_eq!(uses["profile:daily"], ["Default", "Delegation policy"]);
        assert_eq!(uses["profile:deep"], ["Session title"]);
    }
}
