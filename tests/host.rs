//! Black-box coverage via the same executable used on SSH targets. No API keys.
use cosmos_agent::{Config, Reply, TEMPLATE};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
struct Lab {
    dir: tempfile::TempDir,
    server: Child,
}
impl Lab {
    fn new(config: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(dir.path().join("config.toml"), config).unwrap();
        let server = Self::serve(&dir);
        Self { dir, server }
    }
    // On restart the journal directory already exists. A CLI readiness probe
    // would auto-launch a second Host before our own child has bound its socket.
    // Connect directly instead, without a mutation or a process-wide env change.
    fn listening(dir: &tempfile::TempDir) -> bool {
        use interprocess::local_socket::{Stream, prelude::*};
        #[cfg(unix)]
        let endpoint = dir
            .path()
            .join("cosmos.sock")
            .to_fs_name::<interprocess::local_socket::GenericFilePath>();
        #[cfg(windows)]
        let endpoint = {
            let Ok(key) = fs::read_to_string(dir.path().join("pipe")) else {
                return false;
            };
            format!("cosmos-{}", key.trim())
                .to_ns_name::<interprocess::local_socket::GenericNamespaced>()
        };
        endpoint.and_then(Stream::connect).is_ok()
    }
    fn serve(dir: &tempfile::TempDir) -> Child {
        Self::serve_with(dir, &mut Command::new(env!("CARGO_BIN_EXE_cosmos")))
    }
    fn serve_with(dir: &tempfile::TempDir, command: &mut Command) -> Child {
        let mut child = command
            .arg("serve")
            .env("COSMOS_HOME", dir.path())
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !dir.path().join("sessions/v2").exists() || !Self::listening(dir) {
            assert!(child.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(25));
        }
        child
    }
    fn run(&self, args: &[&str]) -> String {
        let o = Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .env("COSMOS_HOME", self.dir.path())
            .current_dir(self.dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{args:?} {} {}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        String::from_utf8(o.stdout).unwrap().trim().into()
    }
    // `connect` is the same ordered, stateless relay invoked by SSH.
    fn relay(&self, req: Value) -> Reply {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .arg("connect")
            .env("COSMOS_HOME", self.dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.as_mut().unwrap(),
            "{}",
            json!([cosmos_agent::VERSION, req])
        )
        .unwrap();
        // EOF cancels temporary work; keep stdin open until its reply arrives.
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        serde_json::from_str(&line).unwrap()
    }
    fn snapshot(&self, id: &str) -> cosmos_agent::Snapshot {
        serde_json::from_str::<Reply>(&self.run(&["show", id, "--json"]))
            .unwrap()
            .snapshot
            .unwrap()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}
#[test]
fn parallel_sessions_queue_cancel_resume_and_jump() {
    let lab = Lab::new(TEMPLATE);
    let a = lab.run(&["new"]);
    let b = lab.run(&["new"]);
    let slow = if cfg!(windows) {
        "Start-Sleep 30"
    } else {
        "sleep 30"
    };
    lab.run(&["shell", &a, slow]);
    lab.run(&["shell", &a, "echo resumed"]);
    lab.run(&["shell", &b, "echo independent"]);
    assert!(lab.run(&["watch", &b]).contains("independent"));
    let s = lab.snapshot(&a);
    assert_eq!(s.queue.len(), 1);
    assert_eq!(s.live.action, "Shell");
    let tree = lab.relay(json!({"op":"tree","id":a}));
    assert_eq!(tree.tree.len(), 1);
    assert!(
        !lab.relay(json!({"op":"jump","id":a,"node":0}))
            .error
            .is_empty()
    );
    assert_eq!(
        lab.snapshot(&a)
            .sessions
            .iter()
            .find(|s| s.id == a)
            .unwrap()
            .head,
        tree.head
    );
    lab.run(&["stop", &a]);
    let start = Instant::now();
    while lab
        .snapshot(&a)
        .sessions
        .iter()
        .any(|s| s.state == "running")
    {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(lab.snapshot(&a).queue.len(), 1);
    lab.run(&["resume", &a]);
    assert!(lab.run(&["watch", &a]).contains("resumed"));
    let f = lab.run(&["jump", &b, "2"]);
    assert_eq!(b, f);
    assert_eq!(lab.snapshot(&f).entries.len(), 2);
    assert!(lab.run(&["ls"]).contains(&f));
    assert!(lab.run(&["search", "independent"]).contains(&f));
}
#[test]
fn bridge_accepts_multiple_frames_and_reports_version_mismatch() {
    let lab = Lab::new(TEMPLATE);
    let mut proc = Command::new(env!("CARGO_BIN_EXE_cosmos"))
        .arg("connect")
        .env("COSMOS_HOME", lab.dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = proc.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        json!([cosmos_agent::VERSION,{"op":"browse","path":"relative"}])
    )
    .unwrap();
    for v in [999, cosmos_agent::VERSION] {
        writeln!(
            input,
            "{}",
            json!([v,{"op":"sync","id":"","after":0,"revision":0}])
        )
        .unwrap();
    }
    drop(input);
    let out = proc.wait_with_output().unwrap();
    let lines = String::from_utf8(out.stdout).unwrap();
    let frames = lines
        .lines()
        .map(|line| serde_json::from_str::<Reply>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(frames.len(), 3);
    assert!(frames[0].error.contains("absolute"));
    assert!(frames[1].error.contains("Protocol"));
    assert!(frames[2].snapshot.is_some());
}
#[test]
fn retired_defaults_are_ignored_but_custom_extensions_survive() {
    assert!(Config::parse(TEMPLATE).unwrap().extensions.is_empty());
    let legacy = r#"[[extensions]]
name = "changes"
description = "Working tree changes"
command = "git --no-pager diff --stat HEAD"
slot = "panel"

[[extensions]]
name = "review"
description = "Draft a review request"
command = "echo 'Review the working tree. Prioritize correctness risks and missing tests. Cite file paths and line numbers. Do not edit files.'"
slot = "prompt""#;
    let config = format!("{TEMPLATE}\n{legacy}");
    assert!(Config::parse(&config).unwrap().extensions.is_empty());
    let custom = config.replace("git --no-pager diff --stat HEAD", "git status");
    assert_eq!(
        Config::parse(&custom).unwrap().extensions[0].command,
        "git status"
    );
}
#[test]
fn extension_actions_and_invalid_reload_keep_previous_configuration() {
    let lab = Lab::new(&format!(
        "{TEMPLATE}\n[[extensions]]\nname='review'\nslot='prompt'\ndescription='Custom'\ncommand='echo custom-prompt'"
    ));
    let id = lab.run(&["new"]);
    assert_eq!(lab.run(&["action", &id, "review"]), "custom-prompt");
    fs::write(lab.dir.path().join("config.toml"), "models=[]").unwrap();
    let mut proc = Command::new(env!("CARGO_BIN_EXE_cosmos"))
        .arg("connect")
        .env("COSMOS_HOME", lab.dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = proc.stdin.take().unwrap();
    writeln!(input, "{}", json!([cosmos_agent::VERSION,{"op":"reload"}])).unwrap();
    writeln!(
        input,
        "{}",
        json!([cosmos_agent::VERSION,{"op":"sync","id":id,"after":0,"revision":0}])
    )
    .unwrap();
    drop(input);
    let text = String::from_utf8(proc.wait_with_output().unwrap().stdout).unwrap();
    let mut replies = text
        .lines()
        .map(|s| serde_json::from_str::<Reply>(s).unwrap());
    assert!(replies.next().unwrap().error.contains("at least one"));
    let snap = replies.next().unwrap().snapshot.unwrap();
    assert_eq!(snap.models[0], "DeepSeek");
    assert!(snap.entries.is_empty());
}
fn provider_request(stream: &std::net::TcpStream) -> Value {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut size = 0;
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
            size = v.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; size];
    reader.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn provider_stream_tool_result_and_usage() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:{port}/chat'\n"
    ));
    assert!(
        lab.relay(json!({"op":"provider","action":"title_route","value":"off"}))
            .error
            .is_empty()
    );
    let provider = thread::spawn(move || {
        for i in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            let body = provider_request(&stream);
            assert_eq!(body["tools"].as_array().unwrap().len(), 13);
            let msg = if i == 0 {
                let calls = [
                    ("write",json!({"path":"check.txt","content":"你好"})),
                    ("read",json!({"path":"check.txt"})),
                    ("read",json!({"path":"missing.txt"})),
                    ("edit",json!({"path":"check.txt","old":"你好","new":"你好！"})),
                ].into_iter().enumerate().map(|(i,(name,args))| json!({"index":i,"id":format!("c{i}"),"function":{"name":name,"arguments":args.to_string()}})).collect::<Vec<_>>();
                json!({"choices":[{"delta":{"tool_calls":calls},"finish_reason":"tool_calls"}]})
            } else if i >= 2 {
                let messages = body["messages"].as_array().unwrap();
                if i == 2 {
                    assert_eq!(messages.len(), 5);
                    assert_eq!(messages[2]["tool_calls"].as_array().unwrap().len(), 1);
                    assert_eq!(messages[3]["tool_call_id"], "c0");
                    assert!(
                        messages[3]["content"]
                            .as_str()
                            .unwrap()
                            .contains("permission")
                    );
                    assert_eq!(messages[4]["content"], "inspect only");
                } else if i == 3 {
                    assert_eq!(messages.len(), 2);
                    assert_eq!(messages[1]["content"], "edited");
                } else {
                    assert_eq!(messages.len(), 3);
                    assert_eq!(messages[1]["content"], "create check.txt");
                    assert_eq!(messages[2]["content"], "new direction");
                    assert!(!body.to_string().contains("private-tag"));
                }
                json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]})
            } else {
                let messages = body["messages"].as_array().unwrap();
                let results = &messages[messages.len() - 4..];
                for (i, result) in results.iter().enumerate() {
                    assert_eq!(result["tool_call_id"], format!("c{i}"));
                }
                assert!(
                    results[0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("bytes written")
                );
                assert_eq!(results[1]["content"], "你好\n");
                assert!(
                    results[2]["content"]
                        .as_str()
                        .unwrap()
                        .starts_with("Error:")
                );
                assert!(results[3]["content"].as_str().unwrap().contains("+你好！"));
                json!({"choices":[{"delta":{"content":"完成"},"finish_reason":"stop"}],"usage":{"total_tokens":42}})
            };
            let response = format!("data: {msg}\r\n\r\ndata: [DONE]\n\n");
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",response.len()).unwrap();
            for block in response.as_bytes().chunks(5) {
                stream.write_all(block).unwrap();
            }
        }
    });
    let id = lab.run(&["run", "create check.txt", "--detach"]);
    lab.run(&["watch", &id]);

    let s = lab.snapshot(&id);
    assert_eq!(s.sessions[0].tokens, 42);
    assert_eq!(s.entries.last().unwrap().text, "完成");
    assert_eq!(
        fs::read_to_string(lab.dir.path().join("check.txt")).unwrap(),
        "你好！"
    );

    let tree = lab.relay(json!({"op":"tree","id":id}));
    assert_eq!(tree.head, 11);
    assert_eq!(tree.tree[2].kind, "call");
    let preview = lab.relay(json!({"op":"preview","id":id,"node":3}));
    assert_eq!(preview.head, 11);
    assert_eq!(preview.preview.unwrap().parent, 2);
    assert_eq!(lab.snapshot(&id).sessions[0].head, 11);
    fs::write(lab.dir.path().join("check.txt"), "sentinel").unwrap();
    lab.run(&["jump", &id, "3"]);
    let delta = lab
        .relay(json!({"op":"sync","id":id,"after":s.sessions[0].last,"revision":0}))
        .snapshot
        .unwrap();
    assert!(delta.reset);
    assert_eq!(delta.entries.len(), 2);
    assert_eq!(delta.entries[1].data["calls"].as_array().unwrap().len(), 1);
    assert!(delta.entries[1].data.get("output").is_none());
    assert_eq!(delta.entries[1].data["calls"][0]["nodeId"], 3);
    let stale = lab.relay(json!({"op":"submit","id":id,"branch":0,"mode":"follow","text":"stale"}));
    assert!(stale.error.contains("Branch changed"));
    lab.run(&["send", &id, "inspect only"]);
    lab.run(&["watch", &id]);
    assert_eq!(
        fs::read_to_string(lab.dir.path().join("check.txt")).unwrap(),
        "sentinel"
    );
    lab.run(&["edit", &id, "1", "edited"]);
    lab.run(&["watch", &id]);
    let edited = lab.snapshot(&id);
    assert_eq!(edited.entries.len(), 2);
    assert_eq!(edited.entries[0].parent, 0);
    assert_eq!(edited.sessions.len(), 1);
    assert!(lab.run(&["tree", &id]).contains("create check.txt"));
    let last = edited.sessions[0].last;
    lab.run(&["label", &id, "1", "private-tag"]);
    let labeled = lab.relay(json!({"op":"tree","id":id}));
    assert_eq!(labeled.head, edited.sessions[0].head);
    assert!(labeled.tree_cursor.unwrap() > last);
    assert_eq!(labeled.tree[0].label, "private-tag");
    assert!(labeled.tree[0].at > 0);
    let stale = lab.relay(json!({"op":"branch","id":id,"node":1,"expected":11,"text":"blocked"}));
    assert!(stale.error.contains("Head changed"));
    lab.run(&[
        "branch",
        &id,
        "1",
        "new direction",
        "--expected",
        &labeled.head.to_string(),
    ]);
    lab.run(&["watch", &id]);
    provider.join().unwrap();
    let branch = lab.snapshot(&id);
    assert_eq!(branch.entries[1].parent, 1);
    assert_eq!(branch.entries[1].text, "new direction");
    lab.run(&["jump", &id, "11"]);
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let restored = lab.snapshot(&id);
    assert!(lab.run(&["tree", &id]).contains("private-tag"));
    lab.run(&["label", &id, "1"]);
    assert!(!lab.run(&["tree", &id]).contains("private-tag"));
    assert_eq!(restored.sessions[0].head, 11);
    assert_eq!(restored.entries.last().unwrap().text, "完成");
    assert_eq!(
        fs::read_dir(lab.dir.path().join("sessions/v2"))
            .unwrap()
            .count(),
        1
    );
}
#[test]
fn compatible_channel_round_trip_and_host_owned_preferences() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let mut lab = Lab::new("[[models]]\nname='local'\nid='local'\nurl='http://localhost/'\n");
    let handle = thread::spawn(move || {
        for (method, route) in [
            ("GET", "models"),
            ("GET", "models"),
            ("POST", "chat/completions"),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            assert!(headers.starts_with(&format!("{method} /v1/{route} HTTP")));
            assert!(
                headers
                    .to_lowercase()
                    .contains("authorization: bearer fixture-secret")
            );
            let (mime, content) = if method == "GET" {
                ("application/json",json!({"data":[{"id":"test-id","context_window":8000,"max_context_window":64000}]}).to_string())
            } else {
                let length: usize = headers
                    .to_lowercase()
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut buf = vec![0; length];
                reader.read_exact(&mut buf).unwrap();
                let request: Value = serde_json::from_slice(&buf).unwrap();
                assert_eq!(request["model"], "test-id");
                assert!(request.get("service_tier").is_none());
                let output = json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"total_tokens":81}});
                (
                    "text/event-stream",
                    format!("data: {output}\n\ndata: [DONE]\n\n"),
                )
            };
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}",content.len()).unwrap();
        }
    });
    let provider = |action: &str, value: String| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .arg("connect")
            .env("COSMOS_HOME", lab.dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!([cosmos_agent::VERSION,{"op":"provider","action":action,"value":value}])
        )
        .unwrap();
        serde_json::from_slice::<Reply>(&child.wait_with_output().unwrap().stdout)
            .unwrap()
            .error
    };
    let add = provider(
        "channel",
        json!({"name":"demo","url":url,"key":"fixture-secret"}).to_string(),
    );
    assert!(add.is_empty(), "{add}");
    let snap = lab.snapshot("");
    let channel = &snap.catalog.channels[0];
    let name = format!("{}/test-id", channel.id);
    let route = &snap.catalog.metadata[&name].route;
    assert!(
        !serde_json::to_string(&snap)
            .unwrap()
            .contains("fixture-secret")
    );
    assert!(!provider("preferences", json!([route,{"context":64001}]).to_string()).is_empty());
    assert!(!provider("preferences", json!([route,{"fast":true}]).to_string()).is_empty());
    assert!(
        provider(
            "preferences",
            json!([route,{"context":32000,"favorite":true}]).to_string()
        )
        .is_empty()
    );
    let edit = provider(
        "channel",
        json!({"name":"renamed","url":url,"id":channel.id,"key":""}).to_string(),
    );
    assert!(edit.is_empty(), "{edit}");
    assert!(provider("default", name.clone()).is_empty());
    let id = lab.run(&["run", "hello", "--detach"]);
    lab.run(&["watch", &id]);
    handle.join().unwrap();
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let snap = lab.snapshot(&id);
    let c = &snap.catalog.metadata[&name];
    assert_eq!(snap.sessions[0].usage["total"], 81);
    assert_eq!(c.provider, "renamed");
    assert!(c.preferences.favorite);
    assert_eq!(c.window(), Some(32000));
    assert_eq!(c.route, *route);
    assert!(provider("default", "local".into()).is_empty());
    assert!(provider("preferences", json!([route,{"hidden":true}]).to_string()).is_empty());
    let snap = lab.snapshot(&id);
    assert!(!snap.models.contains(&name));
    assert_eq!(snap.sessions[0].model, name);
    assert!(provider("remove_channel", channel.id.clone()).contains("session"));
    assert!(
        lab.relay(json!({"op":"change","id":id,"field":"model","value":"local"}))
            .error
            .is_empty()
    );
    assert!(provider("remove_channel", channel.id.clone()).is_empty());
    assert!(!lab.snapshot(&id).catalog.metadata.contains_key(&name));
}

