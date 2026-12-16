use super::*;

pub(super) const POSES: [(State, &str); 7] = [
    (State::Idle, "online"),
    (State::Thinking, "Thinking"),
    (State::Working, "Working"),
    (State::Waiting, "Awaiting reply"),
    (State::Completed, "Completed"),
    (State::Error, "Failed"),
    (State::Disconnected, "Offline"),
];
const STYLES: [(&str, &str); 3] = [
    ("natural", "Natural"),
    ("brief", "Concise"),
    ("detailed", "Detailed"),
];

fn preference(
    id: &'static str,
    title: &'static str,
    action: Do,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    let p = cx.ink();
    click(id, action, cx)
        .px(px(6.))
        .py(px(12.))
        .gap_2()
        .border_b_1()
        .border_color(p.border.default)
        .text_size(px(13.))
        .hover(|d| d.bg(p.interaction.hover))
        .child(div().flex_shrink_0().child(tr(title)))
}
impl Desk {
    pub(super) fn pa_preferences(&self, cx: &mut Context<Self>) -> Div {
        if let Some(ed) = &self.pa_panel.policy {
            return self.policy_page(ed, cx);
        }
        if let Some(preset) = self.pa_panel.preset {
            let mut body = col()
                .gap_2()
                .child(header("Name and avatar", cx.ink()))
                .child(Input::new(&self.pa_panel.name).bg(cx.ink().surface.input));
            for start in [0, 3] {
                let mut choices = row().gap_2();
                for i in start..start + 3 {
                    let sample =
                        blobatar::avatar(&self.identity.seed, i as u8, 54., State::Idle, false, cx)
                            .into_any_element();
                    let p = cx.ink();
                    choices = choices.child(
                        click(("pa-preset", i), PA(Action::Preset(i)), cx)
                            .flex_1()
                            .justify_center()
                            .py_2()
                            .rounded_xl()
                            .border_1()
                            .border_color(p.border.default)
                            .when(i == preset, |d| {
                                d.bg(p.interaction.selected).border_color(p.border.focus)
                            })
                            .hover(|d| d.bg(p.interaction.hover))
                            .child(sample),
                    );
                }
                body = body.child(choices);
            }
            return body.child(
                row()
                    .gap_2()
                    .justify_end()
                    .child(self.button("pa-cancel-name", I::X, "Cancel", PA(Action::Tab(3)), cx))
                    .child(self.primary("pa-save-name", I::Check, "Save", PA(Action::Save), cx)),
            );
        }
        let p = cx.ink();
        if self.pa_panel.preview {
            return col()
                .child(header("Preview avatar states", p))
                .child(
                    self.button(
                        "pa-live",
                        I::RefreshCw,
                        "Follow conversation",
                        PA(Action::Tab(3)),
                        cx,
                    )
                    .justify_start(),
                )
                .children(POSES.iter().enumerate().map(|(i, &(_, text))| {
                    click(("pa-pose", i), PA(Action::Pose(i)), cx)
                        .h(px(36.))
                        .rounded_lg()
                        .px_2()
                        .text_size(px(13.))
                        .hover(|d| d.bg(p.interaction.hover))
                        .child(tr(text))
                        .when(self.pa_panel.pose == Some(i), |d| {
                            d.bg(p.interaction.selected)
                                .child(grow())
                                .child(glyph(I::Check, 14.))
                        })
                }));
        }
        let reduced = !self.identity.motion;
        let mut body = col()
            .child(header("Identity", p))
            .child(
                preference("pa-identity", "Name and avatar", PA(Action::Edit), cx)
                    .child(
                        label(self.identity.name.clone(), p.foreground.secondary)
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_right(),
                    )
                    .child(glyph(I::ChevronRight, 14.)),
            )
            .child(header("Model and replies", p));
        if let Some(s) = self.current() {
            let capability = self.data().catalog.metadata.get(&s.model);
            let anchor = self.model_menu.anchor.clone();
            let mut selectors = col()
                .on_children_prepainted(move |children, _, _| {
                    if let Some(bounds) = children.first() {
                        anchor.set(*bounds);
                    }
                })
                .child(
                    preference("pa-model", "Model", Do::Open(Menu::Model), cx)
                        .child(
                            label(
                                capability.map_or(&s.model, |c| &c.display).clone(),
                                p.foreground.secondary,
                            )
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_right(),
                        )
                        .child(glyph(I::ChevronDown, 14.)),
                );
            if let Some(c) = capability.filter(|c| !c.levels.is_empty() || c.priority) {
                selectors = selectors.child(
                    preference("pa-effort", "Reasoning", Do::Open(Menu::Effort), cx)
                        .child(
                            label(
                                model_menu::effort_label(c.level(&s.effort)),
                                p.foreground.secondary,
                            )
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_right(),
                        )
                        .child(glyph(I::ChevronDown, 14.)),
                );
            }
            body = body.child(selectors);
        }
        body = body.child(
            preference(
                "pa-policy",
                "Delegation policy",
                PA(Action::Policy(policy::Edit::Open(0))),
                cx,
            )
            .child(grow())
            .child(glyph(I::ChevronRight, 14.)),
        );
        let switch = row()
            .w(px(35.))
            .h(px(21.))
            .p(px(3.))
            .rounded_full()
            .bg(if reduced {
                p.accent.fill
            } else {
                p.foreground.muted
            })
            .when(reduced, |d| d.justify_end())
            .child(
                div()
                    .size(px(15.))
                    .rounded_full()
                    .shadow_sm()
                    .bg(if reduced {
                        p.accent.on_fill
                    } else {
                        p.surface.elevated
                    }),
            );
        body.child(
            div()
                .pt(px(12.))
                .px(px(6.))
                .text_size(px(13.))
                .child(tr("Reply preference")),
        )
        .child(
            row()
                .mt_2()
                .rounded_lg()
                .p_1()
                .bg(p.surface.subtle)
                .children(STYLES.iter().map(|&(style, title)| {
                    click(style, PA(Action::Style(style)), cx)
                        .flex_1()
                        .h(px(28.))
                        .text_size(px(12.))
                        .justify_center()
                        .rounded_md()
                        .when(self.identity.style == style, |d| {
                            d.bg(p.surface.canvas).shadow_sm()
                        })
                        .when(self.identity.style != style, |d| {
                            d.hover(|d| d.bg(p.interaction.hover))
                        })
                        .child(tr(title))
                })),
        )
        .child(header("Appearance", p))
        .child(
            preference("pa-motion", "Reduce motion", PA(Action::Motion), cx)
                .child(grow())
                .child(switch),
        )
        .child(
            preference(
                "pa-preview",
                "Preview avatar states",
                PA(Action::Preview),
                cx,
            )
            .child(grow())
            .child(glyph(I::ChevronRight, 14.)),
        )
    }
}
