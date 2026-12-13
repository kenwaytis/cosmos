use super::super::model_menu::effort_label;
use super::*;

fn capacity(n: Option<u64>) -> String {
    n.map_or_else(|| tr("Unknown").into(), crate::formatter::tokens)
}
impl Desk {
    pub(super) fn directory_rows(&self, g: &mut Group<'_>, data: &Snapshot, cx: &Context<Self>) {
        let p = cx.ink();
        let cat = &data.catalog;
        let mut names = cat
            .directory
            .iter()
            .filter_map(|name| cat.metadata.get(name))
            .filter(|c| {
                (!g.query.is_empty()
                    || match self.settings.visibility {
                        1 => c.preferences.favorite,
                        2 => c.visible(),
                        3 => c.preferences.hidden,
                        4 => c.preferences.disabled,
                        _ => true,
                    })
                    && (self.settings.filter.is_empty()
                        || !g.query.is_empty()
                        || self.settings.filter == c.provider)
                    && (g.matches(&[&c.provider, &c.display, &c.id, "Context length"])
                        || c.priority && g.matches(&["Fast mode"])
                        || !c.levels.is_empty() && g.matches(&["Reasoning"])
                        || c.preferences.favorite && g.matches(&["Favorites"]))
            })
            .collect::<Vec<_>>();
        if names.is_empty() && g.query.is_empty() {
            g.push(label(tr("No models found"), p.foreground.secondary).py_2());
        }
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
                summary.push(effort_label(c.level("")))
            }
            if c.priority && c.preferences.fast {
                summary.push("Fast".into())
            }
            g.push(
                click(
                    ("configure-model", i),
                    Do::Setting(Setting::Sheet(Sheet::Model(c.route.clone()))),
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
    pub(super) fn model_editor(&self, route: &str, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let draft = &self.settings.model;
        let Some(c) = self.machines[self.settings.scope]
            .data
            .catalog
            .metadata
            .values()
            .find(|c| c.route == route)
        else {
            return text(tr("model not found"));
        };
        let state = if draft.disabled {
            2
        } else if draft.hidden {
            1
        } else {
            0
        };
        let mut modes = line().gap_1();
        for (i, title) in ["Enabled", "Hidden", "Disabled"].into_iter().enumerate() {
            modes = modes.child(
                action(
                    ("model-state", i),
                    title,
                    Do::Setting(Setting::ModelState(i as u8)),
                    p,
                    cx,
                )
                .when(state == i, |s| {
                    s.bg(p.interaction.selected)
                        .text_color(p.interaction.selected_foreground)
                })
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
        let mut body = stack()
            .gap_2()
            .child(text(format!("{} · {}", c.display, c.provider)).truncate())
            .child(
                line()
                    .child(modes)
                    .child(grow())
                    .child(label(tr("Favorites"), p.foreground.secondary))
                    .child(toggle("favorite", draft.favorite, Setting::Favorite, p, cx)),
            )
            .child(heading("Context length", p).mt_1())
            .child(
                line()
                    .flex_wrap()
                    .child(label(
                        format!("{} {}", tr("Recommended"), capacity(c.recommended)),
                        p.foreground.secondary,
                    ))
                    .child(label(
                        format!(
                            "{} {}",
                            tr("Known maximum"),
                            capacity(c.maximum.filter(|_| c.reported_maximum))
                        ),
                        p.foreground.secondary,
                    ))
                    .child(label(
                        format!("{} {}", tr("In use"), capacity(c.window())),
                        p.accent.text,
                    )),
            )
            .child(Input::new(&self.settings.tokens).bg(p.surface.input))
            .when_some(preview, |s, window| {
                s.child(label(
                    format!(
                        "{} {} · {} {}",
                        tr("After saving"),
                        capacity(window),
                        tr("Compression budget"),
                        capacity(Some(c.budget_for(window)))
                    ),
                    p.foreground.secondary,
                ))
            })
            .child(label(
                tr("Blank follows discovery. Verify larger windows with your provider."),
                p.foreground.secondary,
            ));
        if !c.levels.is_empty() {
            let mut options = line().flex_wrap().gap_1();
            for (i, id) in std::iter::once(None)
                .chain(c.levels.iter().map(Some))
                .enumerate()
            {
                let title = id.map_or_else(
                    || format!("{} · {}", tr("Default"), effort_label(&c.default_level)),
                    |s| effort_label(s),
                );
                let selected = draft.effort.as_ref() == id;
                options = options.child(
                    action(
                        ("default-effort", i),
                        &title,
                        Do::Setting(Setting::DefaultEffort(id.cloned())),
                        p,
                        cx,
                    )
                    .when(selected, |s| {
                        s.bg(p.interaction.selected)
                            .text_color(p.interaction.selected_foreground)
                    })
                    .when(!selected, |s| s.text_color(p.foreground.secondary)),
                );
            }
            body = body.child(heading("Default effort", p)).child(options);
        }
        if c.priority {
            body = body.child(
                line()
                    .py_1()
                    .child(text(tr("Fast mode")).flex_1())
                    .child(toggle("default-fast", draft.fast, Setting::Fast, p, cx)),
            )
        }
        body.child(line().child(action(
            "auto-model",
            "Restore automatic parameters",
            Do::Setting(Setting::Auto),
            p,
            cx,
        )))
    }
}
