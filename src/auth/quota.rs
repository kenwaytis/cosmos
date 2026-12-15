//! Codex plan usage. Never send a Cell token to ChatGPT or expose a grant over IPC.
use super::*;
const CLIENT: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
pub const REDIRECT: &str = "http://localhost:1455/auth/callback";
const USAGE: &str = "https://chatgpt.com/backend-api/wham/usage";

#[derive(Serialize, Deserialize, Clone)]
pub struct Window {
    pub seconds: u64,
    pub remaining: f64,
    pub reset_at: Option<i64>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Reading {
    pub observed: i64,
    pub windows: Vec<Window>,
}
impl Reading {
    pub fn fresh_for(&self, at: i64, ttl: i64) -> Duration {
        if at < self.observed {
            return Duration::ZERO;
        }
        let until = self
            .windows
            .iter()
            .filter_map(|w| w.reset_at)
            .fold(self.observed.saturating_add(ttl), i64::min);
        Duration::from_secs(until.saturating_sub(at).max(0) as u64)
    }
}
#[derive(Default, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub enum Status {
    #[default]
    Disconnected,
    Ready,
    Reauthorize,
    Throttled,
    Unavailable,
}
#[derive(Default, Serialize, Deserialize)]
pub struct View {
    pub status: Status,
    pub reading: Option<Reading>,
}
fn parse(body: &Value) -> Option<Reading> {
    let mut windows = vec![];
    for key in ["primary_window", "secondary_window"] {
        let w = &body["rate_limit"][key];
        if w.is_null() {
            continue;
        }
        let used = w["used_percent"]
            .as_f64()
            .filter(|n| (0.0..=100.0).contains(n))?;
        windows.push(Window {
            seconds: w["limit_window_seconds"].as_u64().filter(|n| *n > 0)?,
            remaining: 100. - used,
            reset_at: if w["reset_at"].is_null() {
                None
            } else {
                Some(
                    w["reset_at"]
                        .as_i64()
                        .filter(|n| (1..4_102_444_800).contains(n))?,
                )
            },
        });
    }
    windows.sort_by_key(|w| w.seconds);
    (!windows.is_empty()).then(|| Reading {
        observed: seconds(),
        windows,
    })
}
fn start() -> Result<(PendingLogin, String)> {
    let p = PendingLogin {
        state: random()?,
        verifier: random()?,
        nonce: String::new(),
        redirect: REDIRECT.into(),
        client: CLIENT.into(),
        expires: seconds() + 600,
    };
    let challenge = B64.encode(digest::digest(&digest::SHA256, p.verifier.as_bytes()));
    let mut url = Url::parse("https://auth.openai.com/oauth/authorize")?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", CLIENT),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT),
        ("scope", "openid profile email offline_access"),
        ("state", &p.state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("id_token_add_organizations", "true"),
        ("codex_cli_simplified_flow", "true"),
        ("originator", "cosmos"),
    ]);
    Ok((p, url.into()))
}
#[derive(Serialize, Deserialize)]
struct Credential {
    access: String,
    refresh: String,
    account: String,
    expires: i64,
}
fn status(code: reqwest::StatusCode) -> Status {
    match code.as_u16() {
        401 => Status::Reauthorize,
        429 => Status::Throttled,
        _ => Status::Unavailable,
    }
}
async fn exchange(http: &Client, fields: &[(&str, &str)]) -> Result<Credential, Status> {
    let r = http
        .post("https://auth.openai.com/oauth/token")
        .form(fields)
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|_| Status::Unavailable)?;
    if !r.status().is_success() {
        return Err(if r.status() == 400 {
            Status::Reauthorize
        } else {
            status(r.status())
        });
    }
    let v: Value = r.json().await.map_err(|_| Status::Unavailable)?;
    credential(&v).map_err(|_| Status::Reauthorize)
}
fn credential(v: &Value) -> Result<Credential> {
    let access = field(v, "access_token")?;
    // Routing hint only, from the fixed TLS token endpoint, not proof of identity.
    let payload = access.split('.').nth(1).context("Missing claims")?;
    let claims: Value = serde_json::from_slice(&B64.decode(payload)?)?;
    let account = field(&claims["https://api.openai.com/auth"], "chatgpt_account_id")?;
    let ttl = v["expires_in"]
        .as_i64()
        .filter(|n| *n > 0)
        .context("Invalid expiry")?;
    Ok(Credential {
        access: access.into(),
        refresh: field(v, "refresh_token")?.into(),
        account: account.into(),
        expires: seconds().saturating_add(ttl),
    })
}
fn save(g: &Credential) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(home())?;
    tmp.write_all(&protect(&serde_json::to_vec(g)?, true)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(home().join("quota.dat"))?;
    Ok(())
}
async fn read(http: &Client, mut g: Credential) -> Result<Reading, Status> {
    if g.expires <= seconds() + 120 {
        let next = exchange(
            http,
            &[
                ("client_id", CLIENT),
                ("grant_type", "refresh_token"),
                ("refresh_token", &g.refresh),
            ],
        )
        .await?;
        if g.account != next.account {
            return Err(Status::Reauthorize);
        }
        save(&next).map_err(|_| Status::Unavailable)?;
        g = next;
    }
    let r = http
        .get(USAGE)
        .bearer_auth(g.access)
        .header("chatgpt-account-id", g.account)
        .header("cache-control", "no-store")
        .header("accept", "application/json")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| Status::Unavailable)?;
    if !r.status().is_success() {
        return Err(status(r.status()));
    }
    parse(&r.json().await.map_err(|_| Status::Unavailable)?).ok_or(Status::Unavailable)
}
#[derive(Default)]
pub(crate) struct Service {
    login: Option<PendingLogin>,
    reading: Option<Reading>,
    failure: Option<(i64, Status)>,
}
impl Service {
    pub(crate) async fn handle(&mut self, http: &Client, op: &str, value: &str) -> Result<Reply> {
        let path = home().join("quota.dat");
        match op {
            "login" => {
                let (p, text) = start()?;
                self.login = Some(p);
                return Ok(Reply {
                    text,
                    ..Default::default()
                });
            }
            "callback" => {
                let p = self.login.take().context("Login expired")?;
                let (_, code) = p.callback(value)?;
                let g = exchange(
                    http,
                    &[
                        ("client_id", CLIENT),
                        ("grant_type", "authorization_code"),
                        ("redirect_uri", REDIRECT),
                        ("code", &code),
                        ("code_verifier", &p.verifier),
                    ],
                )
                .await
                .map_err(|_| anyhow::anyhow!("Sign-in failed"))?;
                save(&g)?;
                *self = Self::default();
                return Ok(Reply::default());
            }
            "disconnect" => {
                if path.try_exists()? {
                    fs::remove_file(&path)?;
                }
                *self = Self::default();
            }
            "open" | "refresh" => (),
            _ => anyhow::bail!("Unknown quota operation"),
        }
        let status = if !path.try_exists()? {
            self.reading = None;
            self.failure = None;
            Status::Disconnected
        } else if op == "open"
            && let Some((at, error)) = self.failure
            && seconds() - at < 30
        {
            error
        } else if op == "open"
            && self.failure.is_none()
            && self
                .reading
                .as_ref()
                .is_some_and(|r| !r.fresh_for(seconds(), 30).is_zero())
        {
            Status::Ready
        } else {
            let stored = fs::read(path)?;
            let result = match protect(&stored, false)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
            {
                Some(g) => read(http, g).await,
                None => Err(Status::Reauthorize),
            };
            match result {
                Ok(r) => {
                    self.reading = Some(r);
                    self.failure = None;
                    Status::Ready
                }
                Err(e) => {
                    self.failure = Some((seconds(), e));
                    e
                }
            }
        };
        Ok(Reply {
            text: serde_json::to_string(&View {
                status,
                reading: self.reading.clone(),
            })?,
            ..Default::default()
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_real_main_windows() {
        let w = json!({"used_percent":21.5,"limit_window_seconds": 18000});
        assert!(parse(&json!({"credits":w})).is_none());
        let mut body = json!({"rate_limit":{"secondary_window":w}});
        let r = parse(&body).unwrap();
        assert_eq!(r.windows.len(), 1);
        assert_eq!(r.windows[0].remaining, 78.5);
        assert_eq!(r.fresh_for(r.observed + 29, 30), Duration::from_secs(1));
        assert!(r.fresh_for(r.observed + 30, 30).is_zero());
        body["rate_limit"]["primary_window"] =
            json!({"used_percent":100,"limit_window_seconds":604800,"reset_at":100});
        let r = parse(&body).unwrap();
        assert_eq!(r.windows[1].remaining, 0.);
        assert!(r.fresh_for(r.observed, 30).is_zero());
        for (field, value) in [
            ("used_percent", 101),
            ("limit_window_seconds", 0),
            ("reset_at", 1_800_000_000_000i64),
        ] {
            let mut invalid = body.clone();
            invalid["rate_limit"]["primary_window"][field] = value.into();
            assert!(parse(&invalid).is_none());
        }
    }
    #[test]
    fn isolated_login() -> Result<()> {
        let (p, url) = start()?;
        assert!(!url.contains(&p.verifier));
        assert!(p.callback("state=bad&code=x").is_err());
        assert_eq!(p.callback(&format!("state={}&code=x", p.state))?.0, CLIENT);
        let payload =
            B64.encode(br#"{"https://api.openai.com/auth":{"chatgpt_account_id":"team"}}"#);
        let v =
            json!({"access_token":format!("x.{payload}.y"),"refresh_token":"r","expires_in":3600});
        assert_eq!(credential(&v)?.account, "team");
        Ok(())
    }
}
