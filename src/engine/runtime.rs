//! Host-side registry. A route is a model selection, never a session identity.
use super::*;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
mod drivers;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Adapter {
    Cell,
    Pi,
    Codex,
    Claude,
}
use Adapter::*;
impl Adapter {
    pub(super) fn id(self) -> &'static str {
        match self {
            Cell => "cell",
            Pi => "pi",
            Codex => "codex",
            Claude => "claude",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Cell => "Cosmos Cell",
            Pi => "Pi",
            Codex => "Codex",
            Claude => "Claude Code",
        }
    }
    fn features(self) -> &'static str {
        match self {
            Cell => "stream tools ask steer compact cache vision",
            Pi => "RPC stream tools extensions compact resume effort",
            Codex => "App-Server stream tools approvals resume effort",
            Claude => "Stream-JSON tools approvals resume MCP effort",
        }
    }
    fn route(self, model: &str) -> String {
        format!("agent:{}/{}", self.id(), model)
    }
}
#[derive(Clone)]
pub(super) struct Driver {
    kind: Adapter,
    path: PathBuf,
    version: String,
    models: Vec<Capability>,
    status: String,
}
#[derive(Clone)]
pub(super) struct Registry(Vec<Driver>);
impl Registry {
    pub(super) fn new() -> Self {
        Self(
            [Cell, Pi, Codex, Claude]
                .into_iter()
                .map(|kind| {
                    let path = locate(kind).unwrap_or_default();
                    let status = if path.as_os_str().is_empty() {
                        "Not found"
                    } else if kind == Cell {
                        "Built in"
                    } else {
                        "Native config · not checked"
                    };
                    Driver {
                        kind,
                        path,
                        version: if kind == Cell {
                            env!("CARGO_PKG_VERSION").into()
                        } else {
                            String::new()
                        },
                        models: vec![],
                        status: status.into(),
                    }
                })
                .collect(),
        )
    }
    pub(super) async fn discover(mut self) -> Self {
        futures_util::future::join_all(
            self.0
                .iter_mut()
                .filter(|d| d.kind != Cell && d.path.is_file())
                .map(|d| async move {
                    d.status = match timeout(Duration::from_secs(20), d.probe()).await {
                        Ok(Ok(())) => {
                            format!("Protocol OK · {} models · {}", d.models.len(), d.status)
                        }
                        Ok(Err(_)) => "Probe failed · check CLI and native settings".into(),
                        Err(_) => "Probe timed out".into(),
                    };
                }),
        )
        .await;
        self
    }
    pub(super) fn catalog(
        &self,
        providers: &providers::Providers,
        cfg: &Config,
    ) -> (Catalog, Vec<String>, Vec<AgentInfo>) {
        let (mut cat, models) = providers.available(cfg);
        let mut routes: Vec<_> = models
            .into_iter()
            .filter(|m| m.capabilities.visible())
            .map(|m| m.name)
            .collect();
        let mut agents = vec![];
        for d in &self.0 {
            let mut info = AgentInfo {
                setup: match d.kind {
                    Cell => "",
                    Pi => "https://pi.dev/",
                    Codex => "https://developers.openai.com/codex/cli/",
                    Claude => "https://code.claude.com/docs/en/setup",
                }
                .into(),
                id: d.kind.id().into(),
                name: d.kind.name().into(),
                features: d
                    .kind
                    .features()
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
                version: d.version.clone(),
                path: d.path.display().to_string(),
                status: d.status.clone(),
                ..Default::default()
            };
            if d.kind == Cell {
                info.routes = routes.clone();
                if !cfg.cell {
                    info.status = "Disabled".into();
                }
            } else if !info.path.is_empty() {
                for mut c in std::iter::once(Capability {
                    display: "Native default".into(),
                    ..Default::default()
                })
                .chain(d.models.iter().cloned())
                {
                    let name = d.kind.route(&c.id);
                    if cat.metadata.contains_key(&name) {
                        continue;
                    }
                    c.provider = info.name.clone();
                    c.route = name.clone();
                    cat.metadata.insert(name.clone(), c);
                    info.routes.push(name.clone());
                    routes.push(name);
                }
            }
            agents.push(info);
        }
        (cat, routes, agents)
    }
    pub(super) fn resolve(&self, route: &str) -> Driver {
        self.0
            .iter()
            .find(|d| d.kind != Cell && route.starts_with(&d.kind.route("")))
            .unwrap_or(&self.0[0])
            .clone()
    }
}

