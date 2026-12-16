//! Inline subpages share only the inspector's scroll area. Edits stay in a
//! draft until all active choices validate against the selected Host.
use super::*;
use cosmos_agent::delegation::{Choice, Mode as Routing, Policy, levels};

#[derive(Clone)]
pub(crate) enum Edit {
    Open(usize),
    Hosts,
    Mode(Routing),
    Models(usize),
    Efforts(usize),
    Model(Choice),
    Effort(Option<String>),
    Back,
    Save,
}
#[derive(Clone, Copy, Default)]
enum Page {
    #[default]
    Main,
    Hosts,
    Models(usize),
    Efforts(usize),
}
#[derive(Default)]
pub(super) struct Editor {
    host: usize,
    draft: Policy,
    page: Page,
    error: Option<&'static str>,
}
fn do_edit(e: Edit) -> Do {
    PA(Action::Policy(e))
}
fn choice(p: &mut Policy, i: usize) -> &mut Choice {
    if p.mode == Routing::Fixed {
        &mut p.fixed
    } else {
        &mut p.tiers[i]
    }
}
fn active(p: &Policy) -> &[Choice] {
    match p.mode {
        Routing::Default => &[],
        Routing::Fixed => std::slice::from_ref(&p.fixed),
        Routing::Auto => &p.tiers,
    }
}
const MODES: [(Routing, &str); 3] = [
    (Routing::Default, "Default"),
    (Routing::Fixed, "Fixed"),
    (Routing::Auto, "Auto"),
];
const CARDS: [(&str, &str); 3] = [
    ("Lightweight", "Copy, config and small edits"),
    ("Regular", "Features, fixes and tests"),
    ("Complex", "Architecture and deep debugging"),
];
fn item(id: impl Into<ElementId>, e: Edit, cx: &Context<Desk>) -> Stateful<Div> {
    click(id, do_edit(e), cx)
        .min_w_0()
        .px_2()
        .py_1()
        .min_h(px(30.))
        .gap_1()
        .rounded_md()
        .text_size(px(13.))
        .hover(|d| d.bg(cx.ink().interaction.hover))
}
fn name(c: &Choice) -> String {
    if c.model.is_empty() {
        return tr("Choose route").into();
    }
    let model = c
        .model
        .strip_prefix(&format!("agent:{}/", c.agent))
        .unwrap_or(&c.model);
    format!(
        "{} · {}",
        c.agent,
        if model.is_empty() {
            tr("Native default")
        } else {
            model
        }
    )
}
impl Desk {
    pub(super) fn edit_policy(&mut self, e: Edit, win: &mut Window, cx: &mut Context<Self>) {
        let panel = &mut self.pa_panel;
        panel.scroll[3].set_offset(point(px(0.), px(0.)));
        if let Edit::Open(host) = e {
            let mut ed = Editor {
                host,
                ..Default::default()
            };
            match Policy::load(&home(), &self.hosts[host]) {
                Ok(p) => ed.draft = p,
                Err(_) => ed.error = Some("Policy unreadable or Host changed. Save to replace."),
            }
            panel.policy = Some(ed);
            return;
        }
        let Some(ed) = &mut panel.policy else { return };
        let machine = &self.machines[ed.host];
        let data = &machine.data;
        ed.error = None;
        match e {
            Edit::Open(_) => unreachable!(),
            Edit::Back => {
                if matches!(ed.page, Page::Main) {
                    panel.policy = None;
                } else {
                    ed.page = Page::Main;
                }
            }
            Edit::Hosts => ed.page = Page::Hosts,
            Edit::Models(i) => {
                ed.page = Page::Models(i);
                panel.model_query.update(cx, |q, cx| {
                    q.set_value("", win, cx);
                    q.focus(win, cx);
                });
            }
            Edit::Efforts(i) => ed.page = Page::Efforts(i),
            Edit::Mode(m) => ed.draft.mode = m,
            Edit::Model(c) => {
                if let Page::Models(i) = ed.page {
                    let old = choice(&mut ed.draft, i);
                    if old.route != c.route || old.validate(&data.agents, &data.catalog).is_err() {
                        *old = c;
                    }
                    ed.page = Page::Main;
                }
            }
            Edit::Effort(level) => {
                if let Page::Efforts(i) = ed.page {
                    choice(&mut ed.draft, i).effort = level;
                    ed.page = Page::Main;
                }
            }
            Edit::Save => {
                if ed.draft.mode != Routing::Default
                    && (!machine.online
                        || !data.routed_starts
                        || !self.machines[0].data.routed_starts
                        || active(&ed.draft)
                            .iter()
                            .any(|c| c.validate(&data.agents, &data.catalog).is_err()))
                {
                    ed.error = Some("Check Host and all routes before saving");
                } else if ed.draft.save(&home(), &self.hosts[ed.host]).is_err() {
                    ed.error = Some("Could not save policy");
                } else {
                    panel.policy = None;
                }
            }
        }
    }
    pub(super) fn policy_page(&self, ed: &Editor, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let machine = &self.machines[ed.host];
        let data = &machine.data;
        let mut body = col().min_w_0().pt_2().gap_2().child(
            item("policy-back", Edit::Back, cx)
                .child(glyph(I::ChevronLeft, 15.))
                .child(tr(match ed.page {
                    Page::Main => "Delegation policy",
                    Page::Hosts => "Host",
                    Page::Models(_) => "Choose route",
                    Page::Efforts(_) => "Reasoning",
                })),
        );
        let draft = &ed.draft;
        match ed.page {
            Page::Hosts => {
                return body.children(self.hosts.iter().enumerate().map(|(i, h)| {
                    item(("policy-host", i), Edit::Open(i), cx)
                        .child(div().flex_1().min_w_0().truncate().child(h.name.clone()))
                        .child(label(self.machines[i].status(), p.foreground.muted))
                        .when(i == ed.host, |d| d.child(glyph(I::Check, 14.)))
                }));
            }
            Page::Models(i) => {
                let q = self
                    .pa_panel
                    .model_query
                    .read(cx)
                    .value()
                    .trim()
                    .to_lowercase();
                body = body.child(Input::new(&self.pa_panel.model_query).bg(p.surface.input));
                let mut groups = std::collections::BTreeMap::<String, Vec<Choice>>::new();
                for a in &data.agents {
                    for model in &a.routes {
                        let Some(c) = data.catalog.metadata.get(model) else {
                            continue;
                        };
                        if data.catalog.routing_blocked.contains(model)
                            || !c.visible()
                            || c.route.is_empty()
                            || !format!(
                                "{} {} {} {} {}",
                                a.name, c.provider, model, c.id, c.display
                            )
                            .to_lowercase()
                            .contains(&q)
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
                    body = body.child(label(group, p.foreground.muted).truncate().px_2().pt_1());
                    for c in choices {
                        let selected = active(draft)[i].route == c.route;
                        let title = if c.agent == "cell" {
                            c.model.clone()
                        } else {
                            tr(&data.catalog.metadata[&c.model].display).to_string()
                        };
                        body = body.child(
                            item(format!("policy-route-{}", c.model), Edit::Model(c), cx)
                                .child(div().min_w_0().flex_1().truncate().child(title.clone()))
                                .when(selected, |d| d.child(glyph(I::Check, 14.)))
                                .tooltip(move |w, cx| {
                                    gpui_component::tooltip::Tooltip::new(title.clone())
                                        .build(w, cx)
                                }),
                        );
                    }
                }
                return body;
            }
            Page::Efforts(i) => {
                let c = &active(draft)[i];
                let options = data
                    .catalog
                    .metadata
                    .get(&c.model)
                    .into_iter()
                    .flat_map(levels)
                    .map(Some);
                return body.children(std::iter::once(None).chain(options).enumerate().map(
                    |(j, v)| {
                        item(("policy-level", j), Edit::Effort(v.cloned()), cx)
                            .child(v.map_or_else(
                                || tr("Inherit").into(),
                                |s| tr(&model_menu::effort_label(s)).to_owned(),
                            ))
                            .when(c.effort.as_ref() == v, |d| {
                                d.child(grow()).child(glyph(I::Check, 14.))
                            })
                    },
                ));
            }
            Page::Main => {}
        }
        body = body
            .child(
                item("policy-hosts", Edit::Hosts, cx)
                    .child(tr("Host"))
                    .child(
                        label(self.hosts[ed.host].name.clone(), p.foreground.secondary)
                            .min_w_0()
                            .flex_1()
                            .text_right()
                            .truncate(),
                    )
                    .child(glyph(I::ChevronDown, 14.)),
            )
            .child(row().bg(p.surface.subtle).p_1().rounded_lg().children(
                MODES.iter().enumerate().map(|(i, &(mode, title))| {
                    item(("policy-mode", i), Edit::Mode(mode), cx)
                        .flex_1()
                        .justify_center()
                        .when(mode == draft.mode, |d| {
                            d.bg(p.surface.canvas)
                                .text_color(p.accent.text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .shadow_sm()
                        })
                        .child(tr(title))
                }),
            ));
        if let Some(err) = ed.error {
            body = body.child(label(tr(err), p.status.error));
        }
        if draft.mode == Routing::Default {
            body = body.child(hint(
                "New delegations inherit the executor’s model and reasoning.",
                p,
            ));
        } else if !machine.online || !data.routed_starts || !self.machines[0].data.routed_starts {
            body = body.child(hint(
                "Connect and update both Hosts to configure routing",
                p,
            ));
        } else {
            for (i, c) in active(draft).iter().enumerate() {
                let valid = c.validate(&data.agents, &data.catalog);
                let invalid = valid.is_err() && !c.model.is_empty();
                let (heading, detail) = CARDS[i];
                let mut card = col()
                    .min_w_0()
                    .p_1()
                    .gap_1()
                    .rounded_lg()
                    .border_1()
                    .border_color(p.border.default)
                    .bg(p.surface.elevated);
                if draft.mode == Routing::Auto {
                    card = card.child(
                        row()
                            .px_2()
                            .pt_1()
                            .gap_2()
                            .child(
                                label(tr(heading), p.foreground.primary)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex_shrink_0(),
                            )
                            .child(label(tr(detail), p.foreground.muted).min_w_0().truncate()),
                    );
                }
                if invalid {
                    card = card.child(label(tr("Model unavailable"), p.status.error).px_2());
                }
                let title = name(c);
                card = card.child(
                    item(("policy-model", i), Edit::Models(i), cx)
                        .bg(p.surface.subtle)
                        .child(div().min_w_0().flex_1().truncate().child(title.clone()))
                        .child(glyph(I::ChevronDown, 14.))
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(title.clone()).build(w, cx)
                        }),
                );
                if valid.is_ok_and(|cap| levels(cap).next().is_some()) {
                    card = card.child(
                        item(("policy-effort", i), Edit::Efforts(i), cx)
                            .child(label(tr("Reasoning"), p.foreground.secondary))
                            .child(grow())
                            .child(c.effort.as_deref().map_or_else(
                                || tr("Inherit").into(),
                                |s| tr(&model_menu::effort_label(s)).to_owned(),
                            ))
                            .child(glyph(I::ChevronDown, 14.)),
                    );
                }
                body = body.child(card);
            }
        }
        body.child(row().justify_end().child(self.primary(
            "policy-save",
            I::Check,
            "Save",
            do_edit(Edit::Save),
            cx,
        )))
    }
}
