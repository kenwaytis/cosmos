//! Host-side registry. A route is a model selection, never a session identity.
use super::*;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
#[cfg(any(windows, test))]
mod appx;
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
            Pi => "RPC stream steer tools extensions compact resume effort",
            Codex => "App-Server stream steer tools approvals resume effort",
            Claude => "Stream-JSON steer tools approvals resume MCP effort",
        }
    }
    fn route(self, model: &str) -> String {
        format!("agent:{}/{}", self.id(), model)
    }
}
#[derive(Clone)]
pub(super) struct Driver {
    pub(super) kind: Adapter,
    sources: Vec<AgentSource>,
    config: managed::Config,
    path: PathBuf,
    version: String,
    models: Vec<Capability>,
    catalog_ready: bool,
    status: String,
}
#[derive(Clone)]
pub(super) struct Registry(Vec<Driver>);
impl Registry {
    pub(super) fn has_app(&self) -> bool {
        self.0
            .iter()
            .any(|d| d.sources.iter().any(|s| s.id == "desktop_app"))
    }
    pub(super) fn installed(&self, id: &str) -> bool {
        self.0
            .iter()
            .any(|d| d.kind.id() == id && !d.path.as_os_str().is_empty())
    }
    pub(super) fn sources(&self, id: &str) -> Vec<AgentSource> {
        self.0
            .iter()
            .find(|d| d.kind.id() == id)
            .map(|d| d.sources.clone())
            .unwrap_or_default()
    }
    pub(super) fn reload(&mut self, id: &str) -> Result<()> {
        self.replace(Driver::load(adapter(id)?));
        Ok(())
    }
    pub(super) fn update_config(&mut self, id: &str, config: managed::Config) {
        if let Some(d) = self.0.iter_mut().find(|d| d.kind.id() == id) {
            d.config = config;
        }
    }
    pub(super) fn keep_newer(&mut self, current: &Self) {
        for (d, live) in self.0.iter_mut().zip(&current.0) {
            if d.config.preference != live.config.preference
                || d.config.current != live.config.current
                || d.config.custom != live.config.custom
            {
                *d = live.clone();
            } else {
                d.config = live.config.clone();
            }
        }
    }

