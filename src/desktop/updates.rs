use super::*;
use anyhow::{Context as _, Result};
use cosmos_agent::transport::{self, Client, Rejected};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
#[path = "installer.rs"]
mod installer;
pub(super) use installer::run_helper;

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Check,
    Notes,
    Manual,
    Download,
    Cancel,
    Restart,
}
#[derive(Default)]
pub struct State {
    pub version: Option<String>,
    pub checking: bool,
    pub checked: bool,
    pub progress: Option<(u64, Option<u64>, f64)>,
    pub restarting: bool,
    pub error: String,
    cancel: CancellationToken,
    stage: Option<installer::Stage>,
}
impl State {
    pub fn ready(&self) -> bool {
        self.stage.is_some()
    }
    pub fn start(prefs: &Prefs, cx: &mut Context<Desk>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |d, cx| d.check_updates(false, cx)).is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(24 * 60 * 60))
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
        Self {
            version,
            error: std::env::var("COSMOS_UPDATE_ERROR").unwrap_or_default(),
            ..Default::default()
        }
    }
}
impl Desk {
    // Keep progress/errors visible as the final group grows, without pulling
    // someone back down after they scrolled away or switched settings tabs.
    fn follow_updates(&self, cx: &Context<Self>) {
        let scroll = &self.settings.scroll;
        if self.menu == Menu::Settings(Page::General)
            && self.settings.query.read(cx).value().is_empty()
            && scroll.offset().y + scroll.max_offset().y <= px(1.)
        {
            scroll.scroll_to_bottom();
        }
    }
    pub fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if (!manual && self.prefs.disable_update_checks)
            || self.updates.checking
            || self.updates.progress.is_some()
            || self.updates.restarting
        {
            return;
        }
        if manual {
            self.updates.error.clear();
        }
        self.updates.checking = true;
        cx.notify();
        let job = self.pool.runtime.spawn(transport::available_update());
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = this.update(cx, |d, cx| {
                d.follow_updates(cx);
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
                    Err(e) if manual => d.updates.error = format!("{e:#}"),
                    Err(_) => (),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn upgrade(&mut self, action: Action, win: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Open => {
                if self.updates.version.is_some() {
                    self.act(Do::Open(Menu::Settings(Page::General)), win, cx);
                    self.settings.scroll.scroll_to_bottom();
                } else {
                    self.act(Do::Open(Menu::Settings(Page::Cosmos)), win, cx);
                }
            }
            Action::Check => self.check_updates(true, cx),
            Action::Manual => cx.open_url("https://github.com/kenwaytis/cosmos/releases"),
            Action::Notes => {
                if let Some(v) = &self.updates.version {
                    cx.open_url(&format!(
                        "https://github.com/kenwaytis/cosmos/releases/tag/v{v}"
                    ));
                }
            }
            Action::Cancel => self.updates.cancel.cancel(),
            Action::Download => self.download_update(cx),
            Action::Restart => self.restart_update(Vec::new(), win, cx),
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
        self.follow_updates(cx);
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
                            d.follow_updates(cx);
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
                d.follow_updates(cx);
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
    fn restart_update(&mut self, confirmed: Vec<String>, win: &mut Window, cx: &mut Context<Self>) {
        if !self.updates.ready() || self.updates.checking || self.updates.restarting {
            return;
        }
        if self.save_draft.is_some() && !self.persist_blanks() {
            return;
        }
        self.updates.restarting = true;
        self.updates.error.clear();
        let job = self.pool.runtime.spawn(async move {
            tokio::time::timeout(Duration::from_secs(20), stop_local(confirmed)).await?
        });
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            let _ = cx.update(|win, cx| {
                this.update(cx, |d, cx| {
                    d.follow_updates(cx);
                    d.updates.restarting = false;
                    match result {
                        Ok(ids) if !ids.is_empty() => d.confirm_stop(ids, win, cx),
                        Ok(_) => match d.updates.stage.take().unwrap().launch() {
                            Ok(()) => {
                                d.links.clear();
                                win.remove_window();
                            }
                            Err(e) => d.updates.error = format!("{e:#}"),
                        },
                        Err(e) => d.updates.error = format!("{e:#}"),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn confirm_stop(&mut self, ids: Vec<String>, win: &mut Window, cx: &mut Context<Self>) {
        self.updates.restarting = true;
        let prompt = win.prompt(
            PromptLevel::Warning,
            &format!("{}: {}", tr("Running local tasks"), ids.len()),
            Some(tr("Stopping tasks may lose unfinished work.")),
            &[
                PromptButton::Cancel(tr("Cancel").into()),
                PromptButton::Other(tr("Stop tasks and update").into()),
            ],
            cx,
        );
        cx.spawn_in(win, async move |this, cx| {
            let confirm = prompt.await == Ok(1);
            let _ = cx.update(|win, cx| {
                this.update(cx, |d, cx| {
                    d.updates.restarting = false;
                    if confirm {
                        d.restart_update(ids, win, cx);
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

// Never use the selected workspace's route here: it may be an SSH connection.
async fn stop_local(confirmed: Vec<String>) -> Result<Vec<String>> {
    let Some(mut client) = Client::local_for_update().await? else {
        return Ok(vec![]);
    };
    let snapshot = client
        .call(Request::sync(""))
        .await?
        .snapshot
        .context("Missing Host snapshot")?;
    let running: Vec<_> = snapshot
        .sessions
        .into_iter()
        .filter(|s| s.state == "running")
        .map(|s| s.id)
        .collect();
    if running.iter().any(|id| !confirmed.contains(id)) {
        return Ok(running);
    }
    for id in running {
        if let Err(e) = client.call(Request::Stop { id }).await
            && !e.is::<Rejected>()
        {
            return Err(e);
        }
    }
    // Shutdown is the final idle-only gate, including tasks started after confirmation.
    loop {
        match client.call(Request::Shutdown).await {
            Ok(_) => return Ok(vec![]),
            Err(e) if e.is::<Rejected>() && !confirmed.is_empty() => {
                tokio::time::sleep(Duration::from_millis(200)).await
            }
            Err(e) => return Err(e),
        }
    }
}