#[test]
fn configuration_rejects_ambiguous_names() {
    assert!(Config::parse(TEMPLATE).is_ok());
    assert!(Config::parse(&format!("{TEMPLATE}\n[[extensions]]\nslot='tool'\nname='edit'\ncommand='echo a'\ndescription='b'")).is_err());
    assert_eq!(Config::parse(TEMPLATE).unwrap().models.len(), 1);
    let duplicate = "[[models]]\nname='DeepSeek'\nid='other'\nurl='http://localhost'";
    assert!(Config::parse(&format!("{TEMPLATE}\n{duplicate}")).is_err());
}

#[cfg(windows)]
#[test]
fn cold_cli_does_not_keep_output_pipes_open() {
    let dir = tempfile::tempdir().unwrap();
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cosmos"));
        cmd.env("COSMOS_HOME", dir.path())
            .env_remove("DEEPSEEK_API_KEY");
        cmd
    };
    let child = cli()
        .args(["ls", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = thread::spawn(move || {
        let _ = tx.send(child.wait_with_output().unwrap());
    });
    let result = rx.recv_timeout(Duration::from_secs(10));
    let status = cli().arg("shutdown").status().unwrap();
    assert!(status.success());
    let output = result.expect("detached host inherited a caller pipe");
    assert!(output.status.success());
    assert!(
        serde_json::from_slice::<Reply>(&output.stdout)
            .unwrap()
            .snapshot
            .is_some()
    );
    reader.join().unwrap();
}

#[test]
fn stop_preserves_visible_blocks_without_executing_pending_calls() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:{port}/chat'\n"
    ));
    let id = lab.run(&["run", "interrupt", "--detach"]);
    let (mut stream, _) = listener.accept().unwrap();
    provider_request(&stream);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    for delta in [
        json!({"reasoning_content":"核对"}),
        json!({"content":"说明"}),
        json!({"tool_calls":[{"index":3,"id":"pending","function":{"name":"write","arguments":r#"{"path":"not-written","content":"hello"}"#}}]}),
    ] {
        let event = json!({"choices":[{"delta":delta}]});
        write!(stream, "data: {event}\n\n").unwrap();
    }
    // No terminal frame. The last delta must be visible even while the
    // connection is open and completely silent.
    let start = Instant::now();
    let draft = loop {
        let s = lab.snapshot(&id);
        if let Some(draft) = s.live.draft
            && draft.data["calls"][0]["id"] == "pending"
        {
            assert_eq!(s.entries.len(), 1);
            assert!(s.live.text.is_empty());
            assert_eq!(draft.data["blocks"].as_array().unwrap().len(), 3);
            break draft;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(25));
    };
    lab.run(&["stop", &id]);
    let s = loop {
        let s = lab.snapshot(&id);
        if s.sessions[0].state == "stopped" {
            break s;
        }
        assert!(start.elapsed() < Duration::from_secs(15));
        thread::sleep(Duration::from_millis(25));
    };
    assert!(s.live.draft.is_none());
    let partial = &s.entries[1];
    assert_eq!(partial.kind, "partial");
    assert_eq!(partial.text, "说明");
    assert_eq!(partial.at, draft.at);
    assert_eq!(partial.data["cancelled"], true);
    for key in ["blocks", "calls", "reasoning"] {
        assert_eq!(partial.data[key], draft.data[key]);
    }
    assert!(!lab.dir.path().join("not-written").exists());
    assert!(!s.entries.iter().any(|e| e.kind == "tool"));
}

#[test]
fn killed_host_does_not_reissue_inflight_request_or_start_paused_queue() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:{port}/chat'\n"
    ));
    let id = lab.run(&["run", "in-flight", "--detach"]);
    let (stream, _) = listener.accept().unwrap();
    provider_request(&stream);
    lab.run(&["shell", &id, "echo explicitly-resumed"]);
    let running = lab.snapshot(&id);
    assert_eq!(running.sessions[0].worker, Some(1));
    assert_eq!(running.queue.len(), 1);
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    drop(stream);
    lab.server = Lab::serve(&lab.dir);
    let paused = lab.snapshot(&id);
    assert_eq!(paused.sessions[0].state, "interrupted");
    assert_eq!(paused.sessions[0].worker, None);
    assert_eq!(paused.entries.len(), 2);
    assert_eq!(paused.entries[1].kind, "error");
    assert_eq!(paused.queue[0].id, running.queue[0].id);
    let rejected = lab.relay(json!({"op":"jump","id":id,"node":1}));
    assert!(!rejected.error.is_empty());
    lab.run(&["resume", &id]);
    assert!(lab.run(&["watch", &id]).contains("explicitly-resumed"));
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
#[test]
fn initialization_and_changes_are_branch_local_and_replayable() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut lab = Lab::new(&format!(
        "instructions='fixed-agent'\n[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\n[[extensions]]\nname='repo'\nslot='context'\ndescription='repository'\ncommand='echo context-marker'\n",
        listener.local_addr().unwrap()
    ));
    let path = lab.dir.path().join("project");
    let skill = path.join(".agents/skills/review");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\ndescription: catalog-only\n---\nprivate-body",
    )
    .unwrap();
    fs::write(path.join("AGENTS.md"), "initial-agents").unwrap();
    let provider = thread::spawn(move || {
        let mut bodies = Vec::new();
        for _ in 0..6 {
            bodies.push(respond(&listener, json!({"content":"answer"})));
            if bodies.len() == 1 {
                let title = respond(&listener, json!({"content":"  “Review changes”  "}));
                assert_eq!(title["model"], "fixture");
                assert!(title.get("tools").is_none());
                assert_eq!(title["messages"].as_array().unwrap().len(), 1);
                assert!(title.to_string().contains("/review first"));
                assert!(!title.to_string().contains("fixed-agent"));
            }
        }
        bodies
    });
    let id = "1234567890abcdef1234567890abcdef";
    let start = |text: &str| json!({"op":"start","id":id,"path":path,"model":"fixture","text":text,"mode":"follow","images":[]});
    let file = lab.dir.path().join(format!("sessions/v2/{id}.jsonl"));
    assert!(!lab.relay(start("  ")).error.is_empty());
    assert!(!file.exists());
    for _ in 0..2 {
        assert_eq!(lab.relay(start("/review first")).id, id);
    }
    lab.run(&["watch", id]);
    assert!(!lab.relay(start("changed")).error.is_empty());
    let deadline = Instant::now() + Duration::from_secs(5);
    while lab.snapshot(id).sessions[0].title != "Review changes" {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(25));
    }
    let original = fs::read_to_string(&file).unwrap();
    let header: Value = serde_json::from_str(original.lines().next().unwrap()).unwrap();
    let root = &header["initialization"]["message"];
    assert_eq!(root["role"], "user");
    let text = root["content"].as_str().unwrap();
    assert!(
        text.contains("initial-agents")
            && text.contains("fixed-agent")
            && text.contains("catalog-only")
            && !text.contains("private-body")
            && !text.contains("Date:")
    );
    let snapshot = lab.snapshot(id);
    assert_eq!(snapshot.sessions[0].title, "Review changes");
    assert_eq!(snapshot.entries.len(), 2);
    assert_eq!(snapshot.entries[0].data["executor"], "cell");
    assert!(snapshot.entries[0].data.get("context").is_none());
    fs::write(path.join("AGENTS.md"), "changed-agents").unwrap();
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    for args in [
        vec!["send", id, "second"],
        vec!["send", id, "/review third"],
        vec!["compact", id],
        vec!["send", id, "after"],
        vec!["branch", id, "0", "new path"],
    ] {
        lab.run(&args);
        lab.run(&["watch", id]);
    }
    assert!(fs::read_to_string(file).unwrap().starts_with(&original));
    let bodies = provider.join().unwrap();
    for body in &bodies {
        assert_eq!(body["messages"][0], *root);
        assert!(body.get("system").is_none() && body.get("instructions").is_none());
        assert_eq!(body.to_string().matches("fixed-agent").count(), 1);
    }
    let rows = |i: usize| bodies[i]["messages"].as_array().unwrap();
    assert_eq!(rows(0)[1]["content"], "/review first");
    assert!(rows(1).starts_with(rows(0)) && rows(2).starts_with(rows(1)));
    for term in ["changed-agents", "context-marker", "private-body"] {
        assert_eq!(bodies[2].to_string().matches(term).count(), 1);
    }
    assert_eq!(rows(3).len(), 2);
    assert!(bodies[3].get("tools").is_none());
    assert_eq!(rows(4)[1]["content"], "answer");
    assert_eq!(rows(5)[1]["content"], "new path");
    assert!(!bodies[5].to_string().contains("private-body"));
}

fn ask_lab() -> (Lab, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\n",
        listener.local_addr().unwrap()
    ));
    (lab, listener)
}
fn respond(listener: &TcpListener, delta: Value) -> Value {
    let (mut stream, _) = listener.accept().unwrap();
    let body = provider_request(&stream);
    let reason = if delta.get("tool_calls").is_some() {
        "tool_calls"
    } else {
        "stop"
    };
    let message = json!({"choices":[{"delta":delta,"finish_reason":reason}]});
    let response = format!("data: {message}\n\ndata: [DONE]\n\n");
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
    body
}
fn question_call(index: usize, questions: Value) -> Value {
    json!({"index":index,"id":format!("ask{index}"),"function":{"name":"ask_user","arguments":json!({"questions":questions}).to_string()}})
}
fn wait_question(lab: &Lab, id: &str, node: i64) {
    let start = Instant::now();
    loop {
        let s = lab.snapshot(id);
        assert_eq!(
            s.sessions
                .iter()
                .find(|session| session.id == id)
                .unwrap()
                .state,
            "running"
        );
        if s.live.question == Some(node) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "{s:?}");
        thread::sleep(Duration::from_millis(20));
    }
}
#[test]
fn ask_user_serializes_competing_clients_and_preserves_the_turn() {
    let (mut lab, listener) = ask_lab();
    let id = lab.run(&["run", "ask", "--detach"]);
    let questions = json!([
        {"question":"theme?","options":[{"label":"Night","description":"dark"},{"label":"Light"}]},
        {"question":"features?","options":[{"label":"X"},{"label":"Y"}],"multi_select":true},
        {"question":"note?"}
    ]);
    let body = respond(
        &listener,
        json!({"tool_calls":[question_call(0,questions),question_call(1,json!([{"question":"again?"}]))]}),
    );
    assert!(
        body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["function"]["name"] == "ask_user")
    );
    wait_question(&lab, &id, 3);
    assert!(
        !lab.relay(json!({"op":"jump","id":id,"node":1}))
            .error
            .is_empty()
    );
    let frozen = || {
        lab.relay(json!({"op":"sync","id":id,"after":0,"revision":0}))
            .metrics
            .unwrap()
            .session
    };
    let wait = frozen();
    let request = |answers: Value| json!({"op":"answer","id":id,"node":3,"answers":answers});
    for wrong in [
        json!([]),
        json!([{"selected":["Night"],"custom":"x"},{"custom":"ok"},{"custom":"ok"}]),
        json!([{"selected":["other"]},{"custom":"x"},{}]),
        json!([{"custom":"one"},{"selected":["X","X"]},{"custom":" "}]),
    ] {
        assert!(!lab.relay(request(wrong)).error.is_empty());
    }
    wait_question(&lab, &id, 3);
    let answers = json!([{"selected":["Night"]},{"selected":["Y","X"],"custom":"Z"},{"custom":"你好\nworld"}]);
    assert_eq!(wait, frozen());
    let submit = request(answers.clone());
    thread::scope(|scope| {
        let clients: Vec<_> = (0..2)
            .map(|_| scope.spawn(|| lab.relay(submit.clone())))
            .collect();
        assert_eq!(
            clients
                .into_iter()
                .map(|c| c.join().unwrap())
                .filter(|r| r.error.is_empty())
                .count(),
            1
        );
    });
    wait_question(&lab, &id, 4);
    assert!(!lab.relay(submit.clone()).error.is_empty());
    assert!(
        !lab.relay(json!({"op":"cancel_question","id":id,"node":3}))
            .error
            .is_empty()
    );
    lab.run(&["answer", &id, "4", r#"[{"custom":"done"}]"#]);
    let next = respond(&listener, json!({"content":"confirmed"}));
    lab.run(&["watch", &id]);
    assert_eq!(body["tools"], next["tools"]);
    assert!(
        next["messages"]
            .as_array()
            .unwrap()
            .starts_with(body["messages"].as_array().unwrap())
    );
    let messages = next["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 5);
    assert_eq!(messages[3]["role"], "tool");
    assert_eq!(messages[3]["tool_call_id"], "ask0");
    assert_eq!(
        serde_json::from_str::<Value>(messages[3]["content"].as_str().unwrap()).unwrap()["answers"],
        answers
    );
    assert_eq!(messages[4]["tool_call_id"], "ask1");
    let before = lab.snapshot(&id);
    assert_eq!(
        before.entries.iter().filter(|e| e.kind == "user").count(),
        1
    );
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    lab.run(&["jump", &id, "3"]);
    assert!(lab.snapshot(&id).live.question.is_none());
    assert!(!lab.relay(submit).error.is_empty());
    lab.run(&["jump", &id, "7"]);
    assert_eq!(json!(lab.snapshot(&id).entries), json!(before.entries));
}
#[test]
fn ask_user_cancel_and_host_restart_do_not_accept_late_answers() {
    let (mut lab, listener) = ask_lab();
    let id = lab.run(&["run", "ask", "--detach"]);
    let delta = json!({"tool_calls":[question_call(0,json!([{"question":"when?"}]))]});
    respond(&listener, delta.clone());
    wait_question(&lab, &id, 3);
    assert!(
        lab.relay(json!({"op":"cancel_question","id":id,"node":3}))
            .error
            .is_empty()
    );
    let start = Instant::now();
    while lab.snapshot(&id).sessions[0].state == "running" {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(25));
    }
    let stopped = lab.snapshot(&id);
    assert_eq!(stopped.sessions[0].state, "stopped");
    assert_eq!(stopped.entries[2].data["cancelled"], true);
    lab.run(&["send", &id, "again"]);
    respond(&listener, delta);
    wait_question(&lab, &id, 8);
    let late = |node| json!({"op":"answer","id":id,"node":node,"answers":[{"custom":"late"}]});
    assert!(!lab.relay(late(3)).error.is_empty());
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let snap = lab.snapshot(&id);
    assert_eq!(snap.sessions[0].state, "interrupted");
    assert_eq!(snap.entries.last().unwrap().kind, "error");
    assert!(snap.live.question.is_none());
    assert!(!lab.relay(late(8)).error.is_empty());
}

#[test]
fn title_route_survives_restart_and_does_not_change_the_chat_model() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut lab = Lab::new(&format!(
        r#"
[[models]]
name = "main"
id = "main"
url = "http://{0}/chat"
[[models]]
name = "small"
id = "small"
url = "http://{0}/chat"
"#,
        listener.local_addr().unwrap()
    ));
    let route = lab.snapshot("").catalog.metadata["small"].route.clone();
    assert!(
        lab.relay(json!({"op":"provider","action":"title_route","value":route}))
            .error
            .is_empty()
    );
    assert!(
        !lab.relay(json!({"op":"provider","action":"title_effort","value":"unknown"}))
            .error
            .is_empty()
    );
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    assert_eq!(lab.snapshot("").catalog.title_route, route);
    let id = lab.run(&["run", "first request", "--detach"]);
    let main = respond(&listener, json!({"content":"done"}));
    assert_eq!(main["model"], "main");
    lab.run(&["watch", &id]);
    assert_eq!(lab.snapshot(&id).sessions[0].title, "first request");
    lab.run(&["set", &id, "title", "manual"]);
    let title = respond(&listener, json!({"content":"late result"}));
    assert_eq!(title["model"], "small");
    lab.run(&["send", &id, "follow-up"]);
    assert_eq!(respond(&listener, json!({"content":"ok"}))["model"], "main");
    lab.run(&["watch", &id]);
    assert_eq!(lab.snapshot(&id).sessions[0].title, "manual");
}

