//! Standalone, separately billed web APIs. Results are untrusted tool data.
use crate::{providers::Providers, *};
use serde_json::json;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub fn retry_delay(r: &reqwest::Response, attempt: u32) -> Option<Duration> {
    let status = r.status();
    if !status.is_server_error() && !matches!(status.as_u16(), 408 | 429) {
        return None;
    }
    let wait = r
        .headers()
        .get("retry-after")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| {
            s.parse::<u64>().ok().or_else(|| {
                chrono::DateTime::parse_from_rfc2822(s)
                    .ok()
                    .map(|t| (t.timestamp() - now() / 1000).max(1) as u64)
            })
        })
        .unwrap_or(1 << attempt);
    (wait <= 60).then(|| Duration::from_secs(wait.max(1)))
}
fn number(a: &Value, k: &str, default: u64, min: u64, max: u64) -> Result<u64> {
    if a.get(k).is_none() {
        return Ok(default);
    }
    a[k].as_u64()
        .filter(|n| (min..=max).contains(n))
        .with_context(|| format!("{k} must be {min}..{max}"))
}
fn payload(search: bool, args: &Value) -> Result<Value> {
    if search {
        let q = args["query"].as_str().context("Missing query")?;
        ensure!(
            !q.trim().is_empty() && q.chars().count() <= 128,
            "Expected 1–128 characters"
        );
        Ok(json!({"query":q,"count":number(args,"count",6,1,50)?,"need_content":false}))
    } else {
        let url = args["url"].as_str().context("Missing URL")?;
        let u = reqwest::Url::parse(url)?;
        ensure!(
            url.chars().count() <= 8192
                && matches!(u.scheme(), "http" | "https")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none(),
            "Expected HTTP(S) URL without credentials"
        );
        number(args, "offset", 0, 0, 16_777_216)?;
        number(args, "limit", 12000, 1, 24000)?;
        Ok(json!({"url":url}))
    }
}
fn render(search: bool, args: &Value, v: Value) -> Result<String> {
    if search {
        let items = v["results"].as_array().context("Invalid search results")?;
        let mut rows = vec![];
        let mut bytes = 0;
        for item in items {
            let summary = item["summary"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| item["snippet"].as_str())
                .unwrap_or_default();
            let row = json!({"title":item["title"],"url":item["url"],"date":item["date"],"site":item["site_name"],"summary":clip(summary,3000)});
            bytes += row.to_string().len();
            if bytes > 36000 {
                break;
            }
            rows.push(row);
        }
        Ok(json!({"results":rows,"omitted":items.len()-rows.len()}).to_string())
    } else {
        let text = v["content"].as_str().context("Missing Markdown")?;
        let start = number(args, "offset", 0, 0, 16_777_216)? as usize;
        let n = number(args, "limit", 12000, 1, 24000)? as usize;
        let mut chars = text.chars().skip(start);
        let page: String = chars.by_ref().take(n).collect();
        let next = if chars.next().is_some() {
            format!("\n[continue with offset={}]", start + n)
        } else {
            String::new()
        };
        Ok(format!(
            "{}\n{}\n\n{page}{next}",
            v["title"].as_str().unwrap_or_default(),
            args["url"].as_str().unwrap_or_default()
        ))
    }
}
pub async fn run(
    p: &Providers,
    search: bool,
    args: &Value,
    cancel: &CancellationToken,
) -> Result<String> {
    let body = payload(search, args)?;
    let key = p.key()?;
    let url = if search {
        "https://api.deepseek.com/v1/tools/search"
    } else {
        "https://api.deepseek.com/v1/tools/fetch"
    };
    let request = async {
        for attempt in 0..=2 {
            let res = p
                .http
                .post(url)
                .bearer_auth(&key)
                .json(&body)
                .timeout(Duration::from_secs(45))
                .send()
                .await;
            if attempt < 2 {
                if let Ok(r) = &res {
                    if let Some(d) = retry_delay(r, attempt) {
                        tokio::time::sleep(d).await;
                        continue;
                    }
                } else {
                    tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                    continue;
                }
            }
            let mut r = res?;
            let status = r.status();
            let mut buf = vec![];
            while let Some(bytes) = r.chunk().await? {
                ensure!(
                    buf.len() + bytes.len() <= 16 * 1024 * 1024,
                    "Web response too large"
                );
                buf.extend(bytes);
            }
            let v: Value = serde_json::from_slice(&buf)
                .with_context(|| format!("DeepSeek Web HTTP {status}"))?;
            ensure!(
                status.is_success(),
                "DeepSeek Web HTTP {status}: {}",
                clip(
                    &v["error"]["message"]
                        .as_str()
                        .unwrap_or_default()
                        .replace(&key, "***"),
                    600
                )
            );
            return render(search, args, v);
        }
        unreachable!()
    };
    tokio::select! {_=cancel.cancelled()=>anyhow::bail!("cancelled"),r=tokio::time::timeout(Duration::from_secs(100),request)=>r?}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_and_validation() -> Result<()> {
        assert!(payload(true, &json!({"query":"界".repeat(128)})).is_ok());
        assert!(payload(true, &json!({"query":"界".repeat(129)})).is_err());
        assert!(payload(false, &json!({"url":"https://a:b@example.org"})).is_err());
        let args = json!({"url":"https://example.org","limit":2,"offset":1});
        assert!(
            render(false, &args, json!({"content":"あWeb中文"}))?
                .ends_with("We\n[continue with offset=3]")
        );
        assert!(render(true, &args, json!({"results":[]}))?.contains("[]"));
        Ok(())
    }
}
