//! Profiles reference a transport, never another profile or a copy of a secret.
//! Re-resolve against the active host/account on every catalog build.
use super::*;

#[derive(Clone, Serialize, Deserialize)]
enum Source {
    Route(String),
    Channel { channel: String, id: String },
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Profile {
    name: String,
    display: String,
    source: Source,
}
impl Profile {
    fn new(source: Source, display: String) -> Self {
        Self {
            name: format!("profile:{}", uuid::Uuid::new_v4()),
            display,
            source,
        }
    }
    fn route(&self) -> String {
        self.name.trim_start_matches("profile:").replace('-', "")
    }
    pub(super) fn uses_channel(&self, key: &str) -> bool {
        matches!(&self.source, Source::Channel{channel,..} if channel == key)
    }
}

pub(super) fn populate(cat: &mut Catalog, models: &mut Vec<Model>, v: &Vault) {
    let originals = models.len();
    for p in &v.profiles {
        if cat.metadata.contains_key(&p.name) {
            continue;
        }
        let base = match &p.source {
            Source::Channel { channel, id } => v
                .channels
                .iter()
                .find(|ch| ch.info.id == *channel)
                .map(|ch| ch.model(id)),
            Source::Route(key) => models[..originals]
                .iter()
                .find(|m| m.capabilities.route == *key)
                .cloned(),
        };
        // A different account, endpoint or config is not a safe substitute.
        let Some(mut m) = base else { continue };
        if m.extra.get("model").is_some_and(|id| id != &m.id) {
            continue;
        }
        m.name.clone_from(&p.name);
        m.legacy_sample = false;
        let c = &mut m.capabilities;
        c.profile = true;
        c.display.clone_from(&p.display);
        c.route = p.route();
        c.preferences = v.preferences.get(&c.route).cloned().unwrap_or_default();
        cat.directory.push(m.name.clone());
        cat.metadata.insert(m.name.clone(), c.clone());
        models.push(m);
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Edit {
    name: String,
    source: String,
    display: String,
    preferences: Option<ModelPreferences>,
}
#[derive(Deserialize)]
struct Batch {
    channel: String,
    ids: Vec<String>,
}
fn valid(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
}

impl Providers {
    pub async fn manage_profile(&self, cfg: &Config, action: &str, value: &str) -> Result<Reply> {
        let guard = self.gate.lock().await;
        let (cat, models) = self.available(cfg);
        let id = match action {
            "add_models" => self.add_models(&cat, value)?,
            "profile" => self.save_profile(&cat, &models, value)?,
            "remove_profile" => {
                let c = cat
                    .metadata
                    .get(value)
                    .filter(|c| c.profile)
                    .context("Profile not found")?;
                ensure!(cat.preferred != value, "Choose another default model first");
                ensure!(
                    cat.title_route != c.route,
                    "Choose another title model first"
                );
                ensure!(
                    cat.metadata.iter().any(|(k, c)| k != value && c.visible()),
                    "Keep at least one visible model"
                );
                self.change(|v| {
                    v.profiles.retain(|p| p.name != value);
                    v.preferences.remove(&c.route);
                })?;
                String::new()
            }
            "test_model" => {
                ensure!(!cat.routing_blocked.contains(value), "Model not available");
                let mut m = models
                    .into_iter()
                    .find(|m| m.name == value)
                    .context("Model not found")?;
                // OAuth refresh takes the same gate. Do not hold it across inference.
                drop(guard);
                m.effort = m.capabilities.level("").into();
                m.fast = m.capabilities.preferences.fast;
                probe(self, m).await?;
                String::new()
            }
            _ => anyhow::bail!("Unknown profile operation"),
        };
        Ok(Reply {
            id,
            ..Default::default()
        })
    }
    fn add_models(&self, cat: &Catalog, value: &str) -> Result<String> {
        let Batch { channel, ids } =
            serde_json::from_str(value).map_err(|_| anyhow::anyhow!("Invalid model list"))?;
        let ch = cat
            .channels
            .iter()
            .find(|ch| ch.id == channel)
            .context("Invalid channel")?;
        ensure!(
            !ids.is_empty()
                && ids.len() <= 1024
                && ids.iter().all(|id| valid(id) && id.trim() == id),
            "Invalid model ID"
        );
        let mut labels: std::collections::HashSet<_> = cat
            .metadata
            .values()
            .filter(|c| c.channel == channel)
            .map(|c| c.display.clone())
            .collect();
        let mut added = Vec::with_capacity(ids.len());
        for id in ids {
            let base = ch
                .directory
                .iter()
                .find(|c| c.id == id && valid(&c.display))
                .map_or(&id, |c| &c.display);
            let mut display = base.to_owned();
            let mut n = 1;
            while !labels.insert(display.clone()) {
                n += 1;
                display = format!("{base} ({n})");
            }
            added.push(Profile::new(
                Source::Channel {
                    channel: channel.clone(),
                    id,
                },
                display,
            ));
        }
        let first = added[0].name.clone();
        self.change(|v| v.profiles.extend(added))?;
        Ok(first)
    }
    fn save_profile(&self, cat: &Catalog, models: &[Model], value: &str) -> Result<String> {
        let Edit {
            name,
            source,
            display,
            preferences,
        } = serde_json::from_str(value).map_err(|_| anyhow::anyhow!("Invalid model profile"))?;
        let display = display.trim().to_owned();
        ensure!(valid(&display), "Invalid model display name");
        let editing = !name.is_empty();
        let source = if editing { &name } else { &source };
        let c = cat.metadata.get(source).context("Model not found")?;
        ensure!(!editing || c.profile, "Cannot rename a built-in model");
        ensure!(
            !cat.metadata.iter().any(|(k, other)| *k != name
                && c.provider == other.provider
                && c.id == other.id
                && other.display == display),
            "Duplicate model profile name"
        );
        ensure!(
            !models
                .iter()
                .any(|m| &m.name == source && m.extra.get("model").is_some_and(|v| v != &m.id)),
            "Model ID overridden in config.toml"
        );
        let base = if c.profile {
            self.lock()
                .vault
                .profiles
                .iter()
                .find(|p| &p.name == source)
                .context("Profile not found")?
                .source
                .clone()
        } else if !c.channel.is_empty() {
            Source::Channel {
                channel: c.channel.clone(),
                id: c.id.clone(),
            }
        } else {
            Source::Route(c.route.clone())
        };
        let mut p = Profile::new(base, display);
        if editing {
            p.name = name;
        }
        let prefs = preferences.unwrap_or_else(|| c.preferences.clone());
        center::validate(cat, &p.name, c, &prefs)?;
        let result = p.name.clone();
        self.change(|v| {
            v.preferences.insert(p.route(), prefs);
            if let Some(old) = v.profiles.iter_mut().find(|old| old.name == p.name) {
                *old = p;
            } else {
                v.profiles.push(p);
            }
        })?;
        Ok(result)
    }
}

async fn probe(providers: &Providers, mut m: Model) -> Result<()> {
    // Keep the same transport, sampling settings and authentication, but never
    // forward tool definitions, previous conversations or user instructions.
    if let Some(extra) = m.extra.as_object_mut() {
        extra.retain(|key, _| {
            matches!(
                key.as_str(),
                "temperature"
                    | "top_p"
                    | "max_tokens"
                    | "max_output_tokens"
                    | "max_completion_tokens"
                    | "reasoning_effort"
                    | "stream_options"
            )
        });
    }
    let id = uuid::Uuid::new_v4().to_string();
    let request = model::body(
        &m,
        &id,
        vec![serde_json::json!({"role":"user","content":"Reply with OK."})],
        vec![],
    );
    let mut answer = model::Answer::default();
    let meter = metrics::Meter::default();
    let completion = model::complete(
        providers,
        &m,
        request,
        &mut answer,
        &meter,
        |_| {},
        model::Origin::Test(&id),
    );
    ensure!(
        matches!(
            tokio::time::timeout(Duration::from_secs(45), completion).await,
            Ok(Ok(()))
        ) && !answer.text.trim().is_empty()
            && answer.calls.is_empty(),
        "Model call failed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_channels_keep_their_routes_and_new_catalogs_are_opt_in() -> Result<()> {
        let cfg = Config::parse(TEMPLATE)?;
        let p = Providers::new(false)?;
        let old = json!({"id":"api-old", "name":"Legacy", "url":"http://localhost", "models":[{"id":"real"}]});
        let mut new = old.clone();
        new["id"] = "api-new".into();
        new["legacy"] = false.into();
        p.lock().vault.channels = serde_json::from_value(json!([old, new]))?;
        let (cat, _) = p.available(&cfg);
        assert!(cat.channels[0].legacy);
        assert_eq!(cat.channels[1].directory[0].id, "real");
        assert!(!cat.metadata.contains_key("api-new/real"));
        assert_eq!(cat.metadata["api-old/real"].channel, "api-old");
        assert!(!serde_json::from_value::<Catalog>(json!({}))?.profiles_supported);
        Ok(())
    }

    #[test]
    fn a_profile_never_follows_a_different_endpoint() -> Result<()> {
        let mut cfg = Config::parse(
            r#"[[models]]
name="base"
id="real"
api="responses"
url="http://localhost/responses"
"#,
        )?;
        cfg.models[0].capabilities.levels = vec!["low".into(), "high".into()];
        let p = Providers::new(false)?;
        let key = p.available(&cfg).0.metadata["base"].route.clone();
        let profile = Profile::new(Source::Route(key), "Daily".into());
        p.lock().vault.preferences.insert(
            profile.route(),
            ModelPreferences {
                effort: Some("low".into()),
                ..Default::default()
            },
        );
        let name = profile.name.clone();
        p.lock().vault.profiles.push(profile);
        let cat = p.available(&cfg).0;
        let cap = &cat.metadata[&name];
        assert_eq!(cap.level(""), "low");
        assert_eq!(cap.level("high"), "high");
        let mut m = p
            .available(&cfg)
            .1
            .into_iter()
            .find(|m| m.name == name)
            .unwrap();
        for (requested, expected) in [("", "low"), ("high", "high")] {
            m.effort = cap.level(requested).into();
            let payload = model::body(&m, "test", vec![], vec![]);
            assert_eq!(payload["model"], "real");
            assert_eq!(payload["reasoning"]["effort"], expected);
        }
        assert!(!cap.supports_max_tokens);
        assert!(
            center::validate(
                &cat,
                &name,
                cap,
                &ModelPreferences {
                    max_tokens: Some(100),
                    ..Default::default()
                }
            )
            .is_err()
        );
        cfg.models[0].url.push_str("/different");
        assert!(!p.available(&cfg).0.metadata.contains_key(&name));
        Ok(())
    }

    // Exercise the actual encrypted/plain vault path in an isolated process.
    // Do not replace COSMOS_HOME in a multithreaded test runner.
    #[tokio::test]
    async fn isolated_profile_round_trip() -> Result<()> {
        let temp = tempfile::tempdir()?;
        if std::env::var_os("COSMOS_PROFILE_TEST_HOME").is_none() {
            let status = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "providers::profiles::tests::isolated_profile_round_trip",
                ])
                .env_remove("DEEPSEEK_API_KEY")
                .env("NO_PROXY", "*")
                .env("no_proxy", "*")
                .env("COSMOS_HOME", temp.path())
                .env("COSMOS_PROFILE_TEST_HOME", temp.path())
                .status()?;
            assert!(status.success());
            assert!(temp.path().join("providers.dat").exists());
            return Ok(());
        }
        assert_eq!(
            home().as_os_str(),
            std::env::var_os("COSMOS_PROFILE_TEST_HOME").unwrap()
        );
        assert!(!home().join("providers.dat").exists());
        let cfg = Config::parse(TEMPLATE)?;
        let p = Providers::new(true)?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let mock = tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            for i in 0..5 {
                let mut io = BufReader::new(listener.accept().await?.0);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert_ne!(io.read_line(&mut head).await?, 0);
                }
                let head = head.to_lowercase();
                assert!(head.contains("authorization: bearer fixture-secret"));
                let mut status = "200 OK";
                let data = if i == 4 {
                    assert!(head.starts_with("get /models "));
                    json!({"data":[{"id":"fixture-secret"}]}).to_string()
                } else if i < 2 {
                    assert!(head.starts_with("get /models "));
                    json!({"data":[{"id":"real","max_output_tokens":300,"effort":{"supported_levels":["max"]}}]}).to_string()
                } else {
                    assert!(head.starts_with("post /chat/completions "));
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .unwrap()
                        .parse()?;
                    let mut raw = vec![0; len];
                    io.read_exact(&mut raw).await?;
                    let b: Value = serde_json::from_slice(&raw)?;
                    assert_eq!(b["model"], "real");
                    assert_eq!(b["max_tokens"], if i == 2 { 123 } else { 234 });
                    assert_eq!(
                        b["messages"],
                        json!([{"role":"user","content":"Reply with OK."}])
                    );
                    assert!(b.get("tools").is_none() && b.get("thinking").is_none());
                    if i == 2 {
                        "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".into()
                    } else {
                        status = "400 Bad Request";
                        "fixture-secret private error".into()
                    }
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
                    data.len()
                );
                io.write_all(reply.as_bytes()).await?;
            }
            Ok::<_, anyhow::Error>(())
        });
        let channel = p
            .manage_channel(
                "save_channel",
                &json!({"name":"Fake","url":url,"key":"fixture-secret"}).to_string(),
            )
            .await?
            .id;
        p.manage_channel("test_channel", &channel).await?;
        assert_eq!(p.available(&cfg).0.channels[0].count, 0);
        p.manage_channel("refresh_channel", &channel).await?;
        assert!(
            p.available(&cfg).0.channels[0].directory[0]
                .levels
                .is_empty()
        );
        let a = p
            .manage_profile(
                &cfg,
                "add_models",
                &json!({"channel":channel,"ids":["real","manual"]}).to_string(),
            )
            .await?
            .id;
        let route = p.available(&cfg).0.metadata[&a].route.clone();
        p.manage_profile(
            &cfg,
            "profile",
            &json!({"name":a,"display":"Daily","preferences":{"max_tokens":123}}).to_string(),
        )
        .await?;
        let b = p
            .manage_profile(
                &cfg,
                "profile",
                &json!({"source":a,"display":"Deep","preferences":{"max_tokens":234}}).to_string(),
            )
            .await?
            .id;
        let p = Providers::new(true)?;
        let cat = p.available(&cfg).0;
        assert_eq!(cat.metadata[&a].route, route);
        assert_ne!(cat.metadata[&b].route, route);
        assert_eq!(cat.metadata[&a].display, "Daily");
        assert!(cat.metadata.values().any(|c| c.profile && c.id == "manual"));
        assert!(!serde_json::to_string(&cat)?.contains("fixture-secret"));
        assert_eq!(
            serde_json::to_string(&p.lock().vault)?
                .matches("fixture-secret")
                .count(),
            1
        );
        assert!(p.manage_channel("remove_channel", &channel).await.is_err());
        assert!(
            p.manage_channel(
                "save_channel",
                &json!({"id":channel,"name":"Fake","url":"http://localhost"}).to_string()
            )
            .await
            .is_err()
        );
        p.manage_profile(&cfg, "test_model", &a).await?;
        let err = p
            .manage_profile(&cfg, "test_model", &b)
            .await
            .err()
            .unwrap();
        assert_eq!(format!("{err:#}"), "Model call failed");
        let err = p
            .manage_channel("refresh_channel", &channel)
            .await
            .err()
            .unwrap();
        assert_eq!(format!("{err:#}"), "Invalid model catalog");
        assert_eq!(p.available(&cfg).0.channels[0].directory[0].id, "real");
        mock.await??;
        p.lock().vault.preferred.clone_from(&a);
        assert!(p.manage_profile(&cfg, "remove_profile", &a).await.is_err());
        p.lock().vault.preferred.clear();
        p.lock().vault.title_route = route;
        assert!(p.manage_profile(&cfg, "remove_profile", &a).await.is_err());
        p.lock().vault.title_route.clear();
        p.manage_profile(&cfg, "remove_profile", &a).await?;
        assert_eq!(p.available(&cfg).0.metadata[&b].display, "Deep");
        Ok(())
    }
}
