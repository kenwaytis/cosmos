use super::*;
use crate::remote::Action;
use cosmos_agent::transport::UpdatePolicy;

impl Desk {
    pub(super) fn remote_panel(&self, n: usize, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let machine = &self.machines[n];
        let state = &machine.remote;
        let policy = self.remote_policy(n);
        let do_it = |a| Do::Remote(n, a);
        let mut panel = stack().pb_3().gap_2();
        if !self.hosts[n].binary.is_empty() {
            return panel.child(label(tr("Externally managed Host"), p.foreground.secondary));
        }
        let external = state.status.as_ref().is_some_and(|s| !s.managed);
        let mut modes = line()
            .gap_1()
            .flex_wrap()
            .child(label(tr("Remote Host updates"), p.foreground.secondary))
            .child(grow());
        for (id, title, mode) in [
            ("remote-auto", "Automatic updates", UpdatePolicy::Auto),
            ("remote-ask", "Ask first", UpdatePolicy::Ask),
            ("remote-manual", "Manual", UpdatePolicy::Manual),
        ] {
            modes = if state.checking || state.confirm {
                modes.child(
                    label(
                        tr(title),
                        if mode == policy {
                            p.accent.text
                        } else {
                            p.foreground.disabled
                        },
                    )
                    .px_2()
                    .py_1(),
                )
            } else {
                modes.child(
                    action((id, n), title, do_it(Action::Policy(mode)), p, cx)
                        .when(mode == policy, |d| {
                            d.bg(p.interaction.selected)
                                .text_color(p.interaction.selected_foreground)
                        })
                        .when(mode != policy, |d| d.text_color(p.foreground.secondary)),
                )
            };
        }
        if !external {
            panel = panel
                .child(modes.border_t_1().border_color(p.border.default).pt_2())
                .child(label(
                    tr(match policy {
                        UpdatePolicy::Auto => "Update automatically when the Host is idle.",
                        UpdatePolicy::Ask => "Notify me in the sidebar and wait for approval.",
                        UpdatePolicy::Manual => "Only show available updates here.",
                    }),
                    p.foreground.secondary,
                ));
        }
        let status = state.notice(policy).unwrap_or_else(|| {
            if state.checking || (state.initial() && !self.prefs.disable_update_checks) {
                "Checking for updates…"
            } else if state.initial() {
                "Manual"
            } else if external {
                "Externally managed Host"
            } else if state
                .status
                .as_ref()
                .is_some_and(|s| s.detail == "Keeping current Host; no downgrade")
            {
                "Keeping current Host; no downgrade"
            } else if !machine.online {
                "Offline"
            } else if machine.runtime.mismatch() {
                "Host version or protocol mismatch; check execution permissions and build"
            } else if state.status.as_ref().is_some_and(|s| s.updated) {
                "Remote Host updated"
            } else {
                "Up to date"
            }
        });
        let tint = if !state.error.is_empty() || state.rolled_back() {
            p.status.error
        } else if state.checking {
            p.status.info
        } else if state.pending() || (machine.online && machine.runtime.mismatch()) {
            p.status.warning
        } else {
            p.foreground.secondary
        };
        let mut info = line()
            .border_t_1()
            .border_color(p.border.default)
            .pt_2()
            .flex_wrap()
            .gap_2()
            .when(state.checking, |d| {
                d.child(
                    div()
                        .id(("remote-progress", n))
                        .child(gpui_component::spinner::Spinner::new().color(p.status.info)),
                )
            })
            .child(label(tr(status), tint));
        if let Some(s) = &state.status
            && !matches!(self.menu, Menu::Settings(Page::Updates))
            && self.settings.query.read(cx).value().is_empty()
        {
            let mut version = s.version.clone();
            if state.pending() && !s.target.is_empty() && s.target != s.version {
                version.push_str(&format!(" → {}", s.target));
            }
            if s.protocol != 0 {
                version.push_str(&format!(" · {} {}", tr("Protocol"), s.protocol));
            }
            info = info.child(label(version, p.foreground.secondary));
        }
        info = info.child(grow());
        if !state.checking && !state.confirm {
            info = info.child(action(
                ("remote-check", n),
                if state.error.is_empty() && !state.rolled_back() {
                    "Check for updates"
                } else {
                    "Retry"
                },
                do_it(Action::Check),
                p,
                cx,
            ));
        }
        panel = panel.child(info);
        if !state.error.is_empty() {
            panel = panel.child(label(clip(&diagnostic(&state.error), 360), p.status.error));
        } else if let Some(s) = &state.status
            && !s.detail.is_empty()
            && s.detail != status
            && !matches!(
                s.detail.as_str(),
                "Up to date"
                    | "Host update available"
                    | "User-managed Host; no automatic replacement"
            )
        {
            panel = panel.child(label(
                clip(&diagnostic(&s.detail), 360),
                p.foreground.secondary,
            ));
        }
        if !state.pending() {
            return panel;
        }
        let tasks: Vec<_> = machine
            .data
            .sessions
            .iter()
            .filter(|s| remote::active_session(s))
            .collect();
        let agents: Vec<_> = machine
            .data
            .agents
            .iter()
            .filter(|a| !a.progress.is_empty() && !a.progress.starts_with("Error:"))
            .collect();
        let delegated: Vec<_> = machine
            .data
            .tasks
            .iter()
            .filter(|t| !t.finished())
            .collect();
        let has_tasks = !tasks.is_empty() || !agents.is_empty() || !delegated.is_empty();
        let mut controls = line().flex_wrap().gap_1();
        if has_tasks || state.status.as_ref().is_some_and(|s| s.busy != Some(false)) {
            controls = controls.child(action(
                ("remote-tasks", n),
                if state.tasks {
                    "Hide tasks"
                } else {
                    "View tasks"
                },
                do_it(Action::Tasks),
                p,
                cx,
            ));
        }
        controls = controls.child(grow());
        if state.confirm {
            panel = panel.child(label(tr("Updating restarts the remote Host and may disconnect other clients. Check remote tasks before continuing."),p.status.warning));
            controls = controls
                .child(action(
                    ("remote-cancel", n),
                    "Cancel",
                    do_it(Action::Cancel),
                    p,
                    cx,
                ))
                .child(command(
                    ("remote-confirm", n),
                    "Confirm update",
                    do_it(Action::Confirm),
                    p,
                    cx,
                ));
        } else if !state.checking && state.error.is_empty() && state.idle_update() {
            controls = controls.child(command(
                ("remote-now", n),
                "Update now",
                do_it(Action::Prompt),
                p,
                cx,
            ));
        }
        panel = panel.child(controls);
        if state.tasks {
            if !has_tasks || !machine.online {
                panel = panel.child(label(
                    tr("No live task details available. Check the remote Host."),
                    p.foreground.secondary,
                ));
            } else {
                for a in agents {
                    panel = panel.child(label(
                        format!("{} · {}", a.id, diagnostic(&a.progress)),
                        p.foreground.secondary,
                    ));
                }
                for t in delegated {
                    panel = panel.child(label(
                        format!("{} · {}", t.title, tr(&t.state)),
                        p.foreground.secondary,
                    ));
                }
                for s in tasks {
                    panel = panel.child(
                        click(
                            SharedString::from(format!("remote-task-{n}-{}", s.id)),
                            Do::Select(n, s.id.clone()),
                            cx,
                        )
                        .gap_2()
                        .py_1()
                        .rounded_md()
                        .hover(|d| d.bg(p.interaction.hover))
                        .child(
                            label(
                                if s.title.is_empty() {
                                    s.path.clone()
                                } else {
                                    s.title.clone()
                                },
                                p.accent.text,
                            )
                            .truncate()
                            .flex_1(),
                        )
                        .child(label(
                            tr(if s.state != "running" && s.queued > 0 {
                                "Queued"
                            } else if s.state == "waiting" {
                                "Awaiting reply"
                            } else {
                                self.status(n, s).title()
                            }),
                            p.foreground.secondary,
                        )),
                    );
                }
            }
        }
        panel
    }
}
