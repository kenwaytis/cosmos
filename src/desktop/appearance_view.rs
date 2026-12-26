use super::*;
use ColorAction::*;
use theme::{Preview, Registry};

fn swatch(c: Hsla, p: &Ink) -> Div {
    div()
        .size(px(17.))
        .flex_shrink_0()
        .rounded_full()
        .border_1()
        .border_color(p.border.default)
        .bg(c)
}
fn sample(ink: &Ink, p: &Ink) -> Div {
    row().gap(px(3.)).flex_shrink_0().children(
        [
            ink.surface.canvas,
            ink.foreground.primary,
            ink.accent.fill,
            ink.status.success,
        ]
        .map(|c| swatch(c, p)),
    )
}
fn origin(local: bool) -> &'static str {
    tr(if local { "Local theme" } else { "Built-in" })
}
impl Desk {
    pub(super) fn appearance(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let reg = cx.global::<Registry>();
        let prefs = &self.prefs.theme;
        let mut group = Group::new(Page::Appearance, "Interface", q);
        group.setting(
            "Appearance mode",
            &["Theme", "Follow system", "Light", "Dark"],
            picker(Picker::Theme, tr(prefs.mode.label()), p, cx),
        );
        for side in [Appearance::Light, Appearance::Dark] {
            let choice = prefs.choice(side);
            let entry = reg.find(&choice.id).filter(|e| e.spec.appearance == side);
            let shown = entry.unwrap_or_else(|| reg.find(side.fallback()).unwrap());
            if !group.matches_row(
                side.label(),
                &["Theme", "Accent color", &shown.spec.name, "Preview", "Copy"],
            ) {
                continue;
            }
            let personal = choice.seed();
            group.push(
                line()
                    .py_2()
                    .min_h(px(72.))
                    .child(
                        click(("theme-side", side as usize), Do::Colors(Edit(side)), cx)
                            .flex_1()
                            .min_w_0()
                            .rounded_lg()
                            .px_2()
                            .py_2()
                            .gap_2()
                            .hover(|s| s.bg(p.interaction.hover))
                            .child(
                                stack()
                                    .flex_1()
                                    .child(text(tr(side.label())).truncate())
                                    .child(
                                        label(
                                            format!(
                                                "{} · {}",
                                                shown.spec.name,
                                                origin(shown.path.is_some())
                                            ),
                                            p.foreground.secondary,
                                        )
                                        .truncate(),
                                    ),
                            )
                            .child(sample(&shown.original, p))
                            .when_some(personal, |s, c| s.child(swatch(c, p)))
                            .child(glyph(I::ChevronsUpDown, 15.)),
                    )
                    .child(self.button(
                        ("copy-color", side as usize),
                        I::Copy,
                        "",
                        Do::Colors(Copy(shown.spec.id.clone())),
                        cx,
                    )),
            );
            if entry.is_none() {
                group.push(
                    label(
                        format!(
                            "{}: {} → {}",
                            tr("Theme unavailable"),
                            choice.id,
                            shown.spec.name
                        ),
                        p.status.warning,
                    )
                    .py_1(),
                );
            }
        }
        if group.matches(&["Accent color", "Preview", "Copy"]) {
            group.push(
                label(
                    tr("Choose a theme to preview it and edit its accent. Copy to edit the JSON."),
                    p.foreground.secondary,
                )
                .py_2(),
            );
        }
        let mut files = Group::new(Page::Appearance, "Theme files", q);
        if files.matches(&[
            "Theme",
            "Import theme",
            "Open theme folder",
            "Copy",
            "Reset appearance",
        ]) {
            files.push(
                line()
                    .flex_wrap()
                    .py_2()
                    .child(command(
                        "theme-import",
                        "Import theme",
                        Do::Colors(Import),
                        p,
                        cx,
                    ))
                    .child(command(
                        "themes-dir",
                        "Open theme folder",
                        Do::Colors(Folder),
                        p,
                        cx,
                    ))
                    .child(action(
                        "theme-reset",
                        "Reset appearance",
                        Do::Colors(Reset),
                        p,
                        cx,
                    )),
            );
            if !self.settings.theme_message.is_empty() {
                files.push(
                    label(
                        clip(&self.settings.theme_message, 230),
                        p.foreground.secondary,
                    )
                    .py_1(),
                );
            }
            for err in &reg.errors {
                files.push(label(clip(err, 230), p.status.error).py_1());
            }
            for entry in &reg.entries {
                for warning in &entry.warnings {
                    files.push(
                        label(
                            format!("{}: {}", entry.spec.name, clip(warning, 150)),
                            p.status.warning,
                        )
                        .py_1(),
                    );
                }
            }
            for warning in &theme::active(cx).diagnostics {
                files.push(
                    label(format!("{} · {warning}", tr("Contrast")), p.status.warning).py_1(),
                );
            }
        }
        [group, files]
            .into_iter()
            .filter_map(|g| g.render(p))
            .collect()
    }
    // No scrim here: the point of live preview is to see the actual canvas.
    pub(super) fn theme_preview(&self, v: &Preview, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let reg = cx.global::<Registry>();
        let side = v.side;
        let mut list = stack()
            .id("theme-choices")
            .track_scroll(&self.settings.theme_scroll)
            .flex_1()
            .flex_shrink(1.)
            .min_h_0()
            .overflow_y_scroll()
            .gap_1();
        for (index, entry) in reg
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.spec.appearance == side)
        {
            let active = v.choice.id == entry.spec.id;
            list = list.child(
                click(
                    ("theme-choice", index),
                    Do::Colors(Select(entry.spec.id.clone())),
                    cx,
                )
                .px_2()
                .gap_2()
                .rounded_lg()
                .h(px(38.))
                .flex_shrink_0()
                .when(active, |r| {
                    r.bg(p.interaction.selected)
                        .text_color(p.interaction.selected_foreground)
                })
                .when(!active, |r| r.hover(|s| s.bg(p.interaction.hover)))
                .child(
                    div()
                        .w(px(15.))
                        .when(active, |s| s.child(glyph(I::Check, 14.))),
                )
                .child(text(entry.spec.name.clone()).flex_1().truncate())
                .child(label(
                    origin(entry.path.is_some()),
                    if active {
                        p.interaction.selected_foreground
                    } else {
                        p.foreground.muted
                    },
                ))
                .child(sample(&entry.original, p)),
            );
        }
        let raw = self.settings.accent.read(cx).value();
        let valid = self.valid_preview(v, cx);
        let saved = self.prefs.theme.choice(side).accent.clone();
        let mut palette = line().gap_1();
        for (index, seed) in theme::presets(side).iter().enumerate() {
            let c = theme::hex(seed).unwrap();
            palette = palette.child(
                click(
                    ("accent", index),
                    Do::Colors(Accent(Some(seed.to_string()))),
                    cx,
                )
                .size(px(24.))
                .justify_center()
                .rounded_full()
                .when(raw.trim().eq_ignore_ascii_case(seed), |d| {
                    d.border_2().border_color(p.border.focus)
                })
                .hover(|d| d.bg(p.interaction.hover))
                .child(swatch(c, p)),
            );
        }
        let accent = stack()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(p.border.default)
            .child(
                line()
                    .child(text(tr("Accent color")).flex_1())
                    .when(saved.is_some() && v.choice.accent != saved, |d| {
                        d.child(action(
                            "personal-color",
                            "Personal",
                            Do::Colors(Accent(saved)),
                            p,
                            cx,
                        ))
                    })
                    .child(action(
                        "original-color",
                        "Theme original",
                        Do::Colors(Accent(None)),
                        p,
                        cx,
                    )),
            )
            .child(
                line()
                    .child(palette)
                    .child(grow().child(Input::new(&self.settings.accent).bg(p.surface.input))),
            )
            .child(label(
                if theme::active(cx).id != v.choice.id {
                    tr("Theme unavailable")
                } else if !valid {
                    tr("Enter #RRGGBB")
                } else if v.choice.accent.is_none() {
                    tr("Using theme original")
                } else {
                    tr("Using personal accent")
                },
                if valid {
                    p.foreground.secondary
                } else {
                    p.status.error
                },
            ));
        let mut card = col()
            .w(px(378.))
            .h(px(594.))
            .max_h_full()
            .gap_3()
            .rounded_xl()
            .shadow_lg()
            .occlude()
            .border_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated)
            .p_4()
            .child(
                line()
                    .child(
                        text(tr(side.label()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_1(),
                    )
                    .child(label(tr("Preview"), p.foreground.secondary))
                    .child(self.button("close-preview", I::X, "", Do::Colors(Cancel), cx)),
            )
            .child(list)
            .child(accent);
        if let Some(warning) = theme::active(cx).diagnostics.first() {
            card = card.child(
                label(format!("{} · {warning}", tr("Contrast")), p.status.warning).truncate(),
            );
        }
        card = card.child(
            line()
                .child(action("discard-theme", "Cancel", Do::Colors(Cancel), p, cx))
                .child(grow())
                .when(valid, |s| {
                    s.when(
                        !matches!(
                            (self.prefs.theme.mode, side),
                            (Mode::Dark, Appearance::Dark) | (Mode::Light, Appearance::Light)
                        ),
                        |s| {
                            s.child(command(
                                "force-theme",
                                "Save & use now",
                                Do::Colors(Save { use_now: true }),
                                p,
                                cx,
                            ))
                        },
                    )
                    .child(self.primary(
                        "save-theme",
                        I::Check,
                        "Save",
                        Do::Colors(Save { use_now: false }),
                        cx,
                    ))
                }),
        );
        row()
            .absolute()
            .inset_0()
            .occlude()
            .justify_end()
            .p_3()
            .child(card)
    }
}