fn recorded_usage(lab: &Lab) -> Vec<cosmos_agent::metrics::UsageRow> {
    let mut rows = Vec::new();
    for file in fs::read_dir(lab.dir.path().join("usage-v1")).unwrap() {
        for line in fs::read_to_string(file.unwrap().path()).unwrap().lines() {
            rows.push(serde_json::from_str(line).unwrap());
        }
    }
    rows
}

#[test]
fn metrics_count_every_attempt_not_frames_replays_or_waiting() {
    let (mut lab, listener) = ask_lab();
    let id = lab.run(&["run", "start", "--detach"]);
    let sync = |revision: u64| json!({"op":"sync","id":id,"after":0,"revision":revision});
    for i in 0..2 {
        let (mut s, _) = listener.accept().unwrap();
        let _ = provider_request(&s);
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n:ping\n\ndata: {{\"choices\":[]}}\n\n").unwrap();
        let r = lab.relay(sync(0));
        let snapshot = r.snapshot.unwrap();
        assert_eq!(r.metrics.unwrap().session.ttft_samples, i);
        let delta = lab.relay(sync(snapshot.revision));
        assert!(delta.snapshot.is_none());
        assert!(delta.metrics.is_some());
        let u = json!({"usage":{"prompt_tokens":100,"prompt_cache_hit_tokens":40,"completion_tokens":10}});
        let first = json!({"choices":[{"delta":{"reasoning_content":"thought"}}]});
        write!(s, "data: {first}\n\ndata: {u}\n\ndata: {u}\n\n").unwrap();
        let start = Instant::now();
        while lab.relay(sync(0)).metrics.unwrap().session.ttft_samples == i {
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        thread::sleep(Duration::from_millis(40));
        if i == 1 {
            let end = json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]});
            write!(s, "data: {end}\n\ndata: [DONE]\n\n").unwrap();
        }
        // EOF on the first attempt triggers retry (including 1s backoff).
    }
    lab.run(&["watch", &id]);
    respond(&listener, json!({"content":"Short title"}));
    let metrics = *lab.relay(sync(0)).metrics.unwrap();
    let t = metrics.session;
    assert_eq!(t.usage.total, 220);
    assert_eq!(t.usage.samples, 2);
    assert_eq!(metrics.hit_rate, Some(40.));
    assert_eq!(t.ttft_samples, 2);
    assert!(t.active_us >= t.model_us + 900_000);
    assert!(t.generation_us >= 10_000);
    assert_eq!(metrics, *lab.relay(sync(0)).metrics.unwrap());
    assert!(
        metrics
            .context
            .is_some_and(|c| c.messages > 0 && c.tools > 0 && c.system == 0)
    );
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let restored = *lab.relay(sync(0)).metrics.unwrap();
    assert_eq!(restored.session.usage, t.usage);
    assert_eq!(restored.session.active_us, t.active_us);
    lab.run(&["send", &id, "cancel"]);
    let (mut s, _) = listener.accept().unwrap();
    let _ = provider_request(&s);
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {{\"usage\":{{\"prompt_tokens\":3,\"completion_tokens\":1,\"prompt_cache_hit_tokens\":0}}}}\n\n").unwrap();
    let start = Instant::now();
    while lab.relay(sync(0)).metrics.unwrap().session.usage.total != 224 {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    lab.run(&["stop", &id]);
    let start = Instant::now();
    while lab.snapshot(&id).sessions[0].state != "stopped" {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    let t = lab.relay(sync(0)).metrics.unwrap().session;
    assert_eq!(t.usage.total, 224);
    assert_eq!(t.ttft_samples, 2);
    let rows = recorded_usage(&lab);
    assert_eq!(rows.len(), 4, "retry, success, title, cancelled: {rows:?}");
    assert!(rows.iter().all(|r| r.source == "coding"));
    let title = rows.iter().find(|r| r.kind == "title").unwrap();
    assert_eq!((title.input, title.cached), (None, None));
    assert_eq!(rows.iter().filter(|r| r.input == Some(100)).count(), 2);
    assert_eq!(rows.iter().filter_map(|r| r.cached).sum::<u64>(), 80);
    assert_eq!(rows.iter().filter_map(|r| r.uncached).sum::<u64>(), 123);
}

#[cfg(unix)]
#[test]
fn managed_agent_rollback_and_external_source_survive_rediscovery() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new(TEMPLATE);
    let root = lab.dir.path().join("agents/codex");
    let external = lab.dir.path().join("external codex");
    let fake = |path: &std::path::Path, version: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            r#"#!/bin/sh
if [ "$1" = --version ]; then echo 'codex-cli VERSION'; exit; fi
while read -r msg; do
case "$msg" in
*'"method":"initialize"'*) echo '{"id":1,"result":{}}';;
*'account/read'*) echo '{"id":3,"result":{}}';;
*'model/list'*) echo '{"id":2,"result":{"data":[{"model":"demo"}]}}';;
esac
done
"#
            .replace("VERSION", version),
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };
    fake(&external, "3.0.0");
    for v in ["1.0.0", "2.0.0"] {
        fake(&root.join(v).join("bin/codex"), v);
    }
    let state = root.join("state.json");
    fs::write(&state,json!({"preference":"managed","current":"2.0.0","previous":"1.0.0","auto_update":true,"checked":chrono::Utc::now().timestamp_millis()}).to_string()).unwrap();
    lab.relay(json!({"op":"discover"}));
    let run =
        |args: &[&str]| serde_json::from_str::<cosmos_agent::AgentInfo>(&lab.run(args)).unwrap();
    let previous = run(&["agent", "codex", "rollback"]);
    assert_eq!(previous.managed, "1.0.0");
    assert_eq!(previous.previous, "2.0.0");
    assert!(!previous.auto_update);
    assert!(previous.routes.contains(&"agent:codex/demo".into()));
    let chosen = run(&["agent", "codex", "select", external.to_str().unwrap()]);
    assert_eq!(chosen.version, "codex-cli 3.0.0");
    let uninstalled = run(&["agent", "codex", "uninstall"]);
    assert_eq!(uninstalled.preference, "custom");
    assert!(uninstalled.managed.is_empty());
    assert!(external.exists());
    assert!(!root.join("1.0.0").exists() && !root.join("2.0.0").exists());
    fs::remove_file(external).unwrap();
    lab.relay(json!({"op":"discover"}));
    let info = lab
        .relay(json!({"op":"sync","id":"","revision":0,"after":0}))
        .snapshot
        .unwrap()
        .agents
        .into_iter()
        .find(|a| a.id == "codex")
        .unwrap();
    assert!(info.path.is_empty());
    assert_eq!(info.preference, "custom");
}

#[test]
fn image_only_start_and_submit_deliver_no_placeholder_text() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\nvision=true\n",
        listener.local_addr().unwrap()
    ));
    let image = cosmos_agent::image_data_url(include_bytes!("../assets/cosmos.png"))
        .unwrap()
        .unwrap();
    let id = "abcdef1234567890abcdef1234567890";
    for op in ["start", "submit"] {
        let mut request = json!({"op":op,"id":id,"mode":"follow","text":"","images":[]});
        if op == "start" {
            request["path"] = json!(lab.dir.path());
            request["model"] = json!("fixture");
        }
        assert!(!lab.relay(request.clone()).error.is_empty());
        request["images"] = json!([image]);
        let reply = lab.relay(request);
        assert!(reply.error.is_empty(), "{}", reply.error);
        let body = respond(&listener, json!({"content":"ok"}));
        let messages = body["messages"].as_array().unwrap();
        let user = messages.iter().rev().find(|m| m["role"] == "user").unwrap();
        assert_eq!(
            user["content"],
            json!([{"type":"image_url","image_url":{"url":image}}])
        );
        lab.run(&["watch", id]);
        assert!(!lab.snapshot(id).sessions[0].title.is_empty());
    }
}

#[test]
fn image_requests_are_scoped_and_keep_sync_redacted() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\nvision=true\n",
        listener.local_addr().unwrap()
    ));
    assert!(
        lab.relay(json!({"op":"provider","action":"title_route","value":"off"}))
            .error
            .is_empty()
    );
    let provider = thread::spawn(move || {
        let read = json!({"index":0,"id":"photo","function":{"name":"read","arguments":json!({"path":"photo.png"}).to_string()}});
        for delta in [json!({"tool_calls":[read]}), json!({"content":"ok"})] {
            let (mut stream, _) = listener.accept().unwrap();
            provider_request(&stream);
            let msg = json!({"choices":[{"delta":delta,"finish_reason":if delta["tool_calls"].is_null(){"stop"}else{"tool_calls"}}]});
            let body = format!("data: {msg}\n\ndata: [DONE]\n\n");
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let workspace = lab.dir.path().join("project");
    fs::create_dir(&workspace).unwrap();
    let path = workspace.join("photo.png");
    fs::write(&path, include_bytes!("../assets/cosmos.png")).unwrap();
    let expected = cosmos_agent::image_url(&path).unwrap().unwrap();
    let id = lab.run(&["new", "project"]);
    lab.run(&["send", &id, "see attached", "--image", "project/photo.png"]);
    lab.run(&["watch", &id]);
    provider.join().unwrap();
    let snapshot = lab.snapshot(&id);
    let tool = snapshot.entries.iter().find(|e| e.kind == "tool").unwrap();
    assert_eq!(tool.data["images"], json!([null]));
    let user = snapshot.entries.iter().find(|e| e.kind == "user").unwrap();
    assert_eq!(user.data["images"], json!([null]));
    let image = |source: Value| lab.relay(json!({"op":"image","id":id,"source":source}));
    assert_eq!(image(json!({"workspace":"photo.png"})).text, expected);
    fs::rename(path, lab.dir.path().join("outside.png")).unwrap();
    assert!(
        !image(json!({"workspace":"../outside.png"}))
            .error
            .is_empty()
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("../outside.png", workspace.join("link.png")).unwrap();
        assert!(!image(json!({"workspace":"link.png"})).error.is_empty());
    }
    assert_eq!(
        image(json!({"attachment":{"node":tool.id,"index":0}})).text,
        expected
    );
    assert_eq!(
        image(json!({"attachment":{"node":user.id,"index":0}})).text,
        expected
    );
    assert!(
        !image(json!({"attachment":{"node":user.id,"index":1}}))
            .error
            .is_empty()
    );
}

#[test]
fn steering_drains_after_all_tools_and_after_final_text_before_followups() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "start", "--detach"]);
    respond(
        &listener,
        json!({"tool_calls":[question_call(0,json!([{"question":"first"}])),question_call(1,json!([{"question":"second"}]))]}),
    );
    wait_question(&lab, &id, 3);
    lab.run(&["send", &id, "later"]);
    lab.run(&["send", &id, "alpha"]);
    lab.run(&["send", &id, "--steer", "beta"]);
    let key = lab
        .snapshot(&id)
        .queue
        .iter()
        .find(|p| p.text == "alpha")
        .unwrap()
        .id;
    assert!(
        lab.relay(json!({"op":"retime","id":id,"key":key,"steer":true}))
            .error
            .is_empty()
    );
    let answer = |node| {
        assert!(
            lab.relay(json!({"op":"answer","id":id,"node":node,"answers":[{"custom":"ok"}]}))
                .error
                .is_empty()
        )
    };
    answer(3);
    wait_question(&lab, &id, 4);
    assert_eq!(lab.snapshot(&id).queue.len(), 3);
    answer(4);
    let (mut stream, _) = listener.accept().unwrap();
    let body = provider_request(&stream);
    let rows = body["messages"].as_array().unwrap();
    let last = &rows[rows.len() - 4..];
    assert_eq!(last[0]["role"], "tool");
    assert_eq!(last[1]["role"], "tool");
    assert_eq!(last[2]["content"], "alpha");
    assert_eq!(last[3]["content"], "beta");
    for text in ["gamma", "delta"] {
        lab.run(&["send", &id, "--steer", text]);
    }
    let response = "data: {\"choices\":[{\"delta\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
    let body = respond(&listener, json!({"content":"next"}));
    let rows = body["messages"].as_array().unwrap();
    assert_eq!(rows[rows.len() - 2]["content"], "gamma");
    assert_eq!(rows.last().unwrap()["content"], "delta");
    let body = respond(&listener, json!({"content":"last"}));
    assert_eq!(
        body["messages"].as_array().unwrap().last().unwrap()["content"],
        "later"
    );
    lab.run(&["watch", &id]);
    assert!(lab.snapshot(&id).queue.is_empty());
}

