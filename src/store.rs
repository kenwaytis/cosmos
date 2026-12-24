//! One Host writer (daemon.lock + Engine's admission mutex). Each newline commits
//! one transition, including all its nodes. No payload cache or second source of truth.
mod tasks;
use crate::context::Initialization;
use crate::*;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom, Write},
    path::Path,
};

const FORMAT: u32 = 2;
type Parameters = BTreeMap<String, (Option<String>, Option<bool>)>;
#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    // A CLI-only profile may not yet have a desktop identity. Never adopt
    // an unbound personal topic from before the single-PA format.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    personal_main: bool,
    session: Session,
    initialization: Initialization,
    start_hash: Option<String>,
    overrides: Parameters,
}
#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    metrics: Option<metrics::SessionMetrics>,
    seq: i64,
    at: i64,
    event: Event,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Event {
    Append {
        nodes: Vec<Entry>,
        take: Option<i64>,
        interrupted: bool,
    },
    Context {
        node: i64,
        updates: Vec<Value>,
    },
    Head(i64),
    // Older v2 logs may contain node labels. Consume the record, not its payload.
    #[serde(rename = "label", skip_serializing)]
    LegacyLabel {},
    Enqueue {
        item: Pending,
        images: Vec<String>,
        edit_parent: Option<i64>,
        start: bool,
    },
    Retime {
        key: i64,
        steer: bool,
    },
    Drop(i64),
    State(String),
    Task(Box<Task>),
    Observe(Box<Task>),
    Delivery {
        state: String,
        git: GitVersion,
    },
    Settings {
        #[serde(default, skip_serializing_if = "is_false")]
        follow_personal: bool,
        model: String,
        title: String,
        // Older v2 journal readers require this field. Ignore it on replay.
        archived: bool,
        pinned: bool,
        overrides: Parameters,
    },
}
struct Index {
    attachments: Vec<attachments::Attachment>,
    reset: bool,
    // Last visible personal message along this branch. Never persisted.
    message: i64,
    text_bytes: usize,
    handoff_bytes: usize,
    at: i64,
    parent: i64,
    kind: String,
    preview: String,
    failed: bool,
    offset: u64,
    cursor: i64,
    context: Option<u64>,
}
struct Journal {
    tracking: tasks::Tracking,
    meter: metrics::Meter,
    path: PathBuf,
    session: Session,
    initialization: Initialization,
    start_hash: Option<String>,
    overrides: Parameters,
    queue: Vec<(Pending, Vec<String>)>,
    queue_high: i64,
    provisional_title: bool,
    nodes: Vec<Index>,
    observations: BTreeMap<i64, subagent::Summary>,
    seq: i64,
    end: u64,
    // A native cursor is a single-use lease, not a property of an ancestor.
    receipts: BTreeMap<String, String>,
    // Single worker: only the current input can ever retry a chat delivery.
    chat_receipts: BTreeMap<String, chat::Receipt>,
    chat_tails: BTreeMap<i64, String>,
    native: BTreeMap<String, (String, i64)>,
    personal_digests: BTreeMap<String, String>,
    poisoned: bool,
}
fn encode(row: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(row)?;
    bytes.push(b'\n');
    Ok(bytes)
}
fn publish_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
impl Journal {
    fn create(
        dir: &Path,
        session: Session,
        initialization: Initialization,
        overrides: Parameters,
        first: Option<(String, Event)>,
    ) -> Result<Self> {
        ensure!(
            !session.id.is_empty()
                && session
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
            "invalid session id"
        );
        let path = dir.join(format!("{}.jsonl", session.id));
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&encode(&Header {
            version: FORMAT,
            personal_main: session.personal,
            session,
            initialization,
            start_hash: first.as_ref().map(|(hash, _)| hash.clone()),
            overrides,
        })?)?;
        // Publish the initial queue item and header together, never an empty
        // session followed by a second fallible write.
        if let Some((_, event)) = first {
            file.write_all(&encode(&Record {
                seq: 1,
                metrics: None,
                at: now(),
                event,
            })?)?;
        }
        file.as_file().sync_all()?;
        file.persist_noclobber(&path)?;
        publish_dir(dir)?;
        Self::load(path, |_, _| true)?.context("missing published session")
    }
    fn load(path: PathBuf, accept: impl FnOnce(&Session, bool) -> bool) -> Result<Option<Self>> {
        let mut reader = BufReader::new(File::open(&path)?);
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line)?;
        let Header {
            version,
            personal_main,
            session,
            initialization,
            start_hash,
            overrides,
        } = serde_json::from_slice(&line)?;
        ensure!(
            line.ends_with(b"\n")
                && version == FORMAT
                && initialization.message["role"] == "user"
                && initialization.message["content"].is_string()
                && path.file_stem() == Some(session.id.as_ref())
                && session.head == 0
                && session.queued == 0
                && session.last == 0
                && session.branch == 0,
            "invalid or unsupported session header"
        );
        if !accept(&session, personal_main) {
            return Ok(None);
        }
        let mut log = Self {
            tracking: Default::default(),
            meter: Default::default(),
            path,
            session,
            initialization,
            start_hash,
            overrides,
            seq: 0,
            end: line.len() as u64,
            queue: vec![],
            queue_high: 0,
            provisional_title: false,
            nodes: vec![],
            observations: Default::default(),
            receipts: BTreeMap::new(),
            chat_receipts: BTreeMap::new(),
            chat_tails: BTreeMap::new(),
            native: BTreeMap::new(),
            personal_digests: BTreeMap::new(),
            poisoned: false,
        };
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            if !line.ends_with(b"\n") {
                // A missing commit marker is never interpreted as a completed effect.
                let backup = log
                    .path
                    .with_extension(format!("tail-{}", uuid::Uuid::new_v4()));
                let mut saved = File::create_new(&backup)?;
                saved.write_all(&line)?;
                saved.sync_all()?;
                let file = File::options().write(true).open(&log.path)?;
                file.set_len(log.end)?;
                file.sync_all()?;
                eprintln!("Uncommitted tail saved to {}", backup.display());
                break;
            }
            let offset = log.end;
            let record: Record = serde_json::from_slice(&line)
                .with_context(|| format!("corrupt record at byte {offset}"))?;
            // Checkpoints replace counters. Only legacy appends without one need
            // reconstruction, independent of the current head or branch.
            if let Some(t) = record.metrics {
                log.meter.restore(t);
            } else if let Event::Append { nodes, .. } = &record.event
                && let Some(e) = nodes.first()
            {
                log.meter.legacy(e);
            }
            log.apply(record)
                .with_context(|| format!("invalid transition at byte {offset}"))?;
            log.end += line.len() as u64;
        }
        Ok(Some(log))
    }
    fn commit(&mut self, event: Event) -> Result<()> {
        ensure!(
            !self.poisoned,
            "journal write failed; restart Host before continuing"
        );
        let row = Record {
            seq: self.seq + 1,
            metrics: Some(self.meter.snapshot()),
            at: now(),
            event,
        };
        let bytes = encode(&row)?;
        let mut file = File::options().append(true).open(&self.path)?;
        ensure!(
            file.metadata()?.len() == self.end,
            "session file changed outside Host"
        );
        // A write or flush failure is ambiguous: never append beyond a torn record.
        self.poisoned = true;
        file.write_all(&bytes)?;
        file.sync_data()?;
        self.apply(row)?;
        self.end += bytes.len() as u64;
        self.poisoned = false;
        Ok(())
    }
    fn apply(&mut self, Record { seq, at, event, .. }: Record) -> Result<()> {
        ensure!(seq == self.seq + 1, "non-contiguous log");
        self.seq = seq;
        self.tracking.apply(&event, &self.session, &self.queue)?;
        let s = &mut self.session;
        match event {
            Event::Append {
                nodes,
                take,
                interrupted,
            } => {
                if let Some(key) = take {
                    let i = self
                        .queue
                        .iter()
                        .position(|(p, _)| p.id == key)
                        .context("missing queue entry")?;
                    self.queue.remove(i);
                }
                ensure!(!nodes.is_empty(), "empty append");
                for (position, e) in nodes.into_iter().enumerate() {
                    ensure!(
                        (position > 0) == (e.kind == "call"),
                        "invalid call grouping"
                    );
                    if position == 0 && take.is_some() && s.state == "running" {
                        self.chat_receipts.clear();
                        s.worker = Some(e.id);
                    }
                    ensure!(
                        e.id == self.nodes.len() as i64 + 1 && e.parent == s.head,
                        "invalid node or parent"
                    );
                    if let Some(agent) = e.data["executor"].as_str() {
                        if position == 0 && take.is_some() && e.kind != "command" {
                            self.native.remove(agent);
                            self.personal_digests.remove(agent);
                        }
                        if e.kind == "assistant"
                            && let Some(native) = e.data["native"].as_str()
                        {
                            self.native.insert(agent.into(), (native.into(), seq));
                            if let Some(digest) = e.data["personal_digest"].as_str() {
                                self.personal_digests.insert(agent.into(), digest.into());
                            }
                        }
                    }
                    let reset = s.personal
                        && e.kind == "summary"
                        && e.data["epoch"] == 1
                        && e.data["reason"] == "reset";
                    if reset {
                        self.native.clear();
                        self.personal_digests.clear();
                    }
                    let group = chat::group(&e);
                    let message = if !s.personal || reset {
                        0
                    } else if group.is_some()
                        || e.kind == "user"
                        || (e.kind == "assistant" && !e.text.trim().is_empty())
                    {
                        e.id
                    } else if e.parent > 0 {
                        self.nodes[e.parent as usize - 1].message
                    } else {
                        0
                    };
                    let preview = if let Some((receipt, messages)) = group {
                        self.chat_receipts.insert(receipt.key.clone(), receipt);
                        self.chat_tails
                            .insert(e.id, clip(messages.last().unwrap(), 120));
                        clip(&messages.join(" · "), 120)
                    } else if s.personal && e.kind == "call" && e.data["name"] == chat::NAME {
                        // Don't preview undelivered chat text as an actual message.
                        chat::NAME.to_owned()
                    } else if e.kind == "call" {
                        format!(
                            "{} {}",
                            e.data["name"].as_str().unwrap_or_default(),
                            clip(&e.text, 120)
                        )
                    } else if e.text.is_empty() {
                        clip(e.data["reasoning"].as_str().unwrap_or_default(), 120)
                    } else {
                        clip(&e.text, 120)
                    };
                    if matches!(e.kind.as_str(), "assistant" | "summary")
                        && (s.follow_personal || e.data["model"] == s.model)
                    {
                        s.usage = e.data["usage"].clone();
                    }
                    let attachments = attachments::from_entry(&e)?;
                    // Match the public projection used by external adapters. Never
                    // charge for the local path/identity, or add them to the text.
                    let handoff_bytes = e.text.len() + attachments::metadata(&attachments).len();
                    if e.kind == subagent::native::KIND
                        && let Ok(s) = serde_json::from_value(e.data["summary"].clone())
                    {
                        self.observations.insert(e.id, s);
                    }
                    self.nodes.push(Index {
                        attachments,
                        handoff_bytes,
                        reset,
                        message,
                        text_bytes: e.text.len(),
                        at: e.at,
                        parent: e.parent,
                        failed: e.kind == "error" || e.data["failed"] == true,
                        kind: e.kind,
                        preview,
                        offset: self.end,
                        cursor: seq,
                        context: None,
                    });
                    s.head = e.id;
                }
                if interrupted {
                    s.worker = None;
                    s.state = "interrupted".into();
                }
                s.last = seq;
                s.updated = at;
            }
            Event::Context { node, updates } => {
                ensure!(node == self.nodes.len() as i64, "not the latest input");
                let last = self.nodes.last_mut().context("missing context owner")?;
                ensure!(
                    node == s.head
                        && matches!(last.kind.as_str(), "user" | "wake")
                        && last.context.is_none()
                        && !updates.is_empty(),
                    "invalid context update"
                );
                last.context = Some(self.end);
            }
            Event::LegacyLabel {} => s.last = seq,
            Event::Head(id) => {
                ensure!(
                    (0..=self.nodes.len() as i64).contains(&id)
                        && self.queue.is_empty()
                        && s.state != "running",
                    "invalid Head transition"
                );
                self.native.clear();
                self.personal_digests.clear();
                s.head = id;
                s.branch = seq;
                s.last = seq;
                s.usage = Value::Null;
                s.updated = at;
            }
            Event::Enqueue {
                item,
                images,
                edit_parent,
                start,
            } => {
                if let Some(id) = edit_parent {
                    ensure!(
                        (0..=self.nodes.len() as i64).contains(&id)
                            && self.queue.is_empty()
                            && s.state != "running",
                        "invalid edit"
                    );
                    self.native.clear();
                    self.personal_digests.clear();
                    s.head = id;
                    s.branch = seq;
                    s.last = seq;
                    s.usage = Value::Null;
                }
                if start {
                    s.state = "running".into();
                    s.updated = at;
                    if s.title == "New session" && !item.text.trim().is_empty() {
                        self.provisional_title = item.id == 1;
                        s.title = clip(item.text.lines().next().unwrap_or("").trim(), 80);
                    }
                }
                ensure!(item.id > self.queue_high, "duplicate queue key");
                self.queue_high = item.id;
                if item.peer() {
                    let v: Value = serde_json::from_str(&item.text)?;
                    self.receipts.insert(
                        v["message_id"].as_str().context("missing id")?.into(),
                        crate::context::fingerprint(
                            v["message"].as_str().context("missing message")?,
                        ),
                    );
                }
                self.queue.push((item, images));
                self.queue.sort_by_key(|(p, _)| (!p.steering(), p.id));
            }
            Event::Retime { key, steer } => {
                let (p, _) = self
                    .queue
                    .iter_mut()
                    .find(|(p, _)| p.id == key && p.editable())
                    .context("invalid queue entry")?;
                p.mode = if steer { "steer" } else { "follow" }.into();
                self.queue.sort_by_key(|(p, _)| (!p.steering(), p.id));
            }
            Event::Drop(key) => {
                let i = self
                    .queue
                    .iter()
                    .position(|(p, _)| p.id == key)
                    .context("missing queue entry")?;
                self.queue.remove(i);
            }
            Event::Task(_) | Event::Observe(_) => (),
            Event::State(state) | Event::Delivery { state, .. } => {
                if state != "running" {
                    s.worker = None;
                }
                s.state = state;
                s.updated = at;
            }
            Event::Settings {
                follow_personal,
                title,
                pinned,
                archived: _,
                model,
                overrides,
            } => {
                if s.model != model {
                    s.usage = Value::Null;
                }
                if s.title != title {
                    self.provisional_title = false;
                }
                s.title = title;
                s.pinned = pinned;
                s.model = model;
                s.follow_personal = s.personal && follow_personal;
                self.overrides = overrides;
            }
        }
        s.tokens = self.meter.snapshot().usage.total;
        s.queued = self.queue.len() as u32;
        Ok(())
    }
    fn append(&mut self, mut entry: Entry, take: Option<i64>, interrupted: bool) -> Result<()> {
        entry.id = self.nodes.len() as i64 + 1;
        entry.parent = self.session.head;
        // Keep provider output indivisible on its owner. Calls are separate tree
        // nodes; a cut inside a batch must not expose calls beyond that cut.
        let calls = if entry.kind == "assistant" {
            entry.data.as_object_mut().and_then(|d| d.remove("calls"))
        } else {
            None
        };
        let mut nodes = vec![entry];
        let calls = match calls {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(calls)) => calls,
            _ => anyhow::bail!("malformed call list"),
        };
        for mut call in calls {
            let parent = nodes.last().unwrap().id;
            let text = call
                .as_object_mut()
                .and_then(|m| m.remove("arguments"))
                .and_then(|v| {
                    if let Value::String(s) = v {
                        Some(s)
                    } else {
                        None
                    }
                })
                .context("missing call arguments")?;
            nodes.push(Entry {
                id: parent + 1,
                parent,
                kind: "call".into(),
                text,
                data: call,
                at: nodes[0].at,
            });
        }
        self.commit(Event::Append {
            nodes,
            take,
            interrupted,
        })
    }
    fn check_resume(&self, id: i64) -> Result<()> {
        self.check(id)?;
        // A privacy reset revokes all earlier working paths, not read-only
        // history. All later nodes must descend from this fence.
        if self.session.personal
            && let Some(index) = self.nodes.iter().rposition(|n| n.reset)
        {
            ensure!(
                id > index as i64,
                "Before the last context reset; view or quote history instead"
            );
        }
        Ok(())
    }
    fn check(&self, id: i64) -> Result<()> {
        ensure!(
            (0..=self.nodes.len() as i64).contains(&id),
            "unknown node #{id}"
        );
        Ok(())
    }
    fn node(&self, id: i64) -> &Index {
        &self.nodes[id as usize - 1]
    }
    fn path_to(&self, mut head: i64, after: i64) -> Vec<i64> {
        let mut ids = Vec::new();
        while head != 0 {
            let n = self.node(head);
            if n.cursor <= after {
                break;
            }
            ids.push(head);
            head = n.parent;
        }
        ids.reverse();
        ids
    }
    fn read_group(reader: &mut BufReader<File>, offset: u64) -> Result<Vec<Entry>> {
        reader.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        reader.read_until(b'\n', &mut bytes)?;
        let Event::Append { nodes, .. } = serde_json::from_slice::<Record>(&bytes)?.event else {
            anyhow::bail!("journal changed")
        };
        Ok(nodes)
    }
    fn preview(&self, id: i64) -> Result<Entry> {
        self.check(id)?;
        ensure!(id > 0, "root has no message");
        Self::read_group(
            &mut BufReader::new(File::open(&self.path)?),
            self.node(id).offset,
        )?
        .into_iter()
        .find(|e| e.id == id)
        .context("missing node")
    }
    fn plan(&self, ids: Vec<i64>) -> ReadPlan {
        ReadPlan {
            handoff: false,
            path: self.path.clone(),
            context: BTreeMap::new(),
            nodes: ids
                .into_iter()
                .map(|id| (id, self.node(id).offset))
                .collect(),
        }
    }
    fn context(&self) -> Result<ReadPlan> {
        // A long personal timeline should not require walking to the virtual
        // root on each model step. Stop at the retained ancestor, if present.
        let mut ids = if self.session.personal {
            let mut ids = vec![];
            let mut head = self.session.head;
            let mut boundary = None;
            while head > 0 {
                let n = self.node(head);
                ids.push(head);
                if boundary.is_none() && n.kind == "summary" {
                    boundary = self.preview(head)?.data["firstKept"].as_i64();
                    if boundary.is_none() {
                        break;
                    }
                }
                if boundary == Some(head) {
                    break;
                }
                head = n.parent;
            }
            ids.reverse();
            ids
        } else {
            self.path_to(self.session.head, 0)
        };
        ids.retain(|&id| {
            matches!(
                self.node(id).kind.as_str(),
                "user" | "peer" | "wake" | "subagent" | "assistant" | "call" | "summary" | "tool"
            )
        });
        if let Some(i) = ids.iter().rposition(|&id| self.node(id).kind == "summary") {
            let summary = self.preview(ids[i])?;
            let mut before = ids[..i]
                .iter()
                .copied()
                .filter(|&id| self.node(id).kind != "summary")
                .collect::<Vec<_>>();
            let start = if let Some(first) = summary.data["firstKept"].as_i64() {
                before
                    .iter()
                    .position(|&id| id == first)
                    .context("summary boundary not on path")?
            } else {
                before.len()
            };
            let mut kept = vec![ids[i]];
            kept.extend(before.drain(start..));
            kept.extend_from_slice(&ids[i + 1..]);
            ids = kept;
        }
        let updates = ids
            .iter()
            .filter_map(|&id| Some((id, self.node(id).context?)))
            .collect();
        let mut plan = self.plan(ids);
        plan.context = updates;
        Ok(plan)
    }
    fn tree(&self) -> Vec<TreeNode> {
        let mut children = vec![vec![]; self.nodes.len() + 1];
        let mut active = vec![false; children.len()];
        for id in self.path_to(self.session.head, 0) {
            active[id as usize] = true;
        }
        for (i, n) in self.nodes.iter().enumerate() {
            children[n.parent as usize].push(i + 1);
        }
        let mut stack = vec![(0, 0)];
        let mut tree = Vec::new();
        while let Some((i, depth)) = stack.pop() {
            if i != 0 {
                let n = &self.nodes[i - 1];
                tree.push(TreeNode {
                    at: n.at,
                    id: i as i64,
                    parent: n.parent,
                    depth,
                    active: active[i],
                    kind: n.kind.clone(),
                    preview: n.preview.clone(),
                    failed: n.failed,
                });
            }
            for &child in children[i].iter().rev() {
                stack.push((child, depth + usize::from(children[i].len() > 1)));
            }
        }
        tree
    }
}

