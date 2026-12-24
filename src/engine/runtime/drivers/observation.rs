//! A passive observer. No IDs from a subprocess are used for Host lookups.
use super::*;
use crate::subagent::Summary;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Observer {
    run: i64,
    calls: HashMap<String, i64>,
    children: HashMap<String, Child>,
    tasks: HashMap<String, String>,
}

#[derive(Default)]
struct Child {
    summary: Summary,
    task: String,
    messages: Vec<Entry>,
    consumed: usize,
    waits: BTreeSet<String>,
    last: Option<Summary>,
}

impl Child {
    fn new(adapter: &str, run: i64, node: i64, slot: usize, role: &str, task: &str) -> Self {
        Self {
            summary: Summary {
                id: format!("native:{adapter}:{run}:{node}:{slot}"),
                parent_run: run,
                node,
                started: now(),
                state: "running".into(),
                role: clip(role, 120),
                description: clip(task, 240),
                ..Default::default()
            },
            task: clip(task, 16_000),
            ..Default::default()
        }
    }
    fn state(&mut self, status: &str, result: &str) {
        let s = &mut self.summary;
        if s.state != status {
            s.state = status.into();
            s.ended = (status != "running").then(now);
            self.waits.clear();
            s.waiting = false;
            s.activity.clear();
            s.result.clear();
        }
        if !result.is_empty() && s.result != clip(result, 480) {
            s.result = clip(result, 480);
            self.message("assistant", result, Value::Null);
        }
    }
    fn message(&mut self, kind: &str, body: &str, data: Value) {
        self.messages.push(Entry {
            at: now(),
            kind: kind.into(),
            text: clip(body, 8000),
            data,
            ..Default::default()
        });
    }
    fn event(&mut self) -> Option<Value> {
        if Some(&self.summary) == self.last.as_ref() && self.messages.is_empty() {
            return None;
        }
        let mut out = json!({"summary":self.summary});
        if self.last.is_none() {
            out["task"] = json!(self.task);
        }
        self.last = Some(self.summary.clone());
        if !self.messages.is_empty() {
            out["entries"] = json!(std::mem::take(&mut self.messages));
        }
        Some(out)
    }
}

