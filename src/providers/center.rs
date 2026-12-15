//! Host-owned model preferences and user-added Chat Completions endpoints.
use super::*;
use ring::digest::{SHA256, digest};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ModelPreferences {
    pub context: Option<u64>,
    pub effort: Option<String>,
    pub fast: bool,
    pub hidden: bool,
    pub disabled: bool,
    pub favorite: bool,
}
impl Capability {
    pub fn visible(&self) -> bool {
        !self.preferences.hidden && !self.preferences.disabled
    }
    pub fn window(&self) -> Option<u64> {
        self.preferences
            .context
            .filter(|n| self.valid_window(*n))
            .or_else(|| self.automatic_window())
    }
    pub fn automatic_window(&self) -> Option<u64> {
        match (self.context, self.maximum.filter(|_| self.reported_maximum)) {
            (Some(n), Some(max)) => Some(n.min(max)),
            (n, _) => n,
        }
    }
    // Before instructions, tools and emergency retries. An explicit legacy byte
    // cap remains a safety limit even when the token window is overridden.
    pub fn budget_for(&self, window: Option<u64>) -> u64 {
        match (window, self.context_chars) {
            (Some(n), Some(bytes)) => (n.saturating_mul(4) / 5).min(bytes as u64 / 3),
            (Some(n), None) => n.saturating_mul(4) / 5,
            (None, bytes) => bytes.unwrap_or(300000) as u64 / 3,
        }
    }
    pub fn valid_window(&self, n: u64) -> bool {
        n > 0
            && n <= u32::MAX as u64
            && (!self.reported_maximum || self.maximum.is_none_or(|max| n <= max))
    }
    pub fn usage_percent(&self, total: u64) -> Option<f64> {
        self.window()
            .filter(|n| *n > 0)
            .map(|n| total as f64 * 100. / n as f64)
    }
    pub fn level(&self, requested: &str) -> &str {
        [
            Some(requested),
            self.preferences.effort.as_deref(),
            Some(&self.default_level),
        ]
        .into_iter()
        .flatten()
        .find_map(|l| self.levels.iter().find(|v| *v == l))
        .map_or("", String::as_str)
    }
}
impl Model {
    pub(crate) fn matches_entry(&self, e: &Entry) -> bool {
        e.data["model"] == self.name
            && e.data["account"] == self.account
            && e.data["provider"] == self.api
            && e.data["model_id"] == self.id
    }
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelInfo {
    pub id: String,
    pub name: String,
    pub url: String,
    pub authenticated: bool,
    pub count: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Channel {
    #[serde(flatten)]
    info: ChannelInfo,
    #[serde(default)]
    key: String,
    #[serde(default)]
    models: Vec<Capability>,
}
fn route(m: &Model) -> String {
    // Do not publish a credential-bearing URL or raw account identifier.
    let bytes = serde_json::to_vec(&(&m.api, &m.account, &m.name, &m.id, &m.url)).unwrap();
    digest(&SHA256, &bytes).as_ref()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(super) fn populate(cat: &mut Catalog, models: &mut Vec<Model>, v: &Vault) {
    for ch in &v.channels {
        cat.channels.push(ch.info.clone());
        for c in &ch.models {
            let name = format!("{}/{}", ch.info.id, c.id);
            if models.iter().any(|m| m.name == name) {
                continue;
            }
            let mut capabilities = c.clone();
            capabilities.provider = ch.info.name.clone();
            models.push(Model {
                legacy_sample: false,
                vision: c.vision,
                capabilities,
                account: String::new(),
                effort: String::new(),
                fast: false,
                name,
                id: c.id.clone(),
                url: format!("{}/chat/completions", ch.info.url),
                api: "openai".into(),
                key_env: None,
                channel_key: (!ch.key.is_empty()).then(|| ch.key.clone()),
                headers: Default::default(),
                extra: Value::Null,
                context_chars: None,
                stream_usage: true,
            });
        }
    }
    for m in models.iter_mut() {
        let key = route(m);
        let c = &mut m.capabilities;
        if c.id.is_empty() {
            c.id = m.id.clone();
            c.display = m.name.clone();
            c.vision = m.vision;
            c.provider = if m.api == "deepseek" {
                "DeepSeek"
            } else {
                "config.toml"
            }
            .into();
        }
        c.context_chars = m.context_chars;
        c.priority &= matches!(m.api.as_str(), "chatgpt" | "responses");
        if m.api == "chatgpt" {
            c.provider = "OpenAI".into();
        }
        c.preferences = v
            .preferences
            .get(&key)
            .cloned()
            .unwrap_or_else(|| ModelPreferences {
                hidden: m.legacy_sample
                    && cat.preferred != m.name
                    && m.key_env
                        .as_ref()
                        .is_none_or(|k| std::env::var(k).map_or(true, |v| v.trim().is_empty())),
                ..Default::default()
            });
        c.route = key;
        cat.directory.push(m.name.clone());
        cat.metadata.insert(m.name.clone(), c.clone());
    }
    merge_stock_flash(cat, models, v);
}

fn merge_stock_flash(cat: &mut Catalog, models: &mut [Model], v: &Vault) {
    // Keep both names resolvable for saved sessions, but publish only one choice
    // for the stock Flash route and its automatically discovered counterpart.
    let Some(stock) = models.iter().position(|m| {
        m.name == "DeepSeek"
            && m.api == "deepseek"
            && m.id == "deepseek-flash"
            && m.extra.is_null()
            && m.headers.is_empty()
            && !m.vision
            && m.stream_usage
            && m.context_chars.is_none()
    }) else {
        return;
    };
    let Some(auto) = models.iter().position(|m| {
        m.name == "DeepSeek/deepseek-flash" && m.api == "deepseek" && m.key_env.is_none()
    }) else {
        return;
    };
    let use_auto = cat.preferred == models[auto].name
        || (cat.preferred != models[stock].name
            && v.preferences.contains_key(&models[auto].capabilities.route)
            && !v
                .preferences
                .contains_key(&models[stock].capabilities.route));
    let (keep, alias) = if use_auto {
        (auto, stock)
    } else {
        (stock, auto)
    };
    let mut prefs = models[keep].capabilities.preferences.clone();
    prefs.hidden = true;
    let alias = &mut models[alias];
    alias.capabilities.preferences = prefs;
    cat.directory.retain(|n| n != &alias.name);
    cat.metadata
        .insert(alias.name.clone(), alias.capabilities.clone());
}
const EFFORTS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];
fn rank(level: &str) -> usize {
    EFFORTS
        .iter()
        .position(|e| *e == level)
        .unwrap_or(EFFORTS.len())
}
impl Catalog {
    pub fn title_models(&self) -> impl Iterator<Item = (&str, &Capability)> {
        self.directory.iter().filter_map(|name| {
            let c = self.metadata.get(name)?;
            (!c.preferences.disabled).then_some((name.as_str(), c))
        })
    }
    pub fn title_levels(&self) -> Vec<&str> {
        let mut levels: Vec<_> = self
            .title_models()
            .filter(|(_, c)| self.title_route.is_empty() || self.title_route == c.route)
            .flat_map(|(_, c)| c.levels.iter().map(String::as_str))
            .collect();
        levels.sort_by_key(|l| (rank(l), *l));
        levels.dedup();
        levels
    }
}
impl Providers {
    pub async fn save_title(&self, cfg: &Config, action: &str, value: &str) -> Result<Reply> {
        let _guard = self.gate.lock().await;
        let (mut cat, _) = self.available(cfg);
        if action == "title_route" {
            ensure!(
                matches!(value, "" | "off")
                    || cat
                        .title_models()
                        .any(|(_, c)| c.route == value && c.visible()),
                "unknown model"
            );
            cat.title_route = value.into();
            if !cat.title_levels().contains(&cat.title_effort.as_str()) {
                cat.title_effort.clear();
            }
        } else {
            ensure!(
                value.is_empty() || cat.title_levels().contains(&value),
                "Unsupported reasoning effort"
            );
            cat.title_effort = value.into();
        }
        self.change(|v| {
            v.title_route = cat.title_route;
            v.title_effort = cat.title_effort;
        })?;
        Ok(Reply::default())
    }
    pub fn title_model(&self, cfg: &Config, session_route: &str) -> Option<Model> {
        let (cat, models) = self.available(cfg);
        let route = match cat.title_route.as_str() {
            "off" => return None,
            "" => session_route,
            route => route,
        };
        let mut model = models
            .into_iter()
            .find(|m| !m.capabilities.preferences.disabled && m.capabilities.route == route)?;
        let levels = &model.capabilities.levels;
        model.effort = levels
            .iter()
            .find(|l| **l == cat.title_effort)
            .or_else(|| levels.iter().min_by_key(|l| rank(l)))
            .cloned()
            .unwrap_or_else(|| {
                if model.api == "deepseek" {
                    "none".into()
                } else {
                    String::new()
                }
            });
        model.fast = false;
        Some(model)
    }
    pub async fn save_preferences(&self, cfg: &Config, value: &str) -> Result<Reply> {
        let _guard = self.gate.lock().await;
        let (key, p): (String, ModelPreferences) = serde_json::from_str(value)?;
        let (cat, _) = self.available(cfg);
        let (name, c) = cat
            .metadata
            .iter()
            .find(|(_, c)| c.route == key)
            .context("model not found")?;
        ensure!(
            p.context.is_none_or(|n| c.valid_window(n)),
            "Invalid context length"
        );
        ensure!(
            p.effort.as_ref().is_none_or(|l| c.levels.contains(l)),
            "Unsupported reasoning effort"
        );
        ensure!(!p.fast || c.priority, "Priority not available");
        ensure!(
            !p.hidden && !p.disabled
                || (cat.preferred != *name
                    && cat.metadata.iter().any(|(k, v)| k != name && v.visible())),
            "Choose another default model first"
        );
        self.change(|v| {
            if p == ModelPreferences::default()
                && !cfg
                    .models
                    .iter()
                    .any(|m| m.legacy_sample && &m.name == name)
            {
                v.preferences.remove(&key);
            } else {
                v.preferences.insert(key, p);
            }
        })?;
        Ok(Reply::default())
    }
    // Called under the provider gate. Only use a key supplied for this endpoint;
    // changing the origin or path must never redirect a previously saved key.
    pub(super) async fn manage_channel(&self, action: &str, value: &str) -> Result<Reply> {
        let old_id;
        let mut ch = if action == "channel" {
            let mut next: Channel =
                serde_json::from_str(value).map_err(|_| anyhow::anyhow!("Invalid channel"))?;
            old_id = next.info.id.clone();
            next.info.name = next.info.name.trim().to_owned();
            ensure!(
                !next.info.name.is_empty()
                    && next.info.name.len() <= 120
                    && !next.info.name.chars().any(char::is_control),
                "Invalid channel"
            );
            next.info.url = next.info.url.trim().trim_end_matches('/').to_string();
            let url = reqwest::Url::parse(&next.info.url).context("invalid model URL")?;
            ensure!(
                matches!(url.scheme(), "http" | "https")
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none(),
                "invalid model URL"
            );
            ensure!(
                next.key.is_ascii()
                    && next.key.len() < 4096
                    && !next.key.chars().any(char::is_whitespace),
                "Invalid API key"
            );
            ensure!(
                !matches!(
                    next.info.name.to_lowercase().as_str(),
                    "openai" | "deepseek" | "config.toml"
                ),
                "Duplicate channel name"
            );
            let s = self.lock();
            ensure!(
                !s.vault
                    .channels
                    .iter()
                    .any(|c| c.info.name.eq_ignore_ascii_case(&next.info.name)
                        && c.info.id != next.info.id),
                "Duplicate channel name"
            );
            if next.info.id.is_empty() {
                next.info.id = format!("api-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            } else {
                let old = s
                    .vault
                    .channels
                    .iter()
                    .find(|c| c.info.id == next.info.id)
                    .context("Invalid channel")?;
                if next.key.is_empty() && old.info.url == next.info.url {
                    next.key.clone_from(&old.key)
                }
                if old.info.url != next.info.url {
                    next.info.id =
                        format!("api-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                }
            }
            next
        } else {
            old_id = value.to_owned();
            self.lock()
                .vault
                .channels
                .iter()
                .find(|c| c.info.id == value)
                .cloned()
                .context("Invalid channel")?
        };
        if action == "remove_channel" {
            self.change(|v| v.channels.retain(|c| c.info.id != value))?;
            return Ok(Reply::default());
        }
        let mut req = self
            .http
            .get(format!("{}/models", ch.info.url))
            .timeout(Duration::from_secs(24));
        if !ch.key.is_empty() {
            req = req.bearer_auth(&ch.key);
        }
        let mut response = req.send().await?.error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024,
                "Invalid model catalog"
            );
            bytes.extend_from_slice(&chunk);
        }
        let raw = serde_json::from_slice(&bytes).context("Invalid model catalog")?;
        let mut rows = parse(raw, false)?;
        ensure!(!rows.is_empty(), "No models found");
        for row in &mut rows {
            // Generic Chat Completions cannot assume DeepSeek thinking or Responses tiers.
            row.levels.clear();
            row.default_level.clear();
            row.priority = false;
        }
        ch.info.count = rows.len();
        ch.info.authenticated = !ch.key.is_empty();
        ch.models = rows;
        self.change(|v| {
            if let Some(old) = v.channels.iter_mut().find(|c| c.info.id == old_id) {
                *old = ch
            } else {
                v.channels.push(ch)
            }
        })?;
        Ok(Reply::default())
    }
}
