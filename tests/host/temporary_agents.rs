use super::*;
type Request = (std::net::TcpStream, Value);
fn receive(listener: &TcpListener) -> Request {
    listener.set_nonblocking(true).unwrap();
    let t = Instant::now();
    loop {
        if let Ok((socket, _)) = listener.accept() {
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let body = provider_request(&socket);
            return (socket, body);
        }
        assert!(t.elapsed() < Duration::from_secs(12), "No model request");
        thread::sleep(Duration::from_millis(15));
    }
}
fn has(body: &Value, name: &str) -> bool {
    body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["function"]["name"] == name)
}
fn answer(req: Request, delta: Value) {
    answer_usage(req, delta, 10, 2);
}
fn answer_usage((mut socket, _): Request, delta: Value, input: u64, output: u64) {
    let reason = if delta.get("tool_calls").is_some() {
        "tool_calls"
    } else {
        "stop"
    };
    let msg = json!({"choices":[{"delta":delta,"finish_reason":reason}],"usage":{"prompt_tokens":input,"completion_tokens":output,"total_tokens":input+output}});
    let body = format!("data: {msg}\n\ndata: [DONE]\n\n");
    write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
}
fn call(i: usize, name: &str, args: Value) -> Value {
    json!({"index":i,"id":format!("q{i}"),"function":{"name":name,"arguments":args.to_string()}})
}
fn start(n: usize) -> (Lab, TcpListener, String, Request, Vec<Request>) {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "parent-only", "--detach"]);
    let parent = receive(&listener);
    assert!(
        has(&parent.1, "spawn_agent")
            && has(&parent.1, "read_attachment")
            && !has(&parent.1, "start_session")
    );
    let mut calls: Vec<_> = (0..n)
        .map(|i| {
            call(
                i,
                "spawn_agent",
                json!({"role":if i%2==0{"explorer"}else{"worker"},"task":format!("task-{i}")}),
            )
        })
        .collect();
    calls.push(call(
        n,
        "spawn_agent",
        json!({"role":"explorer","task":"task-0"}),
    ));
    answer(parent, json!({"tool_calls":calls}));
    // No response until *all* n children and the parent issued requests.
    let mut batch: Vec<_> = (0..=n.min(4)).map(|_| receive(&listener)).collect();
    let parent = batch.remove(
        batch
            .iter()
            .position(|(_, b)| has(b, "spawn_agent"))
            .unwrap(),
    );
    for (_, b) in &batch {
        assert!(
            !has(b, "start_session")
                && !has(b, "read_attachment")
                && !b.to_string().contains("parent-only")
        );
        assert!(has(b, "read") && has(b, "search"));
        if b.to_string().contains("task-0") {
            assert!(!has(b, "shell") && !has(b, "write") && !has(b, "edit"));
        }
    }
    (lab, listener, id, parent, batch)
}
fn done(lab: &Lab, id: &str) -> cosmos_agent::Snapshot {
    for _ in 0..120 {
        let s = lab.snapshot(id);
        if s.sessions
            .iter()
            .any(|v| v.id == id && v.state != "running")
        {
            return s;
        }
        thread::sleep(Duration::from_millis(30));
    }
    panic!("parent did not retire")
}
#[test]
fn join_once_and_reopen() {
    let (mut lab, listener, id, parent, batch) = start(5);
    assert!(parent.1.to_string().contains("concurrency limit"));
    answer(parent, json!({"content":"early"}));
    let s = lab.snapshot(&id);
    assert_eq!(s.subagents.len(), 4);
    assert_eq!(s.sessions.len(), 1);
    let child = s.subagents[0].id.clone();
    for (i, r) in batch.into_iter().enumerate() {
        answer(
            r,
            json!({"content":format!("evidence-{i}"),"reasoning_content":"private-reason"}),
        );
    }
    let report = receive(&listener);
    for i in 0..4 {
        assert_eq!(
            report
                .1
                .to_string()
                .matches(&format!("evidence-{i}"))
                .count(),
            1
        );
    }
    answer(report, json!({"content":"integrated"}));
    let s = done(&lab, &id);
    assert!(
        s.subagents.iter().all(|j| j.state == "completed"
            && j.tokens == 12
            && j.input_tokens == Some(10)
            && j.output_tokens == Some(2)),
        "{:?}",
        s.subagents
    );
    assert_eq!(s.entries.iter().filter(|e| e.kind == "subagent").count(), 1);
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    assert_eq!(lab.snapshot(&id).subagents, s.subagents);
    let detail = |after| {
        lab.relay(json!({"op":"sub_agent","id":id,"agent":child,"after":after,"stop":false}))
            .text
    };
    let text = detail(0);
    assert!(!text.contains("private-reason") && text.contains("evidence-"));
    let d: cosmos_agent::subagent::Detail = serde_json::from_str(&text).unwrap();
    assert!(
        serde_json::from_str::<cosmos_agent::subagent::Detail>(&detail(d.cursor))
            .unwrap()
            .entries
            .is_empty()
    );
    assert!(
        lab.relay(json!({"op":"jump","id":id,"node":1}))
            .error
            .is_empty()
    );
    let branch = lab.snapshot(&id);
    assert!(branch.subagents.is_empty());
    assert!(detail(0).is_empty());
    let expected = branch.sessions.iter().find(|s| s.id == id).unwrap().last;
    assert!(
        lab.relay(json!({"op":"delete_session","id":id,"expected":expected}))
            .error
            .is_empty()
    );
    assert!(!lab.dir.path().join("subagents").join(id).exists());
}
#[test]
fn stop_and_restart() {
    let (mut lab, _listener, id, _parent, _batch) = start(2);
    let agent = lab.snapshot(&id).subagents[0].id.clone();
    for _ in 0..2 {
        assert!(
            lab.relay(json!({"op":"sub_agent","id":id,"agent":agent,"after":0,"stop":true}))
                .error
                .is_empty()
        );
    }
    for _ in 0..50 {
        if lab.snapshot(&id).subagents[0].state == "cancelled" {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let s = lab.snapshot(&id);
    assert_eq!(s.subagents[0].state, "cancelled");
    assert_eq!(s.subagents[1].state, "interrupted");
}
#[test]
fn wait_any_then_all_and_steer_at_final_answer() {
    let (lab, listener, id, parent, mut batch) = start(2);
    let s = lab.snapshot(&id);
    let ids: Vec<_> = s.subagents.iter().map(|j| j.id.clone()).collect();
    answer(
        parent,
        json!({"tool_calls":[
            call(0,"send_agent_message",json!({"id":"foreign","message":"no"})),
            call(1,"send_agent_message",json!({"id":ids[0],"message":"new constraint"})),
            call(2,"wait_agent",json!({"ids":ids,"timeout_ms":10,"all":true}))
        ]}),
    );
    let parent = receive(&listener);
    assert!(parent.1.to_string().contains("Unknown child"));
    assert!(parent.1.to_string().contains("timed_out"));
    answer(
        parent,
        json!({"tool_calls":[call(0,"wait_agent",json!({"ids":ids}))]}),
    );
    let explorer = batch.remove(batch.iter().position(|(_, b)| !has(b, "shell")).unwrap());
    answer(explorer, json!({"content":"stale final"}));
    let explorer = receive(&listener);
    assert!(explorer.1.to_string().contains("new constraint"));
    answer_usage(
        explorer,
        json!({"tool_calls":[call(0,"spawn_agent",json!({"task":"recurse"})),call(1,"write",json!({"path":"forbidden","content":"bad"}))]}),
        1000,
        500,
    );
    let explorer = receive(&listener);
    assert_eq!(explorer.1.to_string().matches("Tool denied").count(), 2);
    let current = lab.snapshot(&id);
    let child = current
        .subagents
        .iter()
        .find(|j| j.role == "explorer")
        .unwrap();
    assert_eq!(
        (child.input_tokens, child.output_tokens),
        (Some(1000), Some(500))
    );
    answer_usage(explorer, json!({"content":"updated evidence"}), 1200, 300);
    let parent = receive(&listener);
    assert!(parent.1.to_string().contains("updated evidence"));
    answer(
        parent,
        json!({"tool_calls":[call(0,"wait_agent",json!({"ids":ids,"all":true}))]}),
    );
    answer(batch.pop().unwrap(), json!({"content":"other result"}));
    let parent = receive(&listener);
    for text in ["updated evidence", "other result"] {
        assert_eq!(parent.1.to_string().matches(text).count(), 1);
    }
    answer(parent, json!({"content":"done"}));
    let s = done(&lab, &id);
    assert!(s.subagents.iter().all(|j| j.state == "completed"));
    let child = s.subagents.iter().find(|j| j.role == "explorer").unwrap();
    assert_eq!(
        (child.input_tokens, child.output_tokens),
        (Some(1200), Some(300))
    );
    assert_eq!(child.tokens, 3012);
    assert!(!s.entries.iter().any(|e| e.kind == "subagent"));
    assert!(!lab.dir.path().join("forbidden").exists());
    assert_eq!(
        s.child_tokens,
        s.subagents.iter().map(|s| s.tokens).sum::<u64>()
    );
}
#[test]
fn disabled_does_not_block_basic_tools() {
    let (lab, listener) = ask_lab();
    fs::write(
        lab.dir.path().join("subagents.json"),
        r#"{"enabled":false}"#,
    )
    .unwrap();
    let id = lab.run(&["run", "normal", "--detach"]);
    let parent = receive(&listener);
    assert!(!has(&parent.1, "spawn_agent") && has(&parent.1, "shell"));
    answer(
        parent,
        json!({"tool_calls":[call(0,"spawn_agent",json!({"task":"disabled"})),call(1,"start_session",json!({"personal":true}))]}),
    );
    let parent = receive(&listener);
    assert!(
        parent.1.to_string().contains("Sub Agents disabled")
            && parent.1.to_string().contains("Tool not permitted")
    );
    answer(parent, json!({"content":"done"}));
    assert!(done(&lab, &id).subagents.is_empty());
}
#[test]
fn personal_children_do_not_inherit_memory_or_management() {
    let (lab, listener) = ask_lab();
    let id = lab.run(&["run", "--personal", "private chat", "--detach"]);
    let parent = receive(&listener);
    assert!(has(&parent.1, "spawn_agent") && has(&parent.1, "start_session"));
    answer(
        parent,
        json!({"tool_calls":[call(0,"spawn_agent",json!({"task":"analyze"}))]}),
    );
    let mut a = receive(&listener);
    let mut b = receive(&listener);
    if has(&a.1, "spawn_agent") {
        std::mem::swap(&mut a, &mut b)
    }
    assert!(
        !has(&a.1, "start_session")
            && !a.1.to_string().contains("private chat")
            && !a.1.to_string().contains("Cosmos personal coordination")
    );
    answer(a, json!({"content":"report"}));
    answer(b, json!({"content":"early"}));
    answer(receive(&listener), json!({"content":"integrated"}));
    let s = done(&lab, &id);
    assert_eq!(s.subagents.len(), 1);
    assert!(s.tasks.is_empty());
}
#[test]
fn parent_stop() {
    let (lab, _listener, id, _parent, _batch) = start(2);
    lab.run(&["stop", &id]);
    assert!(
        done(&lab, &id)
            .subagents
            .iter()
            .all(|j| j.state == "cancelled")
    );
}
#[test]
fn failed_child_and_duplicate_close_leave_sibling_running() {
    let (lab, listener, id, parent, mut batch) = start(3);
    let s = lab.snapshot(&id);
    let id_to_close = &s.subagents[0].id;
    answer(
        parent,
        json!({"tool_calls":[call(0,"close_agent",json!({"id":id_to_close})),call(1,"close_agent",json!({"id":id_to_close})),call(2,"wait_agent",json!({"ids":s.subagents.iter().map(|s|&s.id).collect::<Vec<_>>(),"all":true}))]}),
    );
    let _closed = batch.remove(
        batch
            .iter()
            .position(|(_, b)| b.to_string().contains("task-0"))
            .unwrap(),
    );
    let (mut failed, _) = batch.pop().unwrap();
    write!(
        failed,
        "HTTP/1.1 400 Bad Request\r\nContent-Length: 6\r\nConnection: close\r\n\r\nfailed"
    )
    .unwrap();
    answer(
        batch.pop().unwrap(),
        json!({"content":"successful sibling"}),
    );
    let report = receive(&listener);
    assert!(report.1.to_string().contains("successful sibling"));
    answer(report, json!({"content":"integrated"}));
    let s = done(&lab, &id);
    for state in ["cancelled", "completed", "failed"] {
        assert_eq!(s.subagents.iter().filter(|s| s.state == state).count(), 1);
    }
}
#[test]
fn fork_shares_public_text_not_provider_state() {
    let (lab, listener) = ask_lab();
    let id = lab.run(&["run", "public requirement", "--detach"]);
    answer(
        receive(&listener),
        json!({"reasoning_content":"hidden reason","tool_calls":[call(0,"spawn_agent",json!({"task":"analysis","fork_context":true}))]}),
    );
    let mut first = receive(&listener);
    let mut second = receive(&listener);
    if has(&first.1, "spawn_agent") {
        std::mem::swap(&mut first, &mut second)
    }
    let body = first.1["messages"].to_string();
    assert!(body.contains("public requirement") && !body.contains("hidden reason"));
    answer(first, json!({"content":"findings"}));
    answer(second, json!({"content":"early"}));
    answer(receive(&listener), json!({"content":"integrated"}));
    assert_eq!(done(&lab, &id).subagents[0].state, "completed");
}
#[test]
fn steering_interrupts_explicit_and_implicit_wait_without_consuming_late_result() {
    for explicit in [true, false] {
        let (lab, listener, id, parent, mut batch) = start(1);
        let child = lab.snapshot(&id).subagents[0].id.clone();
        answer(
            parent,
            if explicit {
                json!({"tool_calls":[call(0,"wait_agent",json!({"ids":[child],"timeout_ms":60000}))]})
            } else {
                json!({"content":"early"})
            },
        );
        let start = Instant::now();
        while !lab.snapshot(&id).subagents[0].waiting {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(20));
        }
        lab.run(&["send", &id, "--steer", "priority instruction"]);
        let resumed = receive(&listener);
        assert_eq!(
            resumed
                .1
                .to_string()
                .matches("priority instruction")
                .count(),
            1
        );
        answer(resumed, json!({"content":"continue"}));
        answer(batch.pop().unwrap(), json!({"content":"late evidence"}));
        let report = receive(&listener);
        assert_eq!(report.1.to_string().matches("late evidence").count(), 1);
        answer(report, json!({"content":"done"}));
        assert_eq!(done(&lab, &id).subagents[0].state, "completed");
    }
}