impl Observer {
    pub(super) fn new(run: i64) -> Self {
        Self {
            run,
            ..Default::default()
        }
    }
    pub(super) fn has_call(&self, key: &str) -> bool {
        self.calls.contains_key(key)
    }
    pub(super) fn call(&mut self, key: &str, node: i64) {
        if !key.is_empty() {
            self.calls.insert(key.into(), node);
        }
    }
    // Some servers forward notifications for child threads. A foreign thread
    // must never drive the parent answer, usage ledger or approval path.
    pub(super) fn codex_child(&mut self, method: &str, p: &Value) -> bool {
        let Some(c) = self.children.get_mut(text(&p["threadId"])) else {
            return false;
        };
        let item = &p["item"];
        match method {
            "thread/tokenUsage/updated" => {
                let usage = &p["tokenUsage"];
                let last = &usage["last"];
                let latest = (last["inputTokens"].as_u64(), last["outputTokens"].as_u64());
                let previous = (c.summary.input_tokens, c.summary.output_tokens);
                (c.summary.input_tokens, c.summary.output_tokens) = latest;
                if let Some(tokens) = usage["total"]["totalTokens"].as_u64() {
                    c.summary.tokens = tokens;
                } else if latest == previous {
                    return false;
                }
            }
            "item/completed" if item["type"] == "agentMessage" && item["text"].is_string() => {
                c.message("assistant", text(&item["text"]), Value::Null);
            }
            "item/started"
                if c.summary.state == "running"
                    && matches!(
                        text(&item["type"]),
                        "commandExecution"
                            | "fileChange"
                            | "webSearch"
                            | "mcpToolCall"
                            | "dynamicToolCall"
                    ) =>
            {
                c.summary.activity = text(&item["type"]).into();
            }
            _ => return false,
        }
        true
    }
    pub(super) fn codex(&mut self, item: &Value, started: bool) {
        let key = text(&item["id"]);
        let Some(&node) = self.calls.get(key) else {
            return;
        };
        if item["type"] == "subAgentActivity" {
            let id = text(&item["agentThreadId"]);
            if id.is_empty() {
                return;
            }
            if item["kind"] == "started" {
                let c = self
                    .children
                    .entry(id.into())
                    .or_insert_with(|| Child::new("codex", self.run, node, 0, "Codex", ""));
                if let Some(m) = item["model"].as_str() {
                    c.summary.model = clip(m, 160);
                }
                if let Some(path) = item["agentPath"].as_str() {
                    c.summary.role = clip(path, 120);
                }
                c.state("running", "");
            } else if let Some(c) = self.children.get_mut(id) {
                match text(&item["kind"]) {
                    "interrupted" => c.state("interrupted", ""),
                    "completed" if c.summary.state == "running" => c.state("completed", ""),
                    _ => {}
                }
            }
            return;
        }
        let tool = text(&item["tool"]);
        if tool == "wait" && !started {
            // A timeout may omit all receivers from the completion frame.
            for c in self.children.values_mut() {
                c.waits.remove(key);
                c.summary.waiting = !c.waits.is_empty();
            }
        }
        let targets = item["receiverThreadIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(
                item["agentsStates"]
                    .as_object()
                    .into_iter()
                    .flat_map(|o| o.keys().map(String::as_str)),
            )
            .collect::<BTreeSet<_>>();
        for (i, id) in targets.into_iter().filter(|s| !s.is_empty()).enumerate() {
            let state = &item["agentsStates"][id];
            if tool == "spawnAgent"
                && (item["status"] == "completed" || state["status"].is_string())
            {
                let c = self.children.entry(id.into()).or_insert_with(|| {
                    Child::new("codex", self.run, node, i, "Codex", text(&item["prompt"]))
                });
                if c.task.is_empty()
                    && let Some(prompt) = item["prompt"].as_str()
                {
                    c.task = clip(prompt, 16000);
                    c.summary.description = clip(prompt, 240);
                    c.summary.node = node;
                    c.last = None;
                }
                if c.summary.model.is_empty() {
                    c.summary.model = clip(text(&item["model"]), 160);
                }
            }
            let Some(c) = self.children.get_mut(id) else {
                continue;
            };
            if tool == "wait" && started && c.summary.state == "running" {
                c.waits.insert(key.into());
                c.summary.waiting = true;
            }
            // A completed spawn or wait is not a completed agent.
            let message = text(&state["message"]);
            match text(&state["status"]) {
                "completed" => c.state("completed", message),
                "errored" => c.state("failed", message),
                "interrupted" => c.state("interrupted", message),
                "shutdown" | "notFound" if c.summary.state == "running" => {
                    c.state("interrupted", message)
                }
                "running" | "pendingInit"
                    if matches!(tool, "resumeAgent" | "sendInput" | "followupTask") =>
                {
                    c.state("running", "")
                }
                _ => {}
            }
        }
    }
    pub(super) fn claude_call(&mut self, key: &str, node: i64, input: &Value) {
        if key.is_empty() {
            return;
        }
        let mut child = Child::new(
            "claude",
            self.run,
            node,
            0,
            "Claude",
            text(&input["prompt"]),
        );
        let s = &mut child.summary;
        if let Some(role) = input["subagent_type"].as_str() {
            s.role = clip(role, 120);
        }
        if let Some(desc) = input["description"].as_str() {
            s.description = clip(desc, 240);
        }
        s.model = clip(text(&input["model"]), 160);
        // Claude's default changed between versions. Omission is not proof
        // of foreground execution.
        s.waiting = input["run_in_background"] == false;
        self.children.insert(key.into(), child);
    }
    pub(super) fn claude(&mut self, v: &Value) {
        if let Some(key) = v["parent_tool_use_id"].as_str() {
            if let Some(child) = self.children.get_mut(key)
                && matches!(text(&v["type"]), "assistant" | "user")
            {
                child.message_blocks(&v["message"]);
            }
            return;
        }
        if v["type"] == "user" {
            for b in v["message"]["content"].as_array().into_iter().flatten() {
                if b["type"] != "tool_result" {
                    continue;
                }
                let Some(c) = self.children.get_mut(text(&b["tool_use_id"])) else {
                    continue;
                };
                let r = &v["tool_use_result"];
                let foreground = std::mem::take(&mut c.summary.waiting);
                if let Some(model) = r["resolvedModel"].as_str() {
                    c.summary.model = clip(model, 160);
                }
                if let Some(role) = r["agentType"].as_str() {
                    c.summary.role = clip(role, 120);
                }
                if b["is_error"] == true {
                    c.state("failed", &contents(&b["content"]));
                } else if r["status"] == "completed"
                    || (foreground && r["status"].is_null() && c.summary.state == "running")
                {
                    let content = r.get("content").unwrap_or(&b["content"]);
                    c.state("completed", &contents(content));
                }
                if let Some(tokens) = r["totalTokens"].as_u64() {
                    c.summary.tokens = tokens;
                }
            }
            return;
        }
        if v["type"] != "system" {
            return;
        }
        let task = text(&v["task_id"]);
        let key = v["tool_use_id"]
            .as_str()
            .or_else(|| self.tasks.get(task).map(String::as_str));
        let Some(key) = key else { return };
        let Some(c) = self.children.get_mut(key) else {
            return;
        };
        match text(&v["subtype"]) {
            "task_started" => {
                if !task.is_empty() {
                    self.tasks.insert(task.into(), key.into());
                }
                if let Some(bg) = v["is_backgrounded"].as_bool() {
                    c.summary.waiting = !bg && c.summary.state == "running";
                }
                if let Some(role) = v["subagent_type"].as_str() {
                    c.summary.role = clip(role, 120);
                }
            }
            "task_progress" if c.summary.state == "running" => {
                c.summary.activity = clip(
                    v["summary"]
                        .as_str()
                        .or(v["last_tool_name"].as_str())
                        .unwrap_or(text(&v["description"])),
                    240,
                );
            }
            "task_updated" => {
                let p = &v["patch"];
                if let Some(bg) = p["is_backgrounded"].as_bool() {
                    c.summary.waiting = !bg && c.summary.state == "running";
                }
                match text(&p["status"]) {
                    "completed" => c.state("completed", ""),
                    "failed" => c.state("failed", text(&p["error"])),
                    "killed" => c.state("cancelled", ""),
                    _ => {}
                }
            }
            "task_notification" => {
                let state = match text(&v["status"]) {
                    "completed" => "completed",
                    "failed" => "failed",
                    "stopped" => "cancelled",
                    _ => return,
                };
                c.state(state, text(&v["summary"]));
            }
            _ => return,
        }
        if let Some(tokens) = v["usage"]["total_tokens"].as_u64() {
            c.summary.tokens = tokens;
        }
    }
    pub(super) fn pi(&mut self, v: &Value) {
        if v["toolName"] != "subagent" {
            return;
        }
        let Some(&node) = self.calls.get(text(&v["toolCallId"])) else {
            return;
        };
        let details = match text(&v["type"]) {
            "tool_execution_update" => &v["partialResult"]["details"],
            "tool_execution_end" => &v["result"]["details"],
            _ => return,
        };
        if !matches!(text(&details["mode"]), "single" | "parallel" | "chain") {
            return;
        }
        for (i, r) in details["results"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let (Some(role), Some(task), Some(messages)) = (
                r["agent"].as_str(),
                r["task"].as_str(),
                r["messages"].as_array(),
            ) else {
                continue;
            };
            let status = match text(&r["status"]) {
                "running" => "running",
                "completed" => "completed",
                "aborted" => "cancelled",
                "failed" => "failed",
                _ => continue,
            };
            let c = self
                .children
                .entry(format!("{node}:{i}"))
                .or_insert_with(|| Child::new("pi", self.run, node, i, role, task));
            if c.summary.state != "running" {
                continue;
            }
            c.summary.waiting = status == "running";
            if let Some(model) = r["model"].as_str() {
                c.summary.model = clip(model, 160);
            }
            let u = &r["usage"];
            c.summary.tokens = ["input", "output", "cacheRead", "cacheWrite"]
                .into_iter()
                .filter_map(|key| u[key].as_u64())
                .fold(0, u64::saturating_add);
            // Pi's subagent example appends complete `message_end` snapshots.
            // Select the latest assistant message before looking at usage; an
            // earlier response's counters do not describe a later request.
            let latest = messages.iter().rev().find(|m| m["role"] == "assistant");
            (c.summary.input_tokens, c.summary.output_tokens) =
                latest.map(pi_request_usage).unwrap_or_default();
            for m in messages.iter().skip(c.consumed) {
                c.message_blocks(m);
            }
            c.consumed = c.consumed.max(messages.len());
            c.state(status, text(&r["errorMessage"]));
            if status == "completed"
                && let Some(m) = latest
            {
                c.summary.result = clip(&contents(&m["content"]), 480);
            }
        }
    }
    pub(super) fn finish(&mut self) {
        for c in self.children.values_mut() {
            if c.summary.state == "running" {
                c.state("interrupted", "");
            }
        }
    }
    pub(super) fn events(&mut self) -> impl Iterator<Item = Value> + '_ {
        self.children.values_mut().filter_map(Child::event)
    }
}

