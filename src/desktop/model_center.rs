use super::super::model_menu::effort_label;
use super::*;

fn capacity(n: Option<u64>) -> String {
    n.map_or_else(|| tr("Unknown").into(), crate::formatter::tokens)
}
impl Desk {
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
                .child(label(tr("New session default"), p.accent.text))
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
    pub(super) fn model_filters(&self, pending: bool, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        line()
            .gap_2()
            .flex_wrap()
            .child(picker(
                Picker::Channel,
                if self.settings.filter.is_empty() {
                    tr("All channels")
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
            .child(grow())
            .child(self.refresh_models(pending, cx))
    }
    pub(super) fn model_directory(&self, data: &Snapshot, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let cat = &data.catalog;
        let mut providers = std::collections::BTreeMap::new();
        let mut selected = None;
        for name in &cat.directory {
            let Some(c) = cat.metadata.get(name).filter(|c| self.settings.includes(c)) else {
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
            .w(relative(0.40))
            .min_w_0()
            .flex_shrink_0()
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
                let badge = if m.preferences.disabled {
                    "Disabled"
                } else if m.preferences.hidden {
                    "Hidden"
                } else if data.models.first() == Some(key) {
                    "Default"
                } else {
                    ""
                };
                let tip = format!("{} · {} · {}", m.display, m.id, capacity(m.window()));
                branch = branch.child(
                    click(
                        format!("model-{}", m.route),
                        Do::Setting(Setting::SelectModel(m.route.clone())),
                        cx,
                    )
                    .min_w_0()
                    .h(px(34.))
                    .px_2()
                    .gap_1()
                    .rounded_md()
                    .when(active, |s| {
                        s.bg(p.interaction.selected)
                            .text_color(p.interaction.selected_foreground)
                    })
                    .when(!active, |s| s.hover(move |s| s.bg(p.interaction.hover)))
                    .child(
                        text(m.display.clone())
                            .text_size(px(13.))
                            .flex_1()
                            .truncate(),
                    )
                    .when(m.preferences.favorite, |s| s.child(glyph(I::Star, 12.)))
                    .when(!badge.is_empty(), |s| {
                        s.child(
                            label(
                                tr(badge),
                                if m.visible() {
                                    p.accent.text
                                } else {
                                    p.foreground.secondary
                                },
                            )
                            .text_size(px(11.))
                            .flex_shrink_0(),
                        )
                    })
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    }),
                );
            }
            tree = tree.child(branch);
        }
        line()
            .items_start()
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
                        .child(label(c.provider.clone(), p.foreground.secondary).truncate()),
                )
                .child(label(tr(mode), p.accent.text))
                .child(label(summary.join(" · "), p.foreground.secondary))
                .child(glyph(I::ChevronRight, 14.)),
            );
        }
    }
    pub(super) fn channel_rows(&self, g: &mut Group<'_>, data: &Snapshot, cx: &Context<Self>) {
        let p = cx.ink();
        for (i, ch) in data.catalog.channels.iter().enumerate() {
            if !g.matches(&[&ch.name, "Base URL", "API Key"]) {
                continue;
            }
            g.push(
                line()
                    .py_2()
                    .gap_1()
                    .child(
                        stack()
                            .flex_1()
                            .child(
                                text(format!(
                                    "{} · {}",
                                    ch.name,
                                    if ch.authenticated {
                                        "API Key"
                                    } else {
                                        tr("No key")
                                    }
                                ))
                                .truncate(),
                            )
                            .child(label(ch.url.clone(), p.foreground.secondary).truncate()),
                    )
                    .child(action(
                        ("channel-models", i),
                        &format!("{} {}", ch.count, tr("Models")),
                        Do::Setting(Setting::ChannelFilter(ch.name.clone())),
                        p,
                        cx,
                    ))
                    .child(self.button(
                        ("refresh-channel", i),
                        I::RefreshCw,
                        "",
                        Do::Manage("refresh_channel".into(), ch.id.clone()),
                        cx,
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
                        .text_color(p.foreground.secondary),
                    ),
            );
        }
        g.push(
            line()
                .py_2()
                .child(command(
                    "add-channel",
                    "Add channel",
                    Do::Setting(Setting::Sheet(Sheet::Channel(String::new()))),
                    p,
                    cx,
                ))
                .child(
                    label(tr("Compatible API or local server"), p.foreground.secondary).flex_1(),
                ),
        );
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
                    .child(label(tr("New session default"), p.accent.text)),
            );
        } else if c.visible() {
            body = body.child(
                self.button(
                    "set-default",
                    I::Plus,
                    "Set as default",
                    Do::Manage("default".into(), name.to_owned()),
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
                    Do::Setting(Setting::SaveModel(c.route.clone())),
                    cx,
                )),
        )
    }
}
