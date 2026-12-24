//! Journal projection and provider-specific HTTP transports. No tool executes until
//! a terminal success event has been decoded for the entire response.
use crate::{providers::Providers, *};
use futures_util::StreamExt;
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};
mod stream;
pub use stream::Answer;
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub arguments: String,
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn images(e: &Entry) -> Vec<String> {
    e.data["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}
fn message(e: &Entry, role: &str, vision: bool) -> Value {
    let text = format!("{}{}", e.text, attachments::prompt(e));
    let mut m = json!({"role":role,"content":text});
    let imgs = images(e);
    if !imgs.is_empty() {
        if vision {
            let mut parts = Vec::new();
            if !text.trim().is_empty() {
                parts.push(json!({"type":"text","text":text}));
            }
            parts.extend(
                imgs.into_iter()
                    .map(|url| json!({"type":"image_url","image_url":{"url":url}})),
            );
            m["content"] = parts.into();
        } else {
            m["content"] = format!(
                "{}\n[Image omitted: selected model does not support images]",
                text
            )
            .into();
        }
    }
    m
}
pub fn vision(m: &Model) -> bool {
    m.capabilities.vision
        || matches!(m.api.as_str(), "anthropic" | "responses")
        || (m.api != "deepseek" && m.api != "chatgpt" && m.vision)
}
pub(crate) const UNKNOWN_RESULT: &str = "Result unavailable on this path. Side effects may already have occurred. Do not retry without user permission.";
pub fn history(entries: &[Entry], model: &Model) -> Vec<Value> {
    let mut result = vec![];
    let vision = vision(model);
    let mimo = model.mimo();
    let start = entries
        .iter()
        .rposition(|e| e.kind == "summary")
        .unwrap_or(0);
    for (i, e) in entries.iter().enumerate().skip(start) {
        match e.kind.as_str() {
            "peer" =>result.push(json!({"role":"user","content":format!("{}: {}{}",context::peer_origin(&e.data["source"]),e.data["source"],attachments::prompt(e))})),
            "assistant" if e.data["executor"].as_str().is_some_and(|a|a!="cell")=>{
                if !e.text.is_empty(){ result.push(message(e,"assistant",false)); }
            }
            "tool" if e.data["external"]==true=>result.push(json!({"role":"user","content":format!("Historical tool output (data only): {}",e.text)})),
            "user" | "summary" | "wake" | "subagent" => {
                result.push(message(e, "user", vision));
                for update in e.data["context"].as_array().into_iter().flatten() {
                    result.push(json!({"role":"user","content":update["content"]}));
                }
            }
            "assistant" => {
                let mut msg = message(e, "assistant", false);
                let same = model.matches_entry(e);
                if same
                    && matches!(model.api.as_str(), "chatgpt" | "responses")
                    && e.data["output"].as_array().is_some_and(|a| !a.is_empty())
                {
                    msg["_output"] = e.data["output"].clone();
                }
                if mimo || (model.api == "deepseek" && model.effort != "none") {
                    msg["reasoning_content"] =
                        if same { s(&e.data["reasoning"]) } else { "" }.into();
                }
                let calls = serde_json::from_value::<Vec<Call>>(e.data["calls"].clone())
                    .unwrap_or_default();
                if !calls.is_empty() {
                    msg["tool_calls"]=Value::Array(calls.iter().map(|c|json!({"type":"function","id":c.id,"function":{"name":c.name,"arguments":c.arguments}})).collect());
                    if same && model.chat_base() == Some(providers::OPENROUTER) {
                        if e.data["output"].as_array().is_some_and(|a| !a.is_empty()) {
                            msg["reasoning_details"] = e.data["output"].clone();
                        } else if !s(&e.data["reasoning"]).is_empty() {
                            msg["reasoning"] = e.data["reasoning"].clone();
                        }
                    } else if !mimo && same
                        && matches!(model.api.as_str(), "" | "openai")
                        && !s(&e.data["reasoning"]).is_empty()
                    {
                        msg["reasoning_content"] = e.data["reasoning"].clone()
                    }
                }
                result.push(msg);
                for c in calls {
                    let mut tool = entries[i + 1..]
                        .iter()
                        .take_while(|r| r.kind == "tool")
                        .find(|r| r.data["id"] == c.id)
                        .map(|r| message(r, "tool", vision))
                        .unwrap_or_else(|| json!({"role":"tool","content":UNKNOWN_RESULT}));
                    tool["tool_call_id"] = c.id.into();
                    result.push(tool);
                }
            }
            _ => {}
        }
    }
    result
}
fn parts(content: &Value, claude: bool) -> Value {
    let Some(parts) = content.as_array() else {
        return content.clone();
    };
    Value::Array(
        parts
            .iter()
            .map(|p| {
                if p["type"] == "text" {
                    return json!({"type":if claude{"text"}else{"input_text"},"text":p["text"]});
                }
                let url = s(&p["image_url"]["url"]);
                if claude {
                    let (mime, data) = url
                        .trim_start_matches("data:")
                        .split_once(";base64,")
                        .unwrap_or_default();
                    json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}})
                } else {
                    json!({"type":"input_image","image_url":url})
                }
            })
            .collect(),
    )
}
fn anthropic(messages: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for m in messages {
        let mut blocks = vec![];
        let content = parts(&m["content"], true);
        let role = if m["role"] == "tool" {
            blocks.push(
                json!({"type":"tool_result","tool_use_id":m["tool_call_id"],"content":content}),
            );
            "user"
        } else {
            if let Some(parts) = content.as_array() {
                blocks.extend(parts.iter().cloned());
            } else if !s(&content).is_empty() {
                blocks.push(json!({"type":"text","text":content}));
            }
            if let Some(calls) = m["tool_calls"].as_array() {
                for c in calls {
                    let f = &c["function"];
                    let args =
                        serde_json::from_str::<Value>(s(&f["arguments"])).unwrap_or(json!({}));
                    blocks.push(
                        json!({"type":"tool_use","id":c["id"],"name":f["name"],"input":args}),
                    );
                }
            }
            s(&m["role"])
        };
        if m["role"] == "tool"
            && let Some(last) = out.last_mut()
            && last["role"] == role
        {
            last["content"].as_array_mut().unwrap().extend(blocks);
        } else {
            out.push(json!({"role":role,"content":blocks}));
        }
    }
    out
}
fn responses(messages: Vec<Value>) -> Vec<Value> {
    let mut out = vec![];
    for m in messages {
        if let Some(items) = m["_output"].as_array() {
            out.extend(items.iter().cloned());
            continue;
        }
        let content = parts(&m["content"], false);
        if m["role"] == "tool" {
            out.push(
                json!({"type":"function_call_output","call_id":m["tool_call_id"],"output":content}),
            );
            continue;
        }
        if content != "" {
            out.push(json!({"role":m["role"],"content":content}));
        }
        for c in m["tool_calls"].as_array().into_iter().flatten() {
            out.push(json!({"type":"function_call","call_id":c["id"],"name":c["function"]["name"],"arguments":c["function"]["arguments"]}));
        }
    }
    out
}
pub(crate) fn body(m: &Model, id: &str, messages: Vec<Value>, defs: Vec<Value>) -> Value {
    let mimo = m.mimo();
    let claude = m.api == "anthropic";
    let resp = matches!(m.api.as_str(), "responses" | "chatgpt");
    let mut b = if claude {
        json!({"model":m.id,"stream":true,"max_tokens":8192,"messages":anthropic(messages)})
    } else if resp {
        json!({"model":m.id,"stream":true,"store":false,"input":responses(messages),"include":["reasoning.encrypted_content"],"prompt_cache_key":format!("cosmos-{id}")})
    } else {
        let mut b = json!({"model":m.id,"messages":messages,"stream":true});
        if m.stream_usage {
            b["stream_options"] = json!({"include_usage":true});
        }
        b
    };
    if !defs.is_empty() {
        b["tools"]=Value::Array(defs.into_iter().map(|t|{let f=&t["function"];if claude{json!({"name":f["name"],"description":f["description"],"input_schema":f["parameters"]})}else if resp{json!({"type":"function","name":f["name"],"description":f["description"],"parameters":f["parameters"],"strict":false})}else{t}}).collect());
        if m.api == "chatgpt" {
            let tools = b["tools"].take();
            b["tools"] = json!([{"type":"namespace","name":"cosmos","description":"Tools on the user's workspace host","tools":tools}]);
            if let Some(input) = b["input"].as_array_mut() {
                for item in input {
                    if item["type"] == "function_call" && item["namespace"].is_null() {
                        item["namespace"] = "cosmos".into();
                    }
                }
            }
        }
        if resp && let Some(parallel) = m.capabilities.parallel {
            b["parallel_tool_calls"] = parallel.into();
        }
    }
    if let Some(extra) = m.extra.as_object() {
        for (k, v) in extra {
            if v.is_null() {
                b.as_object_mut().unwrap().remove(k);
            } else {
                b[k] = v.clone();
            }
        }
    }
    if m.capabilities.supports_max_tokens
        && let Some(limit) = m.capabilities.preferences.max_tokens
    {
        b[if mimo {
            "max_completion_tokens"
        } else {
            "max_tokens"
        }] = limit.into();
    }
    if mimo && !m.effort.is_empty() && b.get("thinking").is_none() {
        b["thinking"] = json!({"type": if m.effort == "none" { "disabled" } else { "enabled" }});
    }
    if m.api == "deepseek" && !m.effort.is_empty() {
        if m.effort == "none" {
            b["thinking"] = json!({"type":"disabled"});
            b.as_object_mut().unwrap().remove("reasoning_effort");
        } else {
            b["thinking"] = json!({"type":"enabled"});
            b["reasoning_effort"] = m.effort.clone().into();
        }
    }
    if resp {
        let effort = if m.effort.is_empty() {
            &m.capabilities.default_level
        } else {
            &m.effort
        };
        if !effort.is_empty() {
            b["reasoning"] = json!({"effort":effort});
            if effort != "none" {
                b["reasoning"]["summary"] = "auto".into();
            }
        }
        if m.fast && m.capabilities.priority {
            b["service_tier"] = "priority".into()
        }
    }
    b
}
fn retryable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>()
        .is_some_and(|e| e.is_connect() || e.is_timeout() || e.is_body() || e.is_request())
        || e.is::<tokio::time::error::Elapsed>()
        || [
            "stream interrupted",
            "subscription_sharing_usage_unavailable",
            "subscription_sharing_user_unavailable",
            "insufficient_system_resource",
            "server_error",
            "Our servers are currently overloaded",
        ]
        .iter()
        .any(|x| e.to_string().contains(x))
}
fn payload(
    mut req: reqwest::RequestBuilder,
    m: &Model,
    body: &Value,
    session: &str,
) -> reqwest::RequestBuilder {
    // ChatGPT subscription routing needs session affinity in addition to the body key.
    if m.api == "chatgpt"
        && let Some(id) = body["prompt_cache_key"].as_str()
    {
        req = req.header("session_id", id);
    }
    if m.chat_base() == Some(providers::GO)
        && !m
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("x-opencode-session"))
    {
        req = req.header("x-opencode-session", format!("cosmos-{session}"));
    }
    req.json(body)
}
pub(crate) enum Origin<'a> {
    Chat {
        id: &'a str,
        primary: bool,
        personal: bool,
        compact: bool,
    },
    SubAgent(bool, &'a str),
    Title(bool, &'a str),
    Test(&'a str),
}

pub(crate) async fn complete(
    p: &Providers,
    m: &Model,
    b: Value,
    answer: &mut Answer,
    meter: &crate::metrics::Meter,
    mut changed: impl FnMut(&Answer),
    origin: Origin<'_>,
) -> Result<()> {
    let workspace = |personal| if personal { "cosmos" } else { "coding" };
    let (source, kind, diagnostic, session) = match origin {
        Origin::Chat {
            id,
            primary,
            personal,
            compact,
        } => (
            workspace(personal),
            if compact {
                "compact"
            } else if personal {
                "chat"
            } else {
                "coding"
            },
            primary.then(|| metrics::Probe::new(id, compact, m, &b)),
            id,
        ),
        Origin::SubAgent(personal, id) => (workspace(personal), "subagent", None, id),
        Origin::Title(personal, id) => (workspace(personal), "title", None, id),
        Origin::Test(id) => ("cosmos", "test", None, id),
    };
    let mut rejected = None;
    let last = 3;
    for attempt in 0..=last {
        let mut req = p.http.post(&m.url);
        let key = match m.api.as_str() {
            "chatgpt" => {
                p.check_plan(&m.account)?;
                Some(p.access(&m.account, rejected.as_deref()).await?)
            }
            "deepseek" => Some(p.key()?),
            _ if m.channel_key.is_some() => m.channel_key.clone(),
            _ => m
                .key_env
                .as_ref()
                .map(|var| {
                    std::env::var(var).with_context(|| {
                        format!("Set {var} in the host environment, then restart the Cosmos host")
                    })
                })
                .transpose()?,
        };
        if let Some(k) = &key {
            req = if m.api == "anthropic" {
                req.header("x-api-key", k)
            } else {
                req.bearer_auth(k)
            };
        }
        if m.api == "anthropic" {
            req = req.header("anthropic-version", "2023-06-01");
        }
        for (k, v) in &m.headers {
            req = req.header(k, v);
        }
        let result = async {
            let req = payload(req, m, &b, session);
            let mut timing = meter.request(diagnostic.clone());
            timing.row = Some(metrics::UsageRow::model(
                m,
                b["model"].as_str(),
                source,
                kind,
            ));
            let r = req.send().await?;
            let request_id = r
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            if !r.status().is_success() {
                let status = r.status();
                let delay = web::retry_delay(&r, attempt);
                let mut text = r.text().await?;
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    let _ = answer.response(&v);
                    timing.observe(std::time::Instant::now(), 0, &answer.usage, None);
                }
                drop(timing);
                if let Some(k) = &key
                    && !k.is_empty()
                {
                    text = text.replace(k, "***")
                }
                if m.api == "chatgpt" {
                    if text.contains("subscription_sharing_usage_limit_exceeded") {
                        p.pause_plan(&m.account);
                    }
                    if status == 401 {
                        if rejected.is_none() && attempt < last {
                            rejected = key.clone();
                            return Ok(None);
                        }
                        p.invalidate(&m.account, key.as_deref()).await?;
                        anyhow::bail!(
                            "Sign in with OpenAI again · HTTP {status} {request_id}: {}",
                            clip(&text, 1800)
                        );
                    }
                }
                if attempt < last
                    && !text.contains("subscription_sharing_usage_limit_exceeded")
                    && let Some(delay) = delay
                {
                    tokio::time::sleep(delay).await;
                    return Ok(None);
                }
                anyhow::bail!("HTTP {status} {request_id}: {}", clip(&text, 1800))
            }
            let decoded = decode(r, m, answer, &mut changed, &timing).await;
            if let Some(probe) = &mut timing.probe {
                probe.success = decoded.is_ok();
            }
            drop(timing);
            if let Err(e) = &decoded
                && m.api == "chatgpt"
            {
                let msg = e.to_string();
                if msg.contains("subscription_sharing_usage_limit_exceeded") {
                    p.pause_plan(&m.account);
                }
                if !request_id.is_empty() && !retryable(e) {
                    anyhow::bail!("{msg} · {request_id}")
                }
            }
            decoded.map(Some)
        }
        .await;
        match result {
            Ok(Some(a)) => return Ok(a),
            Ok(None) => {}
            Err(e) if attempt < last && retryable(&e) => {
                tokio::time::sleep(Duration::from_secs(1 << attempt)).await
            }
            Err(e) => return Err(e),
        }
        *answer = Answer::default();
        changed(answer);
    }
    anyhow::bail!("Request failed")
}
async fn decode(
    response: reqwest::Response,
    m: &Model,
    a: &mut Answer,
    changed: &mut impl FnMut(&Answer),
    timing: &crate::metrics::Attempt<'_>,
) -> Result<()> {
    let resp = matches!(m.api.as_str(), "chatgpt" | "responses");
    let messages = m.api == "anthropic";
    let chat = !resp && !messages;
    // Compatible endpoints may return a single non-streaming Chat JSON
    // object despite stream=true. Only a whole text-only standalone message
    // at clean EOF can stand in for finish_reason; tools always need it.
    let mut first_line = chat
        && !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| {
                value
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .eq_ignore_ascii_case("text/event-stream")
            });
    let mut standalone_message = false;
    let mut next_publish = tokio::time::Instant::now();
    let mut dirty = false;
    for (k, v) in response.headers() {
        let name = k.as_str();
        if (name.starts_with("x-ratelimit-") || name.starts_with("x-codex-"))
            && let Ok(v) = v.to_str()
        {
            a.limits.insert(name.to_owned(), clip(v, 100));
        }
    }
    let mut stream = response.bytes_stream();
    let mut buf = vec![];
    'stream: loop {
        // Publish the final coalesced update even if the next network chunk
        // doesn't arrive for seconds. The reader itself is cancellation-safe.
        let chunk = tokio::select! {
            _ = tokio::time::sleep_until(next_publish), if dirty => {
                a.publish_preview(changed);
                dirty = false;
                next_publish = tokio::time::Instant::now() + Duration::from_millis(32);
                continue;
            }
            chunk = tokio::time::timeout(Duration::from_secs(180), stream.next()) => chunk?,
        };
        let received = std::time::Instant::now();
        let eof = chunk.is_none();
        if let Some(chunk) = chunk {
            buf.extend(chunk?);
        } else {
            buf.push(b'\n');
        }
        ensure!(buf.len() <= 32 * 1024 * 1024, "Stream frame too large");
        let mut used = 0;
        while let Some(n) = buf[used..].iter().position(|b| *b == b'\n') {
            let line = std::str::from_utf8(&buf[used..used + n])?.trim();
            used += n + 1;
            if line.is_empty() {
                continue;
            }
            let first = std::mem::take(&mut first_line);
            standalone_message = false;
            let Some(data) = line
                .strip_prefix("data:")
                .map(str::trim)
                .or_else(|| line.starts_with('{').then_some(line))
            else {
                continue;
            };
            if data == "[DONE]" {
                break 'stream;
            }
            if !data.is_empty() {
                let v: Value = serde_json::from_str(data)?;
                standalone_message = first
                    && line.starts_with('{')
                    && v["choices"][0]["message"].is_object()
                    && v["choices"][0]["delta"].is_null();
                let parsed = if resp {
                    a.response(&v)
                } else if messages {
                    a.messages(v)
                } else if m.chat_base() == Some(providers::OPENROUTER) {
                    a.openrouter(v)
                } else {
                    a.accept(v)
                };
                let visible = a.visible_tokens(&m.api);
                timing.observe(received, a.output_weight(), &a.usage, visible);
                parsed?;
                if a.done && !chat {
                    break 'stream;
                }
            }
        }
        buf.drain(..used);
        dirty |= used > 0;
        if eof {
            break;
        }
    }
    ensure!(
        a.done || (standalone_message && a.calls.is_empty()),
        "stream interrupted before finish"
    );
    ensure!(
        !a.text.is_empty() || !a.calls.is_empty(),
        "empty provider response"
    );
    let mut ids = std::collections::HashSet::new();
    for c in a.calls.values_mut() {
        if c.arguments.is_empty() {
            c.arguments = "{}".into()
        }
        ensure!(
            !c.id.is_empty() && !c.name.is_empty() && ids.insert(&c.id),
            "invalid tool call"
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anthropic_tool_stream_and_usage() -> Result<()> {
        let mut a = Answer::default();
        for v in [
            json!({"type":"message_start","message":{"usage":{"input_tokens":10}}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"read"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"partial_json":"{\"path\":"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"partial_json":"\".\"}"}}),
            json!({"type":"message_delta","usage":{"output_tokens":5}}),
            json!({"type":"message_stop"}),
        ] {
            a.messages(v)?;
        }
        assert!(a.done);
        assert_eq!(a.tokens, 15);
        assert_eq!(a.calls[&1].arguments, r#"{"path":"."}"#);
        Ok(())
    }
    #[test]
    fn summary_retains_recent_turns_not_ancient_history() {
        let entries = [
            ("user", "old"),
            ("summary", "goal"),
            ("user", "current"),
            ("assistant", "response"),
        ]
        .map(|(kind, text)| Entry {
            kind: kind.into(),
            text: text.into(),
            ..Default::default()
        });
        let ctx = history(&entries, &Config::parse(TEMPLATE).unwrap().models[0]);
        assert_eq!(ctx.len(), 3);
        assert_eq!(ctx[0]["content"], "goal");
        assert_eq!(ctx[2]["content"], "response");
    }
    #[test]
    fn split_calls_and_interrupted_history() -> Result<()> {
        let mut a = Answer::default();
        for arg in ["{", "}"] {
            a.accept(json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":arg}}]}}]}))?;
        }
        assert_eq!(a.calls[&0].arguments, "{}");
        let e = Entry {
            kind: "assistant".into(),
            data: json!({"calls":[{"name":"write","id":"1","arguments":"{}"}]}),
            ..Default::default()
        };
        let h = history(&[e], &Config::parse(TEMPLATE)?.models[0]);
        assert_eq!(h[1]["tool_call_id"], "1");
        assert_eq!(anthropic(h)[1]["content"][0]["type"], "tool_result");
        Ok(())
    }

    #[test]
    fn subscription_affinity_follows_the_journal_not_the_request() -> Result<()> {
        let http = reqwest::Client::new();
        let mut m = Config::parse(TEMPLATE)?.models.remove(0);
        m.api = "chatgpt".into();
        let build = |m: &Model, id: &str, messages| {
            payload(http.post(&m.url), m, &body(m, id, messages, vec![]), id).build()
        };
        let mut messages = vec![];
        for next in [
            json!({"role":"user","content":"first"}),
            json!({"role":"tool","tool_call_id":"call_1","content":"result"}),
            json!({"role":"user","content":"follow-up"}),
        ] {
            messages.push(next);
            let req = build(&m, "abc", messages.clone())?;
            let wire: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap())?;
            assert_eq!(wire["prompt_cache_key"], "cosmos-abc");
            assert_eq!(req.headers()["session_id"], "cosmos-abc");
        }
        assert_eq!(
            build(&m, "def", vec![])?.headers()["session_id"],
            "cosmos-def"
        );
        for api in ["responses", "deepseek", "anthropic", "openai", ""] {
            m.api = api.into();
            let req = build(&m, "abc", vec![])?;
            assert!(!req.headers().contains_key("session_id"));
        }
        for (name, base) in CHANNEL_PRESETS {
            m.url = format!("{base}/chat/completions");
            for id in ["abc", "abc", "def"] {
                let req = build(&m, id, vec![])?;
                if name == "OpenCode Go" {
                    assert_eq!(req.headers()["x-opencode-session"], format!("cosmos-{id}"));
                } else {
                    assert!(!req.headers().contains_key("x-opencode-session"));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn openrouter_tool_reasoning_stays_with_its_profile() -> Result<()> {
        let mut m = Config::parse(TEMPLATE)?.models.remove(0);
        m.api = "openai".into();
        m.url = format!("{}/chat/completions", providers::OPENROUTER);
        let mut a = Answer::default();
        for text in ["one", "two"] {
            a.openrouter(json!({"choices":[{"delta":{"reasoning":text,"reasoning_details":[{"type":"reasoning.text","index":0,"text":text}]}}]}))?;
        }
        a.openrouter(json!({"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.text","index":0,"signature":"signed"}],"tool_calls":[{"index":0,"id":"t","function":{"name":"read","arguments":"{}"}}]}}]}))?;
        assert_eq!(a.reasoning, "onetwo");
        let mut e = a.draft(&m.name, false, 0);
        e.data["output"] = json!(a.items.values().collect::<Vec<_>>());
        e.data["account"] = json!(m.account);
        e.data["provider"] = json!(m.api);
        e.data["model_id"] = json!(m.id);
        let entries = [e];
        let msg = &history(&entries, &m)[0];
        assert_eq!(msg["reasoning_details"][0]["text"], "onetwo");
        assert_eq!(msg["reasoning_details"][0]["signature"], "signed");
        assert!(msg.get("reasoning_content").is_none());
        m.name.push_str("-other");
        assert!(history(&entries, &m)[0].get("reasoning_details").is_none());
        Ok(())
    }

    #[test]
    fn responses_preserve_encrypted_items_usage_and_images() -> Result<()> {
        let mut a = Answer::default();
        let thought =
            json!({"type":"reasoning","id":"rs_a","encrypted_content":"opaque","summary":[]});
        let call = json!({"type":"function_call","id":"fc_a","name":"read","namespace":"cosmos","call_id":"call_123","arguments":"{\"path\":\"icon.png\"}"});
        for v in [
            json!({"type":"response.reasoning_summary_text.delta","delta":"checking"}),
            json!({"type":"response.output_item.done","output_index":0,"item":thought}),
            json!({"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","name":"read","call_id":"call_123"}}),
            json!({"type":"response.function_call_arguments.delta","output_index":1,"delta":"{\"path\":"}),
            json!({"type":"response.function_call_arguments.delta","output_index":1,"delta":"\"icon.png\"}"}),
        ] {
            a.response(&v)?;
        }
        assert!(!a.done);
        assert_eq!(a.calls[&1].arguments, call["arguments"]);
        a.response(&json!({"type":"response.completed","response":{"output":[thought,call],"usage":{"input_tokens":100,"output_tokens":25,"input_tokens_details":{"cached_tokens":60}}}}))?;
        assert_eq!(a.usage["cached"], 60);
        assert_eq!(a.tokens, 125);
        assert!(a.done);
        let cfg = Config::parse(TEMPLATE)?;
        let mut m = cfg.models[0].clone();
        m.api = "chatgpt".into();
        m.account = "account1".into();
        m.capabilities.vision = true;
        m.effort = "max".into();
        let entries = [
            Entry {
                kind: "assistant".into(),
                data: json!({"model":m.name,"provider":m.api,"model_id":m.id,"account":"account1","reasoning":a.reasoning,"calls":a.calls.into_values().collect::<Vec<_>>(),"output":a.items.into_values().collect::<Vec<_>>()}),
                ..Default::default()
            },
            Entry {
                kind: "tool".into(),
                data: json!({"id":"call_123","images":["data:image/png;base64,AA=="]}),
                text: "icon".into(),
                ..Default::default()
            },
        ];
        let req = body(&m, "s", history(&entries, &m), tools::definitions(&cfg));
        assert_eq!(req["input"][0], thought);
        assert_eq!(req["input"][1], call);
        assert_eq!(req["input"][2]["output"][1]["type"], "input_image");
        assert_eq!(req["reasoning"]["effort"], "max");
        assert_eq!(
            req["tools"][0]["tools"].as_array().unwrap().len(),
            tools::definitions(&cfg).len()
        );
        assert_eq!(req["store"], false);
        assert_eq!(req["stream"], true);
        assert!(req.get("max_output_tokens").is_none());
        m.account = "account2".into();
        assert!(
            !Value::Array(responses(history(&entries, &m)))
                .to_string()
                .contains("opaque")
        );
        m.api = "deepseek".into();
        let data = history(&entries, &m);
        assert!(!data[0].to_string().contains("checking"));
        assert!(!data[0].to_string().contains("opaque"));
        Ok(())
    }
    #[test]
    fn responses_fail_after_partial_output() -> Result<()> {
        for terminal in ["response.failed", "response.incomplete", "error"] {
            let mut a = Answer::default();
            a.response(&json!({"type":"response.output_text.delta","delta":"x"}))?;
            assert!(a.response(&json!({"type":terminal,"response":{"error":{"code":"subscription_sharing_usage_limit_exceeded"}}})).is_err());
            assert!(!a.done);
        }
        Ok(())
    }
    #[test]
    fn mimo_replays_reasoning_across_turns_without_crossing_profiles() -> Result<()> {
        let cfg = Config::parse(TEMPLATE)?;
        for (_, base) in MIMO_PRESETS {
            let mut m = cfg.models[0].clone();
            m.api = "openai".into();
            m.id = "mimo-v2.6-pro".into();
            m.url = format!("{base}/chat/completions");
            m.effort = "high".into();
            m.capabilities.supports_max_tokens = true;
            m.capabilities.preferences.max_tokens = Some(1234);
            let mut reply = Entry {
                kind: "assistant".into(),
                text: "result".into(),
                data: json!({"model":m.name,"provider":m.api,"model_id":m.id,"account":m.account,"reasoning":" prior\n"}),
                ..Default::default()
            };
            let mut call = reply.clone();
            call.data["calls"] = json!([{"id":"r","name":"read","arguments":"{}"}]);
            call.data["reasoning"] = json!("tool reasoning");
            let mut entries = vec![call, reply.clone()];
            reply.data["model"] = json!("other profile");
            entries.push(reply);
            let b = body(&m, "s", history(&entries, &m), vec![]);
            assert_eq!(b["messages"][0]["reasoning_content"], "tool reasoning");
            assert_eq!(b["messages"][2]["reasoning_content"], " prior\n");
            assert_eq!(b["messages"][3]["reasoning_content"], "");
            assert_eq!(b["thinking"]["type"], "enabled");
            assert_eq!(b["max_completion_tokens"], 1234);
            assert!(b.get("reasoning_effort").is_none() && b.get("max_tokens").is_none());
            m.effort = "none".into();
            assert_eq!(
                body(&m, "s", vec![], vec![])["thinking"]["type"],
                "disabled"
            );
            m.url = "https://example.org/v1/chat/completions".into();
            assert!(history(&entries, &m)[2].get("reasoning_content").is_none());
        }
        Ok(())
    }
    #[test]
    fn deepseek_reasoning_includes_non_tool_assistants() -> Result<()> {
        let cfg = Config::parse(TEMPLATE)?;
        let mut m = cfg.models[0].clone();
        m.api = "deepseek".into();
        m.effort = "high".into();
        let entries = [Entry {
            kind: "assistant".into(),
            text: "result".into(),
            data: json!({"model":m.name,"provider":m.api,"model_id":m.id,"account":m.account,"reasoning":"prior"}),
            ..Default::default()
        }];
        let b = body(&m, "s", history(&entries, &m), tools::definitions(&cfg));
        assert_eq!(b["messages"][0]["reasoning_content"], "prior");
        assert_eq!(b["thinking"]["type"], "enabled");
        assert_eq!(b["reasoning_effort"], "high");
        m.effort = "none".into();
        let b = body(&m, "s", history(&entries, &m), tools::definitions(&cfg));
        assert_eq!(b["thinking"]["type"], "disabled");
        assert!(b.get("reasoning_effort").is_none());
        Ok(())
    }
}
