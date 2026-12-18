//! DeepSeek web APIs and keyless Exa search / local fetch.
//! Results are untrusted tool data.
mod local;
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
fn exa_results(buf: &[u8], count: usize) -> Result<Value> {
    // Hosted MCP returns either JSON or a server-sent message event.
    let raw = std::str::from_utf8(buf)?;
    let data = raw
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .find(|line| line.contains("\"result\"") || line.contains("\"error\""))
        .unwrap_or(raw);
    let v: Value = serde_json::from_str(data).context("Invalid Exa response")?;
    ensure!(
        v.get("error").is_none() && v["result"]["isError"] != true,
        "Exa search failed or reached its free limit. Retry later or configure a DeepSeek API key."
    );
    let content = v["result"]["content"]
        .as_array()
        .context("Missing Exa content")?;
    let mut rows = Vec::new();
    for block in content {
        let Some(text) = block["text"].as_str() else {
            continue;
        };
        if text.trim().starts_with("No results found") {
            continue;
        }
        for entry in text.split("\n\n---\n\nTitle: ") {
            let mut lines = entry.trim().lines();
            let title = lines
                .next()
                .unwrap_or_default()
                .trim_start_matches("Title: ");
            let url = lines
                .next()
                .and_then(|l| l.strip_prefix("URL: "))
                .context("Invalid Exa search result")?;
            let mut date = None;
            let mut summary = Vec::new();
            for line in lines {
                if summary.is_empty() {
                    if let Some(d) = line.strip_prefix("Published: ") {
                        date = (d != "N/A").then_some(d);
                        continue;
                    }
                    if line.starts_with("Author: ") || matches!(line, "Highlights:" | "Text:") {
                        continue;
                    }
                }
                summary.push(line);
            }
            rows.push(json!({"title":title,"url":url,"date":date,"summary":summary.join("\n")}));
            if rows.len() == count {
                return Ok(json!({"results":rows}));
            }
        }
    }
    Ok(json!({"results":rows}))
}
pub async fn run(
    p: &Providers,
    search: bool,
    args: &Value,
    cancel: &CancellationToken,
) -> Result<String> {
    let body = payload(search, args)?;
    let request = async {
        if let Some(key) = p.deepseek_key()
            && let Some(result) = remote(p, search, args, &body, Some(&key)).await?
        {
            return Ok(result);
        }
        if search {
            remote(p, true, args, &body, None)
                .await?
                .context("Missing Exa response")
        } else {
            tokio::time::timeout(Duration::from_secs(45), local::fetch(args)).await?
        }
    };
    tokio::select! {_=cancel.cancelled()=>anyhow::bail!("cancelled"),r=tokio::time::timeout(Duration::from_secs(100),request)=>r?}
}

fn use_free(key: Option<&str>, status: u16) -> bool {
    key.is_some() && matches!(status, 401 | 402 | 403 | 429)
}

// None requests a keyless retry. Never forward credentials or the authenticated request.
async fn remote(
    p: &Providers,
    search: bool,
    args: &Value,
    body: &Value,
    key: Option<&str>,
) -> Result<Option<String>> {
    let count = body["count"].as_u64().unwrap_or_default() as usize;
    let url = if key.is_none() {
        "https://mcp.exa.ai/mcp"
    } else if search {
        "https://api.deepseek.com/v1/tools/search"
    } else {
        "https://api.deepseek.com/v1/tools/fetch"
    };
    let body = if key.is_none() {
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
            "name":"web_search_exa","arguments":{"query":body["query"],"numResults":count}
        }})
    } else {
        body
    };
    for attempt in 0..=2 {
        let req = p.http.post(url);
        let req = match key {
            Some(k) => req.bearer_auth(k),
            None => req.header("Accept", "application/json, text/event-stream"),
        };
        let res = req.json(body).timeout(Duration::from_secs(45)).send().await;
        if res
            .as_ref()
            .is_ok_and(|r| use_free(key, r.status().as_u16()))
        {
            return Ok(None);
        }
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
        let Some(key) = key else {
            ensure!(status.is_success(), "Exa search HTTP {status}");
            return render(true, args, exa_results(&buf, count)?).map(Some);
        };
        let v: Value =
            serde_json::from_slice(&buf).with_context(|| format!("DeepSeek Web HTTP {status}"))?;
        ensure!(
            status.is_success(),
            "DeepSeek Web HTTP {status}: {}",
            clip(
                &v["error"]["message"]
                    .as_str()
                    .unwrap_or_default()
                    .replace(key, "***"),
                600
            )
        );
        return render(search, args, v).map(Some);
    }
    unreachable!()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_only_for_deepseek_account_errors() {
        for status in [401, 402, 403, 429] {
            assert!(use_free(Some("test"), status));
            assert!(!use_free(None, status));
        }
        for status in [200, 400, 404, 500] {
            assert!(!use_free(Some("test"), status));
        }
    }
    #[test]
    fn keyless_results() -> Result<()> {
        let v = json!({"result":{"content":[{"type":"text","text":"Title: A\nURL: https://a.org/\nPublished: N/A\nAuthor: N/A\nHighlights:\n中文\n\n---\n\nTitle: B\nURL: https://b.org/\nPublished: 2026-01-01\nText: example"}]}});
        let event = format!("event: message\ndata: {v}\n\n");
        let rows = exa_results(event.as_bytes(), 2)?;
        assert_eq!(rows["results"][0]["summary"], "中文");
        assert_eq!(rows["results"][1]["title"], "B");
        assert_eq!(
            exa_results(v.to_string().as_bytes(), 1)?["results"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(exa_results(br#"{"result":{"isError":true,"content":[]}}"#, 2).is_err());
        Ok(())
    }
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
