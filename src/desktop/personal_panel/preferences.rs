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
pub(super) fn preference(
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
        let global = self.menu == Menu::Settings(Page::Cosmos);
        if global && self.route_picker_open() {
            return self.default_settings(0, "cosmos", cx);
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
                .when(global, |d| {
                    d.child(row().justify_center().child(blobatar::avatar(
                        &self.identity.seed,
                        self.identity.preset as u8,
                        96.,
                        self.pa_panel.pose.map_or(State::Idle, |i| POSES[i].0),
                        self.identity.motion,
                        cx,
                    )))
                })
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
        let body = col()
            .min_w_0()
            .child(
                preference("global-identity", "Name and avatar", PA(Action::Edit), cx)
                    .child(grow())
                    .child(blobatar::avatar(
                        &self.identity.seed,
                        self.identity.preset as u8,
                        48.,
                        State::Idle,
                        self.identity.motion,
                        cx,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .max_w(relative(0.42))
                            .truncate()
                            .child(self.identity.name.clone()),
                    )
                    .child(glyph(I::ChevronRight, 14.)),
            )
            .child(header("Model and replies", p))
            .child(self.default_settings(0, "cosmos", cx));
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
        body.child(header("Appearance", p))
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

    pub(super) fn profile_document(
        &self,
        name: &'static str,
        title: &'static str,
        icon: I,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        click(name, PA(Action::Document(name)), cx)
            .w_full()
            .h(px(48.))
            .gap_2()
            .px(px(6.))
            .rounded_md()
            .hover(|d| d.bg(p.interaction.hover))
            .text_size(px(14.))
            .child(glyph(icon, 15.))
            .child(grow().truncate().child(tr(title)))
            .child(label(name, p.foreground.secondary).text_size(px(12.)))
            .child(glyph(I::ArrowUpRight, 13.))
    }
    pub(super) fn persona(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        col()
            .pt_2()
            .child(self.profile_document("SOUL.md", "Identity and persona", I::Sparkles, cx))
            .when_some(
                self.pa_panel.soul.as_ref().filter(|s| !s.is_empty()),
                |d, text| {
                    d.child(
                        label(text.clone(), p.foreground.secondary)
                            .px(px(6.))
                            .pb_2()
                            .text_size(px(13.))
                            .line_height(px(21.)),
                    )
                },
            )
            .child(self.profile_document("AGENTS.md", "Work rules", I::FileText, cx))
    }
    pub(super) fn load_soul(&mut self, cx: &mut Context<Self>) {
        self.pa_panel.soul = Some(String::new());
        let job = cx.background_executor().spawn(async {
            use std::io::Read;
            let mut text = Vec::new();
            std::fs::File::open(profile_path("SOUL.md")?)
                .ok()?
                .take(4096)
                .read_to_end(&mut text)
                .ok()?;
            let text = String::from_utf8_lossy(&text);
            let prose = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .collect::<Vec<_>>()
                .join(" ");
            Some(clip(&prose, 200))
        });
        cx.spawn(async move |this, cx| {
            let excerpt = job.await;
            let _ = this.update(cx, |s, cx| {
                s.pa_panel.soul = Some(excerpt.unwrap_or_default());
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn open_profile_document(&mut self, name: &'static str, cx: &mut Context<Self>) {
        let job = cx
            .background_executor()
            .spawn(async move { profile_path(name) });
        cx.spawn(async move |this, cx| {
            let path = job.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(path) = path {
                    cx.open_with_system(&path);
                } else {
                    s.error = format!("{}: {name}", tr("Cannot open path"));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

// Resolve only fixed local profile documents, never a path supplied by a session.
fn profile_path(name: &str) -> Option<std::path::PathBuf> {
    if !matches!(name, "USER.md" | "SOUL.md" | "AGENTS.md") {
        return None;
    }
    let root = std::path::PathBuf::from(cosmos_agent::personal_files::ensure().ok()?)
        .canonicalize()
        .ok()?;
    let file = root.join(name);
    targets::safe_file(&file).filter(|path| *path == file)
}