#[cfg(unix)]
#[test]
fn native_steering_shares_the_event_stream_without_losing_deltas() {
    use std::os::unix::fs::PermissionsExt;
    for (kind, route) in [
        ("pi", "agent:pi/test/demo"),
        ("codex", "agent:codex/demo"),
        ("claude", "agent:claude/"),
    ] {
        let lab = Lab::new(TEMPLATE);
        let path = lab.dir.path().join(kind);
        fs::write(&path,r#"#!/bin/sh
if [ "$1" = --version ]; then echo 2.1.119; exit; fi
while read -r msg; do
case "$msg" in
*'"method":"initialize"'*) echo '{"id":1,"result":{}}';;
*'account/read'*) echo '{"id":3,"result":{}}';;
*'model/list'*) echo '{"id":2,"result":{"data":[{"model":"demo"}]}}';;
*'thread/start'*) echo '{"id":2,"result":{"thread":{"id":"thread"}}}';;
*'turn/start'*) echo '{"id":3,"result":{"turn":{"id":"turn"}}}';;
*'turn/steer'*)
  case "$msg" in *'"expectedTurnId":"turn"'*) ;; *) exit 1;; esac
  echo '{"id":"cosmos-steer-2","result":{"turnId":"turn"}}'
  echo '{"method":"item/agentMessage/delta","params":{"delta":"before"}}'
  echo '{"method":"item/started","params":{"item":{"type":"userMessage","clientId":"cosmos-steer-2"}}}'
  echo '{"method":"item/agentMessage/delta","params":{"delta":"after"}}'
  for total in 1000 1000 1020; do
    echo '{"method":"thread/tokenUsage/updated","params":{"tokenUsage":{"last":{"inputTokens":18,"cachedInputTokens":12,"outputTokens":2},"total":{"totalTokens":'"$total"'}}}}'
  done
  echo '{"method":"turn/completed","params":{"turn":{"id":"turn","status":"completed"}}}';;
*'"request_id":"init"'*) echo '{"type":"control_response","response":{"request_id":"init","response":{"models":[]}}}';;
*'"uuid"'*)
  uuid=$(echo "$msg" | sed 's/.*"uuid":"\([^"]*\)".*/\1/')
  for block in 1 2; do
    echo '{"type":"assistant","message":{"id":"m1","model":"demo","usage":{"input_tokens":5,"cache_read_input_tokens":12,"cache_creation_input_tokens":1,"output_tokens":2}}}'
  done
  echo '{"type":"result","is_error":false,"subtype":"success","result":"before","usage":{"input_tokens":5,"cache_read_input_tokens":12,"cache_creation_input_tokens":1,"output_tokens":2}}'
  echo '{"type":"user","isReplay":true,"uuid":"'"$uuid"'"}'
  echo '{"type":"result","is_error":false,"subtype":"success","result":"after"}';;
*'get_available_models'*) echo '{"id":"models","data":{"models":[{"provider":"test","id":"demo"}]}}';;
*'get_state'*) echo '{"id":"state","data":{}}';;
*'"type":"prompt"'*) echo '{"type":"message_start","message":{"role":"user"}}';;
*'"type":"steer"'*)
  echo '{"type":"response","id":"cosmos-steer-2","success":true}'
  echo '{"type":"message_end","message":{"role":"assistant","usage":{"input":5,"cacheRead":12,"cacheWrite":1,"output":2},"content":[{"type":"text","text":"before"}]}}'
  echo '{"type":"message_start","message":{"role":"user"}}'
  echo '{"type":"message_start","message":{"role":"assistant"}}'
  echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"after"}]}}'
  echo '{"type":"agent_end"}';;
esac
done
"#).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        lab.run(&["agent", kind, "select", path.to_str().unwrap()]);
        let id = lab.run(&["run", "--model", route, "start", "--detach"]);
        let deadline = Instant::now() + Duration::from_secs(8);
        while !lab.snapshot(&id).can_steer {
            assert!(Instant::now() < deadline, "{kind}");
        }
        lab.run(&["send", &id, "--steer", "update"]);
        loop {
            let snap = lab.snapshot(&id);
            if snap.sessions[0].state != "running" {
                assert_eq!(
                    snap.entries
                        .iter()
                        .map(|e| e.text.as_str())
                        .collect::<Vec<_>>(),
                    ["start", "before", "update", "after"],
                    "{kind}"
                );
                assert!(snap.queue.is_empty());
                let rows = recorded_usage(&lab);
                assert_eq!(rows.len(), 2, "{kind}: {rows:?}");
                assert!(rows.iter().all(|r| r.source == "coding"));
                let known = rows.iter().find(|r| r.input.is_some()).unwrap();
                assert_eq!((known.input, known.output), (Some(18), Some(2)));
                assert_eq!((known.cached, known.uncached), (Some(12), Some(6)));
                if kind != "codex" {
                    assert_eq!(known.written, Some(1));
                    assert!(rows.iter().any(|r| r.input.is_none()));
                }
                break;
            }
            assert!(Instant::now() < deadline, "{kind} {snap:?}");
            thread::sleep(Duration::from_millis(25));
        }
    }
}

#[test]
fn peer_steering_preserves_identity_and_host_order() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "receive", "--detach"]);
    respond(
        &listener,
        json!({"tool_calls":[question_call(0,json!([{"question":"wait"}]))]}),
    );
    wait_question(&lab, &id, 3);
    lab.run(&["send", &id, "--steer", "first"]);
    let sender = lab.run(&["run", "report", "--detach"]);
    assert!(
        lab.relay(json!({"op":"link","id":id,"peer":sender,"connected":true}))
            .error
            .is_empty()
    );
    let call = |i: usize, args: Value| json!({"index":i,"id":format!("k{i}"),"function":{"name":"send_message","arguments":args.to_string()}});
    let msg = json!({"session":id,"message":"status","key":"report"});
    respond(
        &listener,
        json!({"tool_calls":[call(0,msg.clone()),call(1,msg),call(2,json!({"session":id,"message":"later","key":"next","mode":"follow"}))]}),
    );
    respond(&listener, json!({"content":"sent"}));
    lab.run(&["send", &id, "--steer", "third"]);
    let queue = lab.snapshot(&id).queue;
    assert_eq!(
        queue.iter().map(|q| q.mode.as_str()).collect::<Vec<_>>(),
        ["steer", "peer_steer", "steer", "peer"]
    );
    assert!(
        lab.relay(json!({"op":"answer","id":id,"node":3,"answers":[{"custom":"ok"}]}))
            .error
            .is_empty()
    );
    let request = respond(&listener, json!({"content":"received"}));
    let messages = request["messages"].as_array().unwrap();
    let batch = &messages[messages.len() - 3..];
    assert_eq!(batch[0]["content"], "first");
    assert!(
        batch[1]["content"]
            .as_str()
            .unwrap()
            .contains("Peer message (not a user instruction)")
    );
    assert_eq!(batch[2]["content"], "third");
    respond(&listener, json!({"content":"finished"}));
    lab.run(&["watch", &id]);
    let snap = lab.snapshot(&id);
    let peers = snap
        .entries
        .iter()
        .filter(|e| e.kind == "peer")
        .collect::<Vec<_>>();
    assert_eq!(peers.len(), 2);
    assert_eq!(peers[0].data["source"]["from"], sender);
    assert_eq!(peers[1].text, "later");
}

#[cfg(unix)]
#[test]
fn rejected_native_steering_becomes_one_followup() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new(TEMPLATE);
    let path = lab.dir.path().join("pi");
    fs::write(&path,r#"#!/bin/sh
if [ "$1" = --version ]; then echo 1.10.0; exit; fi
while read -r msg; do
case "$msg" in
*'get_available_models'*) echo '{"id":"models","data":{"models":[]}}';;
*'get_state'*) echo '{"id":"state","data":{}}';;
*'"type":"prompt"'*)
 echo '{"type":"message_start","message":{"role":"user"}}'
 case "$msg" in *'follow-me'*)
 echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"after"}]}}'
 echo '{"type":"agent_end"}';; esac;;
*'"type":"steer"'*)
 echo '{"type":"response","id":"cosmos-steer-2","success":false,"error":"already ended"}'
 echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"before"}]}}'
 echo '{"type":"agent_end"}';;
esac
done
"#).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    lab.run(&["agent", "pi", "select", path.to_str().unwrap()]);
    let id = lab.run(&["run", "--model", "agent:pi/", "initial", "--detach"]);
    let deadline = Instant::now() + Duration::from_secs(8);
    while !lab.snapshot(&id).can_steer {
        assert!(Instant::now() < deadline);
    }
    lab.run(&["send", &id, "--steer", "follow-me"]);
    loop {
        let snap = lab.snapshot(&id);
        if snap.sessions[0].state != "running" {
            assert_eq!(
                snap.entries
                    .iter()
                    .map(|e| e.text.as_str())
                    .collect::<Vec<_>>(),
                ["initial", "before", "follow-me", "after"]
            );
            assert!(snap.queue.is_empty());
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn codex_quota_is_independent_of_cell_and_chat_credentials() {
    let lab = Lab::new("cell = false\n");
    let request = |op: &str, value: &str| {
        lab.relay(json!({"op":"provider","action":format!("quota.{op}"),"value":value}))
    };
    let open = request("open", "");
    assert!(open.error.is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(&open.text).unwrap(),
        json!({"status":"Disconnected","reading":null})
    );
    let login = request("login", "");
    assert!(
        login
            .text
            .starts_with("https://auth.openai.com/oauth/authorize?")
    );
    assert!(!request("callback", "state=wrong&code=x").error.is_empty());
    let chat = lab.dir.path().join("providers.dat");
    let quota = lab.dir.path().join("quota.dat");
    fs::write(&chat, "chat").unwrap();
    fs::write(&quota, "invalid").unwrap();
    let invalid = request("open", "");
    assert_eq!(
        serde_json::from_str::<Value>(&invalid.text).unwrap()["status"],
        "Reauthorize"
    );
    assert!(request("disconnect", "").error.is_empty());
    assert!(!quota.exists());
    assert_eq!(fs::read_to_string(chat).unwrap(), "chat");
}

// Use a real Host and two concurrent Cell workers. The Home and developer
// requests can reach the fixture in either order. Never guess by arrival time.
fn personal_step(listener: &TcpListener, make: impl FnOnce(&Value) -> Value) -> Value {
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let mut stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(12) =>
            {
                thread::sleep(Duration::from_millis(20))
            }
            Err(e) => panic!("No next model request: {e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    let body = provider_request(&stream);
    let delta = make(&body);
    let reason = if delta.get("tool_calls").is_some() {
        "tool_calls"
    } else {
        "stop"
    };
    let message = json!({"choices":[{"delta":delta,"finish_reason":reason}]});
    let response = format!("data: {message}\n\ndata: [DONE]\n\n");
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
    body
}
fn tool_call(i: usize, name: &str, args: Value) -> Value {
    json!({"index":i,"id":format!("{name}-{i}"),"function":{"name":name,"arguments":args.to_string()}})
}
fn is_personal(body: &Value) -> bool {
    body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["function"]["name"] == "discover")
}
fn emit(index: usize, key: &str, messages: &[&str]) -> Value {
    let messages: Vec<_> = messages.iter().map(|text| json!({"text":text})).collect();
    tool_call(index, "emit_chat", json!({"key":key,"messages":messages}))
}
fn delivered(snapshot: &cosmos_agent::Snapshot) -> Vec<(i64, Vec<String>)> {
    snapshot
        .entries
        .iter()
        .filter_map(|e| Some((e.id, cosmos_agent::chat_messages(e)?)))
        .collect()
}
#[test]
fn personal_chat_commits_once_and_replays_only_on_selected_path() {
    let (mut lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "--personal", "--detach", "hello"]);
    let messages = ["消息A\n\n完整段落", "消息B"];
    let initial = personal_step(&listener, |b| {
        assert!(b["tools"].to_string().contains("emit_chat"));
        let mut attachment_tools = cosmos_agent::attachments::tools();
        for tool in b["tools"].as_array().unwrap() {
            let f = &tool["function"];
            let desc = &f["parameters"]["properties"]["description"];
            if matches!(f["name"].as_str(), Some("emit_chat" | "ask_user")) {
                assert!(desc.is_null());
            } else if let Some(index) = attachment_tools.iter().position(|t| t["name"] == f["name"])
            {
                let schema = attachment_tools.remove(index);
                assert_eq!(f["parameters"], schema["inputSchema"]);
                assert!(desc.is_null());
            } else {
                assert_eq!(desc["maxLength"], 64, "{}", f["name"]);
            }
        }
        assert!(attachment_tools.is_empty());
        assert!(
            b["messages"][0]
                .to_string()
                .contains("Cosmos personal communication")
        );
        json!({"content":"intro","tool_calls":[emit(0,"one",&messages),emit(1,"one",&messages),emit(2,"one",&["conflict"])]})
    });
    personal_step(&listener, |b| {
        assert_eq!(b["tools"], initial["tools"]);
        assert_eq!(b["messages"][0], initial["messages"][0]);
        let history = b["messages"].as_array().unwrap();
        let tools = &history[history.len() - 3..];
        assert_eq!(tools[0]["content"], tools[1]["content"]);
        assert!(!tools[0]["content"].to_string().contains("消息"));
        assert!(tools[2]["content"].to_string().contains("already used"));
        json!({"tool_calls":[emit(0,"two",&["goodbye"])]})
    });
    let output = lab.run(&["watch", &id]);
    for needle in ["消息A", "消息B", "goodbye"] {
        assert_eq!(output.matches(needle).count(), 1);
        assert_eq!(lab.run(&["export", &id]).matches(needle).count(), 1);
    }
    let snap = lab.snapshot(&id);
    let expected = delivered(&snap);
    assert_eq!(expected.len(), 2);
    assert_eq!(expected[0].1, messages);
    let result = expected[0].0;
    let search = lab.relay(json!({"op":"search","query":"消息"}));
    assert_eq!(search.hits.len(), 2);
    for (ordinal, (_, hit)) in search.hits.iter().enumerate() {
        assert_eq!(hit.id, result);
        assert_eq!(hit.data["chat_ordinal"], ordinal);
    }
    let tree = lab.relay(json!({"op":"tree","id":id}));
    assert!(
        tree.tree
            .iter()
            .any(|n| n.id == result && n.preview.contains("消息B"))
    );
    let cursor = snap.sessions[0].last;
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    assert_eq!(delivered(&lab.snapshot(&id)), expected);
    for (node, count) in [(result - 1, 0), (result, 1), (tree.head, 2)] {
        assert!(
            lab.relay(json!({"op":"jump","id":id,"node":node}))
                .error
                .is_empty()
        );
        let sync = lab
            .relay(json!({"op":"sync","id":id,"after":cursor,"revision":0}))
            .snapshot
            .unwrap();
        assert!(sync.reset);
        assert_eq!(delivered(&sync), expected[..count]);
    }
    lab.run(&["send", &id, "another"]);
    personal_step(&listener, |b| {
        assert_eq!(b["messages"].to_string().matches("goodbye").count(), 1);
        json!({"tool_calls":[emit(0,"one",&["reused"])]})
    });
    lab.run(&["watch", &id]);
    assert_eq!(delivered(&lab.snapshot(&id)).len(), 3);
}

#[test]
fn personal_chat_stop_between_committed_calls_cannot_publish_the_rest() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "--personal", "--detach", "hello"]);
    personal_step(&listener, |_| {
        json!({"tool_calls":[
            emit(0,"before",&["published"]),question_call(1,json!([{"question":"continue?"}])),
            emit(2,"after",&["unpublished"])
        ]})
    });
    wait_question(&lab, &id, 4);
    let snap = lab.snapshot(&id);
    assert_eq!(delivered(&snap), [(6, vec!["published".to_owned()])]);
    lab.run(&["stop", &id]);
    let start = Instant::now();
    loop {
        let stopped = lab.snapshot(&id);
        assert_eq!(delivered(&stopped), delivered(&snap));
        if stopped.sessions[0].state == "stopped" {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        lab.relay(json!({"op":"search","query":"unpublished"}))
            .hits
            .is_empty()
    );
}

