//! The host owns discovery, model resolution and authentication. Only sanitized
//! metadata crosses the snapshot boundary. Never use a configured URL for OAuth.
use crate::{
    auth::{PendingLogin, Vault},
    *,
};
use reqwest::Client;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
mod center;
mod mimo;
pub use mimo::MIMO_PRESETS;
pub(crate) const GO: &str = "https://opencode.ai/inference/go/openai/v1";
pub(crate) const OPENROUTER: &str = "https://openrouter.ai/api/v1";
pub const CHANNEL_PRESETS: [(&str, &str); 4] = [
    MIMO_PRESETS[0],
    MIMO_PRESETS[1],
    ("OpenCode Go", GO),
    ("OpenRouter", OPENROUTER),
];
impl Model {
    pub(crate) fn chat_base(&self) -> Option<&str> {
        self.url
            .strip_suffix("/chat/completions")
            .filter(|_| matches!(self.api.as_str(), "" | "openai"))
    }
}
mod profiles;
pub(crate) use center::Channel;
pub use center::{ChannelInfo, ModelPreferences};
pub(crate) use profiles::Profile;
const CHAT: &str = "https://api.openai.com/v1/responses";
const DEEP: &str = "https://api.deepseek.com/chat/completions";
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Capability {
    pub profile: bool,
    pub channel: String,
    pub supports_max_tokens: bool,
    pub provider: String,
    pub id: String,
    pub display: String,
    pub context: Option<u64>,
    pub maximum: Option<u64>,
    pub output: Option<u64>,
    pub vision: bool,
    pub levels: Vec<String>,
    pub default_level: String,
    pub parallel: Option<bool>,
    pub priority: bool,
    pub recommended: Option<u64>,
    pub context_chars: Option<usize>,
    pub reported_maximum: bool,
    pub preferences: ModelPreferences,
    pub route: String,
}
impl Capability {
    fn name(&self) -> String {
        format!("{}/{}", self.provider, self.id)
    }
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct AccountInfo {
    pub client: String,
    pub label: String,
    pub connected: bool,
    #[serde(default)]
    pub needs_consent: bool,
    pub active: bool,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub profiles_supported: bool,
    /// Known unusable for new policy selections. Keep the ordinary catalog
    /// intact: manual sessions can still select a route to configure it.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub routing_blocked: std::collections::BTreeSet<String>,
    pub metadata: BTreeMap<String, Capability>,
    pub channels: Vec<ChannelInfo>,
    pub directory: Vec<String>,
    pub deepseek: bool,
    pub from_env: bool,
    pub accounts: Vec<AccountInfo>,
    pub preferred: String,
    /// Empty follows the session; "off" disables the extra request.
    pub title_route: String,
    pub title_effort: String,
    pub status: String,
    pub refreshed: i64,
}
fn parse(raw: Value, chat: bool) -> Result<Vec<Capability>> {
    let supplement: Vec<Value> = serde_json::from_str(include_str!("subscription.json"))?;
    let mut out = vec![];
    let mut ids = std::collections::HashSet::new();
    for row in raw[if chat { "models" } else { "data" }]
        .as_array()
        .context("Invalid model catalog")?
    {
        if chat && row["visibility"] != "list" {
            continue;
        }
        let id = row[if chat { "slug" } else { "id" }]
            .as_str()
            .context("Missing model ID")?;
        ensure!(
            !id.trim().is_empty() && !id.chars().any(char::is_control) && ids.insert(id),
            "Invalid model ID"
        );
        let base = supplement
            .iter()
            .find(|v| chat && v["slug"] == id)
            .unwrap_or(&Value::Null);
        let get = |k: &str| {
            let valid = match k {
                "input_modalities" | "supported_reasoning_levels" => row[k].is_array(),
                "supports_parallel_tool_calls" => row[k].is_boolean(),
                _ => row[k].is_string(),
            };
            if valid { &row[k] } else { &base[k] }
        };
        let num = |k: &str| {
            row[k]
                .as_u64()
                .filter(|n| *n > 0)
                .or_else(|| base[k].as_u64())
        };
        let efforts = if chat {
            get("supported_reasoning_levels")
        } else {
            &row["effort"]["supported_levels"]
        };
        let mut levels: Vec<_> = efforts
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["effort"].as_str().or_else(|| v.as_str()))
            .map(|e| if e == "off" { "none" } else { e })
            .filter(|e| {
                !chat
                    || matches!(
                        *e,
                        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                    )
            })
            .map(str::to_string)
            .collect();
        let mut seen = std::collections::HashSet::new();
        levels.retain(|l| !l.is_empty() && seen.insert(l.clone()));
        if !chat && !levels.is_empty() && !levels.iter().any(|e| e == "none") {
            levels.insert(0, "none".into())
        }
        let default = if chat {
            get("default_reasoning_level")
        } else {
            &row["effort"]["default_level"]
        };
        out.push(Capability {
            provider: if chat { "OpenAI" } else { "DeepSeek" }.into(),
            id: id.into(),
            display: row[if chat { "display_name" } else { "name" }]
                .as_str()
                .unwrap_or(id)
                .into(),
            context_chars: None,
            recommended: row["context_window"].as_u64().filter(|n| *n > 0),
            reported_maximum: row["max_context_window"].as_u64().is_some_and(|n| n > 0),
            preferences: Default::default(),
            route: String::new(),
            context: num("context_window"),
            maximum: num("max_context_window"),
            output: num("max_output_tokens"),
            vision: get("input_modalities")
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == "image")),
            default_level: default
                .as_str()
                .map(|d| if d == "off" { "none" } else { d })
                .filter(|d| levels.iter().any(|l| l == d))
                .or_else(|| levels.first().map(String::as_str))
                .unwrap_or_default()
                .into(),
            levels,
            parallel: get("supports_parallel_tool_calls").as_bool(),
            priority: chat
                && row["service_tiers"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|t| t["id"] == "priority")),
            ..Default::default()
        });
    }
    Ok(out)
}
#[derive(Default)]
struct State {
    vault: Vault,
    login: Option<PendingLogin>,
    paused: std::collections::HashSet<String>,
    status: String,
    refreshed: i64,
}
#[derive(Clone)]
pub struct Providers {
    state: Arc<Mutex<State>>,
    gate: Arc<tokio::sync::Mutex<()>>,
    pub http: Client,
}
impl Providers {
    pub fn new(cell: bool) -> Result<Self> {
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                vault: if cell {
                    Vault::load()?
                } else {
                    Vault::default()
                },
                ..Default::default()
            })),
            gate: Default::default(),
            http: Client::builder()
                .user_agent(concat!("Cosmos/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(180))
                .build()?,
        })
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn change(&self, f: impl FnOnce(&mut Vault)) -> Result<()> {
        let mut s = self.lock();
        let mut v = s.vault.clone();
        f(&mut v);
        v.save()?;
        s.vault = v;
        Ok(())
    }
    pub(crate) fn deepseek_key(&self) -> Option<String> {
        self.lock().vault.key()
    }
    pub fn key(&self) -> Result<String> {
        self.deepseek_key()
            .context("Configure a DeepSeek API key on this host")
    }
    pub fn available(&self, cfg: &Config) -> (Catalog, Vec<Model>) {
        if !cfg.cell {
            return (Catalog::default(), vec![]);
        }
        let state = self.lock();
        let v = &state.vault;
        let mut cat = Catalog {
            profiles_supported: true,
            deepseek: v.key().is_some(),
            from_env: v.key.is_empty() && v.key().is_some(),
            preferred: v.preferred.clone(),
            title_route: v.title_route.clone(),
            title_effort: v.title_effort.clone(),
            status: state.status.clone(),
            refreshed: state.refreshed,
            ..Default::default()
        };
        if state.paused.contains(&v.active) {
            cat.status = "subscription_sharing_usage_limit_exceeded".into();
        }
        for g in &v.grants {
            cat.accounts.push(AccountInfo {
                client: g.client.clone(),
                label: format!(
                    "{} · {}",
                    g.email,
                    &g.client[g
                        .client
                        .floor_char_boundary(g.client.len().saturating_sub(6))..]
                ),
                connected: g.signed_in(),
                needs_consent: g.needs_consent(),
                active: v.active == g.client,
            })
        }
        let mut models = cfg.models.clone();
        for m in &mut models {
            if matches!(
                m.url.as_str(),
                DEEP | "https://api.deepseek.com/v1/chat/completions"
            ) && m.key_env.as_deref() == Some("DEEPSEEK_API_KEY")
            {
                m.api = "deepseek".into();
                if m.id == "deepseek-chat" && m.name == "DeepSeek" {
                    m.id = "deepseek-flash".into();
                }
                if let Some(c) = v
                    .models
                    .get("deepseek")
                    .and_then(|rows| rows.iter().find(|c| c.id == m.id))
                {
                    m.capabilities = c.clone();
                }
            }
        }
        for (k, chat) in [("deepseek", false), (v.active.as_str(), true)] {
            if k.is_empty() || (!chat && !cat.deepseek) {
                continue;
            }
            for c in v.models.get(k).into_iter().flatten() {
                let mut c = c.clone();
                if chat {
                    c.provider = "OpenAI".into();
                }
                let name = c.name();
                if models.iter().any(|m| m.name == name) {
                    continue;
                }

                models.push(Model {
                    legacy_sample: false,
                    vision: c.vision,
                    name,
                    id: c.id.clone(),
                    api: if chat { "chatgpt" } else { "deepseek" }.into(),
                    url: if chat { CHAT } else { DEEP }.into(),
                    channel_key: None,
                    account: if chat { k.into() } else { String::new() },
                    capabilities: c.clone(),
                    effort: String::new(),
                    fast: false,
                    context_chars: None,
                    headers: Default::default(),
                    key_env: None,
                    extra: Value::Null,
                    stream_usage: true,
                });
            }
        }
        center::populate(&mut cat, &mut models, v);
        profiles::populate(&mut cat, &mut models, v);
        for m in &models {
            let missing = match m.api.as_str() {
                "deepseek" => !cat.deepseek,
                "chatgpt" => {
                    state.paused.contains(&m.account)
                        || !cat
                            .accounts
                            .iter()
                            .any(|a| a.client == m.account && a.connected && !a.needs_consent)
                }
                _ => {
                    m.channel_key.is_none()
                        && m.key_env.as_ref().is_some_and(|k| {
                            std::env::var(k).map_or(true, |key| key.trim().is_empty())
                        })
                }
            };
            if missing || m.extra.get("model").is_some_and(|v| v != &m.id) {
                cat.routing_blocked.insert(m.name.clone());
            }
        }
        if let Some(i) = models
            .iter()
            .position(|m| m.name == cat.preferred && m.capabilities.visible())
            .or_else(|| {
                if !cat.deepseek
                    && !v.active.is_empty()
                    && models.first().is_some_and(|m| m.api == "deepseek")
                {
                    models
                        .iter()
                        .position(|m| m.api == "chatgpt" && m.capabilities.visible())
                } else {
                    None
                }
            })
        {
            models[..=i].rotate_right(1);
        }
        models.sort_by_key(|m| !m.capabilities.visible());
        (cat, models)
    }
    pub fn check_plan(&self, id: &str) -> Result<()> {
        ensure!(
            !self.lock().paused.contains(id),
            "subscription_sharing_usage_limit_exceeded"
        );
        Ok(())
    }
    pub fn pause_plan(&self, id: &str) {
        self.lock().paused.insert(id.to_owned());
    }
    pub async fn access(&self, id: &str, rejected: Option<&str>) -> Result<String> {
        {
            let s = self.lock();
            ensure!(s.vault.active == id, "OpenAI account changed");
            if let Some(t) = s.vault.grant(id)?.access(rejected) {
                return Ok(t);
            }
        }
        // A cancelled inference must not discard an already rotated refresh token.
        let (this, id, rejected) = (self.clone(), id.to_owned(), rejected.map(str::to_string));
        tokio::spawn(async move {
            let _guard = this.gate.lock().await;
            let mut g = {
                let s = this.lock();
                ensure!(s.vault.active == id, "OpenAI account changed");
                s.vault.grant(&id)?.clone()
            };
            if let Some(t) = g.access(rejected.as_deref()) {
                return Ok(t);
            }
            let result = g.refresh(&this.http).await;
            if let Err(e) = &result {
                if !matches!(
                    e.to_string().as_str(),
                    "Sign in with OpenAI again" | "OpenAI plan usage not authorized"
                ) {
                    return result;
                }
                if !g.needs_consent() {
                    g.clear();
                }
            }
            this.change(|v| {
                if !g.signed_in() || g.needs_consent() {
                    v.active.clear();
                }
                v.put(g)
            })?;
            result
        })
        .await?
    }
    pub async fn invalidate(&self, id: &str, rejected: Option<&str>) -> Result<()> {
        let _guard = self.gate.lock().await;
        self.change(|v| {
            if let Some(g) = v
                .grants
                .iter_mut()
                .find(|g| g.client == id && g.access(None).as_deref() == rejected)
            {
                g.clear();
                if v.active == id {
                    v.active.clear();
                }
            }
        })
    }
    async fn discover(&self, id: &str) -> Result<()> {
        let chat = id != "deepseek";
        let url = if chat {
            "https://api.openai.com/v1/models?client_version=0.177.3"
        } else {
            "https://api.deepseek.com/models"
        };
        let mut key = if chat {
            self.access(id, None).await?
        } else {
            self.key()?
        };
        let send = |key: &str| {
            self.http
                .get(url)
                .timeout(Duration::from_secs(24))
                .header("Cache-Control", "no-cache")
                .bearer_auth(key)
                .send()
        };
        let mut r = send(&key).await?;
        if chat && r.status() == 401 {
            key = self.access(id, Some(&key)).await?;
            r = send(&key).await?;
        }
        if chat && r.status() == 401 {
            self.invalidate(id, Some(&key)).await?;
            anyhow::bail!("Sign in with OpenAI again");
        }
        let rows = parse(r.error_for_status()?.json().await?, chat)?;
        let _guard = self.gate.lock().await;
        let current = if chat {
            self.lock().vault.active == id
        } else {
            self.key().ok().as_ref() == Some(&key)
        };
        if current {
            self.change(|v| {
                v.models.insert(id.into(), rows);
            })?;
        }
        Ok(())
    }
    pub async fn refresh(&self) {
        let id = self.lock().vault.active.clone();
        let mut errors = vec![];
        if self.key().is_ok()
            && let Err(e) = self.discover("deepseek").await
        {
            errors.push(format!("DeepSeek: {e}"))
        }
        if !id.is_empty()
            && let Err(e) = self.discover(&id).await
        {
            errors.push(format!("OpenAI: {e}"))
        }
        let mut s = self.lock();
        s.status = errors.join(" · ");
        s.refreshed = now();
    }
    pub async fn manage(&self, req: Request) -> Result<Reply> {
        let guard = self.gate.lock().await;
        match req {
            Request::Login { port, account } => {
                let mut s = self.lock();
                s.vault.save()?;
                let (p, text) = PendingLogin::start(&s.vault, port, account)?;
                s.login = Some(p);
                return Ok(Reply {
                    text,
                    ..Default::default()
                });
            }
            Request::Callback { query } => {
                let (p, v) = {
                    let mut s = self.lock();
                    (s.login.take().context("Login expired")?, s.vault.clone())
                };
                let g = p.finish(&self.http, &query, &v).await?;
                let disabled = g.needs_consent();
                self.lock().paused.remove(&g.client);
                self.change(|v| {
                    if !disabled {
                        v.active = g.client.clone()
                    } else if v.active == g.client {
                        v.active.clear()
                    }
                    v.put(g)
                })?;
                ensure!(!disabled, "OpenAI plan usage not authorized");
            }
            Request::Provider { action, value } => match action.as_str() {
                "key" => {
                    ensure!(
                        value.is_ascii()
                            && value.len() < 4096
                            && !value.chars().any(char::is_whitespace),
                        "Invalid API key"
                    );
                    // Do not replace a working key if a pasted replacement is invalid.
                    let rows = if value.is_empty() {
                        None
                    } else {
                        let r = self
                            .http
                            .get("https://api.deepseek.com/models")
                            .bearer_auth(&value)
                            .timeout(Duration::from_secs(24))
                            .send()
                            .await?;
                        ensure!(r.status() != 401, "Invalid API key");
                        Some(parse(r.error_for_status()?.json().await?, false)?)
                    };
                    self.change(|v| {
                        v.key = value;
                        v.models.remove("deepseek");
                        if let Some(rows) = rows {
                            v.models.insert("deepseek".into(), rows);
                        }
                    })?;
                }
                "switch" => {
                    ensure!(
                        self.lock().vault.grant(&value)?.signed_in(),
                        "Sign in with OpenAI again"
                    );
                    ensure!(
                        !self.lock().vault.grant(&value)?.needs_consent(),
                        "OpenAI plan usage not authorized"
                    );
                    self.change(|v| v.active = value)?;
                }
                "logout" => {
                    let g = self.lock().vault.grant(&value)?.clone();
                    self.change(|v| {
                        if v.active == value {
                            v.active.clear()
                        }
                        let mut g = g.clone();
                        g.clear();
                        v.put(g);
                        v.models.remove(&value);
                    })?;
                    ensure!(
                        g.revoke(&self.http).await,
                        "Signed out locally. Revocation not confirmed; check OpenAI settings."
                    );
                }
                "default" => {
                    self.change(|v| v.preferred = value)?;
                    return Ok(Reply::default());
                }
                "channel" | "save_channel" | "remove_channel" | "refresh_channel"
                | "test_channel" => {
                    return self.manage_channel(&action, &value).await;
                }
                "refresh" => {
                    let mut s = self.lock();
                    let id = s.vault.active.clone();
                    s.paused.remove(&id);
                }
                _ => anyhow::bail!("Unknown provider operation"),
            },
            _ => unreachable!(),
        }
        drop(guard);
        self.refresh().await;
        Ok(Reply::default())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn title_effort_is_independent_of_session_defaults() -> Result<()> {
        let providers = Providers::new(false)?;
        let mut cfg = Config::parse(
            r#"[[models]]
name = "test"
id = "test"
api = "responses"
url = "http://localhost/""#,
        )?;
        let route = providers.available(&cfg).0.metadata["test"].route.clone();
        cfg.models[0].capabilities.levels = vec!["high".into(), "low".into()];
        cfg.models[0].capabilities.default_level = "high".into();
        let title = providers.title_model(&cfg, &route).unwrap();
        assert_eq!(title.effort, "low");
        assert!(!title.fast);
        cfg.models[0].capabilities.levels.push("none".into());
        assert_eq!(providers.title_model(&cfg, &route).unwrap().effort, "none");
        providers.lock().vault.title_effort = "high".into();
        assert_eq!(providers.title_model(&cfg, &route).unwrap().effort, "high");
        providers.lock().vault.title_route = "missing".into();
        assert!(providers.title_model(&cfg, &route).is_none());
        Ok(())
    }
    #[test]
    fn stock_routes_are_not_duplicate_choices() -> Result<()> {
        let providers = Providers::new(false)?;
        let samples = r#"[[models]]
name = "OpenAI"
id = "gpt-4.1"
url = "https://api.openai.com/v1/chat/completions"
key_env = "OPENAI_API_KEY"

[[models]]
name = "Local"
id = "qwen3:8b"
url = "http://127.0.0.1:11434/v1/chat/completions""#;
        let old = format!(
            "{}\n{samples}",
            TEMPLATE.split("# Optional examples:").next().unwrap()
        );
        let mut cfg = Config::parse(&old)?;
        let custom = Config::parse(&old.replace("qwen3:8b", "my-model"))?;
        assert!(providers.available(&custom).0.metadata["Local"].visible());
        let explicit = Config::parse(&format!("{TEMPLATE}\n{samples}"))?;
        assert!(providers.available(&explicit).0.metadata["Local"].visible());
        {
            let mut state = providers.lock();
            state.vault.key = "test".into();
            state.vault.models.insert(
                "deepseek".into(),
                parse(
                    json!({"data":[{"id":"deepseek-flash","name":"DeepSeek V4.1 Flash"}]}),
                    false,
                )?,
            );
        }
        for preferred in ["DeepSeek", "DeepSeek/deepseek-flash"] {
            providers.lock().vault.preferred = preferred.into();
            let (cat, routes) = providers.available(&cfg);
            assert_eq!(routes[0].name, preferred);
            assert_eq!(
                cat.directory
                    .iter()
                    .filter(|n| cat.metadata[*n].id == "deepseek-flash")
                    .count(),
                1
            );
            assert_eq!(
                routes
                    .iter()
                    .filter(|m| m.id == "deepseek-flash" && m.capabilities.visible())
                    .count(),
                1
            );
            assert!(cat.metadata.contains_key("DeepSeek/deepseek-flash"));
            assert!(!cat.metadata["Local"].visible());
            assert_eq!(
                cat.metadata["OpenAI"].visible(),
                std::env::var("OPENAI_API_KEY").is_ok_and(|k| !k.trim().is_empty())
            );
        }
        let local = providers.available(&cfg).0.metadata["Local"].route.clone();
        providers
            .lock()
            .vault
            .preferences
            .insert(local.clone(), ModelPreferences::default());
        assert!(providers.available(&cfg).0.metadata["Local"].visible());
        providers.lock().vault.preferences.remove(&local);
        providers.lock().vault.preferred = "Local".into();
        assert!(providers.available(&cfg).0.metadata["Local"].visible());
        cfg.models[0].extra = json!({"temperature":0.5});
        assert_eq!(providers.available(&cfg).0.directory.len(), 4);
        Ok(())
    }
    #[test]
    fn subscription_replays_only_for_same_account_and_maps_priority() -> Result<()> {
        let cfg = Config::parse(TEMPLATE)?;
        let mut m = cfg.models[0].clone();
        m.api = "chatgpt".into();
        m.account = "one".into();
        m.id = "example".into();
        m.name = "OpenAI/example".into();
        let entry = Entry {
            data: json!({"model":"OpenAI/example","model_id":"example","account":"one","provider":"chatgpt"}),
            ..Default::default()
        };
        assert!(m.matches_entry(&entry));
        m.account = "two".into();
        assert!(!m.matches_entry(&entry));
        m.capabilities=parse(json!({"models":[{"slug":"example","visibility":"list","service_tiers":[{"id":"priority"}],"context_window":27000,"max_context_window":99000,"supported_reasoning_levels":["low","high"]}]}),true)?.remove(0);
        assert!(m.capabilities.reported_maximum);
        assert!(!m.capabilities.valid_window(99001));
        assert_eq!(m.capabilities.recommended, Some(27000));
        m.effort = "high".into();
        m.fast = true;
        let body = |m: &Model| model::body(m, "test", vec![], vec![]);
        assert_eq!(body(&m)["service_tier"], "priority");
        assert_eq!(body(&m)["reasoning"]["effort"], "high");
        m.fast = false;
        assert!(body(&m).get("service_tier").is_none());
        m.fast = true;
        m.capabilities.priority = false;
        assert!(body(&m).get("service_tier").is_none());
        Ok(())
    }
    #[test]
    fn discovery_and_metadata_precedence() -> Result<()> {
        let rows = parse(
            json!({"models":[{"slug":"hidden","visibility":"hide"},{"visibility":"list","slug":"gpt-6.3-astra","default_reasoning_level":"medium","context_window":123456},{"visibility":"list","slug":"new"}]}),
            true,
        )?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].levels, ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(rows[0].default_level, "medium");
        assert_eq!(rows[0].context, Some(123456));
        assert!(rows[1].context.is_none());
        assert!(rows[0].vision);
        let d = parse(
            json!({"data":[{"id":"d","effort":{"supported_levels":["low","max"]}}]}),
            false,
        )?;
        assert_eq!(d[0].levels, ["none", "low", "max"]);
        Ok(())
    }
}
