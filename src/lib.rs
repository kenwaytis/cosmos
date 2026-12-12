//! Shared protocol. All effects (including extensions) live on the workspace host.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::PathBuf};

mod engine;
mod model;
mod skills;
mod store;
mod tools;
pub mod transport;

pub const TEMPLATE: &str = include_str!("../config.example.toml");
pub const VERSION: u32 = 1;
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
    pub models: Vec<Model>,
    #[serde(default)]
    pub hosts: Vec<Host>,
    #[serde(default)]
    pub extensions: Vec<Extension>,
    #[serde(default)]
    pub instructions: String,
}
impl Config {
    pub fn load() -> Result<Self> {
        let path = home().join("config.toml");
        Self::parse(&fs::read_to_string(&path)?).with_context(|| path.display().to_string())
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut c: Self = toml::from_str(text)?;
        ensure!(!c.models.is_empty(), "define at least one [[models]]");
        let mut names = std::collections::HashSet::new();
        for m in &c.models {
            ensure!(
                names.insert(&m.name) && !m.name.is_empty(),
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
                matches!(m.api.as_str(), "" | "openai" | "anthropic"),
                "unsupported API {}",
                m.api
            );
        }
        let mut seen = vec!["read", "write", "edit", "shell"];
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
pub struct Session {
    pub id: String,
    pub path: String,
    pub title: String,
    pub model: String,
    pub state: String,
    pub updated: i64,
    pub archived: bool,
    pub pinned: bool,
    pub queued: u32,
    pub tokens: u64,
    pub last: i64,
    pub parent: Option<String>,
    #[serde(default)]
    pub activity: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Entry {
    pub seq: i64,
    pub at: i64,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub data: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Live {
    pub text: String,
    pub action: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub id: i64,
    pub text: String,
    pub mode: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub revision: u64,
    pub sessions: Vec<Session>,
    pub models: Vec<String>,
    pub extensions: Vec<Extension>,
    pub id: String,
    pub entries: Vec<Entry>,
    pub live: Live,
    pub queue: Vec<Pending>,
    pub root: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Sync {
        id: String,
        after: i64,
        revision: u64,
    },
    New {
        path: String,
        model: String,
        title: String,
    },
    Submit {
        id: String,
        text: String,
        mode: String,
    },
    Dequeue {
        id: String,
        key: i64,
    },
    Stop {
        id: String,
    },
    Change {
        id: String,
        field: String,
        value: String,
    },
    Fork {
        id: String,
        through: i64,
    },
    Extension {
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
}
impl Request {
    pub fn sync(id: &str) -> Self {
        Self::Sync {
            id: id.into(),
            after: 0,
            revision: 0,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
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
