//! Shared protocol. All effects (including extensions) live on the workspace host.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::PathBuf};

pub mod ask;
pub mod attachments;
mod auth;
#[cfg(test)]
mod build_id;
pub use auth::quota;
mod chat;
pub use chat::chat_messages;
mod context;
pub mod continuity;
pub mod delegation;
pub mod history;
pub mod i18n;
pub mod peer;
pub mod personal_files;
mod providers;
pub mod subagent;
mod web;
mod workspaces;
pub use providers::{
    AccountInfo, CHANNEL_PRESETS, Capability, Catalog, ChannelInfo, MIMO_PRESETS, ModelPreferences,
};
mod agent_packages;
mod engine;
mod live_sync;
pub use live_sync::{LivePatch, StreamCursor};
pub mod metrics;
mod model;
mod skills;
mod store;
mod tools;

/// Maximum Unicode characters in a generated tool activity label.
pub const ACTIVITY_LABEL_LIMIT: usize = 32;
pub use tools::file_path;
pub mod transport;

pub const TEMPLATE: &str = include_str!("../config.example.toml");
pub const VERSION: u32 = 4;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentSource {
    pub id: String,
    pub path: String,
    pub name: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentInfo {
    pub sources: Vec<AgentSource>,
    pub preference: String,
    pub custom_path: String,
    pub managed: String,
    pub latest: String,
    pub previous: String,
    pub auto_update: bool,
    pub pending_proxy: bool,
    pub progress: String,
    #[serde(default)]
    pub setup: String,
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: String,
    pub features: Vec<String>,
    pub routes: Vec<String>,
    pub status: String,
}
impl Session {
    pub(crate) fn upgrade_idle(&self) -> bool {
        matches!(
            self.state.as_str(),
            "idle" | "failed" | "stopped" | "interrupted" | "cancelled"
        ) && self.queued == 0
            && self.worker.is_none()
            && self.activity.is_empty()
    }
}
impl Snapshot {
    pub fn agent(&self, model: &str) -> Option<&AgentInfo> {
        self.agents
            .iter()
            .find(|a| a.routes.iter().any(|r| r == model))
    }
}
pub fn home() -> PathBuf {
    std::env::var_os("COSMOS_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().expect("no home directory").join(".cosmos"))
}
pub fn init() -> Result<()> {
    let dir = home();
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            fs::metadata(&dir)?.permissions().mode() & 0o077 == 0,
            "{} must be private (chmod 700)",
            dir.display()
        );
    }
    let path = dir.join("config.toml");
    if !path.exists() {
        use std::io::Write;
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        temp.write_all(TEMPLATE.as_bytes())?;
        if let Err(err) = temp.persist_noclobber(path)
            && err.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(err.into());
        }
    }
    Ok(())
}
#[derive(Clone, Debug, Deserialize, Serialize, Default)]
pub struct Host {
    pub name: String,
    #[serde(default)]
    pub ssh: String,
    #[serde(default)]
    pub binary: String,
    #[serde(default)]
    pub ssh_config: Option<PathBuf>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Model {
    #[serde(skip)]
    pub(crate) legacy_sample: bool,
    #[serde(default)]
    pub vision: bool,
    #[serde(skip)]
    pub capabilities: Capability,
    #[serde(skip)]
    pub account: String,
    #[serde(skip)]
    pub channel_key: Option<String>,
    #[serde(skip)]
    pub effort: String,
    #[serde(skip)]
    pub fast: bool,
    pub name: String,
    pub url: String,
    pub id: String,
    pub key_env: Option<String>,
    #[serde(default)]
    pub api: String,
    #[serde(default)]
    pub extra: Value,
    #[serde(default)]
    pub headers: std::collections::BTreeMap<String, String>,
    pub context_chars: Option<usize>,
    #[serde(default = "enabled")]
    pub stream_usage: bool,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Extension {
    pub name: String,
    pub description: String,
    pub slot: String,
    #[serde(skip_serializing, default)]
    pub command: String,
    pub schema: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub full_project_access: bool,
    #[serde(default)]
    pub project_roots: Vec<String>,
    #[serde(default)]
    pub default_project_directory: Option<String>,
    #[serde(default = "enabled")]
    pub cell: bool,
    #[serde(default)]
    pub models: Vec<Model>,
    #[serde(default)]
    pub hosts: Vec<Host>,
    #[serde(default)]
    pub extensions: Vec<Extension>,
    #[serde(default)]
    pub instructions: String,
}
impl Config {
    /// Desktop connection edits and Host directory decisions replace the same file.
    /// Lock a stable sibling, not the inode replaced by the atomic rename.
    pub fn edit_lock(path: &std::path::Path) -> Result<fs::File> {
        let lock = fs::File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path.with_extension("toml.lock"))?;
        lock.try_lock()
            .context("Another settings change is in progress")?;
        Ok(lock)
    }
    pub fn load() -> Result<Self> {
        let path = home().join("config.toml");
        Self::parse(&fs::read_to_string(&path)?).with_context(|| path.display().to_string())
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut c: Self = toml::from_str(text)?;
        // Only the old generated trio had these two enabled examples. Match
        // parsed values so a TOML reformat does not bring them back. New
        // templates require deliberate uncommenting, so honor that choice.
        if let [stock, openai, local, ..] = c.models.as_mut_slice()
            && stock.name == "DeepSeek"
            && openai.name == "OpenAI"
            && local.name == "Local"
            && !text.contains("# Optional examples:")
        {
            let plain = |m: &Model| {
                m.api.is_empty()
                    && m.extra.is_null()
                    && m.headers.is_empty()
                    && m.context_chars.is_none()
                    && !m.vision
                    && m.stream_usage
            };
            openai.legacy_sample = plain(openai)
                && openai.id == "gpt-4.1"
                && openai.url == "https://api.openai.com/v1/chat/completions"
                && openai.key_env.as_deref() == Some("OPENAI_API_KEY");
            local.legacy_sample = plain(local)
                && local.id == "qwen3:8b"
                && local.url == "http://127.0.0.1:11434/v1/chat/completions"
                && local.key_env.is_none();
        }
        ensure!(
            !c.cell || !c.models.is_empty(),
            "define at least one [[models]]"
        );
        let mut names = std::collections::HashSet::new();
        for m in &c.models {
            ensure!(
                names.insert(&m.name) && !m.name.is_empty() && !m.name.starts_with("agent:"),
                "invalid/duplicate model {}",
                m.name
            );
            let url = reqwest::Url::parse(&m.url).context("invalid model URL")?;
            ensure!(
                matches!(url.scheme(), "http" | "https") && !m.id.is_empty(),
                "model needs an HTTP(S) URL and id"
            );
            ensure!(
                m.extra.is_object() || m.extra.is_null(),
                "extra must be a table"
            );
            ensure!(
                [
                    "system",
                    "instructions",
                    "input",
                    "messages",
                    "tools",
                    "developer"
                ]
                .iter()
                .all(|key| m.extra.get(*key).is_none()),
                "extra cannot replace history or native tools"
            );
            ensure!(
                matches!(m.api.as_str(), "" | "openai" | "anthropic" | "responses"),
                "unsupported API {}",
                m.api
            );
        }
        let mut seen = vec![
            "read_attachment",
            "search_attachment",
            "read",
            "write",
            "edit",
            "shell",
            "web_search",
            "web_fetch",
            "ask_user",
            "start_session",
            "list_sessions",
            "read_session",
            "send_message",
        ];
        // Ignore only the unmodified defaults from pre-0.6.3 profiles.
        c.extensions.retain(|e| {
            e.schema.is_some() || !matches!(
                (e.name.as_str(), e.slot.as_str(), e.description.as_str(), e.command.as_str()),
                ("changes", "panel", "Working tree changes", "git --no-pager diff --stat HEAD")
                    | (
                        "review",
                        "prompt",
                        "Draft a review request",
                        "echo 'Review the working tree. Prioritize correctness risks and missing tests. Cite file paths and line numbers. Do not edit files.'"
                    )
            )
        });
        for e in &c.extensions {
            ensure!(
                matches!(e.slot.as_str(), "tool" | "panel" | "context" | "prompt")
                    && !e.command.is_empty(),
                "invalid extension {}",
                e.name
            );
            ensure!(
                !seen.contains(&e.name.as_str()) && valid_name(&e.name),
                "invalid or duplicate extension {}",
                e.name
            );
            seen.push(&e.name);
            if let Some(s) = &e.schema {
                ensure!(
                    serde_json::from_str::<Value>(s)?.is_object(),
                    "tool schema must be an object"
                );
            }
        }
        let mut hosts = vec!["local"];
        for h in &c.hosts {
            ensure!(
                valid_name(&h.name)
                    && !hosts.contains(&h.name.as_str())
                    && !h.ssh.is_empty()
                    && !h.ssh.starts_with('-'),
                "invalid or duplicate host {}",
                h.name
            );
            hosts.push(&h.name);
        }
        c.hosts.insert(
            0,
            Host {
                name: "local".into(),
                ..Default::default()
            },
        );
        Ok(c)
    }
}
fn enabled() -> bool {
    true
}
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Session {
    /// Set by the trusted Start operation only. Never inferred from a path or model.
    #[serde(default, skip_serializing_if = "is_false")]
    pub personal: bool,
    /// Only new, unpinned personal starts opt in. Old journals and drafts stay pinned.
    #[serde(default, skip_serializing_if = "is_false")]
    pub follow_personal: bool,
    /// Stable node id; zero is the virtual root. `last` is a log cursor, not a node.
    pub head: i64,
    /// Input anchoring the running turn; never a client preview cursor.
    pub worker: Option<i64>,
    /// Log cursor of the last explicit path change (including edits).
    pub branch: i64,
    pub id: String,
    pub path: String,
    pub title: String,
    pub model: String,
    pub state: String,
    pub updated: i64,
    pub pinned: bool,
    pub queued: u32,
    pub tokens: u64,
    pub last: i64,
    #[serde(default)]
    pub activity: String,
    #[serde(default)]
    pub effort: String,
    #[serde(default)]
    pub fast: bool,
    #[serde(default)]
    pub custom_parameters: bool,
    #[serde(default)]
    pub usage: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Entry {
    #[serde(default, rename = "parentId")]
    pub parent: i64,
    pub id: i64,
    pub at: i64,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub data: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectoryPolicy {
    pub revision: String,
    pub full: bool,
    pub roots: Vec<String>,
    pub default: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum DirectoryChange {
    Full(bool),
    Revoke(String),
    Default(Option<String>),
    Grant { path: String, preferred: bool },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum DirectoryChoice {
    Cancel,
    Allow,
    AllowDefault,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectoryPrompt {
    pub nonce: String,
    pub host: String,
    pub path: String,
    pub target: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum DirectoryTarget {
    Path { path: String, create: bool },
    Workspace(String),
    Session(String),
}

/// UTF-8 byte ranges in the portable assistant text / reasoning and indices
/// into `calls`. Stored in the journal as well as the uncommitted tail.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Block {
    Text(std::ops::Range<usize>),
    Thought(std::ops::Range<usize>),
    Call(usize),
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Live {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory_prompt: Option<DirectoryPrompt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<i64>,
    // Short status for CLI. Never contains tool arguments.
    pub text: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<Entry>,
    /// In-flight executions keyed by provider call ID, scoped to the last answer.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tools: std::collections::BTreeMap<String, String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Pending {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<attachments::Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<Box<delegation::Choice>>,
    pub id: i64,
    pub text: String,
    pub mode: String,
    #[serde(default)]
    pub image_count: usize,
    #[serde(default)]
    pub delivering: bool,
}
impl Pending {
    pub fn peer(&self) -> bool {
        matches!(self.mode.as_str(), "peer" | "peer_steer")
    }
    pub fn steering(&self) -> bool {
        matches!(self.mode.as_str(), "steer" | "peer_steer")
    }
    pub fn editable(&self) -> bool {
        !self.delivering && matches!(self.mode.as_str(), "follow" | "steer")
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TreeNode {
    pub at: i64,
    pub id: i64,
    #[serde(rename = "parentId")]
    pub parent: i64,
    pub kind: String,
    pub preview: String,
    pub failed: bool,
    pub active: bool,
    pub depth: usize,
}
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct GitVersion {
    pub commit: String,
    pub branch: String,
    pub dirty: bool,
}

/// A delegation is an observation of one uninterrupted span of work, not a
/// relationship between executors. The origin journal owns the subscription.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Task {
    pub actual_model: String,
    pub tier: String,
    pub effort: String,
    pub id: String,
    pub source: String,
    pub source_node: i64,
    pub host: String,
    pub path: String,
    pub session: String,
    pub title: String,
    pub agent: String,
    pub model: String,
    pub state: String,
    pub result: String,
    pub node: i64,
    pub wake: String,
    pub group: String,
    pub base: Option<GitVersion>,
    pub delivery: Option<GitVersion>,
    pub branch: i64,
    pub started: i64,
    /// Source Host time of the first terminal receipt. Zero on legacy records.
    pub ended_at: i64,
    /// A rejected follow-up, not an execution or a subscription.
    pub follow_up_blocked: bool,
    pub notified: bool,
    pub depth: u8,
    pub signature: String,
    pub endpoint: String,
}
impl Task {
    pub fn finished(&self) -> bool {
        matches!(
            self.state.as_str(),
            "idle" | "failed" | "interrupted" | "stopped" | "cancelled"
        )
    }
}

/// One hop on an authenticated operator connection (IPC/SSH). Not a Peer
/// tool: the issuing Host supplies all origin fields, never the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Coordination {
    pub name: String,
    pub args: Value,
    pub source: String,
    pub agent: String,
    pub message_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ContactMessage {
    pub session: String,
    pub cursor: i64,
    pub at: i64,
    pub text: String,
    pub incoming: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    /// Cell child model usage across all branches, excluding native SDK totals.
    #[serde(default)]
    pub child_tokens: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subagents: Vec<subagent::Summary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_settings: Option<subagent::settings::Settings>,
    #[serde(default)]
    pub directory_policy: Option<DirectoryPolicy>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<String>,
    #[serde(default)]
    pub routed_starts: bool,
    #[serde(default)]
    pub route_defaults: Option<std::collections::BTreeMap<String, delegation::Choice>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contact: Vec<ContactMessage>,
    #[serde(default)]
    pub personal_path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub agents: Vec<AgentInfo>,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub reset: bool,
    pub revision: u64,
    pub sessions: Vec<Session>,
    pub models: Vec<String>,
    #[serde(default)]
    pub catalog: Catalog,
    pub extensions: Vec<Extension>,
    pub id: String,
    pub entries: Vec<Entry>,
    pub live: Live,
    pub queue: Vec<Pending>,
    #[serde(default)]
    pub can_steer: bool,
    pub root: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageRef {
    Attachment { node: i64, index: usize },
    FilePreview { node: i64, index: usize },
    Workspace(String),
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    SubAgent {
        id: String,
        agent: String,
        after: u64,
        stop: bool,
    },
    SetSubagentSettings {
        expected: subagent::settings::Settings,
        settings: subagent::settings::Settings,
    },
    DirectoryProbe {
        target: DirectoryTarget,
    },
    DirectoryUpdate {
        revision: String,
        change: DirectoryChange,
    },
    DirectoryAnswer {
        id: String,
        nonce: String,
        host: String,
        choice: DirectoryChoice,
    },
    Attached {
        request: Box<Request>,
        attachments: Vec<attachments::Attachment>,
    },
    Timeline {
        id: String,
        query: String,
        before: i64,
    },
    Continuity {
        id: String,
        action: continuity::Control,
    },
    Image {
        id: String,
        source: ImageRef,
    },
    Discover,
    PersonalFolder,
    Register {
        path: String,
    },
    UndoMemory {
        id: String,
        key: String,
    },
    Coordinate {
        request: Coordination,
    },
    AgentTransfer {
        token: String,
        chunk: String,
        done: bool,
    },
    Agent {
        id: String,
        action: String,
        value: String,
    },
    Relay {
        key: String,
        packet: Value,
    },
    Mailbox {
        key: String,
        response: Option<(String, String, String)>,
    },
    Link {
        id: String,
        peer: String,
        connected: bool,
    },
    Peer {
        token: String,
        name: String,
        arguments: Value,
    },
    CancelQuestion {
        id: String,
        node: i64,
    },
    Answer {
        id: String,
        node: i64,
        answers: Vec<ask::Answer>,
    },
    Provider {
        action: String,
        value: String,
    },
    Login {
        port: u16,
        account: String,
    },
    Callback {
        query: String,
    },
    Sync {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stream: Option<Box<StreamCursor>>,
        #[serde(default, skip_serializing_if = "is_false")]
        contact: bool,
        id: String,
        after: i64,
        revision: u64,
    },
    New {
        path: String,
        model: String,
        title: String,
    },
    /// Idempotency key is also the eventual session id, chosen by Desktop.
    Start {
        #[serde(default, skip_serializing_if = "is_false")]
        personal: bool,
        id: String,
        path: String,
        model: String,
        effort: Option<String>,
        fast: Option<bool>,
        text: String,
        mode: String,
        #[serde(default)]
        images: Vec<String>,
    },
    Submit {
        #[serde(default)]
        branch: Option<i64>,
        id: String,
        text: String,
        mode: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<String>,
    },
    Retime {
        id: String,
        key: i64,
        steer: bool,
    },
    Recall {
        id: String,
        key: i64,
        count: usize,
        bytes: usize,
    },
    Dequeue {
        id: String,
        key: i64,
    },
    Stop {
        id: String,
    },
    DeleteSession {
        id: String,
        expected: i64,
    },
    Change {
        id: String,
        field: String,
        value: String,
    },
    Tree {
        id: String,
    },
    Branch {
        id: String,
        node: i64,
        text: String,
        #[serde(default)]
        expected: Option<i64>,
    },
    Preview {
        id: String,
        node: i64,
    },
    Jump {
        id: String,
        node: i64,
        #[serde(default)]
        expected: Option<i64>,
    },
    Edit {
        id: String,
        node: i64,
        text: String,
        #[serde(default)]
        expected: Option<i64>,
    },
    Extension {
        project: Option<String>,
        id: String,
        name: String,
        input: String,
    },
    Search {
        query: String,
    },
    Browse {
        path: String,
    },
    Resume {
        id: String,
    },
    Reload,
    Shutdown,
    /// Management only: refuse to interrupt queues, jobs or delegated work.
    UpgradeShutdown,
}
impl Request {
    pub fn with_attachments(self, attachments: Vec<attachments::Attachment>) -> Self {
        if attachments.is_empty() {
            self
        } else {
            Self::Attached {
                request: Box::new(self),
                attachments,
            }
        }
    }
    pub fn sync(id: &str) -> Self {
        Self::Sync {
            stream: None,
            contact: false,
            id: id.into(),
            after: 0,
            revision: 0,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<Box<StreamCursor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<Box<LivePatch>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub host_version: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Box<metrics::Metrics>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree_cursor: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tree: Vec<TreeNode>,
    pub head: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recalled_images: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recalled_attachments: Vec<attachments::Attachment>,
    pub error: String,
    pub text: String,
    pub id: String,
    pub snapshot: Option<Snapshot>,
    pub hits: Vec<(String, Entry)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<Directory>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Directory {
    pub path: String,
    pub parent: Option<String>,
    pub children: Vec<(String, String)>,
}

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn clip(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.into()
    } else {
        format!("{}…", &s[..s.floor_char_boundary(n)])
    }
}

/// Load local image bytes once. History must not silently change when files do.
pub fn image_url(path: &std::path::Path) -> Result<Option<String>> {
    use std::io::Read;
    if !path.is_file() {
        return Ok(None);
    }
    let mut f = fs::File::open(path)?;
    let mut head = [0; 12];
    let count = f.read(&mut head)?;
    if image_mime(&head[..count]).is_none() {
        return Ok(None);
    }
    ensure!(
        f.metadata()?.len() <= MAX_IMAGE_BYTES as u64,
        "Image exceeds 8 MiB"
    );
    let mut bytes = head[..count].to_vec();
    f.take((MAX_IMAGE_BYTES + 1 - count) as u64)
        .read_to_end(&mut bytes)?;
    image_data_url(&bytes)
}

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

fn image_mime(head: &[u8]) -> Option<&'static str> {
    if head.len() < 8 {
        return None;
    }
    let mime = if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if head.starts_with(&[255, 216, 255]) {
        "jpeg"
    } else if head.starts_with(b"GIF8") {
        "gif"
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        return None;
    };
    Some(mime)
}

/// Encode clipboard and local images with the same signature and size checks.
pub fn image_data_url(bytes: &[u8]) -> Result<Option<String>> {
    use base64::Engine;
    let Some(mime) = image_mime(bytes) else {
        return Ok(None);
    };
    ensure!(bytes.len() <= MAX_IMAGE_BYTES, "Image exceeds 8 MiB");
    Ok(Some(format!(
        "data:image/{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )))
}
