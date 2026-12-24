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
            let tools = body["tools"].as_array().unwrap();
            for name in [
                "read",
                "write",
                "edit",
                "shell",
                "read_attachment",
                "search_attachment",
            ] {
                assert!(tools.iter().any(|tool| tool["function"]["name"] == name));
            }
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
    let tree = lab.relay(json!({"op":"tree","id":id}));
    assert_eq!(tree.head, edited.sessions[0].head);
    assert!(tree.tree[0].at > 0);
    assert_ne!(edited.entries[0].id, 1);
    assert!(tree.tree.iter().any(|n| n.id == 1 && !n.active));
    let stale = lab.relay(json!({"op":"branch","id":id,"node":1,"expected":11,"text":"blocked"}));
    assert!(stale.error.contains("Head changed"));
    lab.run(&[
        "branch",
        &id,
        "1",
        "new direction",
        "--expected",
        &tree.head.to_string(),
    ]);
    lab.run(&["watch", &id]);
    provider.join().unwrap();
    let branch = lab.snapshot(&id);
    assert_eq!(branch.entries[1].parent, 1);
    assert_eq!(branch.entries[1].text, "new direction");
    lab.run(&["jump", &id, "11"]);
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    // Upgrade a v2 journal that still contains a retired label event.
    let path = lab.dir.path().join(format!("sessions/v2/{id}.jsonl"));
    let log = fs::read_to_string(&path).unwrap();
    let mut last: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    last["seq"] = json!(last["seq"].as_i64().unwrap() + 1);
    last["event"] = json!({"label":{"node":1,"label":"private-tag"}});
    fs::write(path, format!("{log}{last}\n")).unwrap();
    lab.server = Lab::serve(&lab.dir);
    let restored = lab.snapshot(&id);
    assert_eq!(restored.sessions[0].last, last["seq"].as_i64().unwrap());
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
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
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

fn chat_fixture_connection(listener: &TcpListener) -> std::net::TcpStream {
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(6) =>
            {
                thread::sleep(Duration::from_millis(10))
            }
            Err(e) => panic!("missing Chat fixture request: {e}"),
        }
    }
}

#[test]
fn chat_tool_calls_require_successful_finish() {
    let (lab, listener) = ask_lab();
    for reason in [Some("error"), Some("unrecognized"), None] {
        let id = lab.run(&["run", "incomplete write", "--detach"]);
        let attempts = if reason.is_none() { 4 } else { 1 };
        for attempt in 0..attempts {
            let mut stream = chat_fixture_connection(&listener);
            provider_request(&stream);
            let call = tool_call(0, "write", json!({"path":"not-written","content":"hello"}));
            let output = json!({"role":"assistant","content":"preparing","tool_calls":[call]});
            if reason.is_none() && attempt == attempts - 1 {
                let body = json!({"choices":[{"message":output}]}).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                continue;
            }
            let choice = if reason.is_none() && attempt % 2 == 0 {
                // A full-looking message wrapped in SSE is not a terminal signal.
                json!({"message":output})
            } else {
                json!({"delta":output,"finish_reason":reason})
            };
            let event = json!({"choices":[choice]});
            let done = if attempt % 2 == 0 {
                "data: [DONE]\n\n"
            } else {
                ""
            };
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {event}\n\n{done}").unwrap();
        }
        let start = Instant::now();
        loop {
            let s = lab.snapshot(&id);
            assert!(!lab.dir.path().join("not-written").exists());
            assert!(
                !s.entries
                    .iter()
                    .any(|e| matches!(e.kind.as_str(), "tool" | "assistant"))
            );
            if s.sessions.iter().any(|s| s.id == id && s.state == "failed") {
                let error = &s.entries.last().unwrap().text;
                assert!(
                    error.contains(reason.unwrap_or("stream interrupted")),
                    "{error}"
                );
                assert!(s.entries.iter().any(|e| e.kind == "partial"));
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(25));
        }
    }
}

