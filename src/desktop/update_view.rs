use super::*;
use cosmos_agent::transport::UpdatePolicy;
use remote::Action as R;
use updates::{BUILD, PACKAGE};

impl Desk {
    pub(super) fn update_groups(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let mut groups = Vec::new();
        groups.extend(self.version_group(q, cx).render(p));
        let mut hosts = Group::new(Page::Updates, "", q);
        for (n, h) in self.hosts.iter().enumerate() {
            if !self.machines[n].remote.removed
                && hosts.matches(&[
                    "Host",
                    if n == 0 { "This computer" } else { "" },
                    &h.name,
                    &h.ssh,
                    "Running version",
                    "Target",
                    "Build",
                    "Protocol",
                    "Missing capabilities",
                    "Update local Host",
                    "Remote Host updates",
                    "Automatic updates",
                    "Ask first",
                    "Manual",
                ])
            {
                hosts.push(self.host_update(n, cx));
            }
        }
        let count = hosts.rows.len();
        if let Some(rows) = hosts.render(p) {
            let heading = line()
                .child(text(format!("Host · {count}")).font_weight(FontWeight::MEDIUM))
                .child(grow())
                .child(label(
                    format!("{} · v{PACKAGE}", tr("Target")),
                    p.foreground.secondary,
                ));
            let card = rows
                .px_3()
                .border_1()
                .border_color(p.border.default)
                .rounded_xl()
                .bg(p.surface.elevated);
            let tip = tr(
                "Hosts target the current desktop version. Updating restarts that Host and disconnects its clients. Wait for tasks to finish.",
            );
            groups.push(
                stack().gap_2().child(heading).child(card).child(
                    line()
                        .gap_2()
                        .text_color(p.foreground.secondary)
                        .child(glyph(I::Info, 14.))
                        .child(label(tip, p.foreground.secondary).flex_1()),
                ),
            );
        }
        let mut g = Group::new(Page::Updates, "", q);
        if g.matches(&[
            "Automatically check for updates",
            "On startup and every hour",
            "Check on startup and every hour. Never restart the desktop automatically.",
        ]) {
            let description =
                tr("Check on startup and every hour. Never restart the desktop automatically.");
            g.push(
                line()
                    .border_t_1()
                    .border_color(p.border.default)
                    .py_3()
                    .child(
                        stack()
                            .flex_1()
                            .gap_1()
                            .child(text(tr("Automatically check for updates")))
                            .child(label(description, p.foreground.secondary)),
                    )
                    .child(toggle(
                        "auto-update",
                        !self.prefs.disable_update_checks,
                        Setting::AutoUpdates,
                        p,
                        cx,
                    )),
            );
        }
        groups.extend(g.render(p));
        groups
    }
    pub(super) fn local_update_tasks(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let data = &self.machines[0].data;
        let mut list = stack().gap_1();
        for session in data.sessions.iter().filter(|s| remote::active_session(s)) {
            let status = if session.queued > 0 && session.state != "running" {
                "Queued"
            } else {
                self.status(0, session).title()
            };
            list = list.child(
                line()
                    .child(text(session.title.clone()).flex_1().truncate())
                    .child(label(tr(status), p.foreground.secondary)),
            );
        }
        for task in data.tasks.iter().filter(|t| !t.finished()) {
            list = list.child(
                line()
                    .child(text(task.title.clone()).flex_1().truncate())
                    .child(label(tr(&task.state).to_owned(), p.foreground.secondary)),
            );
        }
        for agent in data
            .agents
            .iter()
            .filter(|a| !a.progress.is_empty() && !a.progress.starts_with("Error:"))
        {
            list = list.child(
                label(
                    format!("{} · {}", agent.id, diagnostic(&agent.progress)),
                    p.foreground.secondary,
                )
                .truncate(),
            );
        }
        if data.live.question.is_some() {
            list = list.child(text(tr("Waiting for your answer")));
        }
        if !data.queue.is_empty() {
            list = list.child(text(format!("{} · {}", tr("Queued"), data.queue.len())));
        }
        list
    }
    fn host_update(&self, n: usize, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let h = &self.hosts[n];
        let m = &self.machines[n];
        let r = &m.runtime;
        let u = &self.updates;
        let state = &m.remote;
        let expanded = state.expanded || state.confirm;
        let local = n == 0;
        let external =
            !local && (!h.binary.is_empty() || state.status.as_ref().is_some_and(|s| !s.managed));
        let name = if local { tr("This computer") } else { &h.name };
        let detail = if local {
            tr("Runs alongside the desktop").to_owned()
        } else if external {
            h.ssh.clone()
        } else {
            let policy = match self.remote_policy(n) {
                UpdatePolicy::Auto => "Automatic updates",
                UpdatePolicy::Ask => "Ask first",
                UpdatePolicy::Manual => "Manual",
            };
            format!("{} · {}", h.ssh, tr(policy))
        };
        let mut identity = row().min_w_0().gap_2().child(
            text(name.to_owned())
                .truncate()
                .font_weight(FontWeight::MEDIUM),
        );
        if m.online && !r.version.is_empty() {
            let mut version = format!("v{}", clip(&r.version, 36));
            if !external && !r.newer() && r.version != PACKAGE {
                version.push_str(&format!(" → v{PACKAGE}"));
            }
            identity = identity.child(label(version, p.foreground.secondary).truncate());
        }
        let toggle = Do::Remote(n, R::Details);
        let mut head = line().gap_2().flex_wrap().min_h(px(64.)).py_2().child(
            click(("host-identity", n), toggle.clone(), cx)
                .min_w(px(125.))
                .flex_1()
                .gap_3()
                .rounded_md()
                .hover(|d| d.bg(p.interaction.hover))
                .child(
                    row()
                        .size(px(33.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded_lg()
                        .bg(p.surface.subtle)
                        .text_color(p.foreground.secondary)
                        .child(glyph(if local { I::Monitor } else { I::Server }, 16.)),
                )
                .child(
                    stack()
                        .flex_1()
                        .gap_1()
                        .child(identity)
                        .child(label(detail, p.foreground.secondary).truncate()),
                ),
        );
        let retry = !m.online && !m.error.is_empty();
        let local_candidate = local
            && !u.updating_local
            && !u.restarting
            && !(m.online && r.newer())
            && ((m.online && r.mismatch()) || !u.local_error.is_empty() || retry);
        let waiting = local_candidate && m.online && updates::busy(&m.data);
        let (badge, tint) = if local && u.updating_local {
            ("Updating local Host…", p.status.info)
        } else if (local && !u.local_error.is_empty()) || state.rolled_back() {
            ("Update failed", p.status.error)
        } else if state.updating {
            ("Updating remote Host…", p.status.info)
        } else if state.checking {
            ("Checking…", p.status.info)
        } else if !state.error.is_empty() {
            ("Remote Host check failed", p.status.error)
        } else if !m.online {
            (m.status(), p.foreground.secondary)
        } else if external {
            ("Externally managed Host", p.foreground.secondary)
        } else if r.newer() {
            ("Keeping current Host; no downgrade", p.status.warning)
        } else if state.status.as_ref().is_some_and(|s| !s.compatible) {
            ("Incompatible Host protocol", p.status.warning)
        } else if waiting
            || (state.pending() && state.status.as_ref().is_some_and(|s| s.busy == Some(true)))
        {
            ("Waiting for tasks", p.status.warning)
        } else if local_candidate || state.idle_update() {
            ("Update available", p.accent.text)
        } else if state.pending() {
            ("Cannot verify that the Host is idle", p.status.warning)
        } else if r.mismatch() {
            (
                if r.version == PACKAGE {
                    "Build or protocol mismatch"
                } else {
                    "Version mismatch"
                },
                p.status.warning,
            )
        } else {
            ("Matched", p.status.success)
        };
        head = head.child(
            label(tr(badge), tint)
                .rounded_md()
                .px_2()
                .py_1()
                .bg(tint.opacity(0.1)),
        );
        if retry {
            head = head.child(action(("update-retry", n), "Retry", Do::Retry(n), p, cx));
        }
        if waiting && !u.ready() {
            head = head.child(action(
                "local-host-tasks",
                if u.show_tasks {
                    "Hide tasks"
                } else {
                    "View tasks"
                },
                Do::Upgrade(updates::Action::Tasks),
                p,
                cx,
            ));
        }
        if local_candidate && !waiting {
            head = head.child(
                command(
                    "update-local",
                    "Update local Host",
                    Do::Upgrade(updates::Action::Local),
                    p,
                    cx,
                )
                .h(px(30.)),
            );
        } else if !local && !expanded && !external && m.online && !state.checking && !r.newer() {
            let shortcut = if !state.error.is_empty() || state.rolled_back() {
                Some(("Retry", R::Check))
            } else if state.idle_update() {
                Some(("Update now", R::Prompt))
            } else if state.pending()
                && state.status.as_ref().is_some_and(|s| s.busy != Some(false))
            {
                Some(("View tasks", R::ShowTasks))
            } else {
                None
            };
            if let Some((title, a)) = shortcut {
                head = head.child(
                    command(("host-shortcut", n), title, Do::Remote(n, a), p, cx).h(px(30.)),
                );
            }
        }
        if !state.confirm {
            head = head.child(self.button(
                ("host-expand", n),
                if expanded {
                    I::ChevronUp
                } else {
                    I::ChevronDown
                },
                "",
                toggle,
                cx,
            ));
        }
        let mut panel = stack().child(head);
        if waiting && !u.ready() && u.show_tasks {
            panel = panel.child(self.local_update_tasks(cx).pb_2());
        }
        if !expanded {
            return panel;
        }
        panel = panel
            .gap_2()
            .pb_3()
            .child(label(m.status(), p.foreground.secondary));
        if m.online {
            let version = if r.version.is_empty() {
                tr("Unknown").to_owned()
            } else {
                format!("v{}", clip(&r.version, 36))
            };
            let running = format!(
                "{}  {} · {} {} · {} {}",
                tr("Running version"),
                version,
                tr("Build"),
                clip(r.field("build:").unwrap_or(tr("Unknown")), 32),
                tr("Protocol"),
                r.field("protocol:")
                    .map(|v| clip(v, 12))
                    .unwrap_or_else(|| tr("Unknown").to_owned())
            );
            panel = panel.child(label(
                running,
                if r.mismatch() {
                    p.status.warning
                } else {
                    p.foreground.primary
                },
            ));
            if r.mismatch() {
                let mut warnings = Vec::new();
                if r.version != PACKAGE {
                    warnings.push(tr("Version mismatch").to_owned());
                }
                if r.field("build:") != Some(BUILD) {
                    warnings.push(tr("Build mismatch").to_owned());
                }
                if !r.protocol_matches() {
                    warnings.push(tr("Incompatible Host protocol").to_owned());
                }
                let missing = r.missing().collect::<Vec<_>>();
                if !missing.is_empty() {
                    warnings.push(format!(
                        "{}: {}",
                        tr("Missing capabilities"),
                        missing.join(", ")
                    ));
                }
                panel = panel.child(label(warnings.join(" · "), p.status.warning));
            }
        } else if !m.error.is_empty() {
            panel = panel.child(label(clip(&diagnostic(&m.error), 360), p.status.error));
        }
        panel = panel.child(label(
            format!(
                "{}  v{PACKAGE} · {} {BUILD} · {} {}",
                tr("Target"),
                tr("Build"),
                tr("Protocol"),
                cosmos_agent::VERSION
            ),
            p.foreground.secondary,
        ));
        if n != 0 {
            panel = panel.child(self.remote_panel(n, cx));
        } else if !u.local_error.is_empty() {
            panel = panel.child(label(
                clip(&diagnostic(&u.local_error), 360),
                p.status.error,
            ));
        }
        panel
    }
}
