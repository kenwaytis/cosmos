use super::*;
#[derive(Default, Debug)]
pub struct Answer {
    pub actual_model: String,
    pub text: String,
    pub reasoning: String,
    pub calls: BTreeMap<u64, Call>,
    // Calls can be interleaved, and their provider indices need not be dense.
    blocks: Vec<Block>,
    call_order: Vec<u64>,
    seen: std::collections::HashSet<(u64, bool, u64)>,
    weight: u64,
    pub tokens: u64,
    pub items: BTreeMap<u64, Value>,
    pub usage: Value,
    pub limits: BTreeMap<String, String>,
    pub(super) done: bool,
    publishing_preview: bool,
}
// Sixth-token units preserve fractions across tiny UTF-8 deltas.
fn weight(s: &str) -> u64 {
    3 * s.len() as u64 - s.bytes().filter(u8::is_ascii).count() as u64
}
impl Answer {
    pub(super) fn output_weight(&self) -> u64 {
        self.weight
            + self
                .calls
                .values()
                // Arguments can grow to many KB: never rescan their entire prefix on every frame.
                .map(|c| 2 * (c.name.len() + c.arguments.len()) as u64)
                .sum::<u64>()
    }
    pub(super) fn visible_tokens(&self, api: &str) -> Option<u64> {
        let n = self.usage["output"].as_u64()?;
        let raw = &self.usage["raw"];
        match api {
            "deepseek" if !self.reasoning.is_empty() => Some(n),
            "chatgpt" | "responses" if self.reasoning.is_empty() => {
                n.checked_sub(raw["output_tokens_details"]["reasoning_tokens"].as_u64()?)
            }
            "deepseek" | "openai" | "" if self.reasoning.is_empty() => {
                n.checked_sub(raw["completion_tokens_details"]["reasoning_tokens"].as_u64()?)
            }
            // Reasoning summaries are not a transcript of the hidden tokens.
            _ => None,
        }
    }
    fn call(&mut self, index: u64) -> &mut Call {
        self.calls.entry(index).or_insert_with(|| {
            self.blocks.push(Block::Call(self.call_order.len()));
            self.call_order.push(index);
            Call::default()
        })
    }
    fn append(&mut self, thought: bool, delta: &str) {
        if delta.is_empty() {
            return;
        }
        self.weight += weight(delta);
        let buf = if thought {
            &mut self.reasoning
        } else {
            &mut self.text
        };
        let start = buf.len();
        buf.push_str(delta);
        let range = start..buf.len();
        match (thought, self.blocks.last_mut()) {
            (true, Some(Block::Thought(r))) | (false, Some(Block::Text(r))) => r.end = range.end,
            (true, _) => self.blocks.push(Block::Thought(range)),
            _ => self.blocks.push(Block::Text(range)),
        }
    }
    pub(crate) fn calls_in_order(&self) -> Vec<&Call> {
        self.call_order.iter().map(|i| &self.calls[i]).collect()
    }
    // Only the decoder's periodic callback is a preview. The engine also
    // calls its update closure after an error or cancellation to save the
    // full partial, and uses draft() outside the callback for durable entries.
    pub(super) fn publish_preview(&mut self, changed: &mut impl FnMut(&Self)) {
        self.publishing_preview = true;
        changed(self);
        self.publishing_preview = false;
    }
    pub(crate) fn draft(&self, model: &str, compact: bool, at: i64) -> Entry {
        let mut e = self.frame(model, compact, at);
        e.text = self.text.clone();
        e.data["reasoning"] = Value::String(self.reasoning.clone());
        e
    }
    pub(crate) fn frame(&self, model: &str, compact: bool, at: i64) -> Entry {
        const ARGUMENT_PREVIEW_BYTES: usize = 4096;
        let calls = self.calls_in_order();
        let mut data = json!({"model":model, "blocks":self.blocks});
        data["calls"] = if self.publishing_preview {
            Value::Array(
                calls
                    .into_iter()
                    .map(|c| {
                        if c.arguments.len() <= ARGUMENT_PREVIEW_BYTES {
                            json!(c)
                        } else {
                            let preview =
                                clip(&c.arguments, ARGUMENT_PREVIEW_BYTES - '…'.len_utf8());
                            json!({"id":c.id,"name":c.name,"arguments":preview})
                        }
                    })
                    .collect(),
            )
        } else {
            json!(calls)
        };
        Entry {
            at,
            kind: if compact { "summary" } else { "assistant" }.into(),
            data,
            ..Default::default()
        }
    }
    pub(crate) fn action(&self) -> &'static str {
        match self.blocks.last() {
            Some(Block::Call(_)) => "Preparing tools",
            Some(Block::Text(_)) => "Writing",
            _ => "Thinking",
        }
    }
    fn update_usage(&mut self, u: &Value) {
        let Some(delta) = u.as_object() else { return };
        if let Some(previous) = self.usage["raw"].as_object() {
            // Some compatible streams split prompt and completion accounting.
            // These are running totals, not increments (also true of Messages).
            let mut raw = previous.clone();
            raw.extend(
                delta
                    .iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            self.usage(&Value::Object(raw));
        } else {
            self.usage(u);
        }
    }
    fn usage(&mut self, u: &Value) {
        if !u.is_object() {
            return;
        }
        let mut input = u["input_tokens"]
            .as_u64()
            .or_else(|| u["prompt_tokens"].as_u64());
        let output = u["output_tokens"]
            .as_u64()
            .or_else(|| u["completion_tokens"].as_u64());
        let cached = u["input_tokens_details"]["cached_tokens"]
            .as_u64()
            .or_else(|| u["prompt_cache_hit_tokens"].as_u64())
            .or_else(|| u["prompt_tokens_details"]["cached_tokens"].as_u64())
            .or_else(|| u["cache_read_input_tokens"].as_u64());
        // Only Messages separates cache creation and reads from input_tokens.
        if u["input_tokens"].is_u64() {
            input = input.map(|n| {
                n.saturating_add(u["cache_read_input_tokens"].as_u64().unwrap_or_default())
                    .saturating_add(
                        u["cache_creation_input_tokens"]
                            .as_u64()
                            .unwrap_or_default(),
                    )
            });
        } else if input.is_none() {
            input = cached
                .zip(u["prompt_cache_miss_tokens"].as_u64())
                .map(|(h, m)| h.saturating_add(m));
        }
        let total = input
            .zip(output)
            .map(|(i, o)| i.saturating_add(o))
            .or_else(|| u["total_tokens"].as_u64())
            .or(input)
            .or(output);
        if total.is_none() {
            return;
        }
        self.tokens = total.unwrap_or_default();
        self.usage = json!({"input":input,"output":output,"total":total,"cached":cached,"raw":u,"limits":self.limits});
    }
    // Preserve signed reasoning blocks in the same private journal field as Responses items.
    pub(super) fn openrouter(&mut self, v: Value) -> Result<()> {
        let c = &v["choices"][0];
        let d = if c["message"].is_null() {
            &c["delta"]
        } else {
            &c["message"]
        };
        if d["reasoning_content"].is_null() {
            self.append(true, s(&d["reasoning"]));
        }
        for (i, detail) in d["reasoning_details"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let Some(fields) = detail.as_object() else {
                continue;
            };
            let index = detail["index"].as_u64().unwrap_or(i as u64);
            let item = self.items.entry(index).or_insert_with(|| json!({}));
            for (key, value) in fields {
                match (&mut item[key], value) {
                    (Value::String(buf), Value::String(part))
                        if matches!(key.as_str(), "text" | "summary" | "data") =>
                    {
                        buf.push_str(part)
                    }
                    (slot, v) if !v.is_null() => *slot = v.clone(),
                    _ => {}
                }
            }
        }
        self.accept(v)
    }
    fn observe_event(&mut self, v: &Value) -> Result<()> {
        if let Some(id) = [&v["model"], &v["message"]["model"]]
            .into_iter()
            .find_map(Value::as_str)
            && !id.is_empty()
        {
            self.actual_model = clip(id, 256);
        }
        self.update_usage(&v["usage"]);
        ensure!(
            v["error"].is_null(),
            "provider: {}",
            clip(&v["error"].to_string(), 2000)
        );
        Ok(())
    }
    pub(super) fn messages(&mut self, v: Value) -> Result<()> {
        self.observe_event(&v)?;
        let i = v["index"].as_u64().unwrap_or_default();
        match s(&v["type"]) {
            "message_start" => self.usage(&v["message"]["usage"]),
            "content_block_start" => {
                let b = &v["content_block"];
                if b["type"] == "tool_use" {
                    *self.call(i) = Call {
                        id: s(&b["id"]).into(),
                        name: s(&b["name"]).into(),
                        arguments: b["input"]
                            .as_object()
                            .filter(|o| !o.is_empty())
                            .map(|_| b["input"].to_string())
                            .unwrap_or_default(),
                    };
                } else {
                    self.append(true, s(&b["thinking"]));
                    self.append(false, s(&b["text"]));
                }
            }
            "content_block_delta" => {
                let d = &v["delta"];
                self.append(true, s(&d["thinking"]));
                self.append(false, s(&d["text"]));
                if let Some(c) = self.calls.get_mut(&i) {
                    c.arguments.push_str(s(&d["partial_json"]));
                }
            }
            "message_delta" => {
                ensure!(
                    v["delta"]["stop_reason"] != "max_tokens",
                    "provider output limit reached"
                );
            }
            "message_stop" => self.done = true,
            _ => {}
        }
        Ok(())
    }
    pub(super) fn accept(&mut self, v: Value) -> Result<()> {
        self.observe_event(&v)?;
        let c = &v["choices"][0];
        let d = if c["message"].is_null() {
            &c["delta"]
        } else {
            &c["message"]
        };
        let thought = s(&d["reasoning_content"]);
        let content = s(&d["content"]);
        let calls = d["tool_calls"].as_array().filter(|c| !c.is_empty());
        // Trailing usage is allowed, but it must not introduce new output
        // after the selected choice has already finished.
        ensure!(
            !self.done || (thought.is_empty() && content.is_empty() && calls.is_none()),
            "model sent output after finish"
        );
        self.append(true, thought);
        self.append(false, content);
        if let Some(calls) = calls {
            for (j, tc) in calls.iter().enumerate() {
                let call = self.call(tc["index"].as_u64().unwrap_or(j as u64));
                call.id.push_str(s(&tc["id"]));
                call.name.push_str(s(&tc["function"]["name"]));
                call.arguments.push_str(s(&tc["function"]["arguments"]));
            }
        }
        if !c["finish_reason"].is_null() {
            // Some compatible APIs use stop for a completed tool call, and
            // function_call is the legacy terminal reason.
            ensure!(
                matches!(
                    s(&c["finish_reason"]),
                    "stop" | "tool_calls" | "function_call"
                ),
                "model stopped: {}",
                c["finish_reason"]
            );
            self.done = true;
        }
        Ok(())
    }
    fn item(&mut self, i: u64, item: &Value) {
        if item["type"] == "function_call" {
            let c = self.call(i);
            for (dst, key) in [
                (&mut c.id, "call_id"),
                (&mut c.name, "name"),
                (&mut c.arguments, "arguments"),
            ] {
                if let Some(t) = item[key].as_str()
                    && !t.is_empty()
                {
                    *dst = t.to_owned()
                }
            }
        }
        // Some relays send only item.done or completed. Recover missing items,
        // but never append a terminal echo of already streamed text.
        let thought = item["type"] == "reasoning";
        if thought || item["type"] == "message" {
            let parts = &item[if thought { "summary" } else { "content" }];
            for (index, part) in parts.as_array().into_iter().flatten().enumerate() {
                let text = part["text"].as_str().unwrap_or_else(|| s(&part["refusal"]));
                if !text.is_empty() && self.seen.insert((i, thought, index as u64)) {
                    self.append(thought, text);
                }
            }
        }
        if matches!(s(&item["type"]), "reasoning" | "function_call" | "message") {
            self.items.insert(i, item.clone());
        }
    }
    pub(super) fn response(&mut self, v: &Value) -> Result<()> {
        if let Some(id) = v["response"]["model"].as_str().filter(|s| !s.is_empty()) {
            self.actual_model = clip(id, 256);
        }
        let i = v["output_index"].as_u64().unwrap_or_default();
        let r = &v["response"];
        self.update_usage(&v["usage"]);
        self.update_usage(&r["usage"]);
        match s(&v["type"]) {
            "response.output_text.delta"
            | "response.refusal.delta"
            | "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta" => {
                let thought = s(&v["type"]).starts_with("response.reasoning");
                let part = v["summary_index"]
                    .as_u64()
                    .or_else(|| v["content_index"].as_u64())
                    .unwrap_or_default();
                let delta = s(&v["delta"]);
                if !delta.is_empty() {
                    self.seen.insert((i, thought, part));
                    self.append(thought, delta);
                }
            }
            "response.output_item.added" | "response.output_item.done" => self.item(i, &v["item"]),
            "response.function_call_arguments.delta" => {
                self.call(i).arguments.push_str(s(&v["delta"]))
            }
            "response.function_call_arguments.done" => {
                self.call(i).arguments = s(&v["arguments"]).into()
            }
            "response.completed" => {
                ensure!(
                    r["error"].is_null()
                        && !matches!(s(&r["status"]), "failed" | "incomplete" | "cancelled"),
                    "Responses: {}",
                    r["error"]
                );
                if let Some(items) = r["output"].as_array() {
                    for (j, item) in items.iter().enumerate() {
                        self.item(j as u64, item)
                    }
                }
                self.done = true;
            }
            "response.failed" => {
                anyhow::bail!("Responses: {}", clip(&r["error"].to_string(), 1500))
            }
            "response.incomplete" => {
                anyhow::bail!("Incomplete response: {}", r["incomplete_details"])
            }
            "error" => anyhow::bail!("Responses: {} {} {}", v["code"], v["message"], v["error"]),
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_usage_and_hidden_reasoning_are_not_output_events() -> Result<()> {
        let mut a = Answer::default();
        a.accept(json!({"usage":{"prompt_tokens":80,"prompt_cache_hit_tokens":30}}))?;
        a.accept(json!({"usage":{"completion_tokens":12}}))?;
        assert_eq!(a.tokens, 92);
        assert_eq!(a.output_weight(), 0);
        let mut a = Answer::default();
        let event = json!({"type":"response.failed","response":{"usage":{"input_tokens":12,"output_tokens":60,"output_tokens_details":{"reasoning_tokens":55}}}});
        assert!(a.response(&event).is_err());
        assert_eq!(a.visible_tokens("chatgpt"), Some(5));
        assert_eq!(a.output_weight(), 0);
        a.response(&json!({"type":"response.reasoning_summary_text.delta","delta":"abc"}))?;
        assert_eq!(a.visible_tokens("chatgpt"), None);
        assert!(a.output_weight() > 0);
        Ok(())
    }
    #[test]
    fn cache_counts_describe_only_the_last_request() {
        let mut a = Answer::default();
        for (raw, input, hit) in [
            (
                json!({"prompt_tokens":100,"prompt_cache_hit_tokens":80}),
                100,
                Some(80),
            ),
            (
                json!({"input_tokens":20,"input_tokens_details":{"cached_tokens":0}}),
                20,
                Some(0),
            ),
            (
                json!({"input_tokens":10,"cache_creation_input_tokens":20,"cache_read_input_tokens":70}),
                100,
                Some(70),
            ),
            (json!({"prompt_tokens":50}), 50, None),
        ] {
            a.usage(&raw);
            assert_eq!(a.usage["input"], input);
            assert_eq!(a.usage["cached"].as_u64(), hit);
        }
    }
    #[test]
    fn interleaved_calls_keep_first_seen_positions_and_utf8_ranges() -> Result<()> {
        let mut a = Answer::default();
        for delta in [
            json!({"reasoning_content":"思"}),
            json!({"reasoning_content":"考","content":"Hi"}),
            json!({"tool_calls":[{"index":9,"id":"a","function":{"arguments":"{"}}]}),
            json!({"content":"好","tool_calls":[{"index":1,"id":"b","function":{"arguments":"{}"}}]}),
            json!({"tool_calls":[{"index":9,"function":{"arguments":"}"}}]}),
            json!({"reasoning_content":"?"}),
        ] {
            a.accept(json!({"choices":[{"delta":delta}]}))?;
        }
        let draft = a.draft("fixture", false, 10);
        assert_eq!(
            draft.data["blocks"],
            json!([
                Block::Thought(0..6),
                Block::Text(0..2),
                Block::Call(0),
                Block::Text(2..5),
                Block::Call(1),
                Block::Thought(6..7)
            ])
        );
        assert_eq!(draft.data["calls"][0]["id"], "a");
        assert_eq!(draft.data["calls"][0]["arguments"], "{}");
        assert_eq!(draft.data["calls"][1]["id"], "b");
        assert_eq!(draft.text, "Hi好");
        Ok(())
    }

    #[test]
    fn chat_finish_allows_trailing_usage_but_not_new_calls() -> Result<()> {
        for reason in ["stop", "tool_calls", "function_call"] {
            let mut a = Answer::default();
            a.accept(json!({"choices":[{"delta":{"content":"ok"},"finish_reason":reason}]}))?;
            assert!(a.done);
            a.accept(json!({"choices":[],"usage":{"total_tokens":5}}))?;
            assert_eq!(a.tokens, 5);
            let late = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"late","function":{"name":"write","arguments":"{}"}}]}}]});
            assert!(a.accept(late).is_err());
            assert!(a.calls.is_empty());
        }
        Ok(())
    }

    #[test]
    fn long_call_preview_keeps_frame_and_patch_cost_bounded() -> Result<()> {
        let mut a = Answer::default();
        let chunk = "好\"".repeat(2048);
        let mut stable = Value::Null;
        let mut encoded_bytes = 0;
        for i in 0..128 {
            let delta = if i == 0 {
                json!({"index":0,"id":"t","function":{"name":"write","arguments":chunk}})
            } else {
                json!({"index":0,"function":{"arguments":chunk}})
            };
            a.accept(json!({"choices":[{"delta":{"tool_calls":[delta]}}]}))?;
            a.publish_preview(&mut |a| {
                let frame = a.frame("fixture", false, 0);
                let draft = a.draft("fixture", false, 0);
                assert_eq!(frame.data["calls"], draft.data["calls"]);
                let args = &frame.data["calls"][0]["arguments"];
                let prefix = args.as_str().unwrap().strip_suffix('…').unwrap();
                assert!(prefix.len() <= 4096);
                assert!(a.calls[&0].arguments.starts_with(prefix));
                if i == 0 {
                    stable = args.clone();
                }
                assert_eq!(args, &stable);
                let mut patch = LivePatch::default();
                patch.append(&draft, [0, 0]).unwrap();
                encoded_bytes += serde_json::to_vec(&frame).unwrap().len();
                encoded_bytes += serde_json::to_vec(&patch).unwrap().len();
            });
        }
        let full = chunk.repeat(128);
        assert!(encoded_bytes < 12 * 1024 * 128);
        assert_eq!(a.calls[&0].arguments, full);
        assert_eq!(
            a.draft("fixture", false, 0).data["calls"][0]["arguments"],
            full
        );
        assert_eq!(
            a.frame("fixture", false, 0).data["calls"][0]["arguments"],
            full
        );
        Ok(())
    }

    #[test]
    fn terminal_items_fill_missing_parts_without_echo_or_private_state() -> Result<()> {
        let mut a = Answer::default();
        let thought = json!({"type":"reasoning","encrypted_content":"opaque","summary":[{"text":"一"},{"text":"二"}]});
        let message = json!({"type":"message","content":[{"text":"答"}]});
        a.response(&json!({"type":"response.reasoning_summary_text.delta","delta":"一"}))?;
        a.response(&json!({"type":"response.output_item.done","item":thought}))?;
        a.response(&json!({"type":"response.completed","response":{"output":[thought,message]}}))?;
        let draft = a.draft("fixture", false, 10);
        assert_eq!(draft.data["reasoning"], "一二");
        assert_eq!(draft.text, "答");
        assert!(!draft.data.to_string().contains("opaque"));
        Ok(())
    }
}
