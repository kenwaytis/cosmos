//! A remote Host cannot use Desktop as a general HTTP proxy. Restrict the
//! number of artifacts, repository, path syntax and byte budget per action.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
fn allowed(id: &str, url: &str) -> bool {
    let repo = match id {
        "codex" => "openai/codex",
        "pi" => "earendil-works/pi",
        "claude" => "",
        _ => return false,
    };
    if url.len() > 512
        || url.contains("..")
        || !url
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":/-_.".contains(&b))
    {
        return false;
    }
    if id == "claude" {
        return url.starts_with("https://downloads.claude.ai/claude-code-releases/");
    }
    url == format!("https://api.github.com/repos/{repo}/releases/latest")
        || url.starts_with(&format!("https://github.com/{repo}/releases/download/"))
}
impl Client {
    pub async fn agent_operation(&mut self, mut req: Request, remote: bool) -> Result<()> {
        let Request::Agent { id, action, value } = &mut req else {
            anyhow::bail!("Expected agent operation")
        };
        if !remote || !matches!(action.as_str(), "install" | "check" | "retry_update") {
            self.call(req).await?;
            return Ok(());
        }
        let agent = id.clone();
        let token = uuid::Uuid::new_v4().to_string();
        *value = token.clone();
        self.call(req).await?;
        let transfer = |chunk: String, done: bool| Request::AgentTransfer {
            token: token.clone(),
            chunk,
            done,
        };
        let mut remaining = 3;
        loop {
            let r = self.call(transfer(String::new(), false)).await?;
            if r.id == "finished" {
                return Ok(());
            }
            if r.text.is_empty() {
                sleep(Duration::from_millis(400)).await;
                continue;
            }
            ensure!(
                remaining > 0 && allowed(&agent, &r.text) && (1..=512 << 20).contains(&r.head),
                "Unexpected agent artifact"
            );
            remaining -= 1;
            let bytes = match crate::agent_packages::fetch_direct(&r.text, r.head as usize).await {
                Ok(b) => b,
                Err(err) => {
                    self.call(transfer(String::new(), true)).await?;
                    return Err(err);
                }
            };
            for chunk in bytes.chunks(768 * 1024) {
                self.call(transfer(STANDARD.encode(chunk), false)).await?;
            }
            self.call(transfer(String::new(), true)).await?;
        }
    }
}
#[test]
fn proxy_only_accepts_the_expected_upstream() {
    assert!(allowed(
        "codex",
        "https://api.github.com/repos/openai/codex/releases/latest"
    ));
    assert!(!allowed(
        "pi",
        "https://api.github.com/repos/openai/codex/releases/latest"
    ));
    assert!(!allowed(
        "claude",
        "https://downloads.claude.ai/claude-code-releases/../private"
    ));
    assert!(!allowed("codex", "http://localhost/"));
}