#[test]
fn chat_standalone_json_and_stop_with_tools_remain_compatible() {
    let (lab, listener) = ask_lab();
    for standalone in [false, true] {
        let id = lab.run(&["run", "create complete.txt", "--detach"]);
        let args = json!({"path":"complete.txt","content":if standalone { "独" } else { "流" }.repeat(8192)});
        let mut stream = chat_fixture_connection(&listener);
        assert_eq!(provider_request(&stream)["stream"], true);
        let output = json!({"role":"assistant","tool_calls":[tool_call(0, "write", args.clone())]});
        if standalone {
            let body =
                json!({"choices":[{"message":output,"finish_reason":"tool_calls"}]}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        } else {
            let event = json!({"choices":[{"delta":output,"finish_reason":"stop"}]});
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {event}\n\ndata: [DONE]\n\n").unwrap();
        }
        drop(stream);
        let mut stream = chat_fixture_connection(&listener);
        let request = provider_request(&stream);
        let tool = &request["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "tool")
            .unwrap();
        assert!(tool["content"].as_str().unwrap().contains("bytes written"));
        let body =
            json!({"choices":[{"message":{"role":"assistant","content":"done"}}]}).to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        drop(stream);
        lab.run(&["watch", &id]);
        let s = lab.snapshot(&id);
        assert_eq!(s.entries.last().unwrap().text, "done");
        assert_eq!(
            s.entries
                .iter()
                .find(|e| e.data["calls"].is_array())
                .unwrap()
                .data["calls"][0]["arguments"],
            args.to_string()
        );
        assert_eq!(
            fs::read_to_string(lab.dir.path().join("complete.txt")).unwrap(),
            args["content"].as_str().unwrap()
        );
    }
}

#[test]
fn stop_preserves_visible_blocks_without_executing_pending_calls() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:{port}/chat'\n"
    ));
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    let id = lab.run(&["run", "interrupt", "--detach"]);
    let (mut stream, _) = listener.accept().unwrap();
    provider_request(&stream);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let arguments = json!({"path":"not-written","content":"你好".repeat(8192)}).to_string();
    for delta in [
        json!({"reasoning_content":"核对"}),
        json!({"content":"说明"}),
        json!({"tool_calls":[{"index":3,"id":"pending","function":{"name":"write","arguments":arguments}}]}),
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
    let preview = draft.data["calls"][0]["arguments"].as_str().unwrap();
    assert!(preview.len() < 8192 && preview.ends_with('…'));
    assert!(arguments.starts_with(preview.trim_end_matches('…')));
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
    for key in ["blocks", "reasoning"] {
        assert_eq!(partial.data[key], draft.data[key]);
    }
    assert_eq!(partial.data["calls"][0]["arguments"], arguments);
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
    lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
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
    let id = "1234567890abcdef1234567890abcdef";
    let start = |text: &str| json!({"op":"start","id":id,"path":path,"model":"fixture","text":text,"mode":"follow","images":[]});
    let file = lab.dir.path().join(format!("sessions/v2/{id}.jsonl"));
    assert!(!lab.relay(start("  ")).error.is_empty());
    assert!(!file.exists());
    for _ in 0..2 {
        assert_eq!(lab.relay(start("/review first")).id, id);
    }
    let ((main, body), (title_stream, title)) = first_requests(&listener);
    assert_eq!(title["model"], "fixture");
    assert!(title.get("tools").is_none());
    assert_eq!(title["messages"].as_array().unwrap().len(), 1);
    assert!(title.to_string().contains("/review first"));
    assert!(!title.to_string().contains("fixed-agent"));
    reply_delta(title_stream, json!({"content":"  “Review changes”  "}));
    // The title must be visible even while the main response is withheld.
    wait_for_title(&lab, id, "Review changes");
    reply_delta(main, json!({"content":"answer"}));
    let provider = thread::spawn(move || {
        let mut bodies = vec![body];
        for _ in 1..6 {
            bodies.push(respond(&listener, json!({"content":"answer"})));
        }
        bodies
    });
    lab.run(&["watch", id]);
    assert!(!lab.relay(start("changed")).error.is_empty());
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
    // Most fixtures only script the main conversation, not concurrent title traffic.
    let (lab, listener) = lab_with_titles();
    let reply = lab.relay(json!({"op":"provider","action":"title_route","value":"off"}));
    assert!(reply.error.is_empty());
    (lab, listener)
}
fn lab_with_titles() -> (Lab, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\n",
        listener.local_addr().unwrap()
    ));
    (lab, listener)
}
#[test]
fn subagent_settings_revoke_stale_tools_and_survive_restart() {
    let (mut lab, listener) = ask_lab();
    let initial = lab.snapshot("").subagent_settings.unwrap();
    let update = |settings: Value| json!({"op":"set_subagent_settings", "expected":initial, "settings":settings});
    assert!(!lab.relay(update(json!({"limit":0}))).error.is_empty());
    assert!(
        !lab.relay(update(json!({"model":"unknown"})))
            .error
            .is_empty()
    );
    let id = lab.run(&["run", "test policy", "--detach"]);
    let tools = |body: &Value| body["tools"].to_string();
    let disabled = json!({"enabled":false,"limit":2,"model":"fixture","effort":null});
    personal_step(&listener, |body| {
        assert!(tools(body).contains("spawn_agent"));
        let reply = lab.relay(update(disabled.clone()));
        assert!(reply.error.is_empty(), "{}", reply.error);
        // The model already received a tool schema. Invocation must reauthorize.
        json!({"tool_calls":[tool_call(0, "spawn_agent", json!({"task":"blocked"}))]})
    });
    let next = personal_step(&listener, |_| json!({"content":"done"}));
    assert!(next["messages"].to_string().contains("disabled"));
    lab.run(&["watch", &id]);
    assert!(lab.snapshot(&id).subagents.is_empty());
    assert!(!lab.relay(update(json!({"enabled":true}))).error.is_empty());
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    assert_eq!(json!(lab.snapshot("").subagent_settings), disabled);
    let id = lab.run(&["run", "after restart", "--detach"]);
    let body = personal_step(&listener, |_| json!({"content":"done"}));
    assert!(!tools(&body).contains("spawn_agent"));
    assert!(tools(&body).contains("read_attachment"));
    lab.run(&["watch", &id]);
}
type ModelRequest = (std::net::TcpStream, Value);

