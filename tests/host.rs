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
    fn serve(dir: &tempfile::TempDir) -> Child {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .arg("serve")
            .env("COSMOS_HOME", dir.path())
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !dir.path().join("history.sqlite3").exists() {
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
fn parallel_sessions_queue_cancel_resume_and_fork() {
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
    let f = lab.run(&["fork", &b]);
    assert_eq!(lab.snapshot(&f).entries.len(), 2);
    lab.run(&["set", &f, "archived", "true"]);
    assert!(!lab.run(&["ls"]).contains(&f));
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
    writeln!(input, "{}", json!([1,{"op":"browse","path":"relative"}])).unwrap();
    for v in [999, 1] {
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
fn extension_actions_and_invalid_reload_keep_previous_configuration() {
    let lab = Lab::new(TEMPLATE);
    let id = lab.run(&["new"]);
    assert!(
        lab.run(&["action", &id, "review"])
            .starts_with("Review the working tree")
    );
    fs::write(lab.dir.path().join("config.toml"), "models=[]").unwrap();
    let mut proc = Command::new(env!("CARGO_BIN_EXE_cosmos"))
        .arg("connect")
        .env("COSMOS_HOME", lab.dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = proc.stdin.take().unwrap();
    writeln!(input, "{}", json!([1,{"op":"reload"}])).unwrap();
    writeln!(
        input,
        "{}",
        json!([1,{"op":"sync","id":id,"after":0,"revision":0}])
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
    let lab = Lab::new(&format!(
        "[[models]]\nname='fixture'\nid='fixture'\nurl='http://127.0.0.1:{port}/chat'\n"
    ));
    let provider = thread::spawn(move || {
        for i in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let body = provider_request(&stream);
            assert_eq!(body["tools"].as_array().unwrap().len(), 6);
            let msg = if i == 0 {
                let calls = [
                    ("write",json!({"path":"check.txt","content":"你好"})),
                    ("read",json!({"path":"check.txt"})),
                    ("read",json!({"path":"missing.txt"})),
                    ("edit",json!({"path":"check.txt","old":"你好","new":"你好！"})),
                ].into_iter().enumerate().map(|(i,(name,args))| json!({"index":i,"id":format!("c{i}"),"function":{"name":name,"arguments":args.to_string()}})).collect::<Vec<_>>();
                json!({"choices":[{"delta":{"tool_calls":calls},"finish_reason":"tool_calls"}]})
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
    provider.join().unwrap();
    let s = lab.snapshot(&id);
    assert_eq!(s.sessions[0].tokens, 42);
    assert_eq!(s.entries.last().unwrap().text, "完成");
    assert_eq!(
        fs::read_to_string(lab.dir.path().join("check.txt")).unwrap(),
        "你好！"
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
            json!([1,{"op":"provider","action":action,"value":value}])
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
    assert!(provider("remove_channel", channel.id.clone()).is_empty());
    assert!(!lab.snapshot(&id).catalog.metadata.contains_key(&name));
}

#[test]
fn configuration_rejects_ambiguous_names() {
    assert!(Config::parse(TEMPLATE).is_ok());
    assert!(Config::parse(&format!("{TEMPLATE}\n[[extensions]]\nslot='tool'\nname='edit'\ncommand='echo a'\ndescription='b'")).is_err());
    assert!(Config::parse(&TEMPLATE.replace("OpenAI", "DeepSeek")).is_err());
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
