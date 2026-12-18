use super::*;
use updates::{BUILD, PACKAGE};

impl Desk {
    pub(super) fn update_groups(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let mut hosts = Group::new(Page::Updates, "Host", q);
        for (n, h) in self.hosts.iter().enumerate() {
            if !self.machines[n].remote.removed
                && hosts.matches(&[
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
        if !hosts.rows.is_empty() {
            hosts.push(label(tr("Host updates restart the Host and disconnect clients. Wait for tasks to finish before updating."),p.foreground.secondary).py_2());
        }
        let mut g = Group::new(Page::Updates, "", q);
        if g.matches(&[
            "Automatically check for updates",
            "On startup and every hour",
        ]) {
            g.push(
                line()
                    .py_3()
                    .child(
                        stack()
                            .flex_1()
                            .gap_1()
                            .child(text(tr("Automatically check for updates")))
                            .child(label(
                                tr("On startup and every hour"),
                                p.foreground.secondary,
                            )),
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
        [self.version_group(q, cx), hosts, g]
            .into_iter()
            .filter_map(|group| group.render(p))
            .collect()
    }
    fn host_update(&self, n: usize, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let h = &self.hosts[n];
        let m = &self.machines[n];
        let r = &m.runtime;
        let u = &self.updates;
        let name = if n == 0 {
            tr("This computer").to_owned()
        } else {
            format!("{} · {}", h.name, h.ssh)
        };
        let mut head = line()
            .flex_wrap()
            .gap_2()
            .child(dot(if m.online {
                p.status.success
            } else {
                p.foreground.muted
            }))
            .child(text(name).truncate().font_weight(FontWeight::MEDIUM))
            .child(label(m.status(), p.foreground.secondary))
            .child(grow());
        if !m.online && !m.error.is_empty() {
            head = head.child(action(("update-retry", n), "Retry", Do::Retry(n), p, cx));
        }
        if n == 0 {
            if u.updating_local {
                head = head.child(heading("Updating local Host…", p));
            } else if m.online && r.newer() {
                head = head.child(label(
                    tr("Keeping current Host; no downgrade"),
                    p.status.warning,
                ));
            } else if !u.restarting
                && ((m.online && r.mismatch())
                    || !u.local_error.is_empty()
                    || (!m.online && !m.error.is_empty()))
            {
                if m.online && updates::busy(&m.data) {
                    head = head.child(label(tr("Waiting for local tasks"), p.status.warning));
                } else {
                    head = head.child(command(
                        "update-local",
                        "Update local Host",
                        Do::Upgrade(updates::Action::Local),
                        p,
                        cx,
                    ));
                }
            } else if m.online && !r.mismatch() {
                head = head.child(label(tr("Up to date"), p.status.success));
            }
        }
        let mut panel = stack().py_3().gap_2().child(head);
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
                    .unwrap_or_else(|| cosmos_agent::VERSION.to_string())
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
                if r.field("protocol:").is_some() && !r.protocol_matches() {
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