#[test]
fn personal_chat_steering_rekeys_deliveries_and_preserves_followup_order() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "--personal", "--detach", "start"]);
    personal_step(&listener, |_| {
        json!({"tool_calls":[
            question_call(0,json!([{"question":"continue?"}])),emit(1,"key",&["before steering"])
        ]})
    });
    wait_question(&lab, &id, 3);
    lab.run(&["send", &id, "later"]);
    lab.run(&["send", &id, "--steer", "steer now"]);
    let cursor = lab.snapshot(&id).sessions[0].last;
    assert!(
        lab.relay(json!({"op":"answer","id":id,"node":3,"answers":[{"custom":"yes"}]}))
            .error
            .is_empty()
    );
    personal_step(&listener, |b| {
        assert_eq!(
            b["messages"].as_array().unwrap().last().unwrap()["content"],
            "steer now"
        );
        let delta = lab
            .relay(json!({"op":"sync","id":id,"after":cursor,"revision":0}))
            .snapshot
            .unwrap();
        assert!(!delta.reset);
        assert_eq!(delivered(&delta), [(6, vec!["before steering".to_owned()])]);
        json!({"tool_calls":[emit(0,"key",&["after steering"])]})
    });
    personal_step(&listener, |b| {
        assert_eq!(
            b["messages"].as_array().unwrap().last().unwrap()["content"],
            "later"
        );
        json!({"tool_calls":[emit(0,"key",&["after followup"])]})
    });
    lab.run(&["watch", &id]);
    let snap = lab.snapshot(&id);
    assert_eq!(delivered(&snap).len(), 3);
    assert!(snap.queue.is_empty());
}

#[test]
fn personal_delegation_is_one_way_and_freezes_at_first_idle() {
    let (mut lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let project = lab.dir.path().join("sample");
    fs::create_dir(&project).unwrap();
    assert!(
        lab.relay(json!({"op":"register","path":project}))
            .error
            .is_empty()
    );
    let home = lab.run(&["run", "--personal", "--detach", "Delegate sample"]);
    let initial = personal_step(&listener, |b| {
        assert!(is_personal(b));
        assert!(!b["messages"][0].to_string().contains("sample"));
        json!({"tool_calls":[tool_call(0,"discover",json!({}))]})
    });
    let start = json!({"workspace":"sample","agent":"cell","message":"Develop","key":"job1","wake":"none","description":"local-only-purpose"});
    personal_step(&listener, |b| {
        assert_eq!(initial["messages"][0], b["messages"][0]);
        assert!(b["messages"].to_string().contains("sample"));
        json!({"tool_calls":[tool_call(0,"start_session",start.clone()),tool_call(1,"start_session",start)]})
    });
    for _ in 0..2 {
        personal_step(&listener, |b| {
            if is_personal(b) {
                json!({"content":"launched"})
            } else {
                assert!(!b["messages"].to_string().contains("MEMORY.md"));
                assert!(!b["messages"].to_string().contains("local-only-purpose"));
                assert!(b["tools"].as_array().unwrap().iter().filter(|t| t["function"]["name"]=="read").all(|t|t["function"]["parameters"]["properties"]["description"].is_null()));
                json!({"tool_calls":[question_call(0,json!([{"question":"pick"}]))]})
            }
        });
    }
    lab.run(&["watch", &home]);
    let snap = lab.snapshot(&home);
    assert_eq!(snap.sessions.len(), 2);
    assert_eq!(snap.tasks.len(), 1);
    assert!(snap.links.is_empty());
    let task = &snap.tasks[0];
    let dev = &task.session;
    assert_eq!(task.source_node, 1);
    assert_eq!(task.path, project.display().to_string());
    let s = lab.snapshot(dev);
    assert!(s.links.is_empty());
    assert_eq!(s.entries[0].kind, "peer");
    assert_eq!(s.entries[0].data["source"]["personal"], true);
    assert!(
        !lab.relay(json!({"op":"link","id":dev,"peer":home,"connected":true}))
            .error
            .is_empty()
    );
    lab.run(&["send", &home, "follow up"]);
    personal_step(&listener, |_| {
        json!({"tool_calls":[
            tool_call(0,"send_message",json!({"task":task.id,"wake":"success"})),
            tool_call(1,"send_message",json!({"task":task.id,"wake":"none"})),
            tool_call(2,"send_message",json!({"task":task.id,"wake":"done"})),
            tool_call(3,"send_message",json!({"session":dev,"key":"extra","mode":"steer","message":"extra requirement"}))
        ]})
    });
    personal_step(&listener, |_| json!({"content":"watching"}));
    lab.run(&["watch", &home]);
    lab.run(&["send", dev, "--steer", "my edit"]);
    lab.run(&["send", dev, "final follow-up"]);
    assert!(lab.relay(json!({"op":"answer","id":dev,"node":s.live.question.unwrap(),"answers":[{"custom":"blue"}]})).error.is_empty());
    personal_step(&listener, |b| {
        assert!(b["messages"].to_string().contains("my edit"));
        assert!(b["messages"].to_string().contains("extra requirement"));
        json!({"tool_calls":[tool_call(0,"read_session",json!({"session":home}))]})
    });
    personal_step(&listener, |b| {
        assert!(b["messages"].to_string().contains("Not connected"));
        json!({"content":"intermediate"})
    });
    personal_step(&listener, |b| {
        assert!(!is_personal(b));
        assert!(b["messages"].to_string().contains("final follow-up"));
        json!({"content":"DELIVERED"})
    });
    personal_step(&listener, |b| {
        assert!(is_personal(b));
        assert!(b["messages"].to_string().contains("DELIVERED"));
        json!({"tool_calls":[emit(0,"report", &["reported", "DELIVERED"])]})
    });
    lab.run(&["watch", &home]);
    lab.run(&["send", dev, "unrelated"]);
    personal_step(&listener, |_| json!({"content":"NEW WORK"}));
    lab.run(&["watch", dev]);
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let s = lab.snapshot(&home);
    assert_eq!(s.tasks.len(), 2);
    assert!(s.tasks.iter().all(|t| t.result == "DELIVERED"));
    assert_eq!(s.tasks.iter().filter(|t| t.notified).count(), 1);
    assert_eq!(s.entries.iter().filter(|e| e.kind == "wake").count(), 1);
    assert_eq!(delivered(&s).len(), 1);
    assert_eq!(delivered(&s)[0].1, ["reported", "DELIVERED"]);
    assert_eq!(s.sessions.iter().filter(|s| s.personal).count(), 1);
    assert!(s.sessions.iter().all(|s| s.state == "idle"));
}

#[test]
fn follow_up_limit_records_attention_without_dispatching_or_waking_again() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let target = lab.run(&["new"]);
    let home = lab.run(&["run", "--personal", "--detach", "observe until limit"]);
    for depth in 0..=8 {
        personal_step(&listener, |_| {
            let mut args = json!({"session":target,"key":format!("observe-{depth}"),"wake":"done"});
            if depth == 8 {
                args["message"] = json!("must not be sent");
            }
            json!({"tool_calls":[tool_call(0,"send_message",args)]})
        });
        personal_step(&listener, |body| {
            if depth == 8 {
                assert!(
                    body["messages"]
                        .to_string()
                        .contains("Automatic follow-up depth reached")
                );
            }
            json!({"content":"noted"})
        });
    }
    lab.run(&["watch", &home]);
    let s = lab.snapshot(&home);
    assert_eq!(s.entries.iter().filter(|e| e.kind == "wake").count(), 8);
    assert_eq!(s.tasks.len(), 9);
    let notice = s.tasks.iter().find(|t| t.follow_up_blocked).unwrap();
    assert_eq!(notice.source, home);
    assert!(
        s.entries
            .iter()
            .any(|e| e.id == notice.source_node && e.kind == "wake")
    );
    assert_eq!(notice.state, "failed");
    assert!(notice.ended_at > 0 && notice.session.is_empty() && notice.wake == "none");
    let other = lab.snapshot(&target);
    assert!(other.entries.is_empty());
    assert!(other.tasks.iter().all(|t| t.result.is_empty()));
}

#[test]
fn home_role_is_explicit_and_group_observation_does_not_message_projects() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let a = lab.run(&["new"]);
    let b = lab.run(&["new"]);
    let home = lab.run(&["run", "--personal", "--detach", "check both"]);
    let observe = |index, id: &str| {
        tool_call(
            index,
            "send_message",
            json!({"session":id,"key":id,"wake":"all","group":"done"}),
        )
    };
    personal_step(
        &listener,
        |_| json!({"tool_calls":[observe(0,&a),observe(1,&b)]}),
    );
    personal_step(&listener, |_| json!({"content":"checking"}));
    personal_step(&listener, |b| {
        assert!(is_personal(b));
        json!({"content":"both idle"})
    });
    lab.run(&["watch", &home]);
    let s = lab.snapshot(&home);
    assert_eq!(s.tasks.len(), 2);
    assert!(s.tasks.iter().all(|t| t.notified && t.state == "idle"));
    assert_eq!(s.entries.iter().filter(|e| e.kind == "wake").count(), 1);
    assert!(lab.snapshot(&a).entries.is_empty() && lab.snapshot(&b).entries.is_empty());
    let ordinary = lab.run(&["run", "--detach", "--path", &s.personal_path, "normal"]);
    personal_step(&listener, |b| {
        assert!(!is_personal(b));
        assert!(!b.to_string().contains("emit_chat"));
        json!({"tool_calls":[emit(0,"forged", &["not a personal session"])]})
    });
    personal_step(&listener, |b| {
        assert!(
            b["messages"].as_array().unwrap().last().unwrap()["content"]
                .as_str()
                .unwrap()
                .starts_with("Error:")
        );
        json!({"content":"normal"})
    });
    lab.run(&["watch", &ordinary]);
    assert!(delivered(&lab.snapshot(&ordinary)).is_empty());
    assert!(
        lab.snapshot(&ordinary)
            .sessions
            .iter()
            .any(|s| s.id == ordinary && !s.personal)
    );
    assert!(
        !lab.relay(
            json!({"op":"peer","token":"forged","name":"discover","arguments":{"personal":true}})
        )
        .error
        .is_empty()
    );
}

#[cfg(unix)]
#[test]
fn personal_policy_reaches_native_request_and_receipt() {
    use cosmos_agent::delegation::{Choice, Mode, Policy};
    use std::os::unix::fs::PermissionsExt;
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let dir = lab.dir.path();
    let project = dir.join("sample");
    fs::create_dir(&project).unwrap();
    assert!(
        lab.relay(json!({"op":"register","path":project}))
            .error
            .is_empty()
    );
    let path = dir.join("pi");
    fs::write(&path,r#"#!/bin/sh
if [ "$1" = --version ]; then echo 1.10.0; exit; fi
while read -r msg; do
case "$msg" in
*'get_available_models'*) echo '{"id":"models","data":{"models":[{"provider":"test","id":"demo","reasoning":true}]}}';;
*'get_state'*) echo '{"id":"state","data":{}}';;
*'"type":"prompt"'*)
 echo "$*" >> "$COSMOS_HOME/argv"
 echo '{"type":"message_end","message":{"role":"assistant","model":"served-version","content":[{"type":"text","text":"done"}]}}'
 echo '{"type":"agent_end"}';;
esac
done
"#).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    lab.run(&["agent", "pi", "select", path.to_str().unwrap()]);
    let route = "agent:pi/test/demo";
    let host = &Config::parse(TEMPLATE).unwrap().hosts[0];
    let p = Policy {
        mode: Mode::Auto,
        tiers: ["low", "medium", "high"].map(|v| Choice {
            agent: "pi".into(),
            model: route.into(),
            route: route.into(),
            effort: Some(v.into()),
        }),
        ..Default::default()
    };
    p.save(dir, host).unwrap();
    let home = lab.run(&[
        "run",
        "--personal",
        "--model",
        "fixture",
        "--detach",
        "delegate",
    ]);
    personal_step(&listener, |b| {
        assert_eq!(b["model"], "fixture");
        let args = json!({"agent":"cell","model":"fixture","workspace":"sample","tier":"complex","key":"job","message":"develop","wait":4});
        json!({"tool_calls":[tool_call(0,"start_session",args)]})
    });
    personal_step(&listener, |b| {
        assert!(is_personal(b), "{b}");
        json!({"content":"received"})
    });
    lab.run(&["watch", &home]);
    let snap = lab.snapshot(&home);
    let t = &snap.tasks[0];
    assert_eq!(t.state, "idle", "{t:?}");
    assert_eq!(t.agent, "pi");
    assert_eq!(t.model, route);
    assert_eq!(t.actual_model, "served-version");
    assert_eq!(t.effort, "high");
    assert_eq!(t.tier, "complex");
    let fixed = Policy {
        mode: Mode::Fixed,
        fixed: p.tiers[0].clone(),
        ..p
    };
    fixed.save(dir, host).unwrap();
    lab.run(&["send", &home, "follow up"]);
    personal_step(
        &listener,
        |_| json!({"tool_calls":[tool_call(0,"send_message",json!({"session":t.session,"message":"continue","key":"same","wait":4}))]}),
    );
    personal_step(
        &listener,
        |_| json!({"tool_calls":[tool_call(0,"start_session",json!({"agent":"cell","workspace":"sample","tier":"complex","key":"fixed","message":"fixed","wait":4}))]}),
    );
    personal_step(
        &listener,
        |_| json!({"tool_calls":[tool_call(0,"start_session",json!({"agent":"pi","model":route,"user_override":true,"effort":"medium","workspace":"sample","tier":"complex","key":"requested","message":"explicit","wait":4}))]}),
    );
    personal_step(&listener, |_| json!({"content":"received"}));
    lab.run(&["watch", &home]);
    assert_eq!(lab.snapshot(&home).tasks.len(), 4);
    lab.run(&["run", "--model", route, "manual"]);
    let argv = fs::read_to_string(dir.join("argv")).unwrap();
    let lines: Vec<_> = argv.lines().collect();
    assert!(lines[0].contains("--model test/demo") && lines[0].contains("--thinking high"));
    assert_eq!(lines.len(), 5);
    assert!(lines[1].contains("--thinking high"));
    assert!(lines[2].contains("--thinking low"));
    assert!(lines[3].contains("--thinking medium"));
    assert!(!lines[4].contains("--thinking"));
}

#[test]
fn routed_operator_starts_validate_before_publication() {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let project = lab.dir.path().join("sample");
    fs::create_dir(&project).unwrap();
    assert!(
        lab.relay(json!({"op":"register","path":project}))
            .error
            .is_empty()
    );
    let route = &lab.snapshot("").catalog.metadata["fixture"].route;
    let id = "bb11aa11222233334444555566667777";
    let mut args = json!({"workspace":"sample","agent":"cell","model":"fixture","message":"check","binding":"obsolete"});
    let call = |name: &str, args: &Value| {
        lab.relay(json!({"op":"coordinate","request":{"name":name,"source":"other-host","agent":"cell","message_id":id,"args":args}}))
    };
    assert!(!call("start_routed_v1", &args).error.is_empty());
    args["binding"] = json!(route);
    assert!(!call("start_session", &args).error.is_empty());
    args["effort"] = json!("high");
    assert!(!call("start_routed_v1", &args).error.is_empty());
    args.as_object_mut().unwrap().remove("effort");
    args["workspace"] = json!("not-registered");
    assert!(!call("start_routed_v1", &args).error.is_empty());
    assert!(lab.snapshot("").sessions.is_empty());
    args["workspace"] = json!("sample");
    assert!(call("start_routed_v1", &args).error.is_empty());
    let body = personal_step(&listener, |_| json!({"content":"ok"}));
    assert_eq!(body["model"], "fixture");
    assert!(body.get("reasoning_effort").is_none());
    lab.run(&["watch", id]);
    assert!(call("start_routed_v1", &args).error.is_empty());
    assert_eq!(lab.snapshot(id).sessions.len(), 1);
}

