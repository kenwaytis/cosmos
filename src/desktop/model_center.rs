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

impl Desk {
    pub(super) fn model_request(&self, action: &'static str, value: &str) -> Do {
        Do::Setting(Setting::ModelRequest(
            self.settings.scope,
            action,
            value.into(),
        ))
    }

    pub(super) fn profile_uses(&self, data: &Snapshot, name: &str) -> String {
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
    pub(super) fn default_card(&self, data: &Snapshot, name: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let (display, provider) = data
            .catalog
            .metadata
            .get(name)
            .map_or((name, ""), |c| (c.display.as_str(), c.provider.as_str()));
        let mut card = line()
            .relative()
            .overflow_hidden()
            .min_h(px(68.))
            .rounded_lg()
            .px_4()
            .bg(p.accent.subtle);
        // Concentric orbits are clipped to the card, behind the controls.
        for i in 0..9 {
            let r = 32. + i as f32 * 7.;
            card = card.child(
                div()
                    .absolute()
                    .size(px(r * 2.))
                    .right(px(153. - r))
                    .top(px(61. - r))
                    .rounded_full()
                    .border_1()
                    .border_color(p.accent.text.opacity(0.14)),
            );
        }
        card.child(
            stack()
                .flex_1()
                .gap_1()
                .child(label(tr("Host default"), p.accent.text))
                .child(
                    line()
                        .gap_2()
                        .child(
                            text(display.to_owned())
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .when(!provider.is_empty(), |s| {
                            s.child(label(provider.to_owned(), p.foreground.secondary).truncate())
                        }),
                ),
        )
        .child(picker(Picker::Model, tr("Switch"), p, cx))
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
                    |(name, _)| model_title(data, name),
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
                .child(
                    line()
                        .child(text(tr("Title reasoning effort")).flex_1())
                        .child(picker(Picker::TitleEffort, tr(&effort), p, cx)),
                )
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
                Picker::Channel,
                if self.settings.filter.is_empty() {
                    tr("All providers")
                } else {
                    &self.settings.filter
                },
                p,
                cx,
            ))
            .child(picker(
                Picker::Visibility,
                tr(MODEL_FILTERS[self.settings.visibility]),
                p,
                cx,
            ))
            .child(self.primary(
                "go-providers",
                I::Plus,
                "Add models",
                Do::Setting(Setting::Tab(true)),
                cx,
            ))
    }
    pub(super) fn model_directory(&self, data: &Snapshot, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let cat = &data.catalog;
        let mut providers = std::collections::BTreeMap::new();
        let mut selected = None;
        let uses = model_uses(data, &self.settings.delegated);
        let query = self
            .settings
            .model_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        for name in &cat.directory {
            let Some(c) = cat
                .metadata
                .get(name)
                .filter(|c| self.settings.includes(c, &query))
            else {
                continue;
            };
            if c.route == self.settings.selected_model {
                selected = Some((name, c));
            }
            providers
                .entry(&c.provider)
                .or_insert_with(Vec::new)
                .push((name, c));
        }
        let Some((name, c)) = selected else {
            return label(tr("No models found"), p.foreground.secondary)
                .py_4()
                .text_center();
        };
        let mut tree = col()
            .id("model-tree")
            .overflow_y_scroll()
            .max_h(px(412.))
            .flex_1()
            .min_w(px(188.))
            .max_w_full()
            .gap_1();
        for (provider, models) in providers {
            let folded = self.settings.folded.contains(provider);
            tree = tree.child(
                click(
                    format!("provider-{provider}"),
                    Do::Setting(Setting::FoldProvider(provider.clone())),
                    cx,
                )
                .flex_shrink_0()
                .rounded_md()
                .px_1()
                .py_1()
                .gap_2()
                .hover(move |s| s.bg(p.interaction.hover))
                .text_color(p.foreground.secondary)
                .child(glyph(
                    if folded {
                        I::ChevronRight
                    } else {
                        I::ChevronDown
                    },
                    14.,
                ))
                .child(glyph(I::Boxes, 15.))
                .child(
                    label(provider.clone(), p.foreground.primary)
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(label(models.len().to_string(), p.foreground.secondary)),
            );
            if folded {
                continue;
            }
            let mut branch = stack()
                .ml_3()
                .pl_1()
                .border_l_1()
                .border_color(p.border.default)
                .gap_0p5();
            for (key, m) in models {
                let active = key == name;
                let mut badges: Vec<_> =
                    uses.get(key).into_iter().flatten().map(|t| tr(t)).collect();
                let badge = if m.preferences.disabled {
                    "Disabled"
                } else if m.preferences.hidden {
                    "Hidden"
                } else {
                    ""
                };
                if !badge.is_empty() {
                    badges.push(tr(badge));
                }
                let tags = badges.join(" · ");
                let tip = format!(
                    "{} · {} · {}  {}",
                    m.display,
                    m.id,
                    capacity(m.window()),
                    tags
                );
                branch = branch.child(
                    click(
                        format!("model-{}", m.route),
                        Do::Setting(Setting::SelectModel(m.route.clone())),
                        cx,
                    )
                    .min_w_0()
                    .py_1()
                    .min_h(px(48.))
                    .px_2()
                    .gap_1()
                    .rounded_md()
                    .when(active, |s| {
                        s.bg(p.interaction.selected)
                            .text_color(p.interaction.selected_foreground)
                    })
                    .when(!active, |s| s.hover(move |s| s.bg(p.interaction.hover)))
                    .child(
                        stack()
                            .flex_1()
                            .child(
                                line()
                                    .gap_1()
                                    .child(
                                        text(m.display.clone())
                                            .text_size(px(13.))
                                            .flex_1()
                                            .truncate(),
                                    )
                                    .when(m.preferences.favorite, |s| s.child(glyph(I::Star, 12.))),
                            )
                            .child(
                                label(m.id.clone(), p.foreground.secondary)
                                    .text_size(px(12.))
                                    .truncate(),
                            )
                            .when(!tags.is_empty(), |s| {
                                s.child(label(tags, p.accent.text).text_size(px(11.)).truncate())
                            }),
                    )
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    }),
                );
            }
            tree = tree.child(branch);
        }
        line()
            .items_start()
            .flex_wrap()
            .child(tree)
            .child(self.model_editor(data, name, c, cx))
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
                .children(cosmos_agent::MIMO_PRESETS.into_iter().enumerate().map(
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
        for (i, ch) in cat.channels.iter().enumerate() {
            if !g.matches(&[
                &ch.name,
                "Base URL",
                "API Key",
                "Fetch catalog",
                "Test connection",
                "Add models",
            ]) {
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
                .child(action(
                    ("channel-models", i),
                    &format!(
                        "{} {}",
                        if cat.profiles_supported {
                            count
                        } else {
                            ch.count
                        },
                        tr("My models")
                    ),
                    Do::Setting(Setting::ChannelFilter(ch.name.clone())),
                    p,
                    cx,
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
            .child(text(ch.name.clone()).font_weight(FontWeight::SEMIBOLD))
            .child(label(tr("Manual model ID"), p.foreground.secondary))
            .child(Input::new(&self.settings.manual_id).bg(p.surface.input));
        if ch.directory.is_empty() {
            return form.child(label(
                tr("No catalog yet. Enter an ID or go back and fetch the catalog."),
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
    fn model_editor(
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
            .flex_1()
            .flex_grow(1.45)
            .min_w(px(300.))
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
                            .child(label(c.id.clone(), p.foreground.secondary).truncate()),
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
    use super::{HashSet, Snapshot, model_uses};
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
