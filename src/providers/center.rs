//! Host-owned model preferences and user-added Chat Completions endpoints.
use super::*;
use ring::digest::{SHA256, digest};

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ModelPreferences {
    pub context: Option<u64>,
    pub max_tokens: Option<u64>,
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
    #[serde(default = "legacy_channel")]
    pub legacy: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub directory: Vec<Capability>,
}
fn legacy_channel() -> bool {
    true
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Channel {
    #[serde(flatten)]
    pub(super) info: ChannelInfo,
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
// Normalize only known catalog formats. Never take request destinations from metadata.
fn channel_catalog(mut raw: Value, base: &str) -> Result<Vec<Capability>> {
    if matches!(base, GO | OPENROUTER)
        && let Some(rows) = raw.get_mut("data").and_then(Value::as_array_mut)
    {
        rows.retain(|row| match base {
            GO => row["type"].as_str().is_none_or(|kind| kind == "chat"),
            _ => row["architecture"]["output_modalities"]
                .as_array()
                .is_none_or(|items| items.iter().any(|v| v == "text")),
        });
        for row in rows.iter_mut().filter(|row| row.is_object()) {
            let (context, output, input) = if base == GO {
                (
                    &row["limit"]["context"],
                    &row["limit"]["output"],
                    &row["modalities"]["input"],
                )
            } else {
                (
                    &row["context_length"],
                    &row["top_provider"]["max_completion_tokens"],
                    &row["architecture"]["input_modalities"],
                )
            };
            let vision = input.as_array().is_some_and(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|s| s == "image" || s.starts_with("image/"))
            });
            let (context, output) = (context.as_u64(), output.as_u64());
            if let Some(n) = context {
                row["context_window"] = n.into();
                row["max_context_window"] = n.into();
            }
            if let Some(n) = output {
                row["max_output_tokens"] = n.into();
            }
            if vision {
                row["input_modalities"] = serde_json::json!(["image"]);
            }
        }
    }
    parse(raw, false)
}

impl Channel {
    fn ensure_unused(&self, v: &Vault) -> Result<()> {
        ensure!(
            !v.profiles.iter().any(|p| p.uses_channel(&self.info.id)),
            "Remove this channel's model profiles first"
        );
        ensure!(
            !v.preferred.starts_with(&format!("{}/", self.info.id)),
            "Choose another default model first"
        );
        ensure!(
            v.title_route.is_empty()
                || v.title_route == "off"
                || !self
                    .models
                    .iter()
                    .any(|c| route(&self.model_for(c.clone())) == v.title_route),
            "Choose another title model first"
        );
        Ok(())
    }

