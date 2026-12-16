//! Sign in with OpenAI (OSS dynamic agent client). Only this host holds the verifier
//! and tokens. The desktop owns the browser and forwards the loopback query over IPC.
use crate::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::{Client, Url};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
    signature,
};
use std::{io::Write, time::Duration};
pub mod quota;
const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const DYNAMIC: &str = "dynamic_agent_client";
const DIRECT: &str = "chatgpt.tokens.use.direct";

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Grant {
    pub client: String,
    pub email: String,
    subject: String,
    #[serde(default)]
    tokens: Option<Tokens>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Tokens {
    access: String,
    refresh: String,
    id: String,
    scope: String,
    expires: i64,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Vault {
    pub host: String,
    pub key: String,
    pub active: String,
    pub grants: Vec<Grant>,
    #[serde(default)]
    pub models: std::collections::BTreeMap<String, Vec<Capability>>,
    #[serde(default)]
    pub preferred: String,
    #[serde(default)]
    pub title_route: String,
    #[serde(default)]
    pub title_effort: String,
    #[serde(default)]
    pub preferences: std::collections::BTreeMap<String, ModelPreferences>,
    #[serde(default)]
    pub channels: Vec<providers::Channel>,
    #[serde(default)]
    pub profiles: Vec<providers::Profile>,
}
#[cfg(windows)]
fn protect(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI takes a read-only input blob and returns a LocalAlloc buffer.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(data)
    }
}
#[cfg(not(windows))]
fn protect(bytes: &[u8], _: bool) -> Result<Vec<u8>> {
    Ok(bytes.to_owned())
}
impl Vault {
    pub fn load() -> Result<Self> {
        let path = home().join("providers.dat");
        if !path.try_exists()? {
            return Ok(Self {
                host: format!("urn:uuid:{}", uuid::Uuid::new_v4()),
                ..Default::default()
            });
        }
        Ok(serde_json::from_slice(&protect(&fs::read(path)?, false)?)?)
    }
    pub fn save(&self) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(home())?;
        tmp.write_all(&protect(&serde_json::to_vec(self)?, true)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(home().join("providers.dat"))?;
        Ok(())
    }
    pub fn key(&self) -> Option<String> {
        if self.key.is_empty() {
            std::env::var("DEEPSEEK_API_KEY")
                .ok()
                .filter(|v| !v.trim().is_empty())
        } else {
            Some(self.key.clone())
        }
    }
    pub fn grant(&self, id: &str) -> Result<&Grant> {
        self.grants
            .iter()
            .find(|g| g.client == id)
            .context("Sign in with OpenAI again")
    }
    pub fn put(&mut self, g: Grant) {
        self.grants.retain(|old| old.client != g.client);
        self.grants.push(g)
    }
}
fn random() -> Result<String> {
    let mut b = [0; 32];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| anyhow::anyhow!("OS random generator failed"))?;
    Ok(B64.encode(b))
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .with_context(|| format!("Invalid OAuth field: {k}"))
}
fn seconds() -> i64 {
    now() / 1000
}
pub struct PendingLogin {
    state: String,
    nonce: String,
    verifier: String,
    redirect: String,
    client: String,
    expires: i64,
}
impl PendingLogin {
    pub fn start(v: &Vault, port: u16, account: String) -> Result<(Self, String)> {
        ensure!(port > 0, "Invalid callback port");
        if !account.is_empty() {
            v.grant(&account)?;
        }
        let login = Self {
            state: random()?,
            nonce: random()?,
            verifier: random()?,
            redirect: format!("http://127.0.0.1:{port}/auth/callback"),
            client: account,
            expires: seconds() + 600,
        };
        let challenge = B64.encode(digest::digest(&digest::SHA256, login.verifier.as_bytes()));
        let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize")?;
        {
            let mut q = url.query_pairs_mut();
            if login.client.is_empty() {
                q.append_pair("client_id", DYNAMIC)
                    .append_pair("agent_name_hint", "Cosmos");
            } else {
                q.append_pair("client_id", &login.client);
                if v.grant(&login.client)?.needs_consent() {
                    q.append_pair("prompt", "consent");
                }
            }
            q.extend_pairs([
                ("ext_agent_host_id", v.host.as_str()),
                ("response_type", "code"),
                ("redirect_uri", &login.redirect),
                ("resource", RESOURCE),
                (
                    "scope",
                    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
                ),
                ("state", &login.state),
                ("nonce", &login.nonce),
                ("code_challenge_method", "S256"),
                ("code_challenge", &challenge),
            ]);
        }
        Ok((login, url.into()))
    }
    fn callback(&self, query: &str) -> Result<(String, String)> {
        ensure!(seconds() < self.expires, "Login expired");
        let mut u = Url::parse(&self.redirect)?;
        u.set_query(Some(query));
        let mut q = std::collections::HashMap::new();
        for (k, v) in u.query_pairs() {
            ensure!(q.insert(k, v).is_none(), "Duplicate OAuth parameter");
        }
        ensure!(
            q.get("state").is_some_and(|s| s == &self.state),
            "OAuth state mismatch"
        );
        ensure!(!q.contains_key("error"), "OpenAI authorization declined");
        let client = q
            .get("client_id")
            .map_or(self.client.as_str(), |v| v.as_ref());
        ensure!(
            !client.is_empty()
                && client != DYNAMIC
                && (self.client.is_empty() || self.client == client),
            "Invalid OAuth client"
        );
        Ok((
            client.into(),
            q.get("code")
                .filter(|s| !s.is_empty())
                .context("Missing OAuth code")?
                .to_string(),
        ))
    }
    pub async fn finish(self, http: &Client, query: &str, v: &Vault) -> Result<Grant> {
        let (client, code) = self.callback(query)?;
        let reply = exchange(
            http,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", &client),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect),
                ("resource", RESOURCE),
            ],
        )
        .await?;
        let id = field(&reply, "id_token")?;
        let keys: Value = http
            .get(format!("{ISSUER}/.well-known/jwks.json"))
            .timeout(Duration::from_secs(20))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let claims = verify(id, &keys, &client, &self.nonce)?;
        let subject = field(&claims, "sub")?.to_owned();
        if let Ok(old) = v.grant(&client) {
            ensure!(subject == old.subject, "OpenAI identity mismatch");
        }
        Ok(Grant {
            client,
            subject,
            email: claims["email"].as_str().unwrap_or("OpenAI").into(),
            tokens: Some(Tokens::parse(&reply, None)?),
        })
    }
}
fn verify(id: &str, keys: &Value, client: &str, nonce: &str) -> Result<Value> {
    let (signed, sig) = id.rsplit_once('.').context("Invalid ID token")?;
    let (header, payload) = signed.split_once('.').context("Invalid ID token")?;
    let h: Value = serde_json::from_slice(&B64.decode(header)?)?;
    let kid = field(&h, "kid")?;
    ensure!(h["alg"] == "RS256", "Unsupported ID signature");
    let k = keys["keys"]
        .as_array()
        .and_then(|a| a.iter().find(|k| k["kid"] == kid && k["kty"] == "RSA"))
        .context("Unrecognized ID signature")?;
    signature::RsaPublicKeyComponents {
        n: B64.decode(field(k, "n")?)?,
        e: B64.decode(field(k, "e")?)?,
    }
    .verify(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        signed.as_bytes(),
        &B64.decode(sig)?,
    )
    .map_err(|_| anyhow::anyhow!("Invalid ID signature"))?;
    let c: Value = serde_json::from_slice(&B64.decode(payload)?)?;
    ensure!(
        c["iss"] == ISSUER
            && c["nonce"] == nonce
            && c["exp"].as_i64().unwrap_or_default() > seconds()
            && (c["aud"] == client
                || c["aud"].as_array().is_some_and(
                    |a| a.iter().any(|v| v == client) && (a.len() == 1 || c["azp"] == client)
                ))
            && (c["azp"].is_null() || c["azp"] == client),
        "Invalid ID token claims"
    );
    Ok(c)
}
async fn exchange(http: &Client, form: &[(&str, &str)]) -> Result<Value> {
    let r = http
        .post(TOKEN)
        .timeout(Duration::from_secs(25))
        .form(form)
        .send()
        .await?;
    if r.status() == 400 || r.status() == 401 {
        let status = r.status();
        let body = r.json::<Value>().await.unwrap_or_default();
        match body["error"]
            .as_str()
            .or_else(|| body["error"]["code"].as_str())
            .or_else(|| body["code"].as_str())
        {
            Some(
                "invalid_grant"
                | "invalid_refresh_token"
                | "token_expired"
                | "refresh_token_expired"
                | "refresh_token_invalidated"
                | "refresh_token_reused",
            ) => anyhow::bail!("Sign in with OpenAI again"),
            Some("invalid_client") => anyhow::bail!("Invalid OAuth client"),
            _ => anyhow::bail!("OAuth HTTP {status}"),
        }
    }
    Ok(r.error_for_status()?.json().await?)
}
impl Tokens {
    fn parse(v: &Value, old: Option<&Tokens>) -> Result<Self> {
        let scope = v["scope"]
            .as_str()
            .or_else(|| old.map(|o| o.scope.as_str()))
            .unwrap_or_default();
        let enabled = scope.split_whitespace().any(|s| s == DIRECT);
        let ttl = v["expires_in"]
            .as_i64()
            .filter(|n| *n > 0)
            .context("Missing OAuth expiry")?;
        Ok(Self {
            access: field(v, "access_token")?.into(),
            refresh: v["refresh_token"]
                .as_str()
                .or_else(|| old.map(|o| o.refresh.as_str()))
                .filter(|s| !s.is_empty())
                .or_else(|| (!enabled).then_some(""))
                .context("Missing refresh token")?
                .into(),
            scope: scope.into(),
            expires: seconds().saturating_add(ttl),
            id: old.map_or_else(
                || v["id_token"].as_str().unwrap_or_default().into(),
                |o| o.id.clone(),
            ),
        })
    }
}
impl Grant {
    pub fn needs_consent(&self) -> bool {
        self.tokens
            .as_ref()
            .is_some_and(|t| !t.scope.split_whitespace().any(|s| s == DIRECT))
    }
    pub fn signed_in(&self) -> bool {
        self.tokens.is_some()
    }
    pub fn access(&self, rejected: Option<&str>) -> Option<String> {
        self.tokens
            .as_ref()
            .filter(|t| {
                !self.needs_consent()
                    && t.expires > seconds() + 120
                    && Some(t.access.as_str()) != rejected
            })
            .map(|t| t.access.clone())
    }
    pub async fn refresh(&mut self, http: &Client) -> Result<String> {
        let t = self.tokens.as_ref().context("Sign in with OpenAI again")?;
        let v = exchange(
            http,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &self.client),
                ("refresh_token", &t.refresh),
                ("resource", RESOURCE),
            ],
        )
        .await?;
        let next = Tokens::parse(&v, Some(t))?;
        let access = next.access.clone();
        self.tokens = Some(next);
        ensure!(!self.needs_consent(), "OpenAI plan usage not authorized");
        Ok(access)
    }
    pub fn clear(&mut self) {
        self.tokens = None;
    }
    pub async fn revoke(&self, http: &Client) -> bool {
        let Some(t) = &self.tokens else { return true };
        // Published revocation_endpoint in auth.openai.com's OIDC discovery document.
        for delay in [0, 1, 2] {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            if let Ok(r) = http
                .post(format!("{ISSUER}/api/accounts/oauth/revoke"))
                .timeout(Duration::from_secs(8))
                .form(&[
                    (
                        "token",
                        if t.refresh.is_empty() {
                            t.access.as_str()
                        } else {
                            t.refresh.as_str()
                        },
                    ),
                    (
                        "token_type_hint",
                        if t.refresh.is_empty() {
                            "access_token"
                        } else {
                            "refresh_token"
                        },
                    ),
                    ("client_id", &self.client),
                ])
                .send()
                .await
            {
                if r.status() == 200 {
                    return true;
                }
                if !r.status().is_server_error() {
                    break;
                }
            }
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_binding_and_scope() -> Result<()> {
        let (p, url) = PendingLogin::start(&Vault::default(), 4444, String::new())?;
        assert!(url.contains("dynamic_agent_client") && !url.contains(&p.verifier));
        let q = format!("state={}&code=x", p.state);
        assert!(p.callback(&q).is_err());
        assert!(p.callback("state=x&code=x&client_id=y").is_err());
        assert_eq!(p.callback(&format!("{q}&client_id=abc"))?.0, "abc");
        let grant = Grant {
            tokens: Some(Tokens::parse(
                &serde_json::json!({"scope":"openid","access_token":"x","expires_in":3600}),
                None,
            )?),
            ..Default::default()
        };
        assert!(grant.needs_consent() && grant.access(None).is_none());
        Ok(())
    }
    #[test]
    fn returning_login_and_refresh_rotation() -> Result<()> {
        let mut vault = Vault {
            host: format!("urn:uuid:{}", uuid::Uuid::new_v4()),
            ..Default::default()
        };
        let old = Tokens::parse(
            &serde_json::json!({"access_token":"original","refresh_token":"refresh1","scope":DIRECT,"expires_in":3600}),
            None,
        )?;
        let next = Tokens::parse(
            &serde_json::json!({"access_token":"rotated","refresh_token":"refresh2","expires_in":3600}),
            Some(&old),
        )?;
        assert_eq!(next.refresh, "refresh2");
        assert_eq!(next.scope, DIRECT);
        let g = Grant {
            client: "oaiapp_1".into(),
            tokens: Some(next),
            ..Default::default()
        };
        assert!(g.access(Some("rotated")).is_none());
        assert_eq!(g.access(Some("original")).as_deref(), Some("rotated"));
        vault.put(g);
        let (p, url) = PendingLogin::start(&vault, 1234, "oaiapp_1".into())?;
        assert!(!url.contains("agent_name_hint") && !url.contains("rotated"));
        let query = format!("state={}&code=code", p.state);
        assert_eq!(p.callback(&query)?.0, "oaiapp_1");
        assert!(p.callback(&format!("{query}&client_id=other")).is_err());
        assert!(p.callback(&format!("{query}&error=access_denied")).is_err());
        Ok(())
    }
}