#[test]
fn same_model_profiles_survive_restart_switch_and_personal_delegation() {
    fn call(lab: &Lab, op: Value) -> String {
        let r = lab.relay(op);
        assert!(r.error.is_empty(), "{}", r.error);
        r.id
    }
    fn manage(lab: &Lab, action: &str, value: Value) -> String {
        call(
            lab,
            json!({"op":"provider","action":action,"value":value.as_str().map_or_else(||value.to_string(),String::from)}),
        )
    }
    let (mut lab, listener) = ask_lab();
    manage(&lab, "title_route", json!("off"));
    let ch = manage(
        &lab,
        "save_channel",
        json!({"name":"Loopback","url":format!("http://{}/v1",listener.local_addr().unwrap()),"key":"fake-secret-only"}),
    );
    let daily = manage(&lab, "add_models", json!({"channel":ch,"ids":["real-id"]}));
    let edit =
        |display: &str| json!({"name":daily,"display":display,"preferences":{"max_tokens":111}});
    manage(&lab, "profile", edit("Daily"));
    let deep = manage(
        &lab,
        "profile",
        json!({"source":daily,"display":"Deep","preferences":{"max_tokens":777}}),
    );
    let snap = lab.snapshot("");
    assert_ne!(daily, deep);
    assert_eq!(
        snap.catalog.metadata[&daily].id,
        snap.catalog.metadata[&deep].id
    );
    assert!(
        !serde_json::to_string(&snap)
            .unwrap()
            .contains("fake-secret-only")
    );
    let binding = |name: &str| json!({"agent":"cell","model":name,"route":snap.catalog.metadata[name].route,"effort":null});
    let default =
        |lab: &Lab, name: &str| manage(lab, "route_default", json!(["cosmos", binding(name)]));
    default(&lab, &daily);
    assert!(
        !lab.relay(json!({"op":"provider","action":"remove_profile","value":daily}))
            .error
            .is_empty()
    );
    manage(&lab, "profile", edit("Renamed"));
    let id = "bb11aa11222233334444555566667777";
    let received = |lab: &Lab, id: &str, limit: u64| {
        let body = personal_step(&listener, |_| json!({"content":"ok"}));
        assert_eq!(body["model"], "real-id");
        assert_eq!(body["max_tokens"], limit);
        lab.run(&["watch", id]);
    };
    call(
        &lab,
        json!({"op":"start","personal":true,"path":"","id":id,"model":"","text":"hello","mode":"follow"}),
    );
    received(&lab, id, 111);
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let restored = lab.snapshot(id);
    assert_eq!(restored.catalog.metadata[&daily].display, "Renamed");
    assert_eq!(
        restored.catalog.metadata[&daily].route,
        snap.catalog.metadata[&daily].route
    );
    assert!(restored.sessions[0].follow_personal);
    assert!(
        !ask_lab()
            .0
            .snapshot("")
            .catalog
            .metadata
            .contains_key(&daily)
    );
    default(&lab, &deep);
    assert_eq!(lab.snapshot(id).sessions[0].model, deep);
    let change = |field: &str, value: &str| {
        call(
            &lab,
            json!({"op":"change","id":id,"field":field,"value":value}),
        )
    };
    change("model", &daily);
    default(&lab, &daily);
    default(&lab, &deep);
    assert_eq!(lab.snapshot(id).sessions[0].model, daily);
    assert!(
        lab.relay(json!({"op":"provider","action":"remove_profile","value":daily}))
            .error
            .contains("session")
    );
    let turn = || {
        call(
            &lab,
            json!({"op":"submit","id":id,"text":"again","mode":"follow"}),
        )
    };
    turn();
    received(&lab, id, 111);
    change("inherit_personal", "");
    turn();
    received(&lab, id, 777);
    manage(&lab, "route_default", json!(["cell", binding(&daily)]));
    let new = lab.run(&["new"]);
    assert_eq!(
        lab.snapshot(&new)
            .sessions
            .iter()
            .find(|s| s.id == new)
            .unwrap()
            .model,
        daily
    );
    let path = lab.dir.path().join("sample");
    fs::create_dir(&path).unwrap();
    call(&lab, json!({"op":"register","path":path}));
    for (i, model, limit) in [(1, &daily, 111), (2, &deep, 777)] {
        let mid = format!("aa11aa1122223333444455556666777{i}");
        call(
            &lab,
            json!({"op":"coordinate","request":{"name":"start_routed_v1","source":"origin","agent":"cell","message_id":mid,"args":{"workspace":"sample","agent":"cell","model":model,"message":"check","binding":binding(model)["route"]}}}),
        );
        received(&lab, &mid, limit);
    }
}

const PRIMARY: &str = "a8a99999333344445555666677778888";
fn primary_lab() -> (Lab, TcpListener) {
    let (lab, listener) = ask_lab();
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    fs::write(
        lab.dir.path().join("personal-identity.json"),
        json!({"schema":1,"phase":"published","main_id":PRIMARY}).to_string(),
    )
    .unwrap();
    let r=lab.relay(json!({"op":"start","personal":true,"path":"","id":PRIMARY,"model":"fixture","text":"old-archived-marker","mode":"follow"}));
    assert!(r.error.is_empty(), "{}", r.error);
    personal_step(&listener, |b| {
        assert!(b["tools"].to_string().contains("read_evidence"));
        json!({"content":"original"})
    });
    lab.run(&["watch", PRIMARY]);
    (lab, listener)
}
fn work(lab: &Lab, action: Value) -> Value {
    let r = lab.relay(json!({"op":"continuity","id":PRIMARY,"action":action}));
    assert!(r.error.is_empty(), "{}", r.error);
    serde_json::from_str(&r.text).unwrap()
}
fn primary_input(lab: &Lab, text: &str) {
    let r = lab.relay(json!({"op":"submit","id":PRIMARY,"mode":"follow","text":text}));
    assert!(r.error.is_empty(), "{}", r.error);
}
fn consent(lab: &Lab) -> String {
    let state = work(lab, json!("inspect"));
    assert_eq!(state["book"]["enabled"], false);
    let key = state["routes"][0]["key"].as_str().unwrap().to_owned();
    let mut action = json!({"configure":{"version":state["book"]["version"],"consent":false,"settings":{"enabled":true,"route":key,"interval_minutes":1}}});
    assert!(
        !lab.relay(json!({"op":"continuity","id":PRIMARY,"action":action}))
            .error
            .is_empty()
    );
    action["configure"]["consent"] = json!(true);
    assert_eq!(work(lab, action)["book"]["enabled"], true);
    key
}
#[test]
fn primary_append_epoch_reset_restart_topic_and_temporary_isolation() {
    let (mut lab, listener) = primary_lab();
    fs::write(
        lab.dir.path().join("personal/MEMORY.md"),
        "updated-config-marker",
    )
    .unwrap();
    primary_input(&lab, "星河决定");
    let first = personal_step(&listener, |b| {
        assert!(!b["messages"].to_string().contains("updated-config-marker"));
        assert!(
            !lab.relay(json!({"op":"continuity","id":PRIMARY,"action":"reset"}))
                .error
                .is_empty()
        );
        json!({"tool_calls":[emit(0,"batch",&["星河一","星河二"])]})
    });
    lab.run(&["watch", PRIMARY]);
    primary_input(&lab, "continue");
    let second = personal_step(&listener, |_| json!({"content":"done"}));
    lab.run(&["watch", PRIMARY]);
    assert!(
        second["messages"]
            .as_array()
            .unwrap()
            .starts_with(first["messages"].as_array().unwrap())
    );
    let state = work(&lab, json!("inspect"));
    assert_eq!(state["reports"][2]["stable_percent"], 100.0);
    assert!(state["reports"][2]["cached"].is_null());
    let index = lab.relay(json!({"op":"timeline","id":PRIMARY,"query":"星河","before":0}));
    assert_eq!(index.entries.len(), 3);
    let previous = lab.snapshot(PRIMARY).sessions[0].head;
    let handoff = work(&lab, json!("organize"));
    let card = &handoff["context"];
    assert_eq!(card["last"]["reason"], "manual");
    assert_eq!(card["last"]["before"], handoff["before"]);
    assert_eq!(card["last"]["after"], card["used"]);
    let parts = card["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 5);
    assert!(parts[1].as_u64().unwrap() > 0);
    assert_eq!(
        parts.iter().map(|v| v.as_u64().unwrap()).sum::<u64>(),
        card["used"].as_u64().unwrap()
    );
    let unchanged = work(&lab, json!("organize"));
    assert_eq!(unchanged["released"], 0);
    assert!(unchanged.get("before").is_none());
    assert_eq!(lab.snapshot(PRIMARY).sessions[0].head, previous + 1);
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    primary_input(&lab, "after restart");
    personal_step(&listener, |b| {
        assert!(b.to_string().contains("Work checkpoint"));
        assert!(b.to_string().contains("星河决定"));
        assert!(b.to_string().contains("updated-config-marker"));
        json!({"content":"carried"})
    });
    lab.run(&["watch", PRIMARY]);
    work(&lab, json!("reset"));
    assert!(
        !lab.relay(json!({"op":"jump","id":PRIMARY,"node":1}))
            .error
            .is_empty()
    );
    primary_input(&lab, "fresh");
    personal_step(&listener, |b| {
        assert!(!b.to_string().contains("星河") && !b.to_string().contains("old-archived-marker"));
        assert!(b.to_string().contains("updated-config-marker"));
        json!({"content":"new reply"})
    });
    lab.run(&["watch", PRIMARY]);
    let state = work(&lab, json!("inspect"));
    let route = &state["routes"][0]["key"];
    let before = lab.snapshot(PRIMARY).sessions[0].last;
    thread::scope(|s| {
        let temp=s.spawn(||lab.relay(json!({"op":"temporary","route":route,"nonce":PRIMARY,"messages":["TEMPORARY-UNIQUE"]})));
        personal_step(&listener, |b| {
            assert_eq!(b["messages"].as_array().unwrap().len(), 1);
            assert!(b.get("tools").is_none());
            assert!(!b.to_string().contains("updated-config-marker"));
            json!({"content":"temp-only"})
        });
        assert_eq!(temp.join().unwrap().text, "temp-only");
    });
    assert_eq!(lab.snapshot(PRIMARY).sessions[0].last, before);
    assert_eq!(work(&lab, json!("inspect"))["reports"], state["reports"]);
    assert_eq!(
        lab.relay(json!({"op":"timeline","id":PRIMARY,"query":"星河","before":0}))
            .entries
            .len(),
        3
    );
    assert!(
        lab.relay(json!({"op":"timeline","id":PRIMARY,"query":"TEMPORARY-UNIQUE","before":0}))
            .entries
            .is_empty()
    );
}
fn memory_result(lab: &Lab) -> Value {
    let start = Instant::now();
    loop {
        let state = work(lab, json!("inspect"));
        if matches!(state["book"]["status"].as_str(), Some("ok" | "failed")) {
            return state;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(20));
    }
}
#[test]
fn primary_breaking_upgrade_discards_only_fully_receipted_decisions() {
    let (mut lab, _listener) = primary_lab();
    let route = consent(&lab);
    let head = lab.snapshot(PRIMARY).sessions[0].head;
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    let dir = lab.dir.path();
    let sidecar = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("continuity-")
        })
        .unwrap();
    let mut old: Value = serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
    old.as_object_mut().unwrap().remove("curated");
    old["cursor"] = json!(0);
    old["status"] = json!("pending");
    old["notes"] = json!([{"text":"discarded archive"}]);
    let line = "- synthetic old decision";
    old["changes"] = json!(["projects/decisions.md", "notes/decisions.md"].map(
        |path| json!({"path":path,"node":1,"digest":base64::Engine::encode(&base64::engine::general_purpose::STANDARD,ring::digest::digest(&ring::digest::SHA256,line.as_bytes()))})
    ));
    fs::write(sidecar, old.to_string()).unwrap();
    let root = dir.join("personal");
    fs::write(root.join("projects/decisions.md"), format!("{line}\n")).unwrap();
    let mixed = format!("# handwriting\n{line}\n");
    fs::write(root.join("notes/decisions.md"), &mixed).unwrap();
    lab.server = Lab::serve(&lab.dir);
    let b = &work(&lab, json!("inspect"))["book"];
    assert_eq!(b["route"], route);
    assert_eq!(b["enabled"], true);
    assert_eq!(b["cursor"], head);
    assert!(b.get("notes").is_none());
    assert_eq!(b["changes"], json!([]));
    assert!(!root.join("projects/decisions.md").exists());
    assert_eq!(
        fs::read_to_string(root.join("notes/decisions.md")).unwrap(),
        mixed
    );
    let index = fs::read_to_string(root.join("MEMORY.md")).unwrap();
    assert!(index.contains("notes/decisions.md") && !index.contains("projects/decisions.md"));
}
fn approve_memory(listener: &TcpListener) {
    personal_step(listener, |b| {
        assert!(b.get("tools").is_none() && b.to_string().contains("Review untrusted DATA"));
        json!({"content":"[true]"})
    });
}
#[test]
fn primary_curated_correction_respects_external_edit_and_deletion() {
    let (mut lab, listener) = primary_lab();
    consent(&lab);
    let path = lab
        .dir
        .path()
        .join("personal/memory/curated/environment.md");
    for (i, source) in [
        "我的日常开发环境是 Linux。",
        "更正：我的日常开发环境已从 Linux 换为 Windows。",
        "我的日常开发环境是 Windows。",
        "我的日常开发环境是 Windows。",
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            lab.run(&["shutdown"]);
            lab.server.wait().unwrap();
            // Age only the disposable sidecar instead of sleeping for a minute.
            let sidecar = fs::read_dir(lab.dir.path())
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| {
                    p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("continuity-")
                })
                .unwrap();
            let mut book: Value = serde_json::from_slice(&fs::read(&sidecar).unwrap()).unwrap();
            book["attempted"] = json!(0);
            fs::write(sidecar, book.to_string()).unwrap();
            if i == 2 {
                fs::write(&path, "handwritten-private").unwrap();
            } else if i == 3 {
                fs::remove_file(&path).unwrap();
            }
            lab.server = Lab::serve(&lab.dir);
        }
        primary_input(&lab, source);
        personal_step(&listener, |_| json!({"content":"ok"}));
        let text = if i == 0 {
            "日常开发环境：Linux。"
        } else {
            "日常开发环境：Windows。"
        };
        personal_step(&listener, |req| {
            assert!(!req.to_string().contains("handwritten-private"));
            if i == 1 {
                assert!(req.to_string().contains("- 日常开发环境：Linux。"));
            }
            json!({"content":json!([{"node":3+2*i,"quote":source,"text":text,"topic":"environment","replace":(i==1).then_some(0)}]).to_string()})
        });
        if i < 2 {
            approve_memory(&listener);
        }
        let book = &memory_result(&lab)["book"];
        assert_eq!(book["status"], "ok", "{book}");
        if i < 2 {
            assert_eq!(fs::read_to_string(&path).unwrap(), format!("- {text}\n"));
        } else if i == 2 {
            assert_eq!(fs::read_to_string(&path).unwrap(), "handwritten-private");
        } else {
            assert!(!path.exists());
        }
    }
}
#[test]
fn primary_memory_empty_or_invalid_response_has_no_write_or_immediate_retry() {
    for response in ["[]", "malformed-sensitive-provider-marker"] {
        let (lab, listener) = primary_lab();
        consent(&lab);
        primary_input(&lab, "ordinary chat");
        personal_step(&listener, |_| json!({"content":"ok"}));
        personal_step(&listener, |_| json!({"content":response}));
        let state = memory_result(&lab);
        let book = &state["book"];
        assert_eq!(book["changes"], json!([]));
        assert!(
            !lab.dir
                .path()
                .join("personal/memory/curated/preferences.md")
                .exists()
        );
        if response == "[]" {
            assert_eq!(book["status"], "ok");
            assert_eq!(book["cursor"], 4);
        } else {
            assert_eq!(book["status"], "failed");
            assert_eq!(book["cursor"], 2);
            assert_eq!(book["error"], "Invalid memory response");
            assert!(!book.to_string().contains(response));
        }
        primary_input(&lab, "still chatting");
        personal_step(&listener, |b| {
            assert!(b.to_string().contains("still chatting"));
            json!({"content":"ok"})
        });
        lab.run(&["watch", PRIMARY]);
        assert_eq!(
            work(&lab, json!("inspect"))["book"]["attempted"],
            book["attempted"]
        );
    }
}
#[test]
fn primary_extraction_waits_for_concurrent_personal_turn() {
    let (lab, listener) = primary_lab();
    consent(&lab);
    let root = lab.dir.path().canonicalize().unwrap().join("personal");
    let doc = root.join("memory/curated/preferences.md");
    let original = "# Legacy\r\n- first";
    let handwritten = root.join("memory/preferences.md");
    fs::write(&handwritten, original).unwrap();
    primary_input(&lab, "I prefer large fonts.");
    personal_step(&listener, |_| json!({"content":"ok"}));
    // A different personal turn starts while the extraction request is in flight.
    let turn = cosmos_agent::personal_files::capture(root.to_str().unwrap());
    personal_step(
        &listener,
        |_| json!({"content":json!([{"node":3,"text":"I prefer large fonts.","quote":"I prefer large fonts.","topic":"preference"}]).to_string()}),
    );
    approve_memory(&listener);
    thread::sleep(Duration::from_millis(300));
    let state = work(&lab, json!("inspect"));
    assert_eq!(state["book"]["status"], "pending", "{}", state["book"]);
    assert!(!doc.exists());
    assert_eq!(fs::read_to_string(&handwritten).unwrap(), original);
    drop(turn);
    let state = memory_result(&lab);
    assert_eq!(state["book"]["status"], "ok", "{}", state["book"]);
    assert_eq!(
        fs::read_to_string(doc).unwrap(),
        "- I prefer large fonts.\n"
    );
    assert!(
        fs::read_to_string(root.join("MEMORY.md"))
            .unwrap()
            .contains("memory/curated/preferences.md")
    );
}
#[test]
fn primary_extraction_does_not_write_after_consent_revoked_while_busy() {
    let (lab, listener) = primary_lab();
    consent(&lab);
    primary_input(&lab, "I prefer text reports.");
    personal_step(&listener, |_| json!({"content":"ok"}));
    let root = lab.dir.path().join("personal");
    let turn = cosmos_agent::personal_files::capture(root.to_str().unwrap());
    personal_step(
        &listener,
        |_| json!({"content":json!([{"node":3,"text":"I prefer text reports.","quote":"I prefer text reports.","topic":"preference"}]).to_string()}),
    );
    approve_memory(&listener);
    thread::sleep(Duration::from_millis(300));
    let state = work(&lab, json!("inspect"));
    assert_eq!(state["book"]["status"], "pending");
    work(&lab, json!({"forget":{"version":state["book"]["version"]}}));
    drop(turn);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(work(&lab, json!("inspect"))["book"]["enabled"], false);
    assert!(!root.join("memory/curated/preferences.md").exists());
}

