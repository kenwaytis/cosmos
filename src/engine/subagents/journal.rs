use super::*;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};

#[derive(Default)]
pub(in crate::engine) struct Archive(HashMap<String, Vec<Summary>>);
fn root() -> PathBuf {
    home().join("subagents")
}
fn path(parent: &str, id: &str) -> PathBuf {
    root().join(parent).join(id)
}

pub(super) fn save(parent: &str, s: &Summary) -> Result<()> {
    let dest = path(parent, &s.id).with_extension("json");
    let mut f = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
    serde_json::to_writer(&mut f, s)?;
    f.persist(dest)?;
    Ok(())
}
impl Archive {
    pub(in crate::engine) fn load() -> Result<Self> {
        let mut archive = Self::default();
        fs::create_dir_all(root())?;
        for folder in fs::read_dir(root())? {
            let folder = folder?;
            if !folder.file_type()?.is_dir() {
                continue;
            }
            let parent = folder.file_name().to_string_lossy().into_owned();
            for f in fs::read_dir(folder.path())? {
                let p = f?.path();
                if p.extension().is_none_or(|e| e != "json") {
                    continue;
                }
                let Ok(mut s) = serde_json::from_slice::<Summary>(&fs::read(&p)?) else {
                    eprintln!("Invalid subagent summary: {}", p.display());
                    continue;
                };
                if uuid::Uuid::parse_str(&s.id).is_err()
                    || path(&parent, &s.id).with_extension("json") != p
                {
                    continue;
                }
                if s.state == "running" {
                    s.state = "interrupted".into();
                    s.result = "Host interrupted".into();
                    s.activity.clear();
                    s.waiting = false;
                    save(&parent, &s)?;
                }
                archive.0.entry(parent.clone()).or_default().push(s);
            }
        }
        Ok(archive)
    }
    pub(in crate::engine) fn delete(&mut self, parent: &str) -> Result<()> {
        self.0.remove(parent);
        let dir = root().join(parent);
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
    pub(super) fn add(&mut self, parent: &str, items: impl Iterator<Item = Summary>) {
        self.0.entry(parent.into()).or_default().extend(items);
    }
}

pub(super) struct Trace {
    pub file: File,
    pub count: i64,
}
impl Trace {
    pub fn new(parent: &str, id: &str, task: &str) -> Result<Self> {
        let p = path(parent, id).with_extension("jsonl");
        fs::create_dir_all(p.parent().unwrap())?;
        let mut file = OpenOptions::new().create_new(true).append(true).open(p)?;
        writeln!(file, "{}", serde_json::to_string(task)?)?;
        Ok(Self { file, count: 0 })
    }
    pub fn append(&mut self, mut e: Entry) -> Result<()> {
        e.parent = self.count;
        self.count += 1;
        e.id = self.count;
        writeln!(self.file, "{}", serde_json::to_string(&e)?)?;
        Ok(())
    }
}
fn read(parent: &str, id: &str, after: u64, live: Live, end: u64) -> Result<Detail> {
    let mut file = File::open(path(parent, id).with_extension("jsonl"))?;
    ensure!(after <= end, "Invalid child cursor");
    file.seek(SeekFrom::Start(after))?;
    let mut reader = BufReader::new(std::io::Read::take(file, end - after));
    let mut detail = Detail {
        live,
        cursor: after,
        ..Default::default()
    };
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if !line.ends_with('\n') {
            break;
        }
        if detail.cursor == 0 {
            detail.task = serde_json::from_str(&line)?;
        } else {
            detail.entries.push(serde_json::from_str(&line)?);
        }
        detail.cursor += n as u64;
        if detail.cursor < end && detail.cursor - after >= 256 * 1024 {
            detail.more = true;
            detail.live = Live::default();
            break;
        }
    }
    Ok(detail)
}
impl State {
    pub(in crate::engine) fn child_tokens(&self, id: &str) -> u64 {
        self.archive
            .0
            .get(id)
            .into_iter()
            .flatten()
            .map(|s| s.tokens)
            .chain(
                self.runs
                    .get(id)
                    .into_iter()
                    .flat_map(|r| r.children.jobs.values().map(|j| j.summary.tokens)),
            )
            .fold(0, u64::saturating_add)
    }
    pub(in crate::engine) fn summaries(&self, id: &str) -> Vec<Summary> {
        let history = self
            .archive
            .0
            .get(id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let active = self.runs.get(id).map(|r| r.children.input);
        let mut out = self.store.child_projection(id, history, active);
        if let Some(r) = self.runs.get(id) {
            out.extend(r.children.jobs.values().map(|j| j.summary.clone()));
        }
        out.sort_by_key(|s| s.node);
        out
    }
}
impl Engine {
    pub(in crate::engine) async fn child_detail(
        &self,
        id: String,
        agent: String,
        after: u64,
        stop: bool,
    ) -> Result<Reply> {
        let detail = if agent.starts_with("native:") {
            ensure!(!stop, "Use native runtime controls");
            let plan = self
                .lock()
                .store
                .native_events(&id, &agent)?
                .context("No native events")?;
            tokio::task::spawn_blocking(move || -> Result<_> {
                let mut d = subagent::native::detail(&plan.load(redact)?, &agent)
                    .context("Unknown native agent")?;
                if after > 0 {
                    d.task.clear();
                }
                ensure!(after <= d.cursor, "Invalid child cursor");
                d.entries.drain(..after as usize);
                if d.entries.len() > 64 {
                    d.entries.truncate(64);
                    d.cursor = after + 64;
                    d.more = true;
                    d.live = Live::default();
                }
                Ok(d)
            })
            .await??
        } else {
            let (live, end) = {
                let st = self.lock();
                let active = st.runs.get(&id).and_then(|r| r.children.jobs.get(&agent));
                ensure!(
                    active.is_some() || st.summaries(&id).iter().any(|s| s.id == agent),
                    "Unknown sub-agent on current branch"
                );
                if stop && let Some(j) = active {
                    j.cancel.cancel();
                }
                (
                    active.map(|j| j.live.clone()).unwrap_or_default(),
                    fs::metadata(path(&id, &agent).with_extension("jsonl"))?.len(),
                )
            };
            tokio::task::spawn_blocking(move || read(&id, &agent, after, live, end)).await??
        };
        Ok(Reply {
            text: serde_json::to_string(&detail)?,
            ..Default::default()
        })
    }
}
