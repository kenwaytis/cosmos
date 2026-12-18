//! Host-local path identities and the public, on-demand Personal Agent projection.
use crate::{AgentInfo, GitVersion, Session, ask, clip, home};
use anyhow::{Context, Result, bail, ensure};
use chrono::{Local, NaiveDate};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap},
    fs,
    io::{ErrorKind, Read},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(crate) mod directories;

// Keep Personal additions separate so a restart or a changed root cannot
// silently promote them to operator-selected paths. Both use the same writer.
#[derive(Default, Clone)]
pub(crate) struct Registry(BTreeSet<String>, BTreeSet<String>);

impl Registry {
    pub(crate) fn load() -> Result<Self> {
        Self::read(&home())
    }

    fn read(dir: &Path) -> Result<Self> {
        fn load(path: &Path) -> Result<BTreeSet<String>> {
            match fs::read(path) {
                Ok(bytes) => {
                    serde_json::from_slice(&bytes).with_context(|| path.display().to_string())
                }
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeSet::new()),
                Err(e) => Err(e.into()),
            }
        }
        Ok(Self(
            load(&dir.join("workspaces.json"))?,
            load(&dir.join("personal-workspaces.json"))?,
        ))
    }

    pub(crate) fn guarded(&self, path: &str) -> bool {
        self.1.contains(path)
    }

    pub(crate) fn register(&mut self, path: &str, personal: bool) -> Result<bool> {
        self.insert(&home(), path, personal)
    }

    fn insert(&mut self, dir: &Path, path: &str, personal: bool) -> Result<bool> {
        if self.0.contains(path) || self.1.contains(path) {
            return Ok(false);
        }
        let (set, file) = if personal {
            (&mut self.1, "personal-workspaces.json")
        } else {
            (&mut self.0, "workspaces.json")
        };
        let mut next = set.clone();
        next.insert(path.to_owned());
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut tmp, &next)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join(file))?;
        *set = next;
        Ok(true)
    }

    pub(crate) fn paths(&self, sessions: &[Session]) -> Vec<String> {
        let mut paths = self.0.clone();
        paths.extend(self.1.iter().cloned());
        paths.extend(
            sessions
                .iter()
                .filter(|s| !s.personal)
                .map(|s| s.path.clone()),
        );
        paths.into_iter().collect()
    }

    pub(crate) fn resolve(&self, sessions: &[Session], query: &str) -> Result<String> {
        ensure!(!query.is_empty(), "Expected a workspace path or name");
        let paths = self.paths(sessions);
        if paths.iter().any(|p| p == query) {
            return Ok(query.into());
        }
        let mut matches = paths.into_iter().filter(|p| basename(p) == query);
        let path = matches
            .next()
            .context("Unknown workspace; use discover first")?;
        ensure!(
            matches.next().is_none(),
            "Ambiguous workspace name; use the full path from discover"
        );
        Ok(path)
    }
}

fn basename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
}

// Cheap hint for ordinary checkouts only. A single-workspace lookup also handles
// subdirectories, detached HEAD, linked worktrees and non-files ref storage.
fn branch_hint(path: &str) -> Option<String> {
    let dir = Path::new(path).join(".git");
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let head = dir.join("HEAD");
    if !head.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    fs::File::open(head)
        .ok()?
        .take(1025)
        .read_to_string(&mut text)
        .ok()?;
    let branch = text.trim_end().strip_prefix("ref: refs/heads/")?;
    (text.len() <= 1024 && !branch.contains(char::is_whitespace)).then(|| branch.to_owned())
}