// Never run a .cmd through cmd.exe, nor search the untrusted project directory.
fn locate(kind: Adapter) -> Option<PathBuf> {
    if kind == Cell {
        return std::env::current_exe().ok();
    }
    let id = kind.id();
    let mut dirs: Vec<_> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    if let Some(home) = dirs::home_dir() {
        dirs.extend([
            home.join(".local/bin"),
            home.join(".pi/agent/bin"),
            home.join("AppData/Roaming/npm"),
        ]);
    }
    for dir in dirs {
        let exe = dir.join(format!("{id}{}", std::env::consts::EXE_SUFFIX));
        if exe.is_file() {
            return Some(exe);
        }
        if cfg!(windows) {
            let npm = dir.join("node_modules");
            let candidate = match kind {
                Claude => npm.join("@anthropic-ai/claude-code/bin/claude.exe"),
                Codex => {
                    let arch = std::env::consts::ARCH;
                    let tag = if arch == "aarch64" { "arm64" } else { "x64" };
                    npm.join(format!("@openai/codex/node_modules/@openai/codex-win32-{tag}/vendor/{arch}-pc-windows-msvc/bin/codex.exe"))
                }
                Pi => {
                    let install = dir.join("../install");
                    let v = fs::read_to_string(install.join("current-version")).unwrap_or_default();
                    let v = v.trim();
                    if v.is_empty()
                        || !v
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                        || v.contains("..")
                    {
                        continue;
                    }
                    install.join(format!("releases/{v}/node_modules/@earendil-works/pi-coding-agent/dist/bundle/cli.js"))
                }
                _ => continue,
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
impl Driver {
    fn command(&self) -> Result<Command> {
        ensure!(
            self.path.is_file(),
            "{} is not installed on this Host",
            self.kind.name()
        );
        let mut cmd = if self.path.extension().is_some_and(|e| e == "js") {
            let node = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .filter(|p| p.is_absolute())
                .map(|p| p.join("node.exe"))
                .find(|p| p.is_file())
                .context("Node.js not installed")?;
            let mut c = Command::new(node);
            c.arg(&self.path);
            c
        } else {
            Command::new(&self.path)
        };
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        cmd.kill_on_drop(true).stderr(Stdio::null());
        Ok(cmd)
    }
    async fn probe(&mut self) -> Result<()> {
        let mut cmd = self.command()?;
        cmd.current_dir(home());
        let out = cmd.arg("--version").stdin(Stdio::null()).output().await?;
        ensure!(out.status.success(), "version probe failed");
        self.version = clip(String::from_utf8_lossy(&out.stdout).trim(), 80);
        let mut cmd = self.command()?;
        cmd.current_dir(home());
        let mut rpc = match self.kind {
            Pi => {
                cmd.args([
                    "--mode",
                    "rpc",
                    "--no-session",
                    "--no-extensions",
                    "--no-mcp",
                ]);
                Pipe::open(cmd)?
            }
            Codex => {
                cmd.arg("app-server");
                Pipe::open(cmd)?
            }
            Claude => {
                claude_args(&mut cmd);
                Pipe::open(cmd)?
            }
            Cell => unreachable!(),
        };
        self.status = "Native config · auth not verified".into();
        let rows = match self.kind {
            Pi => rpc
                .request(json!({"id":"models","type":"get_available_models"}))
                .await?["data"]["models"]
                .clone(),
            Codex => {
                rpc.codex_init().await?;
                if let Ok(account) = rpc
                    .request(
                        json!({"id":3,"method":"account/read","params":{"refreshToken":false}}),
                    )
                    .await
                {
                    let state = &account["result"];
                    self.status = if !state["account"].is_null() {
                        "Native account present"
                    } else if state["requiresOpenaiAuth"] == true {
                        "Sign-in required"
                    } else {
                        "Native provider"
                    }
                    .into();
                }
                rpc.request(json!({"id":2,"method":"model/list","params":{}}))
                    .await?["result"]["data"]
                    .clone()
            }
            Claude => rpc.request(claude_init()).await?["response"]["response"]["models"].clone(),
            Cell => unreachable!(),
        };
        for m in rows.as_array().context("unsupported model protocol")? {
            let id = match self.kind {
                Pi => format!("{}/{}", text(&m["provider"]), text(&m["id"])),
                Codex => text(&m["model"]).into(),
                _ => text(&m["value"]).into(),
            };
            if id.is_empty()
                || id.starts_with('-')
                || id.chars().any(char::is_control)
                || id.len() > 256
            {
                continue;
            }
            let mut cap = Capability {
                context: m["contextWindow"].as_u64(),
                display: id.clone(),
                id,
                ..Default::default()
            };
            if self.kind == Pi && m["reasoning"] == true {
                // The Pi models.ts contract: null disables; extended levels
                // require an explicit mapping, not just a reasoning flag.
                let mapping = &m["thinkingLevelMap"];
                cap.levels = ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
                    .into_iter()
                    .filter(|k| match mapping.get(*k) {
                        Some(v) => !v.is_null(),
                        None => !matches!(*k, "xhigh" | "max"),
                    })
                    .map(str::to_owned)
                    .collect();
            } else if self.kind == Claude && m["supportsEffort"] == true {
                cap.levels = m["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|l| l.as_str().map(str::to_owned))
                    .collect();
            }
            if !cap.levels.is_empty() {
                cap.levels.insert(0, "auto".into());
                cap.default_level = "auto".into();
            }
            if self.kind == Codex {
                if m["hidden"] == true {
                    continue;
                }
                cap.priority = m["serviceTiers"]
                    .as_array()
                    .is_some_and(|tiers| tiers.iter().any(|t| t["id"] == "priority"));
                cap.levels = m["supportedReasoningEfforts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r["reasoningEffort"].as_str().map(str::to_owned))
                    .collect();
                cap.default_level = text(&m["defaultReasoningEffort"]).into();
            }
            self.models.push(cap);
        }
        rpc.close().await;
        Ok(())
    }
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn claude_args(cmd: &mut Command) {
    cmd.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
    ]);
}
fn claude_init() -> Value {
    json!({"type":"control_request","request_id":"init","request":{"subtype":"initialize","hooks":{}}})
}
struct Pipe {
    child: Child,
    output: Lines<BufReader<ChildStdout>>,
    input: ChildStdin,
}
impl Pipe {
    fn open(mut cmd: Command) -> Result<Self> {
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        Ok(Self {
            output: BufReader::new(child.stdout.take().unwrap()).lines(),
            input: child.stdin.take().unwrap(),
            child,
        })
    }
    async fn send(&mut self, v: Value) -> Result<()> {
        let mut b = serde_json::to_vec(&v)?;
        b.push(b'\n');
        self.input.write_all(&b).await?;
        self.input.flush().await?;
        Ok(())
    }
    async fn next(&mut self) -> Result<Value> {
        loop {
            let line = self.output.next_line().await?.context(
                "Agent closed protocol stream; check CLI version, auth and native session",
            )?;
            if !line.trim().is_empty() {
                return serde_json::from_str(&line).context("invalid agent protocol frame");
            }
        }
    }
    async fn request(&mut self, msg: Value) -> Result<Value> {
        let id = msg["id"].clone();
        self.send(msg).await?;
        timeout(Duration::from_secs(45), async {
            loop {
                let v = self.next().await?;
                if (!id.is_null() && v["id"] == id && v["method"].is_null())
                    || (id.is_null() && v["response"]["request_id"] == "init")
                {
                    ensure!(
                        v["error"].is_null()
                            && v["success"] != false
                            && v["response"]["subtype"] != "error",
                        "Agent rejected request: {}",
                        clip(&v["error"].to_string(), 512)
                    );
                    return Ok(v);
                }
            }
        })
        .await
        .context("agent handshake timeout")?
    }
    async fn codex_init(&mut self) -> Result<()> {
        self.request(json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"cosmos","title":"Cosmos","version":env!("CARGO_PKG_VERSION")}}})).await?;
        self.send(json!({"method":"initialized"})).await
    }
    async fn close(mut self) {
        drop(self.input);
        if timeout(Duration::from_secs(2), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }
}

/// A turn freezes the route at durable queue admission, even if the user selects another adapter.
pub(super) struct Turn {
    pub driver: Driver,
    pub session: Session,
    pub capability: Capability,
    pub cursor: Option<(String, i64)>,
    pub token: String,
}
impl Turn {
    pub fn agent(&self) -> &'static str {
        self.driver.kind.id()
    }
    pub fn metadata(&self) -> Value {
        json!({"executor":self.agent(),"model":self.session.model,"effort":self.session.effort,"fast":self.session.fast})
    }
    pub async fn execute(
        &self,
        engine: &Engine,
        item: Pending,
        cancel: &CancellationToken,
        meter: &metrics::Meter,
    ) -> Result<()> {
        if item.mode == "shell" {
            return engine.host_shell(&self.session, item, cancel, meter).await;
        }
        match self.driver.kind {
            Cell => engine.cell_turn(self, item, cancel, meter).await,
            _ => self.external(engine, item, cancel).await,
        }
    }
}
impl State {
    pub(super) fn selection(&self, providers: &providers::Providers, id: &str) -> Result<Turn> {
        let mut session = self.store.get(id)?;
        let driver = self.registry.resolve(&session.model);
        let (catalog, _, _) = self.registry.catalog(providers, &self.config);
        let mut capability = catalog
            .metadata
            .get(&session.model)
            .cloned()
            .unwrap_or_default();
        // Live probes can be offline at restart. Never silently substitute a native default.
        if driver.kind != Cell && capability.route.is_empty() {
            capability.id = session
                .model
                .strip_prefix(&driver.kind.route(""))
                .unwrap_or_default()
                .into();
            capability.route = session.model.clone();
            ensure!(
                !capability.id.starts_with('-') && !capability.id.chars().any(char::is_control),
                "Invalid native model"
            );
        }
        self.store.parameters(&mut session, &capability)?;
        let cursor = self.store.cursor(id, driver.kind.id())?;
        Ok(Turn {
            driver,
            session,
            capability,
            cursor,
            token: uuid::Uuid::new_v4().to_string(),
        })
    }
}
