//! All settings pickers use the same live Host snapshot. Only an explicit
//! choice leaves the picker; no change of scope can retarget an old click.
use super::*;
use cosmos_agent::delegation::{Choice, levels};

#[derive(Clone, PartialEq)]
pub(crate) struct Target {
    host: usize,
    scope: String,
}
#[derive(Clone)]
pub(crate) enum Edit {
    Models(Target),
    Effort(Target),
    Set(Target, Option<Choice>),
    Close,
}
fn action(e: Edit) -> Do {
    PA(Action::Route(e))
}
impl Target {
    fn active(&self, d: &Desk) -> bool {
        if self.scope == "cosmos" {
            self.host == 0 && d.menu == Menu::Settings(Page::Cosmos)
        } else {
            d.menu == Menu::Settings(Page::Agents)
                && self.host == d.settings.scope
                && self.scope == d.settings.selected_agent
        }
    }
    fn current(&self, data: &Snapshot) -> Option<Choice> {
        if let Some(c) = data.route_defaults.as_ref()?.get(&self.scope) {
            return Some(c.clone());
        }
        let model = if self.scope == "cosmos" {
            data.models.first()?
        } else {
            data.agents
                .iter()
                .find(|a| a.id == self.scope)?
                .routes
                .first()?
        };
        Some(Choice {
            agent: data.agent(model)?.id.clone(),
            model: model.clone(),
            route: data.catalog.metadata.get(model)?.route.clone(),
            effort: None,
        })
    }
}
fn option(id: impl Into<ElementId>, a: Do, selected: bool, cx: &Context<Desk>) -> Stateful<Div> {
    let p = cx.ink();
    click(id, a, cx)
        .min_h(px(36.))
        .min_w_0()
        .rounded_lg()
        .gap_2()
        .px_2()
        .py_1()
        .text_size(px(13.))
        .when(selected, |d| {
            d.bg(p.interaction.selected)
                .text_color(p.interaction.selected_foreground)
        })
        .hover(|d| d.bg(p.interaction.hover))
        .child(
            div()
                .w(px(16.))
                .when(selected, |d| d.child(glyph(I::Check, 14.))),
        )
}
impl Desk {
    pub(super) fn route_action(&mut self, e: Edit, win: &mut Window, cx: &mut Context<Self>) {
        if let Edit::Models(t) | Edit::Effort(t) | Edit::Set(t, _) = &e
            && !t.active(self)
        {
            return;
        }
        self.settings.top();
        self.focus.focus(win, cx);
        self.pa_panel.route = None;
        match e {
            Edit::Close => {}
            Edit::Models(t) => {
                self.pa_panel.route = Some((t, false));
                self.pa_panel.model_query.update(cx, |q, cx| {
                    q.set_value("", win, cx);
                    q.focus(win, cx);
                });
            }
            Edit::Effort(t) => self.pa_panel.route = Some((t, true)),
            Edit::Set(t, c) => {
                let n = t.host;
                if n != 0
                    && !self
                        .settings
                        .configured
                        .iter()
                        .any(|h| crate::settings::same_host(h, &self.hosts[n]))
                {
                    self.error = tr("Reopen Cosmos to apply connection changes.").into();
                    return;
                }
                let machine = &self.machines[n];
                if !machine.online || machine.pending || machine.data.route_defaults.is_none() {
                    self.error = tr("Request not sent").into();
                    return;
                }
                if c.as_ref().is_some_and(|v| {
                    v.validate(&machine.data.agents, &machine.data.catalog)
                        .is_err()
                }) {
                    self.error = tr("Model unavailable").into();
                    return;
                }
                let value = serde_json::json!([t.scope, c]).to_string();
                self.error.clear();
                self.machines[n].pending = self.links[n]
                    .try_send(Intent::Call(Request::Provider {
                        action: "route_default".into(),
                        value,
                    }))
                    .is_ok();
                if !self.machines[n].pending {
                    self.error = tr("Request not sent").into();
                }
            }
        }
    }
    pub(crate) fn route_picker_open(&self) -> bool {
        self.pa_panel
            .route
            .as_ref()
            .is_some_and(|(t, _)| t.active(self))
    }
    pub(in crate::view) fn default_settings(
        &self,
        host: usize,
        scope: &str,
        cx: &Context<Self>,
    ) -> Div {
        let p = cx.ink();
        let t = Target {
            host,
            scope: scope.into(),
        };
        let machine = &self.machines[host];
        let data = &machine.data;
        let personal = scope == "cosmos";
        let current = t.current(data);
        let mut body = col().min_w_0().gap_1().flex_shrink_0();
        if !machine.online {
            return body.child(hint("Offline", p));
        }
        let Some(defaults) = &data.route_defaults else {
            return body.child(hint("Update this Host to configure model defaults", p));
        };
        if let Some((target, effort)) = &self.pa_panel.route
            && target == &t
        {
            body = body.child(
                self.button(
                    "back-route",
                    I::ChevronLeft,
                    "Back",
                    action(Edit::Close),
                    cx,
                )
                .justify_start(),
            );
            if *effort {
                let Some(c) = current else {
                    return body.child(hint("Model unavailable", p));
                };
                return body.child(self.settings_levels(
                    data,
                    &c,
                    |level| {
                        action(Edit::Set(
                            t.clone(),
                            Some(Choice {
                                effort: level,
                                ..c.clone()
                            }),
                        ))
                    },
                    cx,
                ));
            }
            return body.child(self.settings_routes(
                data,
                (!personal).then_some(scope),
                current.as_ref(),
                |c| action(Edit::Set(t.clone(), Some(c))),
                cx,
            ));
        }
        let mut title = current.as_ref().map_or_else(
            || tr("Choose route").to_owned(),
            |c| model_title(data, &c.model),
        );
        if !defaults.contains_key(scope) {
            title = format!("{} · {title}", tr("Inherit"));
        }
        body = body.child(
            preferences::preference(
                "default-route",
                "Default model",
                action(Edit::Models(t.clone())),
                cx,
            )
            .child(
                label(title, p.foreground.secondary)
                    .min_w_0()
                    .flex_1()
                    .text_right()
                    .truncate(),
            )
            .child(glyph(I::ChevronRight, 14.)),
        );
        if let Some(c) = &current {
            if let Ok(cap) = c.validate(&data.agents, &data.catalog) {
                if levels(cap).next().is_some() {
                    let effort = c.effort.as_deref().map_or_else(
                        || {
                            format!(
                                "{} · {}",
                                tr("Inherit"),
                                model_menu::effort_label(cap.level(""))
                            )
                        },
                        model_menu::effort_label,
                    );
                    body = body.child(
                        preferences::preference(
                            "default-effort",
                            "Reasoning",
                            action(Edit::Effort(t.clone())),
                            cx,
                        )
                        .child(grow())
                        .child(label(effort, p.foreground.secondary))
                        .child(glyph(I::ChevronRight, 14.)),
                    );
                }
            } else {
                body = body.child(label(tr("Model unavailable"), p.status.warning));
            }
        }
        if !personal && defaults.contains_key(scope) {
            body = body.child(
                self.button(
                    "reset-route",
                    I::RefreshCw,
                    "Restore inheritance",
                    action(Edit::Set(t, None)),
                    cx,
                )
                .justify_start(),
            );
        }
        body.child(
            label(
                tr(if personal {
                    "Used for new chats and chats following Cosmos. Pinned chats stay unchanged."
                } else {
                    "Applies when selecting this agent or starting without a model."
                }),
                p.foreground.muted,
            )
            .px_1()
            .pt_1(),
        )
    }
    pub(super) fn settings_routes(
        &self,
        data: &Snapshot,
        scope: Option<&str>,
        current: Option<&Choice>,
        select: impl Fn(Choice) -> Do,
        cx: &Context<Self>,
    ) -> Div {
        let p = cx.ink();
        let q = self
            .pa_panel
            .model_query
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let mut body = col().min_w_0().gap_1().child(
            Input::new(&self.pa_panel.model_query)
                .bg(p.surface.input)
                .cleanable(true),
        );
        let mut groups = std::collections::BTreeMap::<String, Vec<Choice>>::new();
        for a in &data.agents {
            if scope.is_some_and(|s| s != a.id) {
                continue;
            }
            for model in &a.routes {
                let Some(c) = data.catalog.metadata.get(model) else {
                    continue;
                };
                if data.catalog.routing_blocked.contains(model)
                    || !c.visible()
                    || c.route.is_empty()
                    || !model_menu::matches_model(&q, &a.name, model, c)
                {
                    continue;
                }
                let group = if c.provider == a.name {
                    a.name.clone()
                } else {
                    format!("{} · {}", a.name, c.provider)
                };
                groups.entry(group).or_default().push(Choice {
                    agent: a.id.clone(),
                    model: model.clone(),
                    route: c.route.clone(),
                    effort: None,
                });
            }
        }
        if groups.is_empty() {
            return body.child(hint("Model unavailable", p));
        }
        for (group, choices) in groups {
            body = body.child(label(group, p.foreground.muted).truncate().px_2().pt_2());
            for mut c in choices {
                let cap = &data.catalog.metadata[&c.model];
                let selected = current.is_some_and(|old| old.route == c.route);
                if selected && let Some(old) = current {
                    c.effort.clone_from(&old.effort);
                }
                let id = format!("settings-model-{}", c.model);
                body = body.child(
                    option(id, select(c), selected, cx)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(tr(&cap.display).to_owned()),
                        )
                        .when(cap.display != cap.id, |d| {
                            d.child(
                                label(cap.id.clone(), p.foreground.muted)
                                    .max_w(relative(0.48))
                                    .truncate(),
                            )
                        }),
                );
            }
        }
        body
    }
    pub(super) fn settings_levels(
        &self,
        data: &Snapshot,
        c: &Choice,
        select: impl Fn(Option<String>) -> Do,
        cx: &Context<Self>,
    ) -> Div {
        let options = data
            .catalog
            .metadata
            .get(&c.model)
            .into_iter()
            .flat_map(levels)
            .map(Some);
        col().gap_1().children(
            std::iter::once(None)
                .chain(options)
                .enumerate()
                .map(|(j, v)| {
                    option(
                        ("settings-level", j),
                        select(v.cloned()),
                        c.effort.as_ref() == v,
                        cx,
                    )
                    .child(v.map_or_else(
                        || tr("Inherit").into(),
                        |s| tr(&model_menu::effort_label(s)).to_owned(),
                    ))
                }),
        )
    }
}
