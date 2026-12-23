use super::*;
use anyhow::{Context as _, Result};
use cosmos_agent::transport::{self, Client};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
#[path = "installer.rs"]
mod installer;
#[cfg(windows)]
pub(super) use installer::installed_desktop;
pub(super) use installer::run_helper;

pub const BUILD: &str = env!("COSMOS_BUILD_ID");
pub const PACKAGE: &str = env!("CARGO_PKG_VERSION");
const REQUIRED: [&str; 3] = [
    "personal-v1",
    "project-directories-v2",
    "upgrade-shutdown-v1",
];

// Only the live snapshot identifies the writer. A managed SSH relay may be
// newer than the daemon it forwards to, even under the same package version.
#[derive(Default)]
pub struct Runtime {
    pub version: String,
    pub capabilities: Vec<String>,
}
impl Runtime {
    pub fn field(&self, prefix: &str) -> Option<&str> {
        self.capabilities
            .iter()
            .find_map(|v| v.strip_prefix(prefix))
            .filter(|v| !v.is_empty())
    }
    pub fn missing(&self) -> impl Iterator<Item = &'static str> + '_ {
        REQUIRED
            .into_iter()
            .filter(|key| !self.capabilities.iter().any(|v| v == key))
    }
    pub fn protocol_matches(&self) -> bool {
        self.field("protocol:").and_then(|s| s.parse::<u32>().ok()) == Some(cosmos_agent::VERSION)
    }
    pub fn mismatch(&self) -> bool {
        self.version != PACKAGE
            || self.field("build:") != Some(BUILD)
            || !self.protocol_matches()
            || self.missing().next().is_some()
    }
    pub fn newer(&self) -> bool {
        semver::Version::parse(&self.version).is_ok_and(|v| {
            v.cmp_precedence(&semver::Version::parse(PACKAGE).unwrap())
                .is_gt()
        })
    }
}