fn pi_request_usage(message: &Value) -> (Option<u64>, Option<u64>) {
    let usage = &message["usage"];
    let input = ["input", "cacheRead", "cacheWrite"]
        .into_iter()
        .try_fold(0u64, |sum, key| sum.checked_add(usage[key].as_u64()?));
    let output = usage["output"].as_u64();
    // Pi emits all-zero EMPTY_USAGE when it synthesizes a failure message.
    if matches!(text(&message["stopReason"]), "error" | "aborted")
        && input.unwrap_or_default() == 0
        && output.unwrap_or_default() == 0
    {
        (None, None)
    } else {
        (input, output)
    }
}

impl Child {
    // Only public assistant text, calls and tool returns. Never spool a raw
    // SDK envelope, images, private reasoning or internal system prompts.
    fn message_blocks(&mut self, m: &Value) {
        if m["role"] == "toolResult" {
            self.message(
                "tool",
                &contents(&m["content"]),
                json!({"id":m["toolCallId"],"name":m["toolName"],"failed":m["isError"]==true}),
            );
            return;
        }
        if let Some(model) = m["model"].as_str() {
            self.summary.model = clip(model, 160);
        }
        for b in m["content"].as_array().into_iter().flatten() {
            match text(&b["type"]) {
                "text" if m["role"] == "assistant" => {
                    self.message("assistant", text(&b["text"]), Value::Null)
                }
                "toolCall" | "tool_use" => {
                    let name = clip(text(&b["name"]), 120);
                    self.summary.activity = name.clone();
                    let args = if b["type"] == "toolCall" {
                        &b["arguments"]
                    } else {
                        &b["input"]
                    };
                    self.message("assistant","",json!({"calls":[{"id":b["id"],"name":name,"arguments":clip(&args.to_string(),4000)}],"blocks":[Block::Call(0)]}));
                }
                "tool_result" => self.message(
                    "tool",
                    &contents(&b["content"]),
                    json!({"id":b["tool_use_id"],"failed":b["is_error"]==true}),
                ),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subagent::native::{KIND, detail, project};

    fn flush(o: &mut Observer, journal: &mut Vec<Entry>) {
        journal.extend(o.events().map(|data| Entry {
            data,
            kind: KIND.into(),
            ..Default::default()
        }));
    }
    #[test]
    fn codex_wait_is_not_an_agent_completion() {
        let mut o = Observer::new(20);
        let mut journal = vec![];
        o.call("spawn", 31);
        o.codex(
            &json!({"id":"spawn","tool":"spawnAgent","status":"inProgress","receiverThreadIds":[]}),
            true,
        );
        assert!(o.events().next().is_none());
        o.codex(&json!({"id":"spawn","tool":"spawnAgent","status":"completed","receiverThreadIds":["a"],"prompt":"search","model":"m"}),false);
        flush(&mut o, &mut journal);
        o.call("wait", 33);
        o.codex(
            &json!({"id":"wait","tool":"wait","receiverThreadIds":["a"]}),
            true,
        );
        flush(&mut o, &mut journal);
        let s = &project(&journal)[0];
        assert_eq!(s.node, 31);
        assert!(s.waiting);
        assert_eq!(s.state, "running");
        o.codex(
            &json!({"id":"wait","tool":"wait","status":"completed","agentsStates":{}}),
            false,
        );
        flush(&mut o, &mut journal);
        assert!(!project(&journal)[0].waiting);
        o.call("wait2", 35);
        o.codex(&json!({"id":"wait2","tool":"wait","status":"completed","agentsStates":{"a":{"status":"errored","message":"missing"}}}),false);
        o.finish();
        flush(&mut o, &mut journal);
        let summary = project(&journal);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].state, "failed");
        let d = detail(&journal, &s.id).unwrap();
        assert_eq!(d.task, "search");
        assert_eq!(d.entries[0].text, "missing");
        assert!(detail(&journal, "native:unknown").is_none());
    }
    #[test]
    fn codex_v2_activity_and_tool_snapshots_merge() {
        let mut o = Observer::new(1);
        o.call("spawn", 15);
        o.codex(&json!({"id":"spawn","tool":"spawnAgent","status":"completed","receiverThreadIds":["thread"]}),false);
        o.call("event", 16);
        let mut item = json!({"type":"subAgentActivity","id":"event","agentThreadId":"thread","kind":"started","agentPath":"/worker","model":"resolved"});
        o.codex(&item, false);
        item["kind"] = "interacted".into();
        o.codex(&item, false);
        let mut journal = vec![];
        flush(&mut o, &mut journal);
        assert_eq!(project(&journal)[0].state, "running");
        let mut usage = json!({"threadId":"other","tokenUsage":{"total":{"totalTokens":78}}});
        assert!(!o.codex_child("thread/tokenUsage/updated", &usage));
        usage["threadId"] = "thread".into();
        assert!(o.codex_child("thread/tokenUsage/updated", &usage));
        assert!(o.codex_child(
            "item/completed",
            &json!({"threadId":"thread","item":{"type":"agentMessage","text":"report"}})
        ));
        item["kind"] = "completed".into();
        o.codex(&item, false);
        flush(&mut o, &mut journal);
        let agents = project(&journal);
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].model, "resolved");
        assert_eq!(agents[0].tokens, 78);
        assert_eq!(
            detail(&journal, &agents[0].id).unwrap().entries[0].text,
            "report"
        );
        assert_eq!(agents[0].state, "completed");
    }
    #[test]
    fn codex_latest_usage_does_not_use_thread_totals() {
        let mut o = Observer::new(1);
        o.call("spawn", 15);
        o.codex(&json!({"id":"spawn","tool":"spawnAgent","status":"completed","receiverThreadIds":["thread"]}),false);
        let mut journal = vec![];
        let method = "thread/tokenUsage/updated";
        let mut event = json!({"threadId":"thread","tokenUsage":{
            "total":{"totalTokens":200,"inputTokens":180,"outputTokens":20},
            "last":{"inputTokens":50,"cachedInputTokens":30,"outputTokens":7}
        }});
        assert!(o.codex_child(method, &event));
        flush(&mut o, &mut journal);
        let s = &project(&journal)[0];
        assert_eq!(s.tokens, 200);
        assert_eq!((s.input_tokens, s.output_tokens), (Some(50), Some(7)));

        event["tokenUsage"] = json!({"last":{"inputTokens":60,"outputTokens":0}});
        assert!(o.codex_child(method, &event));
        flush(&mut o, &mut journal);
        let s = &project(&journal)[0];
        assert_eq!(s.tokens, 200);
        assert_eq!((s.input_tokens, s.output_tokens), (Some(60), Some(0)));

        event["tokenUsage"] =
            json!({"total":{"totalTokens":260,"inputTokens":240,"outputTokens":20}});
        assert!(o.codex_child(method, &event));
        flush(&mut o, &mut journal);
        let s = &project(&journal)[0];
        assert_eq!(s.tokens, 260);
        assert_eq!((s.input_tokens, s.output_tokens), (None, None));
    }
    #[test]
    fn claude_omitted_mode_is_not_proof_of_foreground_execution() {
        let mut o = Observer::new(5);
        o.claude_call("tool", 2, &json!({"prompt":"read"}));
        let mut journal = vec![];
        flush(&mut o, &mut journal);
        assert!(!project(&journal)[0].waiting);
        let mut result = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tool","content":"unspecified"}]}});
        o.claude(&result);
        flush(&mut o, &mut journal);
        assert_eq!(project(&journal)[0].state, "running");
        result["tool_use_result"] = json!({"status":"completed","resolvedModel":"actual","totalTokens":17,"content":[{"type":"text","text":"result"}]});
        o.claude(&result);
        flush(&mut o, &mut journal);
        let agents = project(&journal);
        assert_eq!(agents[0].state, "completed");
        assert_eq!(agents[0].result, "result");
        assert_eq!(agents[0].tokens, 17);
        assert_eq!(agents[0].model, "actual");
    }
    #[test]
    fn claude_background_launch_is_not_a_result_and_bash_is_not_a_child() {
        let mut o = Observer::new(1);
        o.claude(&json!({"type":"system","subtype":"task_started","task_id":"sh","task_type":"local_bash"}));
        assert!(o.events().next().is_none());
        o.claude_call(
            "tool",
            9,
            &json!({"subagent_type":"Explore","prompt":"read","run_in_background":true}),
        );
        o.claude(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tool","content":"launched"}]}}));
        o.claude(
            &json!({"type":"system","subtype":"task_started","task_id":"t","tool_use_id":"tool"}),
        );
        o.claude(&json!({"type":"system","subtype":"task_progress","task_id":"t","usage":{"total_tokens":71},"last_tool_name":"Read"}));
        let mut journal = vec![];
        flush(&mut o, &mut journal);
        assert_eq!(project(&journal)[0].state, "running");
        o.claude(&json!({"type":"assistant","parent_tool_use_id":"tool","message":{"role":"assistant","model":"actual","content":[{"type":"thinking","thinking":"secret"},{"type":"text","text":"found"}]}}));
        o.claude(&json!({"type":"system","subtype":"task_notification","status":"completed","summary":"done","task_id":"t","output_file":"secret","usage":{"total_tokens":72,"input_tokens":49,"output_tokens":23}}));
        flush(&mut o, &mut journal);
        assert!(!json!(journal).to_string().contains("secret"));
        let summary = project(&journal);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].tokens, 72);
        assert_eq!(
            (summary[0].input_tokens, summary[0].output_tokens),
            (None, None)
        );
        assert_eq!(summary[0].model, "actual");
        assert_eq!(summary[0].state, "completed");
        let d = detail(&journal, &summary[0].id).unwrap();
        assert_eq!(d.entries[0].text, "found");
        assert_eq!(d.entries[1].parent, 1);
    }
    #[test]
    fn pi_latest_usage_comes_from_the_last_assistant_message() {
        let mut o = Observer::new(2);
        o.call("pi", 10);
        let mut event = json!({"type":"tool_execution_update","toolName":"subagent","toolCallId":"pi",
        "partialResult":{"details":{"mode":"single","results":[{
            "status":"running","agent":"dev","task":"read","usage":{"input":7,"cacheRead":8,"cacheWrite":10,"output":12},
            "messages":[
                {"role":"assistant","usage":{"input":5,"cacheRead":2,"cacheWrite":7,"output":8}},
                {"role":"assistant","usage":{"input":2,"cacheRead":6,"cacheWrite":3,"output":4}},
                {"role":"toolResult","usage":{"input":99,"cacheRead":0,"cacheWrite":0,"output":99}}
            ]
        }]}}});
        let mut journal = vec![];
        o.pi(&event);
        flush(&mut o, &mut journal);
        let s = &project(&journal)[0];
        assert_eq!(s.tokens, 37);
        assert_eq!((s.input_tokens, s.output_tokens), (Some(11), Some(4)));

        let result = &mut event["partialResult"]["details"]["results"][0];
        result["messages"].as_array_mut().unwrap().push(json!({
            "role":"assistant","content":[{"type":"text","text":"unknown usage"}]
        }));
        result["status"] = "completed".into();
        o.pi(&event);
        flush(&mut o, &mut journal);
        let s = &project(&journal)[0];
        assert_eq!(s.tokens, 37);
        assert_eq!((s.input_tokens, s.output_tokens), (None, None));
    }
    #[test]
    fn pi_does_not_report_empty_failure_usage_as_zero() {
        let mut message = json!({"role":"assistant","stopReason":"error",
            "usage":{"input":0,"cacheRead":0,"cacheWrite":0,"output":0}});
        assert_eq!(pi_request_usage(&message), (None, None));
        message["usage"]["cacheRead"] = 5.into();
        assert_eq!(pi_request_usage(&message), (Some(5), Some(0)));
    }
    #[test]
    fn pi_parallel_snapshots_only_append_new_messages_and_preserve_unknowns() {
        let mut o = Observer::new(2);
        o.call("pi", 10);
        o.pi(&json!({"type":"tool_execution_end","toolName":"subagent","toolCallId":"pi","result":{"content":[{"type":"text","text":"agent completed"}]}}));
        assert!(o.events().next().is_none());
        let mut r = json!({"type":"tool_execution_update","toolName":"subagent","toolCallId":"pi","partialResult":{"details":{"mode":"parallel","results":[
            {"status":"running","agent":"dev","task":"a","messages":[{"role":"assistant","content":[{"type":"text","text":"A"}]}],"usage":{"input":7,"cacheRead":8,"output":3}},
            {"status":"pending","agent":"dev","task":"b","messages":[]}]}}});
        let mut journal = vec![];
        o.pi(&r);
        flush(&mut o, &mut journal);
        o.pi(&r);
        assert!(o.events().next().is_none());
        assert_eq!(project(&journal).len(), 1);
        r["partialResult"]["details"]["results"][0]["status"] = "completed".into();
        r["partialResult"]["details"]["results"][1]["status"] = "running".into();
        o.pi(&r);
        flush(&mut o, &mut journal);
        o.finish();
        flush(&mut o, &mut journal);
        let agents = project(&journal);
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[0].state, "completed");
        assert_eq!(agents[1].state, "interrupted");
        assert_eq!(agents[0].tokens, 18);
        assert_eq!(detail(&journal, &agents[0].id).unwrap().cursor, 1);
    }
}