/// Immutable offsets captured together with the revision. Reading payloads
/// (including attachments) needs neither the writer lock nor a copy of the tree.
pub struct ReadPlan {
    handoff: bool,
    path: PathBuf,
    nodes: Vec<(i64, u64)>,
    context: BTreeMap<i64, u64>,
}
impl ReadPlan {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn load(self, mut visit: impl FnMut(&mut Entry)) -> Result<Vec<Entry>> {
        let ids = &self.nodes;
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let mut reader = BufReader::new(File::open(&self.path)?);
        let mut entries = Vec::new();
        let mut i = 0;
        while i < ids.len() {
            let mut group = Journal::read_group(&mut reader, ids[i].1)?.into_iter();
            let mut e = group.next().context("empty record")?;
            ensure!(e.id == ids[i].0, "invalid projection boundary");
            i += 1;
            if e.kind == "assistant" {
                let count = group.len();
                let mut calls = vec![];
                for call in group {
                    if ids.get(i).map(|n| n.0) != Some(call.id) {
                        break;
                    }
                    let mut data = call.data;
                    data["arguments"] = call.text.into();
                    calls.push(data);
                    i += 1;
                }
                if calls.len() < count {
                    // Native Responses items can encode later calls. Use portable
                    // fields for this cut, never a mismatched encrypted envelope.
                    e.data["output"] = Value::Null;
                    e.data["cutCalls"] = (count - calls.len()).into();
                    if let Some(blocks) = e.data["blocks"].as_array_mut() {
                        blocks
                            .retain(|b| b["call"].as_u64().is_none_or(|n| n < calls.len() as u64));
                    }
                    if calls.is_empty() && e.text.is_empty() {
                        e.text = "[Branch before tool calls; no results included.]".into();
                    }
                }
                if !e.data.is_object() {
                    e.data = json!({});
                }
                e.data["calls"] = Value::Array(calls);
            }
            if let Some(offset) = self.context.get(&e.id) {
                reader.seek(SeekFrom::Start(*offset))?;
                let mut bytes = Vec::new();
                reader.read_until(b'\n', &mut bytes)?;
                let Event::Context { node, updates } =
                    serde_json::from_slice::<Record>(&bytes)?.event
                else {
                    anyhow::bail!("missing context")
                };
                ensure!(node == e.id, "wrong context owner");
                e.data["context"] = updates.into();
            }
            // Handoff consumers only need the public reference. The active
            // branch index, not this projection, remains the read authority.
            if self.handoff
                && matches!(e.kind.as_str(), "user" | "peer")
                && let Some(files) = e.data.get_mut("attachments").and_then(Value::as_array_mut)
            {
                for file in files {
                    file["path"] = json!("");
                    file["identity"] = json!("");
                }
            }
            visit(&mut e);
            entries.push(e);
        }
        Ok(entries)
    }
}
pub struct Store {
    pub(crate) defaults: BTreeMap<String, delegation::Choice>,
    defaults_file: PathBuf,
    dir: PathBuf,
    logs: BTreeMap<String, Journal>,
}
impl Store {
    pub fn open() -> Result<Self> {
        Self::at(&home())
    }
    fn at(root: &Path) -> Result<Self> {
        let dir = root.join("sessions/v2");
        if !dir.try_exists()? {
            fs::create_dir_all(&dir)?;
            publish_dir(&root.join("sessions"))?;
            publish_dir(root)?;
        }
        let mut logs = BTreeMap::new();
        let bound = root.join("personal-identity.json").try_exists()?;
        let main = continuity::main_id_at(root);
        let mut personal_loaded = false;
        for item in fs::read_dir(&dir)? {
            let item = item?;
            let path = item.path();
            if path.extension() != Some("jsonl".as_ref()) {
                continue;
            }
            ensure!(item.file_type()?.is_file(), "not a session file");
            // Reject old topics before replay, tail recovery, or task scheduling.
            let Some(mut log) = Journal::load(path.clone(), |s, personal_main| {
                !s.personal
                    || if bound {
                        main.as_deref() == Some(&s.id)
                    } else {
                        personal_main
                    }
            })
            .with_context(|| path.display().to_string())?
            else {
                continue;
            };
            if log.session.personal {
                ensure!(!personal_loaded, "Multiple Personal Agent journals");
                personal_loaded = true;
            }
            if log.session.state == "running" {
                let mut t = log.meter.snapshot();
                t.partial = true;
                log.meter.restore(t);
                log.append(Entry{kind:"error".into(),text:"Host stopped before this turn finished. Check any side effects before resuming.".into(),at:now(),..Default::default()},None,true)?;
            }
            logs.insert(log.session.id.clone(), log);
        }
        let defaults_file = root.join("route-defaults.json");
        let defaults = if defaults_file.try_exists()? {
            serde_json::from_reader(File::open(&defaults_file)?)
                .context("Invalid route defaults")?
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            dir,
            logs,
            defaults,
            defaults_file,
        })
    }
    pub(crate) fn save_default(
        &mut self,
        scope: String,
        choice: Option<delegation::Choice>,
    ) -> Result<()> {
        let mut defaults = self.defaults.clone();
        match choice {
            Some(c) => {
                defaults.insert(scope, c);
            }
            None => {
                defaults.remove(&scope);
            }
        }
        let mut tmp = tempfile::NamedTempFile::new_in(self.defaults_file.parent().unwrap())?;
        serde_json::to_writer(&mut tmp, &defaults)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.defaults_file)?;
        self.defaults = defaults;
        Ok(())
    }
    fn effective(&self, mut s: Session) -> Session {
        if s.personal
            && s.follow_personal
            && let Some(c) = self.defaults.get("cosmos")
        {
            s.model.clone_from(&c.model);
        }
        s
    }
    fn log(&self, id: &str) -> Result<&Journal> {
        self.logs.get(id).context("unknown session")
    }
    fn writer(&mut self, id: &str) -> Result<&mut Journal> {
        self.logs.get_mut(id).context("unknown session")
    }
    pub(crate) fn contact(&self) -> Vec<ContactMessage> {
        self.logs
            .values()
            .filter_map(|log| {
                let s = &log.session;
                if !s.personal || s.head == 0 {
                    return None;
                }
                let id = log.node(s.head).message;
                if id == 0 {
                    return None;
                }
                let node = log.node(id);
                Some(ContactMessage {
                    session: s.id.clone(),
                    cursor: node.cursor,
                    at: node.at,
                    incoming: node.kind != "user",
                    text: if node.text_bytes == 0 {
                        String::new()
                    } else {
                        log.chat_tails.get(&id).unwrap_or(&node.preview).clone()
                    },
                })
            })
            .collect()
    }
    pub fn all(&self) -> Result<Vec<Session>> {
        let mut all = self
            .logs
            .values()
            .map(|l| self.effective(l.session.clone()))
            .collect::<Vec<_>>();
        all.sort_by_key(|s| std::cmp::Reverse((s.pinned, s.updated)));
        Ok(all)
    }
    pub fn get(&self, id: &str) -> Result<Session> {
        Ok(self.effective(self.log(id)?.session.clone()))
    }
    pub fn create(
        &mut self,
        path: &str,
        title: &str,
        model: &str,
        initialization: Initialization,
        overrides: Parameters,
    ) -> Result<String> {
        let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_owned();
        let s = Session {
            id: id.clone(),
            path: path.into(),
            title: title.into(),
            model: model.into(),
            state: "idle".into(),
            updated: now(),
            ..Default::default()
        };
        self.logs.insert(
            id.clone(),
            Journal::create(&self.dir, s, initialization, overrides, None)?,
        );
        Ok(id)
    }
    pub fn delete_session(&mut self, id: &str, expected: i64) -> Result<()> {
        let log = self.log(id)?;
        ensure!(
            log.session.state != "running" && log.queue.is_empty(),
            "Stop the session and clear its queue before deleting it"
        );
        ensure!(
            log.session.last == expected,
            "Session changed. Review it before deleting"
        );
        ensure!(
            !log.session.personal,
            "The global conversation is permanent"
        );
        fs::remove_file(&log.path)?;
        self.logs.remove(id);
        publish_dir(&self.dir)
    }
    pub fn published(&self, id: &str, hash: &str) -> Result<bool> {
        let Some(log) = self.logs.get(id) else {
            return Ok(false);
        };
        ensure!(
            log.start_hash.as_deref() == Some(hash),
            "session id already used for a different first message"
        );
        Ok(true)
    }
    pub fn start(
        &mut self,
        session: Session,
        initialization: Initialization,
        overrides: Parameters,
        hash: String,
        item: Pending,
        images: Vec<String>,
    ) -> Result<()> {
        if session.personal {
            // Serialized with publication by the Host admission lock. A desktop
            // can reserve its ID after the Host has already started.
            let root = self.defaults_file.parent().unwrap();
            ensure!(
                self.personal_sessions().next().is_none()
                    && (!root.join("personal-identity.json").try_exists()?
                        || continuity::main_id_at(root).as_deref() == Some(&session.id)),
                "Only the designated Personal Agent conversation can be started"
            );
        }
        let event = Event::Enqueue {
            item,
            images,
            edit_parent: None,
            start: true,
        };
        let log = Journal::create(
            &self.dir,
            session,
            initialization,
            overrides,
            Some((hash, event)),
        )?;
        self.logs.insert(log.session.id.clone(), log);
        Ok(())
    }
    pub fn provisional_title(&self, id: &str) -> bool {
        self.logs.get(id).is_some_and(|l| l.provisional_title)
    }
    pub fn configure(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Session, &mut Parameters) -> Result<()>,
    ) -> Result<()> {
        let mut s = self.get(id)?;
        let l = self.writer(id)?;
        let mut overrides = l.overrides.clone();
        change(&mut s, &mut overrides)?;
        l.commit(Event::Settings {
            follow_personal: s.follow_personal,
            title: s.title,
            model: s.model,
            pinned: s.pinned,
            archived: false,
            overrides,
        })
    }
    pub fn resolve_sessions(&self, sessions: &mut [Session], cat: &Catalog) -> Result<()> {
        for s in sessions {
            if let Some(c) = cat.metadata.get(&s.model) {
                self.parameters(s, c)?;
                if s.usage["route"]
                    .as_str()
                    .is_some_and(|route| route != c.route)
                {
                    s.usage = Value::Null;
                }
            }
        }
        Ok(())
    }
    pub fn parameters(&self, s: &mut Session, c: &Capability) -> Result<()> {
        let (effort, fast) = self
            .log(&s.id)?
            .overrides
            .get(&c.route)
            .filter(|_| !s.follow_personal)
            .cloned()
            .unwrap_or_default();
        s.custom_parameters = effort.is_some() || fast.is_some();
        let inherited = self
            .defaults
            .get("cosmos")
            .filter(|d| s.personal && s.follow_personal && d.route == c.route)
            .and_then(|d| d.effort.as_deref());
        s.effort = c
            .level(effort.as_deref().or(inherited).unwrap_or_default())
            .to_owned();
        s.fast = c.priority && fast.unwrap_or(c.preferences.fast);
        Ok(())
    }
    pub fn meter(&self, id: &str) -> Result<metrics::Meter> {
        Ok(self.log(id)?.meter.clone())
    }
    pub fn state(&mut self, id: &str, state: &str) -> Result<()> {
        self.writer(id)?.commit(Event::State(state.into()))
    }
    pub fn tree(&self, id: &str) -> Result<Vec<TreeNode>> {
        Ok(self.log(id)?.tree())
    }
    pub(crate) fn attachment_plan(&self, id: &str, node: i64) -> Result<ReadPlan> {
        let log = self.log(id)?;
        log.check(node)?;
        ensure!(node > 0, "root has no message");
        Ok(log.plan(vec![node]))
    }
    pub fn evidence(&self, id: &str, node: i64) -> Result<Entry> {
        let l = self.log(id)?;
        ensure!(
            node > 0
                && l.path_to(l.session.head, 0).contains(&node)
                && matches!(l.node(node).kind.as_str(), "tool" | "wake"),
            "No evidence on this path"
        );
        ensure!(
            !l.path_to(l.session.head, l.node(node).cursor)
                .iter()
                .any(|&n| l.node(n).reset),
            "Evidence predates reset"
        );
        l.preview(node)
    }
    pub fn preview(&self, id: &str, node: i64) -> Result<Entry> {
        self.log(id)?.preview(node)
    }
    pub fn jump(&mut self, id: &str, node: i64) -> Result<()> {
        let l = self.writer(id)?;
        l.check_resume(node)?;
        ensure!(
            l.session.state != "running" && l.queue.is_empty(),
            "stop worker and resolve queue first"
        );
        l.commit(Event::Head(node))
    }
    pub fn delta(&self, id: &str, after: i64) -> Result<(bool, ReadPlan)> {
        let l = self.log(id)?;
        let reset = after == 0 || after < l.session.branch || after > l.session.last;
        let mut path = l.path_to(l.session.head, if reset { 0 } else { after });
        if !l.observations.is_empty() {
            path.retain(|id| !l.observations.contains_key(id));
        }
        Ok((reset, l.plan(path)))
    }
    #[cfg(test)]
    fn entries(&self, id: &str, after: i64) -> Result<(bool, Vec<Entry>)> {
        let (reset, p) = self.delta(id, after)?;
        Ok((reset, p.load(|_| {})?))
    }
    #[cfg(test)]
    fn context(&self, id: &str) -> Result<Vec<Entry>> {
        self.model_path(id)?.load(|_| {})
    }
    pub fn initialization(&self, id: &str) -> Result<Initialization> {
        Ok(self.log(id)?.initialization.clone())
    }
    pub fn append_context(&mut self, id: &str, node: i64, updates: Vec<Value>) -> Result<()> {
        self.writer(id)?.commit(Event::Context { node, updates })
    }
    pub fn attachments(&self, id: &str) -> Result<Vec<attachments::Attachment>> {
        let log = self.log(id)?;
        let mut allowed = Vec::new();
        let mut head = log.session.head;
        while head > 0 {
            let n = log.node(head);
            if n.reset {
                break;
            }
            allowed.extend_from_slice(&n.attachments);
            head = n.parent;
        }
        Ok(allowed)
    }
    /// Resolve ownership from committed parent links, including after a jump.
    pub fn child_projection(
        &self,
        id: &str,
        history: &[subagent::Summary],
        active: Option<i64>,
    ) -> Vec<subagent::Summary> {
        let Ok(log) = self.log(id) else { return vec![] };
        if history.is_empty() && log.observations.is_empty() {
            return vec![];
        }
        let mut branch = std::collections::HashSet::new();
        let mut native = BTreeMap::new();
        let mut node = log.session.head;
        while node > 0 {
            if !history.is_empty() {
                branch.insert(node);
            }
            if let Some(s) = log.observations.get(&node) {
                native.entry(&s.id).or_insert(s);
            }
            node = log.node(node).parent;
        }
        let mut out: Vec<_> = history
            .iter()
            .filter(|s| branch.contains(&s.node))
            .cloned()
            .collect();
        for mut s in native.into_values().cloned() {
            if s.state == "running" && Some(s.parent_run) != active {
                s.state = "interrupted".into();
                s.waiting = false;
                s.activity.clear();
            }
            out.push(s);
        }
        out
    }
    pub fn native_events(&self, id: &str, agent: &str) -> Result<Option<ReadPlan>> {
        let l = self.log(id)?;
        if l.observations.is_empty() {
            return Ok(None);
        }
        let mut ids = l.path_to(l.session.head, 0);
        ids.retain(|n| l.observations.get(n).is_some_and(|s| s.id == agent));
        Ok(Some(l.plan(ids)))
    }
    pub fn model_path(&self, id: &str) -> Result<ReadPlan> {
        self.log(id)?.context()
    }
    /// A steering node has just been committed. Read only that node, not the
    /// complete branch (which can include many large attachment payloads).
    pub fn latest_input(&self, id: &str) -> Result<ReadPlan> {
        let l = self.log(id)?;
        let head = l.session.head;
        ensure!(
            head > 0 && matches!(l.node(head).kind.as_str(), "peer" | "user"),
            "missing input"
        );
        Ok(l.plan(vec![head]))
    }
    /// Called only by the Cell worker, under the writer lock. The node comes
    /// from the just-committed call group, never from provider arguments.
    pub fn emit_chat(&mut self, id: &str, call: &model::Call, node: i64) -> Result<bool> {
        let l = self.writer(id)?;
        l.check(node)?;
        ensure!(
            node > 0
                && l.node(node).kind == "call"
                && call.name == chat::NAME
                && l.session.personal
                && l.session.state == "running",
            "Invalid chat worker"
        );
        let result = chat::deliver(
            &l.session,
            node,
            l.nodes.len() as i64 + 1,
            &call.arguments,
            &l.chat_receipts,
        );
        let failed = result.is_err();
        self.push(
            id,
            "tool",
            &result.unwrap_or_else(|e| format!("Error: {e:#}")),
            json!({
                "id":call.id, "name":call.name, "args":call.arguments, "failed":failed,
                "chat_call":node, "cancelled":false, "images":[], "ms":0
            }),
        )?;
        Ok(!failed)
    }
    pub fn append(&mut self, id: &str, entry: Entry) -> Result<()> {
        self.writer(id)?.append(entry, None, false)
    }
    pub fn push(&mut self, id: &str, kind: &str, text: &str, data: Value) -> Result<()> {
        self.append(
            id,
            Entry {
                kind: kind.into(),
                text: text.into(),
                at: now(),
                data,
                ..Default::default()
            },
        )
    }
    pub fn enqueue(
        &mut self,
        id: &str,
        text: String,
        mode: String,
        images: Vec<String>,
        edit_parent: Option<i64>,
    ) -> Result<()> {
        self.enqueue_attached(id, text, mode, images, edit_parent, vec![])
    }
    pub fn enqueue_attached(
        &mut self,
        id: &str,
        text: String,
        mode: String,
        images: Vec<String>,
        edit_parent: Option<i64>,
        attachments: Vec<attachments::Attachment>,
    ) -> Result<()> {
        let l = self.writer(id)?;
        let start = l.session.state != "running";
        ensure!(
            l.queue.is_empty() || !start,
            "resume or drop the paused queue first"
        );
        if let Some(node) = edit_parent {
            ensure!(start, "stop worker first");
            l.check_resume(node)?;
        }
        let item = Pending {
            attachments,
            id: l.queue_high.checked_add(1).context("queue key overflow")?,
            text,
            mode,
            ..Default::default()
        };
        l.commit(Event::Enqueue {
            item,
            images,
            edit_parent,
            start,
        })
    }
    pub fn next_pending(&self, id: &str) -> Result<Option<&Pending>> {
        self.pending_at(id, 0)
    }
    pub fn pending_at(&self, id: &str, index: usize) -> Result<Option<&Pending>> {
        Ok(self.log(id)?.queue.get(index).map(|(p, _)| p))
    }
    pub fn pending(&self, id: &str) -> Result<Vec<Pending>> {
        Ok(self
            .log(id)?
            .queue
            .iter()
            .map(|(p, images)| Pending {
                image_count: images.len(),
                ..p.clone()
            })
            .collect())
    }
    pub fn retime(&mut self, id: &str, key: i64, steer: bool) -> Result<()> {
        let l = self.writer(id)?;
        ensure!(
            l.queue.iter().any(|(p, _)| p.id == key && p.editable()),
            "already started"
        );
        l.commit(Event::Retime { key, steer })
    }
    pub fn recall(
        &mut self,
        id: &str,
        key: i64,
        count: usize,
        bytes: usize,
    ) -> Result<(String, Vec<String>)> {
        let l = self.writer(id)?;
        let (p, images) = l
            .queue
            .iter()
            .find(|(p, _)| p.id == key && p.editable())
            .context("already started")?;
        ensure!(
            count.saturating_add(images.len()) <= 8
                && bytes.saturating_add(images.iter().map(String::len).sum::<usize>())
                    <= 24 * 1024 * 1024,
            "Invalid or oversized image"
        );
        let result = (p.text.clone(), images.clone());
        l.commit(Event::Drop(key))?;
        Ok(result)
    }
    pub fn drop_pending(&mut self, id: &str, key: i64) -> Result<()> {
        let l = self.writer(id)?;
        ensure!(l.queue.iter().any(|(p, _)| p.id == key), "already started");
        l.commit(Event::Drop(key))
    }
    pub fn received(&self, id: &str, key: &str, msg: &str) -> Result<bool> {
        let Some(hash) = self.log(id)?.receipts.get(key) else {
            return Ok(false);
        };
        ensure!(
            *hash == crate::context::fingerprint(msg),
            "Key reused for different message"
        );
        Ok(true)
    }
    pub fn personal_digest(&self, id: &str, agent: &str) -> Result<Option<String>> {
        Ok(self.log(id)?.personal_digests.get(agent).cloned())
    }
    pub fn cursor(&self, id: &str, agent: &str) -> Result<Option<(String, i64)>> {
        Ok(self.log(id)?.native.get(agent).cloned())
    }
    /// Only fetch public owners; multi-megabyte private attachments and
    /// discarded tool results must not scale with the size of a long branch.
    /// The running input is supplied separately and never replayed here.
    pub fn handoff(&self, id: &str, after: i64, budget: usize) -> Result<(ReadPlan, bool)> {
        let l = self.log(id)?;
        let head = l.node(l.session.head);
        let mut ids = l.path_to(head.parent, after);
        if l.session.personal
            && let Some(reset) = ids.iter().rposition(|&id| l.node(id).reset)
        {
            ids.drain(..reset);
        }
        ids.retain(|id| {
            l.node(*id).handoff_bytes > 0
                && matches!(
                    l.node(*id).kind.as_str(),
                    "user"
                        | "assistant"
                        | "summary"
                        | "peer"
                        | "wake"
                        | "tool"
                        | "output"
                        | "error"
                )
        });
        let first = ids.iter().copied().find(|n| l.node(*n).kind == "user");
        let mut left = budget.saturating_mul(2);
        let mut omitted = false;
        ids.reverse();
        ids.retain(|id| {
            if Some(*id) == first {
                return true;
            }
            if left == 0 {
                omitted = true;
                return false;
            }
            left = left.saturating_sub(l.node(*id).handoff_bytes.min(budget / 4) + 24);
            true
        });
        ids.reverse();
        let mut plan = l.plan(ids);
        plan.handoff = true;
        Ok((plan, omitted))
    }
    pub(crate) fn personal_sessions(&self) -> impl Iterator<Item = &Session> {
        self.logs
            .values()
            .map(|log| &log.session)
            .filter(|s| s.personal)
    }
    /// Appending messages is harmless; a branch switch or a privacy reset
    /// during an off-lock read invalidates the corresponding search snapshot.
    pub(crate) fn check_personal_read(&self, id: &str, branch: i64, head: i64) -> Result<()> {
        let l = self.log(id)?;
        ensure!(
            l.session.personal
                && l.session.branch == branch
                && l.nodes
                    .get(head as usize..)
                    .is_some_and(|new| !new.iter().any(|n| n.reset)),
            "Conversation changed; retry search"
        );
        Ok(())
    }
    /// Walk only committed personal message owners on this branch. The message
    /// chain stops at a privacy reset; tool output, queues and context deltas
    /// never enter the plan. Chat receipts are validated again when decoded.
    pub(crate) fn personal_messages(&self, id: &str, before: i64) -> Result<ReadPlan> {
        let l = self.log(id)?;
        ensure!(l.session.personal, "Personal conversation required");
        let mut ids = vec![];
        let mut head = l.session.head;
        while head > 0 {
            let message = l.node(head).message;
            if message == 0 {
                break;
            }
            if before == 0 || message < before {
                ids.push(message);
            }
            head = l.node(message).parent;
        }
        ids.reverse();
        Ok(l.plan(ids))
    }
    pub fn history(&self, id: &str, after: i64) -> Result<ReadPlan> {
        let l = self.log(id)?;
        Ok(l.plan(l.path_to(l.session.head, after)))
    }
    #[cfg(test)]
    pub fn take(&mut self, id: &str, steer_only: bool) -> Result<Option<Pending>> {
        self.admit(id, steer_only, Value::Null)
    }
    pub fn admit(
        &mut self,
        id: &str,
        steer_only: bool,
        mut data: Value,
    ) -> Result<Option<Pending>> {
        let l = self.writer(id)?;
        let Some((p, images)) = l.queue.first().filter(|(p, _)| !steer_only || p.steering()) else {
            return Ok(None);
        };
        let p = p.clone();
        let kind = match p.mode.as_str() {
            "shell" => "command",
            "compact" => "notice",
            "wake" => "wake",
            _ => "user",
        };
        if !p.attachments.is_empty() {
            data["attachments"] = json!(p.attachments);
        }
        if !images.is_empty() {
            data["images"] = json!(images);
        }
        let kind = if p.peer() {
            data["source"] = serde_json::from_str::<Value>(&p.text)?;
            "peer"
        } else {
            kind
        };
        l.append(
            Entry {
                kind: kind.into(),
                text: if kind == "peer" {
                    data["source"]["message"]
                        .as_str()
                        .context("missing peer message")?
                        .into()
                } else {
                    p.text.clone()
                },
                data,
                at: now(),
                ..Default::default()
            },
            Some(p.id),
            false,
        )?;
        Ok(Some(p))
    }
    pub fn search_plan(&self) -> Result<SearchPlan> {
        let mut files = vec![];
        for session in self.all()? {
            let log = self.log(&session.id)?;
            let offsets = log
                .nodes
                .iter()
                .rev()
                .filter(|n| n.kind != "call")
                .map(|n| n.offset)
                .collect();
            files.push((session.id, session.personal, log.path.clone(), offsets));
        }
        Ok(SearchPlan(files))
    }
    #[cfg(test)]
    fn search(&self, q: &str) -> Result<Vec<(String, Entry)>> {
        self.search_plan()?.run(q)
    }
}
pub struct SearchPlan(Vec<(String, bool, PathBuf, Vec<u64>)>);
impl SearchPlan {
    pub fn run(self, q: &str) -> Result<Vec<(String, Entry)>> {
        let q = q.to_lowercase();
        let mut hits = vec![];
        for (id, personal, path, offsets) in self.0 {
            let mut file = BufReader::new(File::open(path)?);
            for offset in offsets {
                for e in Journal::read_group(&mut file, offset)? {
                    if personal && e.kind == "call" && e.data["name"] == chat::NAME {
                        // A call may not have been delivered on this path.
                        continue;
                    }
                    let messages = chat_messages(&e);
                    if messages.is_none() && e.kind == "tool" && e.data["chat_call"].is_i64() {
                        continue;
                    }
                    let chat = messages.is_some();
                    let texts = messages
                        .as_deref()
                        .unwrap_or_else(|| std::slice::from_ref(&e.text));
                    for (ordinal, text) in texts.iter().enumerate() {
                        let Some(pos) = text.to_lowercase().find(&q) else {
                            continue;
                        };
                        let start =
                            text.floor_char_boundary(pos.saturating_sub(60).min(text.len()));
                        let hit = Entry {
                            id: e.id,
                            parent: e.parent,
                            at: e.at,
                            kind: e.kind.clone(),
                            text: clip(&text[start..], 220),
                            data: if chat {
                                json!({"chat_ordinal":ordinal})
                            } else {
                                Value::Null
                            },
                        };
                        hits.push((id.clone(), hit));
                        if hits.len() == 100 {
                            return Ok(hits);
                        }
                    }
                }
            }
        }
        Ok(hits)
    }
}
#[cfg(test)]
mod tests;