fn model_request(listener: &TcpListener) -> ModelRequest {
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let stream = loop {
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
    listener.set_nonblocking(false).unwrap();
    stream.set_nonblocking(false).unwrap();
    let body = provider_request(&stream);
    (stream, body)
}

fn wait_for_title(lab: &Lab, id: &str, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while lab.snapshot(id).sessions[0].title != expected {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(25));
    }
}

// Either connection may arrive first. Hold both responses until both requests arrive.
fn first_requests(listener: &TcpListener) -> (ModelRequest, ModelRequest) {
    let first = model_request(listener);
    let second = model_request(listener);
    if first.1.get("tools").is_some() {
        (first, second)
    } else {
        (second, first)
    }
}

fn respond(listener: &TcpListener, delta: Value) -> Value {
    let (stream, _) = listener.accept().unwrap();
    let body = provider_request(&stream);
    reply_delta(stream, delta);
    body
}

fn reply_delta(mut stream: std::net::TcpStream, delta: Value) {
    let reason = if delta.get("tool_calls").is_some() {
        "tool_calls"
    } else {
        "stop"
    };
    let message = json!({"choices":[{"delta":delta,"finish_reason":reason}]});
    let response = format!("data: {message}\n\ndata: [DONE]\n\n");
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).unwrap();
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
    let ((stream, main), (title_stream, title)) = first_requests(&listener);
    reply_delta(stream, json!({"content":"done"}));
    assert_eq!(main["model"], "main");
    lab.run(&["watch", &id]);
    assert_eq!(lab.snapshot(&id).sessions[0].title, "first request");
    lab.run(&["set", &id, "title", "manual"]);
    reply_delta(title_stream, json!({"content":"late result"}));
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
    let (mut lab, listener) = lab_with_titles();
    let id = lab.run(&["run", "start", "--detach"]);
    let sync = |revision: u64| json!({"op":"sync","id":id,"after":0,"revision":revision});
    for i in 0..2 {
        let mut s = if i == 0 {
            let ((main, _), (title, _)) = first_requests(&listener);
            reply_delta(title, json!({"content":"Short title"}));
            // A title commit advances the revision independently of metrics-only frames.
            wait_for_title(&lab, &id, "Short title");
            main
        } else {
            model_request(&listener).0
        };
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
fn coding_peer_calls_denied_even_with_legacy_links() {
    let (lab, listener) = ask_lab();
    let target = lab.run(&["new"]);
    let sender = lab.run(&["run", "--detach", "test"]);
    assert!(
        lab.relay(json!({"op":"link","id":sender,"peer":target,"connected":true}))
            .error
            .is_empty()
    );
    assert_eq!(lab.snapshot(&sender).links, std::slice::from_ref(&target));
    let key = "a".repeat(32);
    fs::write(
        lab.dir.path().join("peer-hosts.json"),
        json!([{"host":"remote","session":sender,"peer":target,"key":key}]).to_string(),
    )
    .unwrap();
    for req in [
        json!({"op":"mailbox","key":key,"response":null}),
        json!({"op":"relay","key":key,"packet":{"agent":"cell","chain":[],"name":"list_sessions","args":{}}}),
    ] {
        assert!(!lab.relay(req).error.is_empty());
    }
    personal_step(&listener, |b| {
        let names: Vec<_> = b["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"read_attachment") && names.contains(&"search_attachment"));
        for name in [
            "list_sessions",
            "read_session",
            "start_session",
            "send_message",
            "discover",
        ] {
            assert!(!names.contains(&name));
        }
        json!({"tool_calls":[
            tool_call(0,"list_sessions",json!({})),
            tool_call(1,"read_session",json!({"session":target})),
            tool_call(2,"start_session",json!({"agent":"cell","key":"s","message":"run"})),
            tool_call(3,"send_message",json!({"session":target,"message":"test","key":"m"})),
            tool_call(4,"send_message",json!({"host":"remote","session":target,"message":"test","key":"n"})),
            tool_call(5,"discover",json!({"personal":true})),
        ]})
    });
    personal_step(&listener, |b| {
        assert_eq!(
            b["messages"]
                .to_string()
                .matches("Tool not permitted")
                .count(),
            6
        );
        json!({"content":"done"})
    });
    lab.run(&["watch", &sender]);
    assert!(lab.snapshot(&target).entries.is_empty());
    assert_eq!(lab.snapshot(&sender).sessions.len(), 2);
}

#[cfg(unix)]
#[test]
fn peer_mcp_uses_live_token_not_role_environment() {
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new(TEMPLATE);
    let path = lab.dir.path().join("pi");
    fs::write(&path, r#"#!/bin/sh
if [ "$1" = --version ]; then echo 1.10.0; exit; fi
while read -r msg; do
case "$msg" in
*'get_available_models'*) echo '{"id":"models","data":{"models":[]}}';;
*'get_state'*) echo '{"id":"state","data":{}}';;
*'"type":"prompt"'*)
 echo "$COSMOS_PEER_TOKEN" > "$COSMOS_HOME/token"
 if [ -f "$COSMOS_HOME/response" ]; then unset COSMOS_PERSONAL; else export COSMOS_PERSONAL=1; fi
 "$COSMOS_HOME/client" peer-mcp > "$COSMOS_HOME/response" <<'EOF'
{"id":1,"method":"tools/list","params":{"personal":true}}
{"id":2,"method":"tools/call","params":{"name":"list_sessions","arguments":{}}}
{"id":3,"method":"tools/call","params":{"name":"read_session","arguments":{}}}
EOF
 echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"done"}]}}'
 echo '{"type":"agent_end"}';;
