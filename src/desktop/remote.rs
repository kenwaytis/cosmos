//! Remote daemon maintenance is independent of transcript sync and local desktop upgrades.
use super::*;
use cosmos_agent::transport::{RemoteStatus, UpdatePolicy};

#[derive(Clone, Copy)]
pub enum Action {
    Policy(UpdatePolicy),
    Check,
    Details,
    ShowTasks,
    Tasks,
    Prompt,
    Cancel,
    Confirm,
}

#[derive(Default)]
pub struct State {
    pub status: Option<RemoteStatus>,
    pub error: String,
    pub checking: bool,
    pub updating: bool,
    pub confirm: bool,
    pub tasks: bool,
    pub expanded: bool,
    pub removed: bool,
}
impl State {
    pub fn initial(&self) -> bool {
        self.status.is_none() && self.error.is_empty() && !self.checking
    }
    pub fn pending(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.pending && s.managed && !s.updated)
    }
    pub fn rolled_back(&self) -> bool {
        self.status.as_ref().is_some_and(|s| {
            s.detail
                .starts_with("Update failed; previous Host restored")
        })
    }
    fn poll(&self) -> bool {
        !self.initial()
            && !self.confirm
            && !self.rolled_back()
            && (self.pending() || !self.error.is_empty())
    }
    pub fn notice(&self, policy: UpdatePolicy) -> Option<&'static str> {
        if self.removed {
            return None;
        }
        if self.updating {
            return Some("Updating remote Host…");
        }
        if !self.error.is_empty() {
            return Some("Remote Host check failed");
        }
        let s = self.status.as_ref()?;
        if self.rolled_back() {
            return Some("Update failed");
        }
        if !s.compatible {
            return Some("Incompatible Host protocol");
        }
        if !self.pending() {
            return None;
        }
        Some(match (s.busy, policy) {
            (Some(true), _) => "Waiting for remote tasks",
            (None, _) => "Cannot verify that the Host is idle",
            (_, UpdatePolicy::Ask) => "Host update needs approval",
            _ => "Host update available",
        })
    }
    pub fn idle_update(&self) -> bool {
        self.pending()
            && self
                .status
                .as_ref()
                .is_some_and(|s| s.compatible && s.busy == Some(false))
    }
    fn begin(&mut self, now: bool, policy: UpdatePolicy) -> bool {
        if self.checking || self.removed || (now && !(self.confirm && self.idle_update())) {
            return false;
        }
        self.confirm = false;
        self.checking = true;
        self.updating = now || (policy == UpdatePolicy::Auto && self.idle_update());
        true
    }
}

pub fn active_session(s: &Session) -> bool {
    s.queued > 0
        || s.worker.is_some()
        || !s.activity.is_empty()
        || matches!(
            s.state.as_str(),
            "running" | "queued" | "waiting" | "paused" | "stopping"
        )
}

