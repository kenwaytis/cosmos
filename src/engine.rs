use crate::{store::Store, tools::Progress, *};
use rusqlite::params;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio_util::sync::CancellationToken;

struct Run {
    cancel: CancellationToken,
    live: Live,
}
struct State {
    db: Store,
    config: Config,
    runs: HashMap<String, Run>,
    rev: u64,
}
#[derive(Clone)]
pub struct Engine {
    shared: Arc<Mutex<State>>,
    http: reqwest::Client,
    pub shutdown: CancellationToken,
}
fn project_path(path: &str) -> Result<PathBuf> {
    let path = if path == "~" || path.starts_with("~/") {
        dirs::home_dir()
            .context("no home directory")?
            .join(path.trim_start_matches('~').trim_start_matches('/'))
    } else {
        PathBuf::from(path)
    };
    ensure!(
        path.is_absolute() && path.is_dir(),
        "enter an existing absolute project directory or ~/path on this host"
    );
    Ok(path)
}
fn browse(path: &str) -> Result<Directory> {
    let root = project_path(path)?;
    let mut children = vec![];
    for entry in fs::read_dir(&root)?.flatten() {
        if entry.path().is_dir() {
            children.push((
                entry.file_name().to_string_lossy().into_owned(),
                entry.path().display().to_string(),
            ));
        }
    }
    children.sort_by_cached_key(|p| p.0.to_lowercase());
    Ok(Directory {
        path: root.display().to_string(),
        parent: root.parent().map(|p| p.display().to_string()),
        children,
    })
}
impl Engine {
    fn spawn_worker(&self, st: &mut State, id: &str) {
        let cancel = CancellationToken::new();
        st.runs.insert(
            id.into(),
            Run {
                cancel: cancel.clone(),
                live: Live::default(),
            },
        );
        let engine = self.clone();
        let name = id.to_owned();
        tokio::spawn(async move {
            engine.worker(name, cancel).await;
        });
    }
    pub fn start() -> Result<Self> {
        Ok(Self {
            shared: Arc::new(Mutex::new(State {
                db: Store::open()?,
                config: Config::load()?,
                runs: HashMap::new(),
                rev: now() as u64,
            })),
            http: reqwest::Client::builder()
                .connect_timeout(std::time::Duration::from_secs(20))
                .read_timeout(std::time::Duration::from_secs(180))
                .build()?,
            shutdown: CancellationToken::new(),
        })
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub async fn handle(&self, req: Request) -> Result<Reply> {
        if let Request::Browse { path } = req {
            return Ok(Reply {
                directory: Some(tokio::task::spawn_blocking(move || browse(&path)).await??),
                ..Default::default()
            });
        }
        if let Request::Extension { id, name, input } = req {
            let (path, cmd) = {
                let st = self.lock();
                let s = st.db.get(&id)?;
                let ext = st
                    .config
                    .extensions
                    .iter()
                    .find(|e| e.name == name && matches!(e.slot.as_str(), "panel" | "prompt"))
                    .context("no such action")?;
                (s.path, ext.command.clone())
            };
            let text = tools::shell(
                &path,
                &cmd,
                Some(json!({"session":id,"input":input})),
                60,
                &CancellationToken::new(),
                Arc::new(|_| {}),
            )
            .await?;
            return Ok(Reply {
                text,
                id,
                ..Default::default()
            });
        }
        let mut st = self.lock();
        let mut r = Reply::default();
        ensure!(!self.shutdown.is_cancelled(), "host stopping");
        if !matches!(req, Request::Sync { .. } | Request::Search { .. }) {
            st.rev += 1;
        }
        match req {
            Request::Sync {
                id,
                after,
                revision,
            } => {
                if revision != st.rev {
                    let mut snap = Snapshot {
                        id: id.clone(),
                        revision: st.rev,
                        sessions: st.db.all()?,
                        models: st.config.models.iter().map(|m| m.name.clone()).collect(),
                        extensions: st.config.extensions.clone(),
                        root: dirs::home_dir().unwrap_or_default().display().to_string(),
                        ..Default::default()
                    };
                    for session in &mut snap.sessions {
                        if let Some(run) = st.runs.get(&session.id) {
                            let latest = run
                                .live
                                .text
                                .lines()
                                .rev()
                                .find(|s| !s.trim().is_empty())
                                .unwrap_or_default();
                            session.activity = if latest.is_empty() {
                                run.live.action.clone()
                            } else {
                                format!("{}  ·  {}", run.live.action, clip(latest, 140))
                            };
                        }
                    }
                    if !id.is_empty() {
                        st.db.get(&id)?;
                        snap.entries = st.db.entries(&id, after)?;
                        snap.queue = st.db.pending(&id)?;
                        if let Some(run) = st.runs.get(&id) {
                            snap.live = run.live.clone();
                        }
                    }
                    r.snapshot = Some(snap);
                }
            }
            Request::New { path, model, title } => {
                let path = project_path(&path)?;
                let model = if model.is_empty() {
                    st.config.models[0].name.clone()
                } else {
                    model
                };
                ensure!(
                    st.config.models.iter().any(|m| m.name == model),
                    "unknown model"
                );
                r.id = st.db.create(
                    &path.display().to_string(),
                    if title.is_empty() {
                        "New session"
                    } else {
                        &title
                    },
                    &model,
                )?;
            }
            Request::Submit { id, text, mode } => {
                let s = st.db.get(&id)?;
                ensure!(!s.archived, "restore session first");
                ensure!(
                    matches!(mode.as_str(), "steer" | "follow" | "compact" | "shell"),
                    "unknown mode"
                );
                ensure!(!text.trim().is_empty(), "empty message");
                let db = &st.db.0;
                let tx = db.unchecked_transaction()?;
                if s.title == "New session" {
                    db.execute(
                        "UPDATE sessions SET title=? WHERE id=?",
                        params![clip(text.lines().next().unwrap_or("").trim(), 80), id],
                    )?;
                }
                db.execute(
                    "INSERT INTO queue(sid,text,mode) VALUES(?,?,?)",
                    params![id, text, mode],
                )?;
                let start = !st.runs.contains_key(&id);
                if start {
                    st.db.state(&id, "running")?;
                }
                tx.commit()?;
                if start {
                    self.spawn_worker(&mut st, &id);
                }
                r.id = id;
            }
            Request::Resume { id } => {
                let s = st.db.get(&id)?;
                ensure!(
                    !s.archived && s.queued > 0 && !st.runs.contains_key(&id),
                    "no paused queue to resume"
                );
                st.db.state(&id, "running")?;
                self.spawn_worker(&mut st, &id);
            }
            Request::Stop { id } => {
                st.runs.get(&id).context("not running")?.cancel.cancel();
            }
            Request::Dequeue { id, key } => {
                ensure!(
                    st.db
                        .0
                        .execute("DELETE FROM queue WHERE sid=? AND id=?", params![id, key])?
                        == 1,
                    "already started"
                );
            }
            Request::Change { id, field, value } => {
                st.db.get(&id)?;
                match field.as_str() {
                    "pinned" | "archived" => {
                        ensure!(
                            field != "archived" || !st.runs.contains_key(&id),
                            "stop session before archiving"
                        );
                        st.db.0.execute(
                            &format!("UPDATE sessions SET {field}=? WHERE id=?"),
                            params![value.parse::<bool>()?, id],
                        )?;
                    }
                    "model" | "title" => {
                        ensure!(!value.trim().is_empty(), "empty value");
                        if field == "model" {
                            ensure!(
                                st.config.models.iter().any(|m| m.name == value),
                                "model not found"
                            );
                        }
                        st.db.0.execute(
                            &format!("UPDATE sessions SET {field}=? WHERE id=?"),
                            params![value, id],
                        )?;
                    }
                    _ => anyhow::bail!("unknown field"),
                }
            }
            Request::Fork { id, through } => {
                r.id = st.db.fork(&st.db.get(&id)?, through)?;
            }
            Request::Reload => st.config = Config::load()?,
            Request::Shutdown => {
                ensure!(st.runs.is_empty(), "host has active sessions");
                self.shutdown.cancel();
            }
            Request::Search { query } => r.hits = st.db.search(&query)?,
            Request::Extension { .. } | Request::Browse { .. } => unreachable!(),
        }
        Ok(r)
    }
    fn live(&self, id: &str, action: &str, text: String) {
        let mut st = self.lock();
        if let Some(run) = st.runs.get_mut(id) {
            run.live = Live {
                action: action.into(),
                text,
            };
            st.rev += 1;
        }
    }
    fn progress(&self, id: &str, label: &str) -> Progress {
        let (engine, id, label) = (self.clone(), id.to_string(), label.to_string());
        self.live(&id, &label, String::new());
        Arc::new(move |out| engine.live(&id, &label, out))
    }
    async fn worker(&self, id: String, cancel: CancellationToken) {
        // Admission and transition to idle share the same lock; a concurrent submit
        // can never be left without an owner between the final pop and exit.
        loop {
            let item = {
                let mut st = self.lock();
                st.rev += 1;
                if cancel.is_cancelled() {
                    st.runs.remove(&id);
                    let _ = st.db.state(&id, "stopped");
                    return;
                }
                match st.db.take(&id, false) {
                    Ok(Some(item)) => item,
                    Ok(None) => {
                        st.runs.remove(&id);
                        let _ = st.db.state(&id, "idle");
                        return;
                    }
                    Err(e) => {
                        st.runs.remove(&id);
                        let _ = st.db.state(&id, "failed");
                        eprintln!("queue: {e}");
                        return;
                    }
                }
            };
            use futures_util::FutureExt;
            let outcome = std::panic::AssertUnwindSafe(self.turn(&id, item, &cancel))
                .catch_unwind()
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("turn panicked")));
            let mut st = self.lock();
            st.rev += 1;
            if outcome.is_err() || cancel.is_cancelled() {
                let stopped = cancel.is_cancelled();
                let note = if stopped {
                    "Stopped by user".into()
                } else {
                    format!("{:#}", outcome.unwrap_err())
                };
                if let Some(run) = st.runs.remove(&id)
                    && !run.live.text.is_empty()
                {
                    let _ = st.db.push(&id, "partial", &run.live.text, Value::Null);
                }
                let _ = st.db.push(
                    &id,
                    if stopped { "notice" } else { "error" },
                    &note,
                    Value::Null,
                );
                let _ = st.db.state(&id, if stopped { "stopped" } else { "failed" });
                return;
            }
        }
    }
    async fn turn(&self, id: &str, item: Pending, cancel: &CancellationToken) -> Result<()> {
        let (cfg, s) = {
            let st = self.lock();
            (st.config.clone(), st.db.get(id)?)
        };
        if item.mode == "shell" {
            let output = tools::shell(
                &s.path,
                &item.text,
                None,
                86400,
                cancel,
                self.progress(id, "Shell"),
            )
            .await?;
            self.lock().db.push(id, "output", &output, Value::Null)?;
            return Ok(());
        }
        let m = cfg
            .models
            .iter()
            .find(|m| m.name == s.model)
            .context("model missing; change model or reload configuration")?;
        let mut system = format!(
            "You are a coding agent working with the user. Host: {}. Shell: {}. Directory: {}. Date: {}.\n{}",
            std::env::consts::OS,
            tools::shell_name(),
            s.path,
            chrono::Local::now().date_naive(),
            cfg.instructions
        );
        for file in [
            home().join("AGENTS.md"),
            PathBuf::from(&s.path).join("AGENTS.md"),
        ] {
            if let Ok(text) = tokio::fs::read_to_string(&file).await {
                system.push_str(&format!("\n{}:\n{}", file.display(), text));
            }
        }
        let project = PathBuf::from(&s.path);
        let input = item.text.clone();
        let skills =
            tokio::task::spawn_blocking(move || skills::instructions(&project, &input)).await?;
        system.push_str(&skills);
        for e in cfg.extensions.iter().filter(|e| e.slot == "context") {
            let output = tools::shell(
                &s.path,
                &e.command,
                Some(json!({"session":id,"input":item.text})),
                60,
                cancel,
                self.progress(id, &e.name),
            )
            .await?;
            system.push_str(&format!("\n{}:\n{output}", e.description));
        }
        let compact = item.mode == "compact";
        loop {
            ensure!(!cancel.is_cancelled(), "cancelled");
            let entries = self.lock().db.context(id)?;
            let mut history = model::history(&entries, m.context_chars.unwrap_or(300000));
            let defs = if compact {
                history.push(json!({"role":"user","content":"Write a concise handoff for the next agent. Keep goals, decisions, files changed, pending work, verification and user preferences. Use the user's language."}));
                vec![]
            } else {
                tools::definitions(&cfg)
            };
            self.live(id, "Thinking", String::new());
            let mut updated = std::time::Instant::now();
            let answer = tokio::select! {
                _=cancel.cancelled()=>anyhow::bail!("cancelled"),
                result=model::complete(&self.http,m,&system,history,defs,|a|{
                    if updated.elapsed().as_millis()>=45 {
                        let label=if !a.calls.is_empty(){"Preparing tools"}else if a.text.is_empty(){"Thinking"}else{"Writing"};
                        self.live(id,label,a.text.clone());updated=std::time::Instant::now();
                    }
                })=>result?,
            };
            let calls = answer.calls.into_values().collect::<Vec<_>>();
            {
                let mut st = self.lock();
                st.rev += 1;
                let tx = st.db.0.unchecked_transaction()?;
                st.db.push(id,if compact{"summary"}else{"assistant"},&answer.text,json!({"calls":calls,"tokens":answer.tokens,"model":m.name,"reasoning":answer.reasoning}))?;
                st.db.0.execute(
                    "UPDATE sessions SET tokens=tokens+?, updated=? WHERE id=?",
                    params![answer.tokens, now(), id],
                )?;
                tx.commit()?;
                if let Some(r) = st.runs.get_mut(id) {
                    r.live = Live::default();
                }
            }
            if compact || calls.is_empty() {
                break;
            }
            for call in calls {
                ensure!(!cancel.is_cancelled(), "cancelled");
                let start = now();
                let args = serde_json::from_str::<Value>(&call.arguments);
                let label = format!("{}  {}", call.name, clip(&call.arguments, 100));
                let result = match args {
                    Ok(args) => {
                        tools::execute(
                            &cfg,
                            &s.path,
                            &call.name,
                            args,
                            cancel,
                            self.progress(id, &label),
                        )
                        .await
                    }
                    Err(e) => Err(e.into()),
                };
                let failed = result.is_err();
                let text = result.unwrap_or_else(|e| format!("Error: {e:#}"));
                let mut st = self.lock();
                st.rev += 1;
                st.db.push(id,"tool",&text,json!({"id":call.id,"name":call.name,"args":call.arguments,"failed":failed,"ms":now()-start}))?;
                if let Some(r) = st.runs.get_mut(id) {
                    r.live = Live::default();
                }
            }
            if !cancel.is_cancelled() {
                self.lock().db.take(id, true)?;
            }
        }
        Ok(())
    }
}