pub fn busy(s: &Snapshot) -> bool {
    s.live.question.is_some()
        || !s.queue.is_empty()
        || s.sessions.iter().any(remote::active_session)
        || s.tasks.iter().any(|t| !t.finished())
        || s.agents
            .iter()
            .any(|a| !a.progress.is_empty() && !a.progress.starts_with("Error:"))
}

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    BuildInfo,
    Tasks,
    Check,
    Notes,
    Manual,
    Download,
    Cancel,
    Restart,
    Local,
}
#[derive(Default)]
pub struct State {
    pub version: Option<String>,
    pub checking: bool,
    pub checked: bool,
    pub build_info: bool,
    pub show_tasks: bool,
    pub progress: Option<(u64, Option<u64>, f64)>,
    pub restarting: bool,
    pub error: String,
    pub check_error: String,
    pub local_error: String,
    pub updating_local: bool,
    cancel: CancellationToken,
    stage: Option<installer::Stage>,
    recovering: bool,
}
impl State {
    pub fn ready(&self) -> bool {
        self.stage.is_some()
    }
    pub fn recovery(&mut self, online: bool) {
        if self.recovering {
            installer::log(
                if online {
                    "local.online"
                } else {
                    "local.offline"
                },
                None,
            );
            self.recovering = !online;
        }
    }
    pub fn start(prefs: &Prefs, cx: &mut Context<Desk>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |d, cx| d.check_updates(false, cx)).is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(60 * 60))
                    .await;
            }
        })
        .detach();
        let version = prefs
            .pending_version
            .as_ref()
            .filter(|v| {
                semver::Version::parse(v).is_ok_and(|v| {
                    v.cmp_precedence(&semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap())
                        .is_gt()
                })
            })
            .cloned();
        let recovering = std::env::var_os("COSMOS_UPDATE_RESTART").is_some()
            || std::env::var_os("COSMOS_UPDATE_ERROR").is_some();
        if recovering {
            installer::log("desktop.started", None);
        }
        Self {
            recovering,
            version,
            error: std::env::var("COSMOS_UPDATE_ERROR").unwrap_or_default(),
            ..Default::default()
        }
    }
}
impl Desk {
    pub fn update_notice(&self) -> bool {
        self.updates.version.is_some()
            || !self.updates.error.is_empty()
            || !self.updates.local_error.is_empty()
            || self.machines.iter().enumerate().any(|(n, m)| {
                !m.remote.removed
                    && (n == 0 || self.remote_policy(n) != transport::UpdatePolicy::Manual)
                    && ((m.online && m.runtime.mismatch())
                        || m.remote.pending()
                        || m.remote.rolled_back())
            })
    }
    pub fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if (!manual && self.prefs.disable_update_checks)
            || self.updates.checking
            || self.updates.progress.is_some()
            || self.updates.restarting
        {
            return;
        }
        // Desktop's manual button must never trigger an SSH update. The live
        // snapshot always refreshes identity, even with release checks off.
        // Deployment and pending work have their own per-Host watcher.
        if !manual {
            for n in 1..self.hosts.len() {
                let m = &self.machines[n];
                if m.online
                    && !m.remote.confirm
                    && !m.remote.rolled_back()
                    && !m.remote.pending()
                    && self.remote_policy(n) != transport::UpdatePolicy::Manual
                {
                    self.check_remote(n, false);
                }
            }
        }
        self.updates.check_error.clear();
        self.updates.checking = true;
        cx.notify();
        let job = self.pool.runtime.spawn(transport::available_update());
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |d, cx| {
                d.updates.checking = false;
                match result {
                    Ok(version) => {
                        if d.updates.version != version {
                            d.updates.stage = None;
                        }
                        d.updates.version = version.clone();
                        d.updates.checked = true;
                        d.prefs.pending_version = version;
                        d.prefs.last_update_check = Some(chrono::Local::now().timestamp());
                        d.save_prefs();
                    }
                    Err(e) => d.updates.check_error = format!("{e:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn upgrade(&mut self, action: Action, win: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Open => {
                if self.update_notice() {
                    self.act(Do::Open(Menu::Settings(Page::Updates)), win, cx);
                } else {
                    self.act(Do::Open(Menu::Settings(Page::Cosmos)), win, cx);
                }
            }
            Action::BuildInfo => self.updates.build_info = !self.updates.build_info,
            Action::Tasks => self.updates.show_tasks = !self.updates.show_tasks,
            Action::Check => self.check_updates(true, cx),
            Action::Manual => cx.open_url("https://github.com/kenwaytis/cosmos/releases"),
            Action::Notes => {
                let v = self.updates.version.as_deref().unwrap_or(PACKAGE);
                cx.open_url(&format!(
                    "https://github.com/kenwaytis/cosmos/releases/tag/v{v}"
                ));
            }
            Action::Cancel => self.updates.cancel.cancel(),
            Action::Download => self.download_update(cx),
            Action::Restart | Action::Local => {
                let desktop = matches!(action, Action::Restart);
                let version = self.updates.version.clone();
                let reply = win.prompt(
                    PromptLevel::Warning,
                    tr(if desktop {"Restart and update"} else {"Update local Host"}),
                    Some(tr(if desktop {
                        "The desktop and local Host will restart. Other clients connected to this Host will disconnect."
                    } else {
                        "The local Host will restart and disconnect its clients. SSH Hosts are not affected."
                    })),
                    &[PromptButton::ok(tr("Confirm update")), PromptButton::cancel(tr("Cancel"))], cx,
                );
                cx.spawn_in(win, async move |this, cx| {
                    if let Ok(0) = reply.await {
                        let _ = cx.update(|win, cx| {
                            this.update(cx, |desk, cx| {
                                if !desktop {
                                    desk.update_local(cx);
                                } else if desk.updates.version == version {
                                    desk.restart_update(win, cx);
                                }
                            })
                        });
                    }
                })
                .detach();
            }
        }
    }
    fn download_update(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.updates.version.clone() else {
            return;
        };
        if self.updates.checking || self.updates.ready() || self.updates.progress.is_some() {
            return;
        }
        self.updates.error.clear();
        self.updates.progress = Some((0, None, 0.));
        self.updates.cancel = CancellationToken::new();
        let cancel = self.updates.cancel.clone();
        let (tx, rx) = async_channel::bounded(1);
        let job = self.pool.runtime.spawn(async move {
            let (name, dir) = installer::destination()?;
            let start = Instant::now();
            let mut tick = start;
            let fetch =
                transport::desktop_package(&semver::Version::parse(&v)?, name, move |n, total| {
                    if tick.elapsed() >= Duration::from_millis(150) || Some(n) == total {
                        let _ = tx.try_send((n, total, n as f64 / start.elapsed().as_secs_f64()));
                        tick = Instant::now();
                    }
                })
                .await?;
            tokio::task::spawn_blocking(move || installer::Stage::prepare(dir, name, &fetch))
                .await?
        });
        // Serialize progress and completion on the UI queue. Late callbacks must
        // never resurrect a cancelled or already completed download.
        cx.spawn(async move |this, cx| {
            let mut job = job;
            let result = loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        job.abort();
                        break None;
                    }
                    result = &mut job => break Some(result.map_err(anyhow::Error::from).and_then(|r|r)),
                    Ok(progress) = rx.recv(), if !rx.is_closed() => {
                        if this.update(cx, |d,cx| {
                            d.updates.progress = Some(progress);
                            cx.notify();
                        }).is_err() {
                            job.abort();
                            return;
                        }
                    }
                }
            };
            let _ = this.update(cx, |d, cx| {
                d.updates.progress = None;
                match result {
                    Some(Ok(stage)) => d.updates.stage = Some(stage),
                    Some(Err(e)) => d.updates.error = format!("{e:#}"),
                    None => (),
                }
                cx.notify();
            });
        }).detach();
    }
    fn update_local(&mut self, cx: &mut Context<Self>) {
        let m = &self.machines[0];
        if self.updates.restarting
            || self.updates.updating_local
            || (m.online && (busy(&m.data) || m.runtime.newer()))
        {
            return;
        }
        self.updates.updating_local = true;
        self.updates.local_error.clear();
        cx.notify();
        let job = self.pool.runtime.spawn(transport::update_local());
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |d, cx| {
                d.updates.updating_local = false;
                match result {
                    Ok(()) => {
                        let _ = d.links[0].try_send(Intent::Reconnect);
                    }
                    Err(e) => d.updates.local_error = format!("{e:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn restart_update(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.updates.ready()
            || self.updates.checking
            || self.updates.restarting
            || self.updates.updating_local
        {
            return;
        }
        if !self.save_update_state(cx) {
            return;
        }
        let launch = self.updates.stage.as_ref().unwrap().launch();
        self.updates.restarting = true;
        self.updates.error.clear();
        installer::log("switch.wait", None);
        if let Some(target) = self
            .updates
            .version
            .as_deref()
            .and_then(|v| semver::Version::parse(v).ok())
        {
            installer::target(&target);
        }
        let job = self.pool.runtime.spawn(async move {
            tokio::time::timeout(Duration::from_secs(20), async {
                let gate = transport::desktop_update_lock().await?;
                installer::log("switch.acquired", None);
                stop_local().await?;
                launch.reserve(gate).await
            })
            .await
            .context("Update timed out; check update.log and retry when idle")?
        });
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = cx.update(|win, cx| {
                this.update(cx, |d, cx| {
                    d.updates.restarting = false;
                    let result = result.and_then(|reservation| {
                        if !d.save_update_state(cx) {
                            anyhow::bail!("{}", d.updates.error);
                        }
                        d.updates
                            .stage
                            .take()
                            .context("Update cancelled")?
                            .commit(reservation)
                    });
                    match result {
                        Ok(()) => win.remove_window(),
                        Err(e) => {
                            installer::failure("desktop.cancelled", &e);
                            d.updates.error = format!("{e:#}");
                            // A failed launch may have left an exit marker. Never reuse it.
                            d.updates.stage =
                                d.updates.stage.take().filter(installer::Stage::reusable);
                            d.updates.recovering = true;
                            let _ = d.links[0].try_send(Intent::Reconnect);
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn save_update_state(&mut self, cx: &App) -> bool {
        // Existing project replies are memory-only (including other tabs).
        // Unlike personal replies and new-session drafts, they cannot be
        // restored on restart. Never silently discard them or pending sends.
        let volatile = |(n, id): &(usize, String)| {
            !(*n == 0
                && self.machines[0]
                    .data
                    .sessions
                    .iter()
                    .any(|s| s.id == *id && s.personal))
        };
        if self.machines.iter().any(|m| m.pending)
            || self.sending()
            || self.attaching()
            || (!self.personal()
                && self.blank().is_none()
                && !self.editor.read(cx).value().is_empty())
            || self
                .drafts
                .iter()
                .any(|(k, v)| !v.is_empty() && volatile(k))
            || self
                .images
                .iter()
                .any(|(k, v)| !v.is_empty() && volatile(k))
            || self
                .attachments
                .files
                .iter()
                .any(|(k, v)| !v.is_empty() && volatile(k))
        {
            self.updates.error =
                tr("Save unsent project messages and finish pending sends before restarting")
                    .into();
            return false;
        }
        if !self.capture_reply(cx) || !self.persist_blanks() {
            self.updates.error.clone_from(&self.error);
            return false;
        }
        if let Err(e) = self.prefs.save() {
            self.updates.error = format!("{e:#}");
            return false;
        }
        true
    }
}

// Never use the selected workspace's route here: it may be an SSH connection.
// Recheck under the Host lock; a UI snapshot cannot authorize shutdown.
async fn stop_local() -> Result<()> {
    installer::log("host.probe", None);
    let Some(mut client) = Client::local_for_update().await? else {
        return Ok(());
    };
    let reply = client.call(Request::sync("")).await?;
    let snapshot = reply.snapshot.context("Missing Host snapshot")?;
    if busy(&snapshot) {
        installer::log("host.busy", None);
        anyhow::bail!("Waiting for local tasks");
    }
    anyhow::ensure!(
        reply
            .capabilities
            .iter()
            .any(|v| v == "upgrade-shutdown-v1"),
        "Update local Host"
    );
    installer::log("shutdown.request", None);
    if let Err(e) = client.call(Request::UpgradeShutdown).await {
        installer::failure("shutdown.failed", &e);
        return Err(e);
    }
    installer::log("shutdown.accepted", None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{BUILD, PACKAGE, REQUIRED, Runtime, Session, Snapshot, busy};

    fn current() -> Runtime {
        let mut capabilities: Vec<_> = REQUIRED.map(String::from).into();
        capabilities.push(format!("build:{BUILD}"));
        capabilities.push(format!("protocol:{}", cosmos_agent::VERSION));
        Runtime {
            version: PACKAGE.into(),
            capabilities,
        }
    }

    #[test]
    fn matching_package_alone_does_not_identify_the_running_host() {
        let mut r = current();
        assert!(!r.mismatch());
        r.capabilities.retain(|v| !v.starts_with("build:"));
        assert!(r.mismatch());
        r.capabilities.push("build:old".into());
        assert!(r.mismatch());
        let mut r = current();
        r.capabilities.retain(|v| v != "project-directories-v2");
        assert!(r.mismatch());
        assert_eq!(r.missing().collect::<Vec<_>>(), ["project-directories-v2"]);
        let mut r = current();
        r.capabilities.retain(|v| !v.starts_with("protocol:"));
        r.capabilities.push("protocol:0".into());
        assert!(r.mismatch());
        assert!(!r.protocol_matches());
        let mut r = current();
        r.version = "999.0.0".into();
        assert!(r.mismatch() && r.newer());
        assert!(Runtime::default().mismatch());
    }

    #[test]
    fn defer_local_update_while_other_sessions_have_work() {
        let mut s = Snapshot::default();
        assert!(!busy(&s));
        s.sessions.push(Session {
            state: "idle".into(),
            queued: 1,
            ..Default::default()
        });
        assert!(busy(&s));
        s.sessions[0].queued = 0;
        assert!(!busy(&s));
        s.sessions[0].state = "waiting".into();
        assert!(busy(&s));
    }
}