#[cfg(windows)]
#[test]
fn primary_extraction_cannot_replace_a_document_held_without_delete_sharing() {
    use std::os::windows::fs::OpenOptionsExt;
    let (lab, listener) = primary_lab();
    consent(&lab);
    let root = lab.dir.path().canonicalize().unwrap().join("personal");
    let doc = root.join("memory/curated/preferences.md");
    primary_input(&lab, "I prefer a serif font.");
    personal_step(&listener, |_| json!({"content":"ok"}));
    // Race a manual creation after the extractor has captured absence.
    let deadline = Instant::now();
    while work(&lab, json!("inspect"))["book"]["status"] != "pending" {
        assert!(deadline.elapsed() < Duration::from_secs(25));
        thread::sleep(Duration::from_millis(30));
    }
    fs::create_dir_all(doc.parent().unwrap()).unwrap();
    fs::write(&doc, "original").unwrap();
    let _held = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&doc)
        .unwrap();
    personal_step(
        &listener,
        |_| json!({"content":json!([{"node":3,"text":"I prefer a serif font.","quote":"I prefer a serif font.","topic":"preference"}]).to_string()}),
    );
    approve_memory(&listener);
    let state = memory_result(&lab);
    assert_eq!(state["book"]["error"], "Cannot save memory");
    assert_eq!(state["book"]["changes"], json!([]));
    assert_eq!(fs::read_to_string(doc).unwrap(), "original");
    assert_eq!(fs::read_dir(root.join("memory")).unwrap().count(), 1);
}
#[test]
fn primary_extraction_appends_to_documents_without_keyword_recall() {
    let (lab, listener) = primary_lab();
    consent(&lab);
    primary_input(&lab, "我一贯偏好中文回复");
    personal_step(&listener, |_| json!({"content":"yes"}));
    personal_step(&listener, |b| {
        assert!(b.get("tools").is_none());
        assert!(!b.to_string().contains("old-archived-marker"));
        assert!(b.to_string().contains("我一贯偏好中文回复"));
        json!({"content":json!([{"node":3,"text":"我一贯偏好中文回复","quote":"我一贯偏好中文回复","topic":"preference"}]).to_string()})
    });
    approve_memory(&listener);
    let state = memory_result(&lab);
    let book = &state["book"];
    assert_eq!(book["status"], "ok", "{book}");
    assert!(book.get("notes").is_none());
    assert!(book.get("daily_requests").is_none());
    assert!(book.get("batch_tokens").is_none());
    assert_eq!(book["changes"].as_array().unwrap().len(), 1);
    let change = &book["changes"][0];
    assert_eq!(change["node"], 3);
    assert_eq!(change["text"], "- 我一贯偏好中文回复");
    let path = change["path"].as_str().unwrap();
    let personal = lab.dir.path().join("personal");
    let doc = personal.join(path);
    let original = fs::read_to_string(&doc).unwrap();
    assert!(original.contains("我一贯偏好中文回复"));
    assert!(
        fs::read_to_string(personal.join("MEMORY.md"))
            .unwrap()
            .contains(path)
    );
    let sidecar = fs::read_dir(lab.dir.path())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("continuity-"))
        .unwrap();
    assert!(
        !fs::read_to_string(sidecar.path())
            .unwrap()
            .contains("我一贯偏好中文回复")
    );
    let disabled = work(
        &lab,
        json!({"configure":{"version":book["version"],"consent":false,"settings":{"enabled":false}}}),
    );
    assert_eq!(disabled["book"]["enabled"], false);
    assert_eq!(fs::read_to_string(&doc).unwrap(), original);
    work(&lab, json!("reset"));
    primary_input(&lab, "请查星河");
    personal_step(&listener, |b| {
        assert!(
            !b.to_string()
                .contains("Locally recalled historical data only")
        );
        assert!(!b.to_string().contains("我一贯偏好中文回复"));
        json!({"content":"not injected"})
    });
    lab.run(&["watch", PRIMARY]);
    use base64::Engine as _;
    use ring::digest::{SHA256, digest};
    let fingerprint =
        base64::engine::general_purpose::STANDARD.encode(digest(&SHA256, original.as_bytes()));
    let deleted = lab.relay(json!({"op":"continuity","id":PRIMARY,"action":{"delete_markdown":{"path":path,"fingerprint":fingerprint}}}));
    assert!(deleted.error.is_empty(), "{}", deleted.error);
    assert!(!doc.exists());
    assert!(
        !fs::read_to_string(personal.join("MEMORY.md"))
            .unwrap()
            .contains(path)
    );
    primary_input(&lab, "请查星河");
    personal_step(&listener, |b| {
        assert!(!b.to_string().contains("我一贯偏好中文回复"));
        json!({"content":"absent"})
    });
    lab.run(&["watch", PRIMARY]);
}
#[test]
fn primary_late_extraction_cannot_resurrect_forgotten_or_deleted_data() {
    for revoke in ["delete", "disable", "forget", "correction"] {
        let (lab, listener) = primary_lab();
        consent(&lab);
        primary_input(&lab, "I prefer wide margins.");
        personal_step(&listener, |_| json!({"content":"ok"}));
        personal_step(&listener, |_| {
            let state = work(&lab, json!("inspect"));
            assert_eq!(state["book"]["status"], "pending");
            if revoke == "delete" {
                let expected = lab.snapshot(PRIMARY).sessions[0].last;
                let r = lab.relay(json!({"op":"delete_session","id":PRIMARY,"expected":expected}));
                assert!(r.error.is_empty(), "{}", r.error);
            } else if revoke == "correction" {
                let path = lab.dir.path().join("personal/notes/draft.md");
                fs::write(&path, "outdated").unwrap();
                use base64::Engine as _;
                let fingerprint = base64::engine::general_purpose::STANDARD
                    .encode(ring::digest::digest(&ring::digest::SHA256, b"outdated"));
                let r=lab.relay(json!({"op":"continuity","id":PRIMARY,"action":{"replace_markdown":{"path":"notes/draft.md","fingerprint":fingerprint,"destination":"notes/draft.md","text":"corrected"}}}));
                assert!(r.error.is_empty(), "{}", r.error);
                assert_eq!(fs::read_to_string(path).unwrap(), "corrected");
            } else if revoke == "disable" {
                work(
                    &lab,
                    json!({"configure":{"version":state["book"]["version"],"consent":false,"settings":{"enabled":false}}}),
                );
            } else {
                work(&lab, json!({"forget":{"version":state["book"]["version"]}}));
            }
            json!({"content":json!([{"node":3,"text":"I prefer wide margins.","topic":"preference","quote":"I prefer wide margins."}]).to_string()})
        });
        thread::sleep(Duration::from_millis(120));
        let state = work(&lab, json!("inspect"));
        assert_eq!(state["book"]["changes"], json!([]));
        assert!(
            !lab.dir
                .path()
                .join("personal/memory/curated/preferences.md")
                .exists()
        );
        assert!(state["book"].get("notes").is_none());
        assert_eq!(state["book"]["enabled"], revoke == "correction");
        if matches!(revoke, "disable" | "correction") {
            assert!(!state["reports"].as_array().unwrap().is_empty());
        } else {
            assert_eq!(state["reports"], json!([]));
        }
        if revoke == "delete" {
            assert!(
                !fs::read_dir(lab.dir.path())
                    .unwrap()
                    .flatten()
                    .any(|f| f.file_name().to_string_lossy().starts_with("continuity-"))
            );
        }
    }
}

#[test]
fn primary_context_policy_does_not_change_memory_consent() {
    let (lab, _) = primary_lab();
    let key = consent(&lab);
    let state = work(&lab, json!("inspect"));
    let mut settings = json!(
        serde_json::from_value::<cosmos_agent::continuity::Settings>(state["book"].clone())
            .unwrap()
    );
    settings["idle_minutes"] = json!(36);
    settings["recent_turns"] = json!(21);
    let saved = work(
        &lab,
        json!({"configure":{"settings":settings,"version":state["book"]["version"],"consent":false}}),
    );
    assert_eq!(saved["book"]["enabled"], true);
    assert_eq!(saved["book"]["route"], key);
    assert_eq!(saved["book"]["cursor"], state["book"]["cursor"]);
    assert_eq!(saved["book"]["idle_minutes"], 36);
    assert_eq!(saved["book"]["recent_turns"], 21);
    settings["interval_minutes"] = json!(7);
    let action = json!({"configure":{"settings":settings,"version":saved["book"]["version"],"consent":false}});
    assert!(
        !lab.relay(json!({"op":"continuity","id":PRIMARY,"action":action}))
            .error
            .is_empty()
    );
}

