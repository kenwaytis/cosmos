//! Settings belong to the selected Host, not the active project or desktop.
use super::super::model_menu::effort_label;
use super::*;
use cosmos_agent::subagent::settings::{MAX_LIMIT, Settings as Policy, routes};

fn change(host: usize, before: &Policy, after: Policy) -> Setting {
    Setting::Subagents(
        host,
        Box::new(Request::SetSubagentSettings {
            expected: before.clone(),
            settings: after,
        }),
    )
}

impl Desk {
    pub(super) fn subagent_settings(&self, query: &str, cx: &Context<Self>) -> Vec<Div> {
        let n = self.settings.scope;
        let machine = &self.machines[n];
        let data = &machine.data;
        let p = cx.ink();
        let mut group = Group::new(Page::Subagents, "", query);
        let hint =
            "These settings apply to new Cosmos Cell tasks on this Host, not to external agents.";
        if !query.is_empty() {
            // Search already includes a Host picker in the model section.
            return group
                .matches(&[
                    hint,
                    "Enabled",
                    "Parallel limit per parent",
                    "Default model",
                    "Reasoning",
                    "explorer",
                    "worker",
                ])
                .then(|| label(tr(hint), p.foreground.secondary))
                .into_iter()
                .collect();
        }
        if !machine.online {
            return vec![label(tr("Offline"), p.status.error)];
        }
        let Some(policy) = &data.subagent_settings else {
            return vec![label(
                tr("Update Host to configure Sub Agents"),
                p.foreground.secondary,
            )];
        };
        let mut panels = vec![label(tr(hint), p.foreground.secondary)];
        if !machine.error.is_empty() {
            panels.push(label(
                clip(&diagnostic(&machine.error), 360),
                p.status.error,
            ));
        }
        group.setting(
            "Enabled",
            &[],
            toggle(
                "subagent-enable",
                policy.enabled,
                change(
                    n,
                    policy,
                    Policy {
                        enabled: !policy.enabled,
                        ..policy.clone()
                    },
                ),
                p,
                cx,
            ),
        );
        group.setting(
            "Parallel limit per parent",
            &[],
            picker(Picker::SubagentLimit, &policy.limit.to_string(), p, cx),
        );
        let model = policy
            .model
            .as_deref()
            .map(|s| model_center::model_label(data, s))
            .unwrap_or_else(|| tr("Same as parent").to_owned());
        group.setting(
            "Default model",
            &[],
            picker(Picker::SubagentModel, &model, p, cx),
        );
        let effort = policy
            .effort
            .as_deref()
            .map(|s| tr(&effort_label(s)).to_owned())
            .unwrap_or_else(|| tr("Inherit").to_owned());
        group.setting(
            "Reasoning",
            &[],
            picker(Picker::SubagentEffort, &effort, p, cx),
        );
        panels.extend(group.render(p));
        if let Err(e) = policy.validate(&data.catalog, &data.models) {
            panels.push(label(diagnostic(&e.to_string()), p.status.warning));
        }
        panels
    }

    pub(super) fn subagent_options(&self, kind: Picker) -> Vec<(String, bool, Do)> {
        let n = self.settings.scope;
        let data = &self.machines[n].data;
        let Some(policy) = &data.subagent_settings else {
            return vec![];
        };
        let option =
            |label, selected, next| (label, selected, Do::Setting(change(n, policy, next)));
        let models = routes(&data.catalog, &data.models);
        match kind {
            Picker::SubagentLimit => (1..=MAX_LIMIT)
                .map(|limit| {
                    option(
                        limit.to_string(),
                        limit == policy.limit,
                        Policy {
                            limit,
                            ..policy.clone()
                        },
                    )
                })
                .collect(),
            Picker::SubagentModel => {
                let select = |model| {
                    let mut next = Policy {
                        model,
                        ..policy.clone()
                    };
                    if next.validate(&data.catalog, &data.models).is_err() {
                        next.effort = None;
                    }
                    next
                };
                let mut options = vec![option(
                    tr("Same as parent").into(),
                    policy.model.is_none(),
                    select(None),
                )];
                options.extend(models.map(|(name, _)| {
                    option(
                        model_center::model_label(data, name),
                        policy.model.as_deref() == Some(name),
                        select(Some(name.into())),
                    )
                }));
                options
            }
            Picker::SubagentEffort => {
                let mut options = vec![option(
                    tr("Inherit").into(),
                    policy.effort.is_none(),
                    Policy {
                        effort: None,
                        ..policy.clone()
                    },
                )];
                let mut seen = HashSet::new();
                for (name, c) in models {
                    if policy.model.as_deref().is_some_and(|m| m != name) {
                        continue;
                    }
                    for level in cosmos_agent::delegation::levels(c).filter(|l| seen.insert(*l)) {
                        options.push(option(
                            tr(&effort_label(level)).into(),
                            policy.effort.as_ref() == Some(level),
                            Policy {
                                effort: Some(level.clone()),
                                ..policy.clone()
                            },
                        ));
                    }
                }
                options
            }
            _ => vec![],
        }
    }
}
