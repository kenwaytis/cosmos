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
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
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
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["tools"].as_array().unwrap().len(), 4);
            let msg = if i == 0 {
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"x","function":{"name":"write","arguments":json!({"path":"check.txt","content":"你好"}).to_string()}}]},"finish_reason":"tool_calls"}]})
            } else {
                let last = body["messages"].as_array().unwrap().last().unwrap();
                assert_eq!(last["tool_call_id"], "x");
                assert!(last["content"].as_str().unwrap().contains("bytes written"));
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
        "你好"
    );
}
#[test]
fn configuration_rejects_ambiguous_names() {
    assert!(Config::parse(TEMPLATE).is_ok());
    assert!(Config::parse(&format!("{TEMPLATE}\n[[extensions]]\nslot='tool'\nname='edit'\ncommand='echo a'\ndescription='b'")).is_err());
    assert!(Config::parse(&TEMPLATE.replace("OpenAI", "DeepSeek")).is_err());
}