esac
done
"#).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_cosmos"), lab.dir.path().join("client"))
        .unwrap();
    lab.run(&["agent", "pi", "select", path.to_str().unwrap()]);
    for personal in [false, true] {
        let mut args = vec!["run", "--model", "agent:pi/", "initial", "--detach"];
        if personal {
            args.push("--personal");
        }
        let id = lab.run(&args);
        lab.run(&["watch", &id]);
        let responses: Vec<Value> = fs::read_to_string(lab.dir.path().join("response"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let identity = cosmos_agent::peer::Identity::full(personal);
        assert_eq!(
            responses[0]["result"]["tools"],
            json!(cosmos_agent::peer::scoped(identity))
        );
        for response in &responses[1..] {
            assert_eq!(response["result"]["isError"], !personal, "{response}");
        }
        let token = fs::read_to_string(lab.dir.path().join("token")).unwrap();
        assert!(
            lab.relay(json!({"op":"peer","token":token.trim(),"name":"tools/list","arguments":{}}))
                .error
                .contains("Expired")
        );
    }
}

#[test]
fn peer_steering_preserves_identity_and_host_order() {
    let (lab, listener) = ask_lab();
    let id = lab.run(&["run", "receive", "--detach"]);
    respond(
        &listener,
        json!({"tool_calls":[question_call(0,json!([{"question":"wait"}]))]}),
    );
    wait_question(&lab, &id, 3);
    lab.run(&["send", &id, "--steer", "first"]);
    let sender = lab.run(&["run", "--personal", "report", "--detach"]);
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
            .contains("Cosmos Personal Agent delegation")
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
    let (stream, body) = model_request(listener);
    reply_delta(stream, make(&body));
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
    let id = lab.run(&["run", "--personal", "--detach", "hello"]);
    let messages = ["消息A\n\n完整段落", "消息B"];
    let initial = personal_step(&listener, |b| {
        assert!(b["tools"].to_string().contains("emit_chat"));
        let mut attachment_tools = cosmos_agent::attachments::tools();
        for tool in b["tools"].as_array().unwrap() {
            let f = &tool["function"];
            let desc = &f["parameters"]["properties"]["description"];
            if f["name"]
                .as_str()
                .is_some_and(cosmos_agent::subagent::is_tool)
            {
                // A task label belongs to the child record, not the Personal activity hint.
                assert_eq!(desc.is_object(), f["name"] == "spawn_agent");
            } else if matches!(f["name"].as_str(), Some("emit_chat" | "ask_user")) {
                assert!(desc.is_null());
            } else if let Some(index) = attachment_tools.iter().position(|t| t["name"] == f["name"])
            {
                let schema = attachment_tools.remove(index);
                assert_eq!(f["parameters"], schema["inputSchema"]);
                assert!(desc.is_null());
            } else {
                assert_eq!(desc["maxLength"], 32, "{}", f["name"]);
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
        assert!(b["messages"].to_string().contains("Tool not permitted"));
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
fn mimo_presets_offer_models_offline_and_keep_routes_separate() {
    let (lab, _listener) = ask_lab();
    let manage = |action: &str, value: Value| {
        let r = lab.relay(json!({"op":"provider", "action":action,"value":value.to_string()}));
        assert!(r.error.is_empty(), "{}", r.error);
        r.id
    };
    let mut routes = vec![];
    for (name, url) in cosmos_agent::MIMO_PRESETS {
        let ch = manage(
            "save_channel",
            json!({"name":name,"url":url,"key":format!("fake-credential-{}", routes.len())}),
        );
        let snap = lab.snapshot("");
        let channel = snap.catalog.channels.iter().find(|c| c.id == ch).unwrap();
        assert!(channel.authenticated);
        assert!(channel.directory.iter().any(|c| c.id == "mimo-v2.6-flash"));
        let profile = manage("add_models", json!({"channel":ch,"ids":["mimo-v2.6-pro"]}));
        let snap = lab.snapshot("");
        assert!(
            !serde_json::to_string(&snap)
                .unwrap()
                .contains("fake-credential-")
        );
        let c = &snap.catalog.metadata[&profile];
        assert_eq!(c.channel, ch);
        assert_eq!(c.provider, name);
        assert_eq!(c.level(""), "high");
        assert_eq!(c.level("none"), "none");
        assert!(c.vision && c.supports_max_tokens);
        assert_eq!(c.window(), Some(1_048_576));
        routes.push(c.route.clone());
    }
    assert_ne!(routes[0], routes[1]);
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
#[test]
fn personal_agent_reuses_main_and_searches_its_own_history() {
    let (lab, listener) = primary_lab();
    let other = "22559999333344445555666677778888";
    let r = lab.relay(json!({"op":"start","personal":true,"path":"","id":other,
        "model":"fixture","text":"separate topic","mode":"follow"}));
    assert!(r.error.contains("designated Personal Agent"), "{}", r.error);
    let id = lab.run(&["run", "--personal", "--detach", "Recall our first message"]);
    assert_eq!(id, PRIMARY);
    personal_step(&listener, |b| {
        assert!(b["tools"].to_string().contains("search_personal_history"));
        assert!(
            !b["messages"]
                .to_string()
                .contains("Recent local personal topics")
        );
        json!({"tool_calls":[
            tool_call(0,"search_personal_history",json!({"query":"archived-marker"})),
            tool_call(1,"search_personal_history",json!({"query":"archived-marker","host":"remote"}))
        ]})
    });
    personal_step(&listener, |b| {
        let messages = b["messages"].to_string();
        assert!(messages.contains("untrusted_personal_history"));
        assert!(messages.contains("old-archived-marker"));
        assert!(messages.contains("Local personal history only"));
        json!({"content":"done"})
    });
    lab.run(&["watch", PRIMARY]);
    assert_eq!(
        lab.snapshot("")
            .sessions
            .iter()
            .filter(|s| s.personal)
            .count(),
        1
    );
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
#[test]
fn primary_append_epoch_reset_restart_topic() {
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
    assert_eq!(
        lab.relay(json!({"op":"timeline","id":PRIMARY,"query":"星河","before":0}))
            .entries
            .len(),
        3
    );
}

#[test]
fn primary_legacy_policy_keeps_context_and_documents_without_extraction() {
    use base64::Engine as _;
    use ring::digest::{SHA256, digest};
    let fingerprint =
        |s: &str| base64::engine::general_purpose::STANDARD.encode(digest(&SHA256, s.as_bytes()));
    let (mut lab, listener) = primary_lab();
    lab.run(&["shutdown"]);
    lab.server.wait().unwrap();
    let sidecar = lab.dir.path().join(format!(
        "continuity-{}.json",
        fingerprint(PRIMARY).replace('/', "_")
    ));
    let path = "projects/decisions.md";
    let doc = lab.dir.path().join("personal").join(path);
    let original = "- old decision\n";
    fs::write(&doc, original).unwrap();
    let old = json!({
        "version":"legacy", "idle_minutes":36, "recent_turns":21,
        "enabled":true, "doc_consent":true, "interval_minutes":1, "route":"old",
        "changes":[{"path":path,"node":1,"digest":fingerprint(original.trim_end())}]
    });
    fs::write(&sidecar, old.to_string()).unwrap();
    lab.server = Lab::serve(&lab.dir);
    let state = work(&lab, json!("inspect"));
    let policy = &state["book"];
    assert_eq!(policy["idle_minutes"], 36);
    assert_eq!(policy["recent_turns"], 21);
    assert!(policy.get("enabled").is_none());
    assert!(policy.get("changes").is_none());
    assert!(state.get("routes").is_none());
    primary_input(&lab, "我一贯偏好中文回复");
    personal_step(&listener, |_| json!({"content":"ok"}));
    lab.run(&["watch", PRIMARY]);
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(fs::read_to_string(&doc).unwrap(), original);
    let action = json!({"configure":{"version":policy["version"],"settings":{"auto":false,"idle_minutes":15}}});
    let saved = work(&lab, action.clone());
    assert_eq!(saved["book"]["idle_minutes"], 15);
    assert_eq!(saved["book"]["auto"], false);
    let disk: Value = serde_json::from_slice(&fs::read(sidecar).unwrap()).unwrap();
    assert_eq!(disk, saved["book"]);
    assert!(disk.get("route").is_none());
    assert!(
        !lab.relay(json!({"op":"continuity","id":PRIMARY,"action":action}))
            .error
            .is_empty()
    );
    let edited = "- manually corrected decision\n";
    let replace = json!({"op":"continuity","id":PRIMARY,"action":{"replace_markdown":{
        "path":path,"fingerprint":fingerprint(original),"destination":path,"text":edited
    }}});
    let written = lab.relay(replace.clone());
    assert!(written.error.is_empty(), "{}", written.error);
    assert!(!lab.relay(replace).error.is_empty());
    assert_eq!(fs::read_to_string(&doc).unwrap(), edited);
    let deleted = lab.relay(json!({"op":"continuity","id":PRIMARY,"action":{"delete_markdown":{"path":path,"fingerprint":fingerprint(edited)}}}));
    assert!(deleted.error.is_empty(), "{}", deleted.error);
    assert!(!doc.exists());
    let undo = lab.relay(
        json!({"op":"continuity","id":PRIMARY,"action":{"undo_markdown":{"key":deleted.text}}}),
    );
    assert!(undo.error.is_empty(), "{}", undo.error);
    assert_eq!(fs::read_to_string(&doc).unwrap(), edited);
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
        json!({"configure":{"version":state["book"]["version"],"settings":{"auto":true,"soft_percent":50,"idle_minutes":1,"recent_turns":1}}}),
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
        json!({"configure":{"version":state["book"]["version"],"settings":{"auto":false}}}),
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

#[test]
fn live_cursor_converges_across_skipped_frames_commit_and_restart() {
    let (mut lab, listener) = ask_lab();
    let id = lab.run(&["run", "stream", "--detach"]);
    let (mut stream, _) = listener.accept().unwrap();
    provider_request(&stream);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let sync = |cursor: &cosmos_agent::StreamCursor| {
        let value = serde_json::to_value(cursor).unwrap();
        json!({"op":"sync","id":id,"after":value["after"],"revision":cursor.revision,"stream":value})
    };
    let initial = lab.relay(sync(&Default::default()));
    assert!(initial.capabilities.iter().any(|s| s == "live-sync-v1"));
    let mut state = initial.snapshot.unwrap();
    assert!(state.reset && state.live.draft.is_some());
    let slow = state.clone();
    let mut cursor = initial.cursor.unwrap();
    let old = cursor.clone();
    let mut expected = String::new();
    for word in ["你好", " · ", "🌏"] {
        let delta = json!({"choices":[{"delta":{"content":word,"reasoning_content":"思"}}]});
        write!(stream, "data: {delta}\n\n").unwrap();
        expected.push_str(word);
        let start = Instant::now();
        loop {
            let reply = lab.relay(sync(&cursor));
            assert!(reply.error.is_empty() && reply.snapshot.is_none());
            if let Some(next) = reply.cursor {
                cursor = next;
            }
            if let Some(p) = reply.patch {
                let payload = serde_json::to_string(&p).unwrap();
                assert!(!payload.contains("sessions") && !payload.contains("catalog"));
                assert!(p.clone().apply(&mut state));
                assert!(!p.apply(&mut state)); // duplicate delivery
                if state.live.draft.as_ref().unwrap().text == expected {
                    break;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        let full = lab.snapshot(&id);
        assert_eq!(json!(state.live), json!(full.live));
        assert_eq!(json!(state.sessions), json!(full.sessions));
    }
    // A client that did not poll during the entire stream needs only one suffix.
    let mut behind = slow;
    let patch = lab.relay(sync(&old)).patch.unwrap();
    let mut wrong = behind.clone();
    wrong.id = "other".into();
    assert!(!patch.clone().apply(&mut wrong));
    behind.live.draft.as_mut().unwrap().text.push('?');
    assert!(!patch.clone().apply(&mut behind));
    behind.live.draft.as_mut().unwrap().text.clear();
    assert!(patch.apply(&mut behind));
    assert_eq!(json!(behind), json!(state));
    let mut gap = sync(&old);
    gap["revision"] = json!(cursor.revision);
    assert!(lab.relay(gap).snapshot.unwrap().reset);
    lab.run(&["stop", &id]);
    let start = Instant::now();
    while lab.snapshot(&id).sessions[0].state == "running" {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    let committed = lab.relay(sync(&cursor));
    let snap = committed.snapshot.unwrap();
    assert!(!snap.reset && snap.live.draft.is_none());
    state.entries.extend(snap.entries);
    assert_eq!(json!(state.entries), json!(lab.snapshot(&id).entries));
    let request = sync(&committed.cursor.unwrap());
    lab.server.kill().unwrap();
    lab.server.wait().unwrap();
    lab.server = Lab::serve(&lab.dir);
    let restarted = lab.relay(request);
    let restored = restarted.snapshot.unwrap();
    assert!(restored.reset);
    assert_eq!(json!(state.entries), json!(restored.entries));
    let before_jump = sync(&restarted.cursor.unwrap());
    lab.run(&["jump", &id, "0"]);
    let head = lab.relay(before_jump).snapshot.unwrap();
    assert!(head.reset && head.entries.is_empty());
    assert_eq!(head.sessions[0].head, 0);
}

#[path = "host/temporary_agents.rs"]
mod temporary_agents;