    pub(super) fn new() -> Self {
        Self(
            [Cell, Pi, Codex, Claude]
                .into_iter()
                .map(Driver::load)
                .collect(),
        )
    }
    pub(super) async fn discover(mut self) -> Self {
        futures_util::future::join_all(
            self.0
                .iter_mut()
                .filter(|d| d.kind != Cell && d.path.is_file())
                .map(Driver::detect),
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
                sources: d.sources.clone(),
                preference: d.config.preference.clone(),
                custom_path: d.config.custom.clone(),
                managed: d.config.current.clone(),
                latest: d.config.latest.clone(),
                previous: d.config.previous.clone(),
                auto_update: d.config.auto_update,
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
                    .filter(|f| *f != "steer" || d.supports_steer())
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
    pub(super) fn replace(&mut self, d: Driver) {
        let kind = d.kind;
        if let Some(slot) = self.0.iter_mut().find(|s| s.kind == kind) {
            *slot = d;
        }
    }
    pub(super) async fn refresh(id: &str) -> Result<Driver> {
        let kind = adapter(id)?;
        let mut d = Driver::load(kind);
        if d.path.is_file() {
            d.detect().await;
        }
        Ok(d)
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
fn sources(kind: Adapter, config: &managed::Config) -> Vec<AgentSource> {
    let mut found = vec![];
    let mut add = |source: &str, name: &str, path: PathBuf| {
        if !path.is_absolute() || !path.is_file() {
            return;
        }
        let path = path.display().to_string();
        if source.is_empty() && found.iter().any(|s: &AgentSource| s.path == path) {
            return;
        }
        found.push(AgentSource {
            id: if source.is_empty() {
                format!("external:{path}")
            } else {
                source.into()
            },
            name: name.into(),
            path,
        });
    };
    if kind == Cell {
        if let Ok(p) = std::env::current_exe() {
            add("builtin", "Built in", p)
        }
        return found;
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
        add("", "System installation", exe);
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
            add("", "npm", candidate);
        }
    }
    #[cfg(windows)]
    if kind == Codex
        && let Some(local) = dirs::data_local_dir()
    {
        add(
            "",
            "System installation",
            local.join("Programs/OpenAI/Codex/bin/codex.exe"),
        );
    }
    if let Some(path) = config.binary(id) {
        add("managed", "Cosmos managed", path);
    }
    #[cfg(windows)]
    if kind == Codex {
        for path in appx::candidates() {
            add("desktop_app", "ChatGPT App", path);
        }
    }
    if !config.custom.is_empty() {
        add("custom", "Custom path", config.custom.clone().into());
    }
    found
}
fn adapter(id: &str) -> Result<Adapter> {
    [Pi, Codex, Claude]
        .into_iter()
        .find(|k| k.id() == id)
        .context("Unknown agent")
}
pub(super) async fn verify(id: &str, path: PathBuf, version: &str) -> Result<()> {
    let mut d = Driver::load(adapter(id)?);
    d.path = path;
    timeout(Duration::from_secs(25), d.probe(false))
        .await
        .context("Agent verification timeout")??;
    ensure!(
        d.version
            .split_whitespace()
            .any(|s| s.trim_start_matches('v') == version),
        "Installed agent version mismatch: {}",
        d.version
    );
    Ok(())
}
impl Driver {
    fn load(kind: Adapter) -> Self {
        let config = managed::Config::read(kind.id()).unwrap_or_else(|_| managed::Config {
            preference: "invalid".into(),
            ..Default::default()
        });
        let sources = sources(kind, &config);
        let path = sources
            .iter()
            .find(|s| config.accepts(s))
            .map(|s| PathBuf::from(&s.path))
            .unwrap_or_default();
        let status = if path.as_os_str().is_empty() && config.preference != "auto" {
            "Preferred source unavailable"
        } else if path.as_os_str().is_empty() {
            "Not found"
        } else if kind == Cell {
            "Built in"
        } else {
            "Native config · not checked"
        };
        Self {
            kind,
            path,
            sources,
            config,
            version: if kind == Cell {
                env!("CARGO_PKG_VERSION").into()
            } else {
                String::new()
            },
            models: vec![],
            catalog_ready: false,
            status: status.into(),
        }
    }
    async fn detect(&mut self) {
        self.catalog_ready = false;
        let mut first = None;
        for candidate in self.sources.clone() {
            if !self.config.accepts(&candidate) {
                continue;
            }
            self.path = candidate.path.into();
            self.models.clear();
            self.version.clear();
            match timeout(Duration::from_secs(20), self.probe(true)).await {
                Ok(Ok(())) => {
                    self.catalog_ready = true;
                    self.status = format!(
                        "Protocol OK · {} models · {}",
                        self.models.len(),
                        self.status
                    );
                    return;
                }
                Ok(Err(_)) => self.status = "Probe failed · check CLI and native settings".into(),
                Err(_) => self.status = "Probe timed out".into(),
            }
            self.models.clear();
            first.get_or_insert_with(|| self.clone());
            // An explicit source can have several layouts, never try a different source.
            if !matches!(self.config.preference.as_str(), "auto" | "desktop_app") {
                break;
            }
        }
        if let Some(driver) = first {
            *self = driver;
        }
    }

    // Older CLIs may accept input but omit the consumption receipt. Never
    // silently reissue an accepted prompt as a follow-up on those versions.
    fn supports_steer(&self) -> bool {
        let minimum = match self.kind {
            Cell | Pi => return true,
            Codex => semver::Version::new(0, 147, 0),
            Claude => semver::Version::new(2, 1, 119),
        };
        self.version
            .split_whitespace()
            .find_map(|v| semver::Version::parse(v.trim_start_matches('v')).ok())
            .is_some_and(|v| v >= minimum)
    }
    fn command(&self) -> Result<Command> {
        #[cfg(windows)]
        let updated = if self.kind == Codex
            && !self.path.is_file()
            && self
                .sources
                .iter()
                .any(|s| s.id == "desktop_app" && Path::new(&s.path) == self.path)
        {
            appx::candidates().into_iter().find(|p| p.is_file())
        } else {
            None
        };
        #[cfg(windows)]
        let path = updated.as_ref().unwrap_or(&self.path);
        #[cfg(not(windows))]
        let path = &self.path;
        ensure!(
            path.is_file(),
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
            Command::new(path)
        };
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        if self.kind == Claude && path.starts_with(home().join("agents/claude")) {
            cmd.env("DISABLE_AUTOUPDATER", "1");
        }
        cmd.kill_on_drop(true).stderr(Stdio::null());
        Ok(cmd)
    }
    async fn probe(&mut self, list_models: bool) -> Result<()> {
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
        // An installation needs a working protocol, not an account or a model list.
        if !list_models {
            match self.kind {
                Codex => rpc.codex_init().await?,
                Claude => {
                    rpc.request(claude_init()).await?;
                }
                Pi => {
                    rpc.request(json!({"id":"state","type":"get_state"}))
                        .await?;
                }
                Cell => unreachable!(),
            }
            rpc.close().await;
            return Ok(());
        }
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
    personal_digest: Option<String>,
    pub token: String,
}
impl Turn {
    pub fn supports_steer(&self) -> bool {
        self.driver.supports_steer()
    }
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
#[derive(Debug)]
pub(super) struct CatalogNotReady(Adapter);

impl std::fmt::Display for CatalogNotReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} model catalog not ready; refresh agent discovery before resuming",
            self.0.name()
        )
    }
}
impl std::error::Error for CatalogNotReady {}

impl Driver {
    fn check_bound_catalog(&self, choice: &delegation::Choice) -> Result<()> {
        if self.kind == Cell {
            return Ok(());
        }
        let model = choice.model.strip_prefix(&self.kind.route(""));
        ensure!(
            choice.agent == self.kind.id()
                && choice.route == choice.model
                && model.is_some_and(|id| !id.starts_with('-')
                    && !id.chars().any(char::is_control)
                    && id.len() <= 256),
            "Invalid native delegation route"
        );
        ensure!(
            !self.path.as_os_str().is_empty(),
            "{} is not installed or its selected source is unavailable",
            self.kind.name()
        );
        let concrete = model.is_some_and(|id| !id.is_empty());
        ensure!(
            choice
                .effort
                .as_deref()
                .is_none_or(|effort| concrete && !matches!(effort, "" | "auto")),
            "Unsupported delegation effort"
        );
        if concrete && !self.catalog_ready {
            return Err(CatalogNotReady(self.kind).into());
        }
        Ok(())
    }
}

impl State {
    pub(super) fn bound_choice(&self, session: &Session) -> Result<Option<&delegation::Choice>> {
        let choice = self
            .store
            .next_pending(&session.id)?
            .and_then(|p| p.delegation.as_deref());
        if let Some(choice) = choice {
            ensure!(
                choice.model == session.model,
                "Delegation model changed before execution"
            );
            self.registry
                .resolve(&choice.model)
                .check_bound_catalog(choice)?;
        }
        Ok(choice)
    }

    pub(super) fn selection(&self, providers: &providers::Providers, id: &str) -> Result<Turn> {
        let mut session = self.store.get(id)?;
        let choice = self.bound_choice(&session)?;
        let driver = self.registry.resolve(&session.model);
        let (catalog, _, agents) = self.registry.catalog(providers, &self.config);
        if session.follow_personal
            && let Some(c) = self.store.defaults.get("cosmos")
        {
            c.validate(&agents, &catalog)?;
        }
        if let Some(choice) = choice {
            choice.validate(&agents, &catalog)?;
        }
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
        if let Some(effort) = choice.and_then(|c| c.effort.as_ref()) {
            // Validation above guarantees this exact level is still supported.
            // Durable delegation wins over later session parameter edits.
            session.effort.clone_from(effort);
            session.custom_parameters = true;
        }
        let cursor = self.store.cursor(id, driver.kind.id())?;
        Ok(Turn {
            personal_digest: self.store.personal_digest(id, driver.kind.id())?,
            driver,
            session,
            capability,
            cursor,
            token: uuid::Uuid::new_v4().to_string(),
        })
    }
}