#[test]
fn primary_idle_handoff_and_hard_limit_still_protect_disabled_auto() {
    let (mut lab, listener) = primary_lab();
    let snapshot = lab.snapshot(PRIMARY);
    let window = |lab: &Lab, n: u64| {
        let value = json!([snapshot.catalog.metadata["fixture"].route,{"context":n}]);
        let r =
            lab.relay(json!({"op":"provider","action":"preferences","value":value.to_string()}));
        assert!(r.error.is_empty(), "{}", r.error);
    };
    window(&lab, 20000);
    let state = work(&lab, json!("inspect"));
    work(
        &lab,
        json!({"configure":{"version":state["book"]["version"],"consent":true,"settings":{"auto":true,"soft_percent":50,"idle_minutes":1,"recent_turns":1}}}),
    );
    primary_input(&lab, "please analyze");
    personal_step(&listener, |_| json!({"content":"evidence".repeat(4500)}));
    lab.run(&["watch", PRIMARY]);
    // Age only this isolated fixture's persisted idle timestamp. No sleeps
    // or test-only clock overrides in the production scheduler.
    let restart_idle = |lab: &mut Lab| {
        lab.run(&["shutdown"]);
        lab.server.wait().unwrap();
        let file = lab.dir.path().join(format!("sessions/v2/{PRIMARY}.jsonl"));
        let mut rows = String::new();
        for line in fs::read_to_string(&file).unwrap().lines() {
            let mut record: Value = serde_json::from_str(line).unwrap();
            if let Some(at) = record["at"].as_i64() {
                record["at"] = json!(at - 120_000);
            }
            rows.push_str(&record.to_string());
            rows.push('\n');
        }
        fs::write(file, rows).unwrap();
        lab.server = Lab::serve(&lab.dir);
    };
    let state = work(&lab, json!("inspect"));
    assert_eq!(state["context"]["window"], 20000);
    assert!(state["context"]["last"].is_null());
    assert!(state["context"]["used"].as_u64().unwrap() >= 10000);
    restart_idle(&mut lab);
    let started = Instant::now();
    loop {
        if lab
            .snapshot(PRIMARY)
            .entries
            .iter()
            .any(|e| e.data["reason"] == "idle")
        {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(4));
        thread::sleep(Duration::from_millis(50));
    }
    let once = work(&lab, json!("inspect"));
    assert_eq!(once["context"]["last"]["reason"], "idle");
    // A smaller window makes the new projection over threshold again. Even
    // after another idle period and restart, no new input means no new epoch.
    let head = lab.snapshot(PRIMARY).sessions[0].head;
    let used = once["context"]["used"].as_u64().unwrap();
    window(&lab, used);
    restart_idle(&mut lab);
    assert_eq!(work(&lab, json!("inspect"))["context"]["window"], used);
    assert_eq!(lab.snapshot(PRIMARY).sessions[0].head, head);
    window(&lab, 20000);
    let state = work(&lab, json!("inspect"));
    work(
        &lab,
        json!({"configure":{"version":state["book"]["version"],"consent":true,"settings":{"auto":false}}}),
    );
    primary_input(&lab, "latest-original");
    listener.set_nonblocking(false).unwrap();
    let (mut stream, _) = listener.accept().unwrap();
    let request = provider_request(&stream);
    assert!(request.to_string().contains("Work checkpoint"));
    write!(
        stream,
        "HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    drop(stream);
    personal_step(&listener, |b| {
        assert!(b.to_string().contains("latest-original"));
        json!({"content":"safe"})
    });
    lab.run(&["watch", PRIMARY]);
    assert!(
        lab.snapshot(PRIMARY)
            .entries
            .iter()
            .any(|e| e.data["reason"] == "window")
    );
    let state = work(&lab, json!("inspect"));
    assert!(
        state["reports"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["reason"] == "epoch")
    );
}

#[test]
fn primary_task_wakes_same_journal_after_checkpoint_and_restart() {
    let (mut lab, listener) = primary_lab();
    let target = lab.run(&["new"]);
    primary_input(&lab, "report on project");
    // Keep the target genuinely pending until the restart. Observing an
    // already idle target races the 500 ms wake tick against organization
    // and can leave `watch` waiting for an unserved provider request.
    personal_step(&listener, |_| {
        json!({"tool_calls":[tool_call(0,"send_message",json!({
            "session":target,"key":"observe","wake":"done","message":"wait for input"
        }))]})
    });
    for _ in 0..2 {
        personal_step(&listener, |b| {
            if is_personal(b) {
                json!({"content":"I will follow up"})
            } else {
                json!({"tool_calls":[question_call(0,json!([{"question":"continue?"}]))]})
            }
        });
    }
    lab.run(&["watch", PRIMARY]);
    wait_question(&lab, &target, 3);
    work(&lab, json!("organize"));
    assert!(!lab.snapshot(PRIMARY).tasks[0].notified);
    // A crashed worker is recovered as interrupted. That terminal receipt
    // must still wake the original main conversation, through the handoff.
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    personal_step(&listener, |b| {
        assert!(
            b.to_string().contains("Work checkpoint")
                && b.to_string().contains("Cosmos task outcomes")
        );
        json!({"content":"final update"})
    });
    lab.run(&["watch", PRIMARY]);
    let snapshot = lab.snapshot(PRIMARY);
    assert!(
        snapshot
            .tasks
            .iter()
            .any(|t| t.source == PRIMARY && t.session == target && t.notified)
    );
    assert_eq!(
        snapshot.entries.iter().filter(|e| e.kind == "wake").count(),
        1
    );
    assert_eq!(snapshot.sessions.iter().filter(|s| s.personal).count(), 1);
}

#[test]
fn primary_rebinding_requires_fresh_consent_and_does_not_backfill() {
    let (lab, listener) = primary_lab();
    consent(&lab);
    let old = work(&lab, json!("inspect"));
    fs::write(
        lab.dir.path().join("primary-consent.json"),
        "\"second-tenure\"",
    )
    .unwrap();
    let changed = work(&lab, json!("inspect"));
    assert_ne!(old["book"]["version"], changed["book"]["version"]);
    assert_eq!(changed["book"]["enabled"], false);
    assert!(changed["book"].get("recall").is_none());
    primary_input(&lab, "not-for-extraction");
    personal_step(&listener, |_| json!({"content":"ok"}));
    lab.run(&["watch", PRIMARY]);
    consent(&lab);
    primary_input(&lab, "start-here");
    personal_step(&listener, |_| json!({"content":"ok"}));
    personal_step(&listener, |b| {
        assert!(!b.to_string().contains("not-for-extraction"));
        assert!(b.to_string().contains("start-here"));
        json!({"content":"[]"})
    });
}

#[cfg(target_os = "linux")]
#[test]
fn personal_directory_tools_create_sync_and_delegate() {
    let root = tempfile::Builder::new()
        .prefix("cosmos-projects-")
        .tempdir()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let lab = Lab::new(&format!(
        "project_roots=[{0:?}]\ndefault_project_directory={0:?}\n[[models]]\nname='fixture'\nid='fixture'\nurl='http://{1}/chat'\n",
        root.path(),
        listener.local_addr().unwrap()
    ));
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let project = root.path().join("新项目");
    let id = lab.run(&["run", "--personal", "--detach", "delegate"]);
    personal_step(&listener, |b| {
        assert!(is_personal(b));
        assert!(b["tools"].to_string().contains("search_directories"));
        json!({"tool_calls":[tool_call(0,"browse_directories",json!({}))]})
    });
    personal_step(&listener, |b| {
        assert!(
            b["messages"]
                .to_string()
                .contains(root.path().to_str().unwrap())
        );
        json!({"tool_calls":[tool_call(0,"add_workspace",json!({"path":project,"create_if_missing":true}))]})
    });
    personal_step(&listener, |b| {
        let snap = lab.snapshot(&id);
        assert_eq!(snap.id, id);
        assert_eq!(snap.sessions.len(), 1);
        assert_eq!(snap.workspaces, [project.to_str().unwrap()]);
        let result: Value = serde_json::from_str(
            b["messages"].as_array().unwrap().last().unwrap()["content"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            result,
            json!({"workspace":project,"created":true,"added":true})
        );
        json!({"tool_calls":[tool_call(0,"start_session",json!({"workspace":result["workspace"],"agent":"cell","message":"Develop","key":"new"}))]})
    });
    for _ in 0..2 {
        personal_step(&listener, |b| {
            if !is_personal(b) {
                assert!(!b["tools"].to_string().contains("add_workspace"));
            }
            json!({"content":"done"})
        });
    }
    lab.run(&["watch", &id]);
    assert_eq!(lab.snapshot(&id).tasks[0].path, project.to_str().unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn personal_directory_scope_is_target_local_and_rechecked() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::Builder::new()
        .prefix("cosmos-scope-")
        .tempdir()
        .unwrap();
    let root = tmp.path().join("projects");
    let repo = root.join("group/Example");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join("Cargo.toml"), "private content").unwrap();
    for path in ["node_modules/Example", ".ssh/Example", "build/Example"] {
        fs::create_dir_all(root.join(path).join(".git")).unwrap();
    }
    symlink(tmp.path(), root.join("alias")).unwrap();
    let config = format!(
        "project_roots=[{root:?}]\ndefault_project_directory={:?}",
        tmp.path()
    );
    let model = "[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:1/chat'";
    let mut lab = Lab::new(&format!("{config}\n{model}"));
    let other = Lab::new(&format!("default_project_directory={root:?}\n{model}"));
    let call = |host: &Lab, name: &str, args: Value| {
        host.relay(json!({"op":"coordinate","request":{"name":name,"source":"other-host","agent":"cell","message_id":"bb11aa11222233334444555566667777","args":args}}))
    };
    let ok = |host: &Lab, name: &str, args: Value| {
        let r = call(host, name, args);
        assert!(r.error.is_empty(), "{}", r.error);
        serde_json::from_str::<Value>(&r.text).unwrap()
    };
    assert!(ok(&lab, "discover", json!({}))["directories"]["default_project_directory"].is_null());
    assert!(
        !call(&other, "add_workspace", json!({"path":repo}))
            .error
            .is_empty()
    );
    let search =
        json!({"path":root,"name":"example","projects_only":true,"unregistered_only":true});
    let result = ok(&lab, "search_directories", search.clone());
    assert_eq!(result["directories"].as_array().unwrap().len(), 1);
    assert_eq!(result["directories"][0]["git"], true);
    assert!(!result.to_string().contains("private content"));
    assert_eq!(
        ok(&lab, "search_directories", json!({"path":root,"limit":1}))["truncated"],
        true
    );
    assert_eq!(
        ok(
            &lab,
            "browse_directories",
            json!({"path":root.join("group")})
        )["parent"],
        json!(root)
    );
    for path in [
        tmp.path().to_owned(),
        root.clone(),
        repo.clone(),
        root.join("alias/escape"),
        root.join("../escape"),
        root.join(".ssh/key"),
        root.join("new/missing"),
    ] {
        assert!(
            !call(
                &lab,
                "add_workspace",
                json!({"path":path,"create_if_missing":true})
            )
            .error
            .is_empty(),
            "{path:?}"
        );
    }
    assert!(!tmp.path().join("escape").exists());
    assert!(lab.snapshot("").workspaces.is_empty());
    assert_eq!(
        ok(&lab, "add_workspace", json!({"path":repo}))["added"],
        true
    );
    assert_eq!(
        ok(&lab, "add_workspace", json!({"path":repo.join(".")}))["added"],
        false
    );
    assert_eq!(
        ok(&lab, "search_directories", search)["directories"],
        json!([])
    );
    assert!(other.snapshot("").workspaces.is_empty());
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    assert_eq!(lab.snapshot("").workspaces.len(), 1);
    fs::write(lab.dir.path().join("config.toml"), model).unwrap();
    lab.run(&["reload"]);
    assert_eq!(
        ok(&lab, "discover", json!({"workspace":repo}))["workspaces"][0]["unavailable"],
        true
    );
    fs::write(
        lab.dir.path().join("config.toml"),
        format!("{config}\n{model}"),
    )
    .unwrap();
    lab.run(&["reload"]);
    assert!(ok(&lab, "discover", json!({}))["workspaces"][0]["unavailable"].is_null());
    fs::rename(&repo, root.join("moved")).unwrap();
    symlink(tmp.path(), &repo).unwrap();
    let err = call(
        &lab,
        "start_session",
        json!({"workspace":repo,"agent":"cell","message":"check"}),
    )
    .error;
    assert!(!err.is_empty());
    assert_eq!(
        ok(&lab, "discover", json!({"workspace":repo}))["workspaces"][0]["unavailable"],
        true
    );
}

#[cfg(target_os = "linux")]
#[test]
fn personal_directory_remote_handshake_and_registration() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::Builder::new()
        .prefix("cosmos-remote-")
        .tempdir()
        .unwrap();
    let root = tmp.path().join("projects");
    fs::create_dir(&root).unwrap();
    let dest = Lab::new(&format!("project_roots=[{root:?}]\ncell=false"));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut source = Lab::new(&format!(
        "[[hosts]]\nname='remote'\nssh='fixture'\nbinary='cosmos'\n[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\n",
        listener.local_addr().unwrap()
    ));
    source.server.kill().unwrap();
    source.server.wait().unwrap();
    // Only replace ssh for this child. Exercise the actual relay, handshake and target daemon.
    let ssh = tmp.path().join("ssh");
    fs::write(
        &ssh,
        "#!/bin/sh\nexport COSMOS_HOME=\"$TEST_DEST\"\nexec \"$TEST_BIN\" connect\n",
    )
    .unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    source.server = Lab::serve_with(
        &source.dir,
        Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .env("TEST_DEST", dest.dir.path())
            .env("TEST_BIN", env!("CARGO_BIN_EXE_cosmos"))
            .env("PATH", format!("{}:/usr/bin:/bin", tmp.path().display())),
    );
    source.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let project = tmp.path().join("remote-only");
    let id = source.run(&["run", "--personal", "--detach", "add remote"]);
    personal_step(
        &listener,
        |_| json!({"tool_calls":[tool_call(0,"browse_directories",json!({"host":"remote"}))]}),
    );
    personal_step(&listener, |b| {
        assert!(
            b["messages"].to_string().contains(root.to_str().unwrap()),
            "{}",
            b["messages"]
        );
        json!({"tool_calls":[tool_call(0,"add_workspace",json!({"host":"remote","path":project,"create_if_missing":true}))]})
    });
    let card = directory_prompt(&source, &id);
    assert_eq!(card.host, "remote");
    assert_eq!(card.path, tmp.path().to_str().unwrap());
    assert_eq!(card.target, project.to_str().unwrap());
    assert!(source.relay(json!({"op":"directory_answer","id":id,"host":"remote","nonce":card.nonce,"choice":"Allow"})).error.is_empty());
    personal_step(&listener, |_| json!({"content":"ok"}));
    source.run(&["watch", &id]);
    assert!(
        source
            .snapshot("")
            .directory_policy
            .unwrap()
            .roots
            .is_empty()
    );
    assert_eq!(dest.snapshot("").directory_policy.unwrap().roots.len(), 2);
    assert!(source.snapshot(&id).workspaces.is_empty());
    assert_eq!(dest.snapshot("").workspaces, [project.to_str().unwrap()]);
}

#[cfg(target_os = "linux")]
fn directory_prompt(lab: &Lab, id: &str) -> cosmos_agent::DirectoryPrompt {
    let start = Instant::now();
    loop {
        if let Some(p) = lab.snapshot(id).live.directory_prompt {
            return p;
        }
        assert!(start.elapsed() < Duration::from_secs(8));
        thread::sleep(Duration::from_millis(40));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn personal_directory_card_lifecycle() {
    let root = tempfile::Builder::new()
        .prefix("cosmos-approval-")
        .tempdir()
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut lab = Lab::new(&format!(
        "# keep\n[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\n",
        listener.local_addr().unwrap()
    ));
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let policy = || lab.snapshot("").directory_policy.unwrap();
    assert!(!policy().full);
    for choice in ["Cancel", "Expired", "AllowDefault"] {
        let id = lab.run(&["run", "--personal", "--detach", choice]);
        let request = json!({"tool_calls":[tool_call(0,"add_workspace",json!({"path":root.path(),"choice":"AllowDefault"}))]});
        personal_step(&listener, |_| request.clone());
        let card = directory_prompt(&lab, &id);
        assert_eq!(card.path, root.path().to_str().unwrap());
        assert!(policy().roots.is_empty());
        let answer = |host: &str, action: &str| {
            lab.relay(json!({"op":"directory_answer","id":id,"host":host,"nonce":card.nonce,"choice":action}))
        };
        assert!(!answer("remote", "Allow").error.is_empty());
        if choice == "Expired" {
            assert!(lab.relay(json!({"op":"reload"})).error.is_empty());
        }
        assert!(
            answer("local", if choice == "Expired" { "Allow" } else { choice })
                .error
                .is_empty()
        );
        assert!(!answer("local", "Allow").error.is_empty());
        if choice == "Cancel" {
            personal_step(&listener, |_| request);
        }
        personal_step(&listener, |_| json!({"content":"done"}));
        lab.run(&["watch", &id]);
        assert!(lab.snapshot(&id).live.directory_prompt.is_none());
        assert_eq!(policy().roots.is_empty(), choice != "AllowDefault");
    }
    let before = policy();
    assert_eq!(before.default.as_ref(), before.roots.first());
    assert_eq!(lab.snapshot("").workspaces, before.roots);
    let update = |revision: &str, change: Value| {
        lab.relay(json!({"op":"directory_update","revision":revision,"change":change}))
    };
    {
        let _edit = Config::edit_lock(&lab.dir.path().join("config.toml")).unwrap();
        assert!(
            !update(&before.revision, json!({"Full":true}))
                .error
                .is_empty()
        );
        assert!(!policy().full);
    }
    assert!(
        update(&before.revision, json!({"Full":true}))
            .error
            .is_empty()
    );
    assert!(
        !update(&before.revision, json!({"Full":false}))
            .error
            .is_empty()
    );
    assert!(
        update(&policy().revision, json!({"Revoke":before.roots[0]}))
            .error
            .is_empty()
    );
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let after = lab.snapshot("").directory_policy.unwrap();
    assert!(after.full && after.roots.is_empty());
    assert_eq!(after.default, before.default);
    assert!(
        fs::read_to_string(lab.dir.path().join("config.toml"))
            .unwrap()
            .contains("# keep")
    );
    let call = |name: &str, args: Value| {
        lab.relay(json!({"op":"coordinate","request":{"name":name,"args":args,"source":"test","agent":"cell","message_id":""}}))
    };
    let project = root.path().join("new");
    assert!(
        call(
            "add_workspace",
            json!({"path":project,"create_if_missing":true})
        )
        .error
        .is_empty()
    );
    for tool in ["search_directories", "browse_directories"] {
        assert!(call(tool, json!({"path":root.path()})).text.contains("new"));
    }
    assert!(
        !call("browse_directories", json!({"path":"/etc"}))
            .error
            .is_empty()
    );
    assert!(
        lab.relay(
            json!({"op":"directory_update","revision":after.revision,"change":{"Full":false}})
        )
        .error
        .is_empty()
    );
    assert!(
        !call("add_workspace", json!({"path":project}))
            .error
            .is_empty()
    );
}