pub(crate) fn git(path: &str) -> Option<GitVersion> {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    // Do not inherit a different repository, index, injected config or tracing.
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(k);
        }
    }
    let mut child = cmd
        .current_dir(path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-ahead-behind",
            "--no-renames",
            "--ignore-submodules=all",
            "--untracked-files=normal",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    // Only the headers and the first changed entry matter. Avoid collecting the
    // entire status of a dirty tree or waiting indefinitely on a filter's pipe.
    const MAX: u64 = 8192;
    let deadline = Instant::now() + Duration::from_secs(2);
    let (tx, rx) = mpsc::channel();
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        if stdout.take(MAX).read_to_end(&mut bytes).is_ok() {
            let _ = tx.send(bytes);
        }
    });
    let result = (|| {
        reader.ok()?;
        let bytes = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()?;
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.lines();
        let oid = lines.next()?.strip_prefix("# branch.oid ")?;
        let branch = lines.next()?.strip_prefix("# branch.head ")?;
        let dirty = lines.any(|line| !line.starts_with("# "));
        if bytes.len() == MAX as usize {
            if !dirty {
                return None;
            }
        } else {
            loop {
                if let Some(status) = child.try_wait().ok()? {
                    if !status.success() {
                        return None;
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    return None;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        Some(GitVersion {
            commit: if oid == "(initial)" {
                String::new()
            } else {
                oid.to_owned()
            },
            branch: branch.to_owned(),
            dirty,
        })
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// Half-open interval of node timestamps, interpreted on the target Host.
pub fn window(args: &Value) -> Result<Option<(i64, i64)>> {
    fn boundary(v: &Value) -> Result<i64> {
        if let Some(ms) = v.as_i64() {
            return Ok(ms);
        }
        let s = v
            .as_str()
            .context("Expected YYYY-MM-DD or Unix milliseconds")?;
        let date = NaiveDate::parse_from_str(s, "%Y-%m-%d")?;
        ensure!(date.to_string() == s, "Expected YYYY-MM-DD");
        Ok(date
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .earliest()
            .context("No local midnight on that date")?
            .timestamp_millis())
    }
    let since = args.get("since").map(boundary).transpose()?;
    let until = args.get("until").map(boundary).transpose()?;
    if since.is_none() && until.is_none() {
        return Ok(None);
    }
    let range = (since.unwrap_or(i64::MIN), until.unwrap_or(i64::MAX));
    ensure!(
        range.0 < range.1,
        "until must be later than since (exclusive)"
    );
    Ok(Some(range))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Filters {
    workspace: Option<String>,
    active: Option<bool>,
    models: bool,
    limit: Option<usize>,
    offset: usize,
}

#[derive(Default)]
struct Counts {
    sessions: usize,
    last_activity: Option<i64>,
    running: usize,
    waiting: usize,
    queued: u64,
}

impl Counts {
    fn add(&mut self, s: &Session, at: i64) {
        self.sessions += 1;
        self.last_activity = self.last_activity.max(Some(at));
        self.running += usize::from(s.state == "running");
        self.waiting += usize::from(waiting(s));
        self.queued += u64::from(s.queued);
    }
}

fn waiting(s: &Session) -> bool {
    s.state == "running" && s.activity == ask::WAITING
}

fn session_info(s: &Session, at: i64) -> Value {
    let agent = s
        .model
        .strip_prefix("agent:")
        .and_then(|r| r.split_once('/'))
        .map_or("cell", |(id, _)| id);
    json!({"session":s.id,"path":s.path,"title":clip(&s.title,256),"agent":agent,"model":s.model,
           "state":s.state,"waiting":waiting(s),"queued":s.queued,"updated":s.updated,"last_activity":at})
}

fn routes(agents: &[AgentInfo], details: bool) -> Vec<Value> {
    agents
        .iter()
        .filter(|a| !a.routes.is_empty())
        .map(|a| {
            let n = if details { 100 } else { 1 };
            json!({"agent":a.id,"default_route":a.routes[0],"route_count":a.routes.len(),
               "routes":&a.routes[..a.routes.len().min(n)]})
        })
        .collect()
}

pub(crate) fn query(
    registry: &Registry,
    sessions: &[Session],
    agents: &[AgentInfo],
    name: &str,
    args: &Value,
    activity: &HashMap<String, i64>,
    scope: &directories::Scope,
) -> Result<Value> {
    let requested = Local::now();
    let filters: Filters = serde_json::from_value(args.clone())?;
    let workspace = filters
        .workspace
        .as_deref()
        .map(|q| registry.resolve(sessions, q))
        .transpose()?;
    let range = window(args)?;
    let offset = filters.offset;
    let limit = filters.limit.unwrap_or(20).clamp(1, 50);
    let mut result = json!({"requested_at":requested.to_rfc3339(),
        "scope":{"workspace":workspace,"since":args["since"],"until_exclusive":args["until"],"active":filters.active},
        "offset":offset,"limit":limit});
    let matches = sessions.iter().filter_map(|s| {
        if s.personal
            || workspace.as_ref().is_some_and(|p| p != &s.path)
            || filters
                .active
                .is_some_and(|v| v != (s.state == "running" || s.queued > 0))
        {
            return None;
        }
        let at = if let Some((start, end)) = range {
            let at = *activity.get(&s.id)?;
            if !(start..end).contains(&at) {
                return None;
            }
            at
        } else {
            s.updated
        };
        Some((s, at))
    });
    let total = match name {
        "discover" => {
            let mut groups = HashMap::<&str, Counts>::new();
            if range.is_none() && filters.active.is_none() {
                if let Some(p) = workspace.as_deref() {
                    groups.entry(p).or_default();
                } else {
                    for p in registry.0.iter().chain(&registry.1) {
                        groups.entry(p).or_default();
                    }
                }
            }
            let mut summary = Counts::default();
            for (s, at) in matches {
                groups.entry(&s.path).or_default().add(s, at);
                summary.add(s, at);
            }
            let mut projects: Vec<_> = groups.into_iter().collect();
            projects.sort_unstable_by_key(|(path, c)| (Reverse(c.last_activity), *path));
            result["summary"] = json!({"sessions":summary.sessions,"running":summary.running,"waiting":summary.waiting,"queued":summary.queued});
            result["workspaces"] = projects.iter().skip(offset).take(limit).map(|(path,c)| {
                let mut item = json!({"name":basename(path),"path":path,"sessions":c.sessions,"last_activity":c.last_activity,
                    "running":c.running,"waiting":c.waiting,"queued":c.queued});
                if registry.guarded(path) && scope.project(path,false).is_err() { item["unavailable"] = json!(true); }
                else if workspace.is_some() { item["git"] = json!(git(path)); }
                else if let Some(branch) = branch_hint(path) { item["branch"] = json!(branch); }
                item
            }).collect();
            projects.len()
        }
        "list_sessions" => {
            let mut rows: Vec<_> = matches.collect();
            rows.sort_unstable_by_key(|(s, at)| (Reverse(*at), &s.id));
            result["sessions"] = rows
                .iter()
                .skip(offset)
                .take(limit)
                .map(|(s, at)| session_info(s, *at))
                .collect();
            result["agents"] = Value::Array(routes(agents, filters.models));
            rows.len()
        }
        _ => bail!("Unknown workspace query"),
    };
    result["total"] = json!(total);
    let next = offset.saturating_add(limit);
    result["next_offset"] = json!((next < total).then_some(next));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_merges_legacy_sessions_without_granting_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut registry = Registry::read(dir.path())?;
        registry.insert(dir.path(), "/a/repo", false)?;
        registry.insert(dir.path(), "/a/repo", false)?;
        let registry = Registry::read(dir.path())?;
        let sessions = [
            Session {
                path: "/b/repo".into(),
                ..Default::default()
            },
            Session {
                path: "/private".into(),
                personal: true,
                ..Default::default()
            },
        ];
        assert_eq!(registry.paths(&sessions), ["/a/repo", "/b/repo"]);
        assert!(registry.resolve(&sessions, "repo").is_err());
        assert!(registry.resolve(&sessions, "/private").is_err());
        assert!(registry.resolve(&sessions, "/a/../a/repo").is_err());
        assert_eq!(registry.resolve(&sessions, "/b/repo")?, "/b/repo");
        assert_eq!(registry.resolve(&[], "repo")?, "/a/repo");
        let result = query(
            &registry,
            &[],
            &[],
            "discover",
            &json!({}),
            &HashMap::new(),
            &directories::Scope::default(),
        )?;
        assert_eq!(result["workspaces"][0]["sessions"], 0);
        Ok(())
    }

    #[test]
    fn activity_is_windowed_not_last_updated_and_never_personal() -> Result<()> {
        assert!(window(&json!({"since":"2025-02-29"})).is_err());
        assert!(window(&json!({"since":1,"until":1})).is_err());
        let (since, until) = window(&json!({"since":"2024-02-29","until":"2024-03-01"}))?.unwrap();
        assert!(since < until);
        let mut s = Session {
            id: "a".into(),
            path: "/src/app".into(),
            state: "running".into(),
            activity: ask::WAITING.into(),
            updated: 99,
            model: "agent:pi/".into(),
            usage: json!("secret"),
            ..Default::default()
        };
        let mut sessions = vec![s.clone()];
        s.id = "b".into();
        s.updated = 12;
        sessions.push(s.clone());
        s.id = "secret".into();
        s.personal = true;
        sessions.push(s);
        let agents = [AgentInfo {
            id: "pi".into(),
            path: "secret".into(),
            routes: vec!["agent:pi/".into(), "agent:pi/demo".into()],
            ..Default::default()
        }];
        let activity = HashMap::from([("a".into(), 10), ("b".into(), 20), ("secret".into(), 15)]);
        let run = |name, args| {
            query(
                &Registry::default(),
                &sessions,
                &agents,
                name,
                &args,
                &activity,
                &directories::Scope::default(),
            )
        };
        let args = json!({"workspace":"app","since":10,"until":20,"active":true});
        let result = run("list_sessions", args.clone())?;
        assert_eq!(result["total"], 1);
        assert_eq!(result["sessions"][0]["last_activity"], 10);
        assert_eq!(result["sessions"][0]["agent"], "pi");
        assert_eq!(result["sessions"][0]["waiting"], true);
        assert_eq!(result["agents"][0]["routes"], json!(["agent:pi/"]));
        assert!(!result.to_string().contains("secret"));
        let summary = run("discover", json!({"since":10,"until":20}))?;
        assert_eq!(summary["summary"]["waiting"], 1);
        assert_eq!(summary["workspaces"][0]["last_activity"], 10);
        let page = run("list_sessions", json!({"limit":1,"models":true}))?;
        assert_eq!(page["total"], 2);
        assert_eq!(page["next_offset"], 1);
        assert_eq!(page["agents"][0]["routes"][1], "agent:pi/demo");
        assert_eq!(
            run("list_sessions", json!({"offset":1}))?["sessions"][0]["session"],
            "b"
        );
        Ok(())
    }

    #[test]
    fn git_status_reports_untracked_without_writing_an_index() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().to_str().unwrap();
        let init = Command::new("git")
            .args(["init", "-q", "-b", "test-branch", path])
            .output();
        if matches!(&init, Err(e) if e.kind()==ErrorKind::NotFound) {
            return Ok(());
        }
        ensure!(init?.status.success(), "git init failed");
        assert_eq!(branch_hint(path).as_deref(), Some("test-branch"));
        let version = git(path).context("No Git status")?;
        assert_eq!(version.branch, "test-branch");
        assert!(!version.dirty);
        fs::write(dir.path().join("new-file.txt"), "test")?;
        assert!(git(path).unwrap().dirty);
        assert!(!dir.path().join(".git/index").exists());
        Ok(())
    }
}
