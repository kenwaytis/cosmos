//! Canonical chat history is provider independent. Never submit an orphan tool result.
use crate::*;
use futures_util::StreamExt;
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub arguments: String,
}
#[derive(Default, Debug)]
pub struct Answer {
    pub text: String,
    pub reasoning: String,
    pub calls: BTreeMap<u64, Call>,
    pub tokens: u64,
    done: bool,
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
impl Answer {
    fn accept(&mut self, v: Value) -> Result<()> {
        if !v["error"].is_null() {
            anyhow::bail!("provider: {}", clip(&v["error"].to_string(), 2000))
        }
        if let Some(n) = v["usage"]["total_tokens"].as_u64() {
            self.tokens = n;
        }
        let i = v["index"].as_u64().unwrap_or_default();
        match s(&v["type"]) {
            "message_start" => {
                self.tokens = v["message"]["usage"]["input_tokens"]
                    .as_u64()
                    .unwrap_or_default()
            }
            "content_block_start" => {
                let b = &v["content_block"];
                if b["type"] == "tool_use" {
                    self.calls.insert(
                        i,
                        Call {
                            id: s(&b["id"]).into(),
                            name: s(&b["name"]).into(),
                            arguments: String::new(),
                        },
                    );
                }
            }
            "content_block_delta" => {
                let d = &v["delta"];
                self.text.push_str(s(&d["text"]));
                if let Some(call) = self.calls.get_mut(&i) {
                    call.arguments.push_str(s(&d["partial_json"]));
                }
            }
            "message_delta" => {
                self.tokens += v["usage"]["output_tokens"].as_u64().unwrap_or(0);
                ensure!(
                    v["delta"]["stop_reason"] != "max_tokens",
                    "provider output limit reached"
                );
            }
            "message_stop" => self.done = true,
            _ => {
                let c = &v["choices"][0];
                let d = if c["message"].is_null() {
                    &c["delta"]
                } else {
                    self.done = true;
                    &c["message"]
                };
                self.text.push_str(s(&d["content"]));
                self.reasoning.push_str(s(&d["reasoning_content"]));
                if let Some(calls) = d["tool_calls"].as_array() {
                    for (j, tc) in calls.iter().enumerate() {
                        let call = self
                            .calls
                            .entry(tc["index"].as_u64().unwrap_or(j as u64))
                            .or_default();
                        call.id.push_str(s(&tc["id"]));
                        call.name.push_str(s(&tc["function"]["name"]));
                        call.arguments.push_str(s(&tc["function"]["arguments"]));
                    }
                }
                if !c["finish_reason"].is_null() {
                    ensure!(
                        !matches!(s(&c["finish_reason"]), "length" | "content_filter"),
                        "model stopped: {}",
                        c["finish_reason"]
                    );
                    self.done = true;
                }
            }
        }
        Ok(())
    }
}
pub fn history(entries: &[Entry], limit: usize) -> Vec<Value> {
    let mut result = vec![];
    let start = entries
        .iter()
        .rposition(|e| e.kind == "summary")
        .unwrap_or(0);
    let mut cost = 0;
    let mut first = start;
    let mut truncated = false;
    for (i, e) in entries.iter().enumerate().skip(start).rev() {
        cost += e.text.len() + e.data.to_string().len();
        if cost > limit && first > start {
            truncated = true;
            break;
        }
        if e.kind == "user" || e.kind == "summary" {
            first = i;
        }
    }
    if !truncated {
        first = start;
    }
    if first > start {
        let anchor = if entries[start].kind == "summary" {
            &entries[start].text
        } else {
            ""
        };
        result.push(
            json!({"role":"user","content":format!("Earlier turns omitted for space. {anchor}")}),
        );
    }
    for (i, e) in entries.iter().enumerate().skip(first) {
        match e.kind.as_str() {
            "user" | "summary" => result.push(json!({"role":"user","content":e.text})),
            "assistant" => {
                let mut msg = json!({"role":"assistant","content":e.text});
                if let Ok(calls) = serde_json::from_value::<Vec<Call>>(e.data["calls"].clone())
                    && !calls.is_empty()
                {
                    msg["tool_calls"]=Value::Array(calls.iter().map(|c|json!({"type":"function","id":c.id,"function":{"name":c.name,"arguments":c.arguments}})).collect());
                    if !s(&e.data["reasoning"]).is_empty() {
                        msg["reasoning_content"] = e.data["reasoning"].clone();
                    }
                    result.push(msg);
                    for c in calls {
                        let text = entries[i + 1..]
                            .iter()
                            .take_while(|r| r.kind == "tool")
                            .find(|r| r.data["id"] == c.id)
                            .map(|r| r.text.as_str())
                            .unwrap_or("Interrupted. Result unknown; inspect before retrying.");
                        result.push(json!({"role":"tool","tool_call_id":c.id,"content":text}));
                    }
                } else {
                    result.push(msg);
                }
            }
            _ => {}
        }
    }
    result
}
fn anthropic(messages: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for m in messages {
        let mut blocks = vec![];
        let role = if m["role"] == "tool" {
            blocks.push(json!({"type":"tool_result","tool_use_id":m["tool_call_id"],"content":m["content"]}));
            "user"
        } else {
            if !s(&m["content"]).is_empty() {
                blocks.push(json!({"type":"text","text":m["content"]}));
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
        if let Some(last) = out.last_mut()
            && last["role"] == role
        {
            last["content"].as_array_mut().unwrap().extend(blocks);
        } else {
            out.push(json!({"role":role,"content":blocks}));
        }
    }
    out
}
pub async fn complete(
    http: &reqwest::Client,
    m: &Model,
    system: &str,
    mut messages: Vec<Value>,
    defs: Vec<Value>,
    mut changed: impl FnMut(&Answer),
) -> Result<Answer> {
    let claude = m.api == "anthropic";
    let mut req = http.post(&m.url);
    if let Some(var) = &m.key_env {
        let key = std::env::var(var).with_context(|| {
            format!("Set {var} in the host environment, then restart the Cosmos host")
        })?;
        req = if claude {
            req.header("x-api-key", key)
        } else {
            req.bearer_auth(key)
        };
    }
    let mut body = if claude {
        req = req.header("anthropic-version", "2023-06-01");
        json!({"model":m.id,"stream":true,"max_tokens":8192,"system":system,"messages":anthropic(messages)})
    } else {
        messages.insert(0, json!({"role":"system","content":system}));
        json!({"model":m.id,"messages":messages,"stream":true,"stream_options":{"include_usage":true}})
    };
    if !m.stream_usage {
        body.as_object_mut().unwrap().remove("stream_options");
    }
    for (k, v) in &m.headers {
        req = req.header(k, v);
    }
    if !defs.is_empty() {
        body["tools"] = if claude {
            Value::Array(defs.iter().map(|t|{let f=&t["function"];json!({"name":f["name"],"description":f["description"],"input_schema":f["parameters"]})}).collect())
        } else {
            Value::Array(defs)
        }
    }
    if let Some(extra) = m.extra.as_object() {
        for (key, value) in extra {
            if value.is_null() {
                body.as_object_mut().unwrap().remove(key);
            } else {
                body[key] = value.clone();
            }
        }
    }
    let response = req.json(&body).send().await?;
    let status = response.status();
    if !status.is_success() {
        anyhow::bail!("HTTP {status}: {}", clip(&response.text().await?, 2000));
    }
    let mut stream = response.bytes_stream();
    let mut a = Answer::default();
    let mut buf = vec![];
    'stream: while let Some(chunk) =
        tokio::time::timeout(Duration::from_secs(150), stream.next()).await?
    {
        buf.extend(chunk?);
        while let Some(end) = buf.iter().position(|b| *b == b'\n') {
            let line = buf.drain(..=end).collect::<Vec<_>>();
            let line = std::str::from_utf8(&line)?.trim();
            if let Some(data) = line
                .strip_prefix("data:")
                .map(str::trim)
                .or_else(|| line.starts_with('{').then_some(line))
            {
                if data == "[DONE]" {
                    a.done = true;
                    buf.clear();
                    break 'stream;
                }
                if data.is_empty() {
                    continue;
                }
                a.accept(serde_json::from_str(data)?)?;
                if claude && a.done {
                    buf.clear();
                    break 'stream;
                }
            }
        }
        changed(&a);
    }
    if !buf.is_empty() {
        let line = std::str::from_utf8(&buf)?
            .trim()
            .trim_start_matches("data:")
            .trim();
        if line == "[DONE]" {
            a.done = true
        } else if !line.is_empty() {
            a.accept(serde_json::from_str(line)?)?;
        }
    }
    ensure!(a.done, "stream interrupted before finish");
    ensure!(
        !a.text.is_empty() || !a.calls.is_empty(),
        "empty provider response"
    );
    for c in a.calls.values_mut() {
        if c.arguments.is_empty() {
            c.arguments = "{}".into()
        }
        ensure!(!c.id.is_empty() && !c.name.is_empty(), "invalid tool call");
    }
    Ok(a)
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
            a.accept(v)?;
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
        let ctx = history(&entries, 1000);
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
        let h = history(&[e], 100);
        assert_eq!(h[1]["tool_call_id"], "1");
        assert_eq!(anthropic(h)[1]["content"][0]["type"], "tool_result");
        Ok(())
    }
}
