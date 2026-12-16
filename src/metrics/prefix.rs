//! Local, best-effort PA diagnostics. Compare whole logical units of the *final*
//! protocol body, not journal rows, JSON object key order or predicted tokens.
use super::*;
use crate::{Model, context::fingerprint};
use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::digest::{Context, SHA256};
use std::{fs, io::Write, path::PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrefixReport {
    pub at: i64,
    pub compact: bool,
    pub success: bool,
    pub reason: String,
    pub stable_percent: Option<f64>,
    pub previous_bytes: u64,
    pub common_bytes: u64,
    pub bytes: u64,
    // Vendor counts only. None is unknown, not a cache miss or a zero bill.
    pub input: Option<u64>,
    pub cached: Option<u64>,
    pub written: Option<u64>,
    pub uncached: Option<u64>,
    pub output: Option<u64>,
}

#[derive(Default, Serialize, Deserialize)]
struct Log {
    baseline: Option<Shape>,
    after_compaction: bool,
    recent: Vec<PrefixReport>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Shape {
    route: String,
    options: String,
    tools: String,
    system: String,
    header_bytes: u64,
    // Cumulative hashes so identical short messages don't share a fingerprint.
    items: Vec<(String, u64)>,
}

fn chained(previous: &str, text: &str) -> String {
    let mut digest = Context::new(&SHA256);
    digest.update(previous.as_bytes());
    digest.update(text.as_bytes());
    STANDARD.encode(digest.finish())
}

impl Shape {
    fn new(m: &Model, body: &Value, session: &str) -> Self {
        let route = fingerprint(
            &serde_json::to_string(&(
                session,
                &m.api,
                &m.capabilities.route,
                &m.account,
                &m.url,
                &body["model"],
            ))
            .unwrap(),
        );
        let key = if matches!(m.api.as_str(), "chatgpt" | "responses") {
            "input"
        } else {
            "messages"
        };
        let items = body[key].as_array();
        let params: std::collections::BTreeMap<_, _> = body
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| {
                !(matches!(k.as_str(), "tools" | "system" | "instructions")
                    || (k.as_str() == key && items.is_some()))
            })
            .collect();
        let options = fingerprint(&serde_json::to_string(&(&route, params)).unwrap());
        let tools_json = body["tools"].to_string();
        let tools = chained(&options, &tools_json);
        let system_json = serde_json::to_string(&(&body["system"], &body["instructions"])).unwrap();
        let system = chained(&tools, &system_json);
        let mut bytes = 0;
        if !body["tools"].is_null() {
            bytes += tools_json.len() as u64;
        }
        if !body["system"].is_null() || !body["instructions"].is_null() {
            bytes += system_json.len() as u64;
        }
        let mut shape = Self {
            route,
            options,
            tools,
            system,
            header_bytes: bytes,
            items: vec![],
        };
        let mut hash = shape.system.clone();
        for (i, item) in items.into_iter().flatten().enumerate() {
            let text = item.to_string();
            bytes += text.len() as u64;
            hash = chained(&hash, &text);
            // Keep an oversized tail as a single comparison unit.
            if i >= 8192 {
                shape.items.pop();
            }
            shape.items.push((hash.clone(), bytes));
        }
        shape
    }
    fn bytes(&self) -> u64 {
        self.items.last().map_or(self.header_bytes, |p| p.1)
    }
    fn compare(&self, old: &Self) -> (&'static str, u64) {
        if self.route != old.route {
            return ("route", 0);
        }
        if self.options != old.options {
            return ("options", 0);
        }
        if self.tools != old.tools {
            return ("tools", 0);
        }
        if self.system != old.system {
            return ("system", 0);
        }
        let mut common = self.header_bytes;
        for (prev, item) in old.items.iter().zip(&self.items) {
            if prev != item {
                return ("history", common);
            }
            common = item.1;
        }
        let reason = match self.items.len().cmp(&old.items.len()) {
            std::cmp::Ordering::Equal => "same",
            std::cmp::Ordering::Greater => "append",
            std::cmp::Ordering::Less => "shorter",
        };
        (reason, common)
    }
}

fn path(id: &str) -> PathBuf {
    crate::home()
        .join("prefix-v1")
        .join(fingerprint(id).replace('/', "_"))
}

fn load(file: &std::path::Path) -> Log {
    if !file
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 1_048_576)
    {
        return Log::default();
    }
    fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Oldest first; no request data or fingerprints are exposed to the UI.
pub fn recent_prefix(id: &str) -> Vec<PrefixReport> {
    load(&path(id)).recent
}

// Only one main PA per Host. Invalidate attempts (including their retries)
// before removing the file so an old drop guard cannot resurrect it.
static GENERATION: Mutex<u64> = Mutex::new(0);

pub fn clear_prefix(id: &str) -> std::io::Result<()> {
    let mut generation = GENERATION.lock().unwrap_or_else(|e| e.into_inner());
    *generation = generation.wrapping_add(1);
    match fs::remove_file(path(id)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

// Local checkpoints cost zero model calls. Do not manufacture a usage row;
// annotate the next real attempt without touching the successful baseline.
pub(crate) fn checkpoint(id: &str) {
    let _guard = GENERATION.lock().unwrap_or_else(|e| e.into_inner());
    let file = path(id);
    let mut log = load(&file);
    if log.baseline.is_some() {
        log.after_compaction = true;
        let _ = crate::continuity::save(&file, &log);
    }
}

#[derive(Clone)]
pub(crate) struct Probe {
    generation: u64,
    file: PathBuf,
    report: PrefixReport,
    shape: Arc<Shape>,
    pub success: bool,
}

impl Probe {
    pub(crate) fn new(id: &str, compact: bool, m: &Model, body: &Value) -> Self {
        let generation = *GENERATION.lock().unwrap_or_else(|e| e.into_inner());
        Self {
            generation,
            file: path(id),
            report: PrefixReport {
                compact,
                ..Default::default()
            },
            shape: Arc::new(Shape::new(m, body, id)),
            success: false,
        }
    }
    pub(super) fn finish(self, usage: Report) -> Option<PrefixReport> {
        self.save(usage).ok().flatten()
    }
    fn save(self, usage: Report) -> Result<Option<PrefixReport>> {
        let generation = GENERATION.lock().unwrap_or_else(|e| e.into_inner());
        if self.generation != *generation {
            return Ok(None);
        }
        let mut log = load(&self.file);
        let mut row = self.report;
        row.at = crate::now();
        row.success = self.success;
        row.input = usage.input;
        row.output = usage.output;
        row.cached = usage.cached.filter(|&n| usage.input.is_none_or(|i| i >= n));
        row.uncached = row.input.zip(row.cached).map(|(i, h)| i - h);
        row.written = usage
            .written
            .filter(|&n| row.uncached.or(row.input).is_none_or(|i| i >= n));
        row.bytes = self.shape.bytes();
        if row.compact {
            row.reason = "compact".into();
            log.after_compaction |= self.success;
        } else {
            if let Some(old) = &log.baseline {
                let (reason, bytes) = self.shape.compare(old);
                row.reason = if log.after_compaction && matches!(reason, "history" | "shorter") {
                    "epoch"
                } else {
                    reason
                }
                .into();
                row.common_bytes = bytes;
                row.previous_bytes = old.bytes();
                if row.previous_bytes > 0 {
                    row.stable_percent = Some(100. * bytes as f64 / row.previous_bytes as f64);
                }
            } else {
                row.reason = "first".into();
            }
            if self.success {
                log.baseline = Some(Arc::unwrap_or_clone(self.shape));
                log.after_compaction = false;
            }
        }
        log.recent.push(row.clone());
        log.recent.drain(..log.recent.len().saturating_sub(32));
        let dir = self.file.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.as_file_mut().write_all(&serde_json::to_vec(&log)?)?;
        temp.persist(self.file)?;
        Ok(Some(row))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, Entry, TEMPLATE, context, model};
    use serde_json::json;

    fn row(kind: &str, text: &str, data: Value) -> Entry {
        Entry {
            kind: kind.into(),
            text: text.into(),
            data,
            ..Default::default()
        }
    }

    fn run(
        file: &std::path::Path,
        m: &Model,
        history: &[Entry],
        compact: bool,
    ) -> Result<PrefixReport> {
        let root = json!({"role":"user","content":"private-initialization"});
        let defs = vec![
            json!({"type":"function","function":{"name":"emit_chat","description":"private-schema","parameters":crate::chat::schema()}}),
        ];
        let plan = context::project(history, m, &root, &defs, compact, 0)?;
        assert_eq!(plan.compact, compact);
        let body = model::body(
            m,
            "fixture",
            plan.messages,
            if compact { vec![] } else { defs },
        );
        let mut probe = Probe::new("fixture", compact, m, &body);
        probe.file = file.into();
        probe.success = true;
        let meter = Meter::default();
        let attempt = meter.request(Some(probe));
        attempt.observe(
            Instant::now(),
            0,
            &json!({"input":100,"output":5,"cached":0,"raw":{"private":"private-raw"}}),
            None,
        );
        drop(attempt);
        // No in-memory baseline retained between samples.
        let report = load(file).recent.pop().unwrap();
        println!(
            "{} {} {:?} read={:?}",
            m.api, report.reason, report.stable_percent, report.cached
        );
        Ok(report)
    }

    #[test]
    fn final_protocol_replay_matrix() -> Result<()> {
        for api in ["openai", "deepseek", "responses", "chatgpt", "anthropic"] {
            let dir = tempfile::tempdir()?;
            let file = dir.path().join("fixture");
            let mut m = Config::parse(TEMPLATE)?.models.remove(0);
            m.api = api.into();
            m.url = "https://private-endpoint.invalid".into();
            let user = |t: &str| row("user", t, Value::Null);
            let reply = || row("assistant", "ok", Value::Null);
            let mut entries = vec![user("hello")];
            assert_eq!(run(&file, &m, &entries, false)?.stable_percent, None);
            let args = json!({"key":"one","messages":[{"text":"a"},{"text":"b"}]}).to_string();
            for delta in [
                vec![reply(), user("again")],
                vec![
                    reply(),
                    row(
                        "user",
                        "next",
                        json!({"context":[{"content":"private-memory"}]}),
                    ),
                ],
                vec![
                    row(
                        "assistant",
                        "",
                        json!({"calls":[{"id":"x","name":"emit_chat","arguments":args}]}),
                    ),
                    row("tool", "private-result", json!({"id":"x"})),
                ],
                vec![reply(), user("one"), user("two")],
                vec![reply(), row("wake", "private-wake", Value::Null)],
            ] {
                entries.extend(delta);
                let r = run(&file, &m, &entries, false)?;
                assert_eq!(r.reason, "append");
                assert_eq!(r.stable_percent, Some(100.));
                assert_eq!(r.cached, Some(0));
            }
            let restored: Vec<Entry> = serde_json::from_slice(&serde_json::to_vec(&entries)?)?;
            assert_eq!(run(&file, &m, &restored, false)?.reason, "same");
            m.id.push_str("-alternate");
            let switched = run(&file, &m, &restored, false)?;
            assert_eq!(switched.reason, "route");
            assert_eq!(switched.stable_percent, Some(0.));
            let compact = run(&file, &m, &restored, true)?;
            assert_eq!(compact.reason, "compact");
            assert_eq!(compact.output, Some(5));
            assert_eq!(compact.stable_percent, None);
            let epoch = run(
                &file,
                &m,
                &[row("summary", "handoff", Value::Null), user("continue")],
                false,
            )?;
            assert_eq!(epoch.reason, "epoch");
            assert!(epoch.stable_percent.is_some_and(|p| p < 100.));
            assert!(!fs::read_to_string(file)?.contains("private-"));
        }
        Ok(())
    }

    #[test]
    fn fresh_process_reloads_then_forgets() -> Result<()> {
        const MARKER: &str = "COSMOS_PREFIX_TEST_CHILD";
        if std::env::var_os(MARKER).is_none() {
            let home = tempfile::tempdir()?;
            for stage in ["before", "after"] {
                let status = std::process::Command::new(std::env::current_exe()?)
                    .args([
                        "--exact",
                        "metrics::prefix::tests::fresh_process_reloads_then_forgets",
                    ])
                    .env("COSMOS_HOME", home.path())
                    .env(MARKER, stage)
                    .status()?;
                assert!(status.success());
            }
            assert_eq!(home.path().join("prefix-v1").read_dir()?.count(), 0);
            return Ok(());
        }
        let m = Config::parse(TEMPLATE)?.models.remove(0);
        let id = "synthetic-restart";
        let mut body = json!({"messages":[{"role":"user","content":"hello"}]});
        let after = std::env::var(MARKER)? == "after";
        if after {
            body["messages"]
                .as_array_mut()
                .unwrap()
                .push(json!({"role":"user","content":"again"}));
        }
        let mut probe = Probe::new(id, false, &m, &body);
        probe.success = true;
        probe.clone().save(Report::default())?;
        if after {
            let log = recent_prefix(id);
            assert_eq!(log.len(), 2);
            assert_eq!(log[1].reason, "append");
            assert_eq!(log[1].stable_percent, Some(100.));
            clear_prefix(id)?;
            probe.save(Report::default())?;
            assert!(recent_prefix(id).is_empty());
        }
        Ok(())
    }

    #[test]
    fn cancellation_unknown_cache_and_retry_do_not_advance_baseline() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("fixture");
        let m = Config::parse(TEMPLATE)?.models.remove(0);
        let mut p = Probe::new(
            "fixture",
            false,
            &m,
            &json!({"messages":[{"role":"user","content":"secret"}]}),
        );
        p.file = file.clone();
        let meter = Meter::default();
        drop(meter.request(Some(p.clone())));
        let a = load(&file).recent.pop().unwrap();
        assert!(!a.success);
        assert_eq!(
            (a.input, a.cached, a.written, a.uncached, a.output),
            (None, None, None, None, None)
        );
        p.success = true;
        p.clone().save(Report::read(
            &json!({"input":100,"cached":70,"output":2,"raw":{"cache_creation_input_tokens":20}}),
        ))?;
        let b = load(&file).recent.pop().unwrap();
        assert_eq!(b.reason, "first");
        assert_eq!(
            (b.input, b.cached, b.written, b.uncached, b.output),
            (Some(100), Some(70), Some(20), Some(30), Some(2))
        );
        for _ in 0..32 {
            p.clone()
                .save(Report::read(&json!({"input":10,"cached":11})))?;
        }
        let mut recent = load(&file).recent;
        assert_eq!(recent.len(), 32);
        let c = recent.pop().unwrap();
        assert_eq!((c.input, c.cached, c.uncached), (Some(10), None, None));
        assert_eq!(c.reason, "same");
        Ok(())
    }
}
