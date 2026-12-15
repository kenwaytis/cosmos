//! External binaries are read-only. Only versioned children of our own agent directory
//! are ever created/removed. A single persisted manifest commits a version switch.
use super::*;
use crate::agent_packages as packages;
use std::{path::Path, time::Duration};
use tokio::time::sleep;
const IDS: [&str; 3] = ["codex", "claude", "pi"];
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Config {
    pub preference: String,
    pub custom: String,
    pub current: String,
    pub previous: String,
    pub latest: String,
    pub auto_update: bool,
    pub(super) checked: i64,
}
fn root(id: &str) -> PathBuf {
    home().join("agents").join(id)
}
fn stable(v: &str) -> bool {
    semver::Version::parse(v).is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
}
fn executable(id: &str) -> String {
    format!(
        "{}{id}{}",
        if id == "codex" { "bin/" } else { "" },
        std::env::consts::EXE_SUFFIX
    )
}
impl Config {
    pub fn read(id: &str) -> Result<Self> {
        let file = root(id).join("state.json");
        let mut cfg: Self = match fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        if cfg.preference.is_empty() {
            cfg.preference = "auto".into();
        }
        ensure!(
            [&cfg.current, &cfg.previous]
                .iter()
                .all(|v| v.is_empty() || stable(v)),
            "Invalid installed version"
        );
        Ok(cfg)
    }
    fn save(&self, id: &str) -> Result<()> {
        let dir = root(id);
        fs::create_dir_all(&dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("state.json"))?;
        Ok(())
    }
    pub fn binary(&self, id: &str) -> Option<PathBuf> {
        stable(&self.current).then(|| root(id).join(&self.current).join(executable(id)))
    }
    pub fn accepts(&self, s: &AgentSource) -> bool {
        if self.preference == "auto" {
            s.id != "custom"
        } else {
            self.preference == s.id
        }
    }
    fn activate(&mut self, version: String) {
        if self.current != version {
            self.previous = std::mem::replace(&mut self.current, version);
        }
    }
    fn select(&mut self, value: &str, sources: &[AgentSource]) -> Result<()> {
        let p = Path::new(value);
        if p.is_absolute() {
            ensure!(p.is_file(), "Executable not found");
            #[cfg(windows)]
            ensure!(
                p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")),
                "Choose an .exe file"
            );
            self.custom = value.into();
            self.preference = "custom".into();
        } else {
            ensure!(
                value == "auto" || sources.iter().any(|s| s.id == value),
                "Source unavailable"
            );
            self.preference = value.into();
        }
        Ok(())
    }
}
impl Engine {
    fn agent_progress(&self, id: &str, label: &str) {
        let mut st = self.lock();
        st.jobs.insert(id.into(), label.into());
        st.rev += 1;
    }
    pub(super) fn start_agent(&self, id: String, action: String, value: String) -> Result<()> {
        ensure!(IDS.contains(&id.as_str()), "Unknown agent");
        ensure!(
            matches!(
                action.as_str(),
                "install"
                    | "check"
                    | "rollback"
                    | "uninstall"
                    | "select"
                    | "auto_update"
                    | "scheduled"
                    | "retry_update"
            ),
            "Unknown action"
        );
        let mut st = self.lock();
        ensure!(!st.jobs.contains_key(&id), "Agent operation in progress");
        if action == "retry_update" && !st.pending_proxy.contains(&id) {
            return Ok(());
        }
        let token = if matches!(action.as_str(), "check" | "install" | "retry_update")
            && !value.is_empty()
        {
            ensure!(
                uuid::Uuid::parse_str(&value).is_ok() && st.proxy_jobs.insert(value.clone()),
                "Invalid transfer"
            );
            value.clone()
        } else {
            String::new()
        };
        if matches!(
            action.as_str(),
            "retry_update" | "auto_update" | "uninstall" | "install" | "rollback" | "scheduled"
        ) {
            st.pending_proxy.remove(&id);
        }
        st.jobs.insert(id.clone(), "Working…".into());
        st.job_errors.remove(&id);
        st.rev += 1;
        drop(st);
        let e = self.clone();
        tokio::spawn(async move {
            let result = PROXY
                .scope(
                    (e.clone(), id.clone(), token.clone()),
                    e.manage(&id, &action, &value),
                )
                .await;
            e.lock().proxy_jobs.remove(&token);
            let mut st = e.lock();
            st.jobs.remove(&id);
            if let Err(err) = result {
                st.job_errors.insert(id, clip(&format!("{err:#}"), 400));
            }
            st.rev += 1;
        });
        Ok(())
    }
    pub(super) fn schedule_agents(&self) {
        let e = self.clone();
        tokio::spawn(async move {
            loop {
                for id in IDS {
                    if let Ok(config) = Config::read(id)
                        && now().saturating_sub(config.checked) >= 86_400_000
                        && (!config.current.is_empty() || e.lock().registry.installed(id))
                    {
                        // A slow version check must not reserve the CLI: the user may
                        // want to change sources immediately after connecting.
                        let host = e.clone();
                        tokio::spawn(async move {
                            if let Ok(latest) = packages::latest(id).await
                                && stable(&latest)
                            {
                                let _ = host.start_agent(id.into(), "scheduled".into(), latest);
                            } else if config.auto_update && !config.current.is_empty() {
                                let mut st = host.lock();
                                st.pending_proxy.insert(id.to_owned());
                                st.rev += 1;
                            }
                        });
                    }
                }
                tokio::select! {_=e.shutdown.cancelled()=>break,_=sleep(Duration::from_secs(86400))=>{}}
            }
        });
    }
    async fn manage(&self, id: &str, action: &str, value: &str) -> Result<()> {
        let mut cfg = Config::read(id)?;
        let before = cfg.clone();
        let mut staged = None;
        match action {
            "select" => cfg.select(value, &self.lock().registry.sources(id))?,
            "auto_update" => {
                ensure!(!cfg.current.is_empty(), "Not managed");
                cfg.auto_update = value.parse()?;
            }
            "check" | "scheduled" | "install" | "retry_update" => {
                if action == "retry_update" && (!cfg.auto_update || cfg.current.is_empty()) {
                    return Ok(());
                }
                self.agent_progress(id, "Checking for updates…");
                cfg.latest = if action == "scheduled" {
                    value.to_owned()
                } else {
                    packages::latest(id).await?
                };
                ensure!(stable(&cfg.latest), "Invalid stable release");
                cfg.checked = now();
                let upgrade = matches!(action, "scheduled" | "retry_update")
                    && cfg.auto_update
                    && !cfg.current.is_empty()
                    && semver::Version::parse(&cfg.latest)? > semver::Version::parse(&cfg.current)?;
                if action == "install" || upgrade {
                    let dir = root(id);
                    fs::create_dir_all(&dir)?;
                    let version = &cfg.latest;
                    if !cfg.current.is_empty() {
                        ensure!(
                            semver::Version::parse(version)?
                                >= semver::Version::parse(&cfg.current)?,
                            "Refusing an implicit downgrade"
                        );
                    }
                    let target = dir.join(version);
                    if !target.exists() {
                        self.agent_progress(id, "Downloading…");
                        let tmp = tempfile::Builder::new()
                            .prefix(".stage-")
                            .tempdir_in(&dir)?;
                        packages::install(id, version, tmp.path()).await?;
                        self.agent_progress(id, "Verifying…");
                        runtime::verify(id, tmp.path().join(executable(id)), version).await?;
                        staged = Some((tmp, target));
                    } else {
                        ensure!(
                            version == &cfg.previous || version == &cfg.current,
                            "Unexpected installation directory"
                        );
                        runtime::verify(id, target.join(executable(id)), version).await?;
                    }
                    cfg.activate(cfg.latest.clone());
                    if action == "install" && before.current.is_empty() {
                        cfg.preference = "managed".into();
                    }
                }
            }
            "rollback" => {
                ensure!(!cfg.previous.is_empty(), "No previous version");
                cfg.activate(cfg.previous.clone());
                runtime::verify(id, cfg.binary(id).context("Missing version")?, &cfg.current)
                    .await?;
                cfg.auto_update = false;
            }
            "uninstall" => {
                ensure!(!cfg.current.is_empty(), "Not managed");
                cfg.current.clear();
                cfg.previous.clear();
                cfg.auto_update = false;
                if cfg.preference == "managed" {
                    cfg.preference = "auto".into();
                }
            }
            _ => anyhow::bail!("Unknown action"),
        }
        let switch = cfg.current != before.current
            || cfg.preference != before.preference
            || cfg.custom != before.custom;
        if !switch {
            cfg.save(id)?;
            let mut st = self.lock();
            st.registry.update_config(id, cfg);
            st.agent_epoch += 1;
            return Ok(());
        }
        self.agent_progress(id, "Waiting for idle…");
        loop {
            {
                let mut st = self.lock();
                if !st.runs.values().any(|r| r.agent == id) {
                    if let Some((tmp, target)) = &staged {
                        fs::rename(tmp.path(), target)?;
                    }
                    if let Err(err) = cfg.save(id) {
                        if let Some((_, target)) = &staged {
                            let _ = fs::remove_dir_all(target);
                        }
                        return Err(err);
                    }
                    st.registry.reload(id)?;
                    st.agent_epoch += 1;
                    st.rev += 1;
                    break;
                }
            }
            tokio::select! {_=self.shutdown.cancelled()=>anyhow::bail!("Host stopping"),_=sleep(Duration::from_millis(500))=>{}}
        }
        self.agent_progress(id, "Verifying…");
        let d = runtime::Registry::refresh(id).await?;
        {
            let mut st = self.lock();
            st.registry.replace(d);
            st.agent_epoch += 1;
        }
        for v in [&before.previous, &before.current] {
            if stable(v) && v != &cfg.previous && v != &cfg.current {
                let dir = root(id).join(v);
                if dir.exists() {
                    fs::remove_dir_all(dir)?;
                }
            }
        }
        Ok(())
    }
}
#[test]
fn management_preferences() {
    let mut cfg = Config {
        preference: "auto".into(),
        ..Default::default()
    };
    let app = AgentSource {
        id: "desktop_app".into(),
        ..Default::default()
    };
    assert!(cfg.accepts(&app));
    cfg.select("desktop_app", std::slice::from_ref(&app))
        .unwrap();
    assert!(!cfg.accepts(&AgentSource {
        id: "managed".into(),
        ..Default::default()
    }));
    assert!(cfg.select("../wrong", &[]).is_err());
    cfg.activate("1.1.1".into());
    cfg.activate("1.1.2".into());
    assert_eq!(cfg.previous, "1.1.1");
    assert!(!stable("1.0.0-alpha"));
    assert!(!stable("../tmp"));
}