    pub(super) fn model(&self, id: &str) -> Model {
        let capabilities = self
            .models
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .unwrap_or_else(|| Capability {
                id: id.into(),
                display: id.into(),
                ..Default::default()
            });
        self.model_for(capabilities)
    }
    fn model_for(&self, mut capabilities: Capability) -> Model {
        let id = capabilities.id.clone();
        if mimo::endpoint(&self.info.url) {
            mimo::supplement(&mut capabilities);
        }
        capabilities.provider = self.info.name.clone();
        capabilities.channel = self.info.id.clone();
        capabilities.supports_max_tokens = true;
        Model {
            legacy_sample: false,
            vision: capabilities.vision,
            capabilities,
            account: String::new(),
            effort: String::new(),
            fast: false,
            name: format!("{}/{}", self.info.id, id),
            id,
            url: format!("{}/chat/completions", self.info.url),
            api: "openai".into(),
            key_env: None,
            channel_key: (!self.key.is_empty()).then(|| self.key.clone()),
            headers: Default::default(),
            extra: Value::Null,
            context_chars: None,
            stream_usage: true,
        }
    }
}
pub(super) fn populate(cat: &mut Catalog, models: &mut Vec<Model>, v: &Vault) {
    let mut names: std::collections::HashSet<_> = models.iter().map(|m| m.name.clone()).collect();
    for ch in &v.channels {
        let mut info = ch.info.clone();
        info.directory = ch.models.clone();
        for c in &mut info.directory {
            c.provider.clone_from(&info.name);
            c.channel.clone_from(&info.id);
            c.supports_max_tokens = true;
            if info.legacy && names.insert(format!("{}/{}", info.id, c.id)) {
                models.push(ch.model_for(c.clone()));
            }
        }
        cat.channels.push(info);
    }
    for m in models.iter_mut() {
        let key = route(m);
        let mimo = m.mimo();
        let preset = CHANNEL_PRESETS
            .iter()
            .find(|&&(_, url)| m.chat_base() == Some(url));
        let c = &mut m.capabilities;
        if c.id.is_empty() {
            c.id = m.id.clone();
            c.display = m.name.clone();
            c.vision = m.vision;
            c.provider = if mimo {
                "Xiaomi MiMo"
            } else if let Some(&(name, _)) = preset {
                name
            } else if m.api == "deepseek" {
                "DeepSeek"
            } else {
                "config.toml"
            }
            .into();
        }
        if mimo {
            mimo::supplement(c);
        }
        c.context_chars = m.context_chars;
        c.supports_max_tokens = matches!(m.api.as_str(), "" | "openai" | "deepseek" | "anthropic")
            && m.extra.get("max_completion_tokens").is_none();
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
pub(super) fn validate(
    cat: &Catalog,
    name: &str,
    c: &Capability,
    p: &ModelPreferences,
) -> Result<()> {
    ensure!(
        p.max_tokens.is_none_or(|n| c.supports_max_tokens
            && n > 0
            && n <= u32::MAX as u64
            && c.output.is_none_or(|max| n <= max)),
        "Invalid output token limit"
    );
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
            || (cat.preferred != name
                && cat.metadata.iter().any(|(k, v)| k != name && v.visible())),
        "Choose another default model first"
    );
    Ok(())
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
        validate(&cat, name, c, &p)?;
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
    async fn directory(&self, ch: &Channel) -> Result<Vec<Capability>> {
        let mut req = self
            .http
            .get(format!("{}/models", ch.info.url))
            .timeout(Duration::from_secs(24));
        if !ch.key.is_empty() {
            req = req.bearer_auth(&ch.key);
        }
        let mut response = req
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Cannot connect to model catalog"))?;
        ensure!(
            response.status().is_success(),
            "Model catalog: HTTP {}",
            response.status().as_u16()
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow::anyhow!("Cannot read model catalog"))?
        {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024,
                "Invalid model catalog"
            );
            bytes.extend_from_slice(&chunk);
        }
        let raw =
            serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!("Invalid model catalog"))?;
        let mut rows = channel_catalog(raw, &ch.info.url)?;
        ensure!(!rows.is_empty(), "No models found");
        for row in &mut rows {
            // Never publish credentials reflected by an endpoint in a name or ID.
            ensure!(
                ch.key.is_empty() || (!row.id.contains(&ch.key) && !row.display.contains(&ch.key)),
                "Invalid model catalog"
            );
            // Generic Chat Completions cannot assume DeepSeek thinking or Responses tiers.
            row.levels.clear();
            row.default_level.clear();
            row.priority = false;
            if mimo::endpoint(&ch.info.url) {
                mimo::supplement(row);
            }
        }
        Ok(rows)
    }
    // Called under the provider gate. Only use a key supplied for this endpoint;
    // changing the origin or path must never redirect a previously saved key.
    pub(super) async fn manage_channel(&self, action: &str, value: &str) -> Result<Reply> {
        let old_id;
        let mut ch = if matches!(action, "channel" | "save_channel") {
            #[derive(Deserialize)]
            struct Input {
                #[serde(default)]
                id: String,
                name: String,
                url: String,
                #[serde(default)]
                key: String,
            }
            let input: Input =
                serde_json::from_str(value).map_err(|_| anyhow::anyhow!("Invalid channel"))?;
            old_id = input.id;
            let mut next = Channel {
                info: ChannelInfo {
                    id: old_id.clone(),
                    name: input.name.trim().into(),
                    url: input.url.trim().trim_end_matches('/').into(),
                    legacy: action == "channel",
                    ..Default::default()
                },
                key: input.key,
                models: Vec::new(),
            };
            ensure!(
                !next.info.name.is_empty()
                    && next.info.name.len() <= 120
                    && !next.info.name.chars().any(char::is_control),
                "Invalid channel"
            );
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
                    && next.key.bytes().all(|b| b.is_ascii_graphic()),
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
                if old.info.url == next.info.url {
                    if next.key.is_empty() {
                        next.key.clone_from(&old.key);
                    }
                    next.info.legacy = old.info.legacy;
                    next.models.clone_from(&old.models);
                } else {
                    old.ensure_unused(&s.vault)?;
                    next.info.id =
                        format!("api-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                }
            }
            ensure!(
                next.key.is_empty()
                    || (!next.info.name.contains(&next.key) && !next.info.url.contains(&next.key)),
                "Invalid channel"
            );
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
            ch.ensure_unused(&self.lock().vault)?;
            self.change(|v| v.channels.retain(|c| c.info.id != value))?;
            return Ok(Reply::default());
        }
        if CHANNEL_PRESETS.iter().any(|&(_, url)| ch.info.url == url) {
            ensure!(!ch.key.is_empty(), "Invalid API key");
        }
        if mimo::endpoint(&ch.info.url) && action == "save_channel" && ch.models.is_empty() {
            ch.models = mimo::directory();
        }
        if action != "save_channel" {
            ch.models = self.directory(&ch).await?;
            if action == "test_channel" {
                return Ok(Reply::default());
            }
        }
        ch.info.count = ch.models.len();
        ch.info.authenticated = !ch.key.is_empty();
        let id = ch.info.id.clone();
        self.change(|v| {
            if let Some(old) = v.channels.iter_mut().find(|c| c.info.id == old_id) {
                *old = ch
            } else {
                v.channels.push(ch)
            }
        })?;
        Ok(Reply {
            id,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn gateway_catalogs_preserve_ids_and_only_offer_chat() -> Result<()> {
        let providers = Providers::new(false)?;
        for (base, id, raw) in [
            (
                GO,
                "deepseek-v4-pro",
                json!({"data":[
                    {"id":"deepseek-v4-pro","type":"chat","limit":{"context":100000,"output":4000},"modalities":{"input":["image/png"]}},
                    {"id":"embedding","type":"embedding"}
                ]}),
            ),
            (
                OPENROUTER,
                "vendor/name:free",
                json!({"data":[
                    {"id":"vendor/name:free","context_length":100000,"top_provider":{"max_completion_tokens":4000},"architecture":{"input_modalities":["image"],"output_modalities":["text"]}},
                    {"id":"vendor/image","architecture":{"output_modalities":["image"]}}
                ]}),
            ),
        ] {
            let input = json!({"name":"Gateway","url":base}).to_string();
            assert!(
                providers
                    .manage_channel("save_channel", &input)
                    .await
                    .is_err()
            );
            let rows = channel_catalog(raw, base)?;
            assert_eq!(rows.len(), 1);
            let c = &rows[0];
            assert_eq!(c.id, id);
            assert!(c.vision && !c.valid_window(100001));
            assert_eq!(c.window(), Some(100000));
            assert_eq!(c.output, Some(4000));
            let channel = Channel {
                info: ChannelInfo {
                    url: base.into(),
                    ..Default::default()
                },
                key: "fixture-key".into(),
                models: rows,
            };
            let m = channel.model(id);
            assert_eq!(m.url, format!("{base}/chat/completions"));
            assert_eq!(m.channel_key.as_deref(), Some("fixture-key"));
            assert_eq!(model::body(&m, "test", vec![], vec![])["model"], id);
        }
        Ok(())
    }
}