pub fn watch(cx: &mut Context<Desk>) {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(15))
                .await;
            if this
                .update(cx, |desk, cx| {
                    for n in 0..desk.hosts.len() {
                        let state = &desk.machines[n].remote;
                        // Let initial SSH deployment finish first. Never invalidate a visible risk prompt.
                        if !desk.prefs.disable_update_checks
                            && state.poll()
                            && desk.check_remote(n, false)
                        {
                            cx.notify();
                        }
                    }
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}

impl Desk {
    pub fn remote_policy(&self, n: usize) -> UpdatePolicy {
        self.prefs
            .remote_updates
            .get(&self.hosts[n].name)
            .copied()
            .unwrap_or_default()
    }
    pub fn check_remote(&mut self, n: usize, now: bool) -> bool {
        let host = &self.hosts[n];
        if host.ssh.is_empty() || !host.binary.is_empty() {
            return false;
        }
        let policy = if self.prefs.disable_update_checks && !now {
            UpdatePolicy::Manual
        } else {
            self.remote_policy(n)
        };
        if !self.machines[n].remote.begin(now, policy) {
            return false;
        }
        // Probe before applying so the auto path also exposes version and progress.
        // The manager always rechecks idleness at the point of replacement.
        let mode = if policy == UpdatePolicy::Auto && !self.machines[n].remote.updating {
            UpdatePolicy::Ask
        } else {
            policy
        };
        self.pool.manage(n, host.clone(), mode, now);
        true
    }
    pub fn remote_result(&mut self, n: usize, result: anyhow::Result<RemoteStatus>) {
        let state = &mut self.machines[n].remote;
        let applied = state.updating;
        state.checking = false;
        state.updating = false;
        if state.removed {
            return;
        }
        match result {
            Ok(status) => {
                let updated = status.updated;
                state.status = Some(status);
                if updated || state.rolled_back() {
                    let _ = self.links[n].try_send(Intent::Reconnect);
                }
                if !state.pending() {
                    state.tasks = false;
                }
                state.error.clear();
                if !self.prefs.disable_update_checks
                    && !applied
                    && state.idle_update()
                    && self.remote_policy(n) == UpdatePolicy::Auto
                {
                    self.check_remote(n, false);
                }
            }
            Err(e) => state.error = format!("{e:#}"),
        }
    }
    pub fn remote_action(&mut self, n: usize, action: Action) {
        let state = &mut self.machines[n].remote;
        if state.removed {
            return;
        }
        match action {
            Action::Details if !state.confirm => state.expanded = !state.expanded,
            Action::ShowTasks => {
                state.expanded = true;
                state.tasks = true;
            }
            Action::Tasks => state.tasks = !state.tasks,
            Action::Cancel => state.confirm = false,
            Action::Prompt if !state.checking && state.idle_update() => {
                state.expanded = true;
                state.confirm = true;
            }
            Action::Confirm => {
                self.check_remote(n, true);
            }
            Action::Check => {
                self.check_remote(n, false);
            }
            Action::Policy(policy) if !state.checking => {
                self.prefs
                    .remote_updates
                    .insert(self.hosts[n].name.clone(), policy);
                self.save_prefs();
                self.check_remote(n, false);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Prefs, RemoteStatus, State, UpdatePolicy};
    use UpdatePolicy::*;

    fn available(busy: Option<bool>) -> State {
        State {
            status: Some(RemoteStatus {
                managed: true,
                compatible: true,
                pending: true,
                busy,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn policy_is_local_per_host_and_old_preferences_default_to_auto() {
        let mut prefs: Prefs = serde_json::from_str("{}").unwrap();
        assert_eq!(
            prefs
                .remote_updates
                .get("build")
                .copied()
                .unwrap_or_default(),
            Auto
        );
        prefs.remote_updates.insert("build".into(), Ask);
        prefs.remote_updates.insert("lab".into(), Manual);
        let restored: Prefs =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(restored.remote_updates["build"], Ask);
        assert_eq!(restored.remote_updates["lab"], Manual);
    }

    #[test]
    fn automatic_apply_requires_known_idle_and_a_managed_candidate() {
        let mut state = State::default();
        assert!(state.begin(false, Auto));
        assert!(!state.updating);
        for policy in [Auto, Ask, Manual] {
            let mut idle = available(Some(false));
            assert!(idle.begin(false, policy));
            assert_eq!(idle.updating, policy == Auto);
            let mut busy = available(Some(true));
            assert!(busy.begin(false, policy));
            assert!(!busy.updating);
        }
    }

    #[test]
    fn approval_is_required_consumed_once_and_cannot_overlap_checks() {
        let mut state = available(Some(false));
        assert!(!state.begin(true, Ask));
        state.confirm = true;
        assert!(state.begin(true, Ask));
        assert!(!state.confirm);
        assert!(state.updating);
        assert!(!state.begin(false, Auto));
        state.checking = false;
        assert!(!state.begin(true, Ask));
        state.removed = true;
        assert!(!state.begin(false, Auto));
        assert!(state.notice(Auto).is_none());
    }

    #[test]
    fn poll_only_for_pending_work_or_transport_failures() {
        let mut state = available(Some(true));
        assert!(state.poll());
        state.confirm = true;
        assert!(!state.poll());
        state.confirm = false;
        state.status.as_mut().unwrap().detail =
            "Update failed; previous Host restored: startup".into();
        assert!(!state.poll());
        assert_eq!(state.notice(Auto), Some("Update failed"));
        let mut settled = State::default();
        assert!(!settled.poll());
        settled.error = "offline".into();
        assert!(settled.poll());
    }

    #[test]
    fn pending_sessions_include_queued_work_and_waiting_workers() {
        let mut s = super::Session {
            state: "idle".into(),
            ..Default::default()
        };
        assert!(!super::active_session(&s));
        s.queued = 2;
        assert!(super::active_session(&s));
        s.queued = 0;
        s.worker = Some(1);
        assert!(super::active_session(&s));
        s.worker = None;
        s.state = "waiting".into();
        assert!(super::active_session(&s));
    }

    #[test]
    fn unknown_busy_and_unmanaged_are_not_reported_as_idle() {
        let mut state = available(None);
        assert_eq!(
            state.notice(Auto),
            Some("Cannot verify that the Host is idle")
        );
        assert_eq!(
            available(Some(true)).notice(Auto),
            Some("Waiting for remote tasks")
        );
        assert_eq!(
            available(Some(false)).notice(Ask),
            Some("Host update needs approval")
        );
        assert!(state.begin(false, Auto));
        assert!(!state.updating);
        state.checking = false;
        state.confirm = true;
        assert!(!state.begin(true, Ask));
        state.status.as_mut().unwrap().busy = Some(true);
        assert!(!state.begin(true, Ask));
        state.status.as_mut().unwrap().busy = Some(false);
        state.status.as_mut().unwrap().managed = false;
        assert!(!state.begin(true, Ask));
        assert!(!state.pending());
    }
}