// An explicit remote operation may fall back to its initiating Desktop. The
// Host constructs the URL and still checks the upstream hash after transfer.
tokio::task_local! {static PROXY:(Engine,String,String);}
pub(super) struct Transfer {
    url: String,
    limit: usize,
    bytes: Vec<u8>,
    answer: tokio::sync::oneshot::Sender<Result<Vec<u8>>>,
}
pub(crate) async fn fetch(
    url: &str,
    limit: usize,
    direct: impl std::future::Future<Output = Result<Vec<u8>>>,
) -> Result<Vec<u8>> {
    let Ok((e, id, token)) = PROXY.try_with(Clone::clone) else {
        return direct.await;
    };
    if token.is_empty() {
        return direct.await;
    }
    let err = match direct.await {
        Ok(data) => return Ok(data),
        Err(err) => err,
    };
    let (answer, rx) = tokio::sync::oneshot::channel();
    e.agent_progress(&id, "Transfer via SSH…");
    e.lock().transfers.insert(
        token.clone(),
        Transfer {
            url: url.into(),
            limit,
            bytes: vec![],
            answer,
        },
    );
    let response = tokio::time::timeout(Duration::from_secs(1200), rx).await;
    e.lock().transfers.remove(&token);
    response.with_context(|| format!("{err}; Desktop transfer timeout"))??
}
impl Engine {
    pub(super) fn transfer(&self, token: String, chunk: String, done: bool) -> Result<Reply> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let mut st = self.lock();
        let mut reply = Reply::default();
        if chunk.is_empty() && !done {
            if let Some(t) = st.transfers.get(&token) {
                reply.text = t.url.clone();
                reply.head = t.limit as i64;
            } else if !st.proxy_jobs.contains(&token) {
                reply.id = "finished".into();
            }
            return Ok(reply);
        }
        let t = st.transfers.get_mut(&token).context("Expired transfer")?;
        ensure!(chunk.len() <= 2 << 20, "Oversized transfer chunk");
        let bytes = STANDARD.decode(chunk)?;
        ensure!(bytes.len() <= t.limit - t.bytes.len(), "Oversized transfer");
        t.bytes.extend(bytes);
        if done {
            let t = st.transfers.remove(&token).unwrap();
            let result = if t.bytes.is_empty() {
                Err(anyhow::anyhow!("Desktop download failed"))
            } else {
                Ok(t.bytes)
            };
            let _ = t.answer.send(result);
        }
        Ok(reply)
    }
}
