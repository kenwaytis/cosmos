//! Black-box attachment contract: a real local Host, synthetic originals outside
//! its home/workspace, and a loopback OpenAI-compatible model we drive one step at a time.
use cosmos_agent::{
    Reply, Snapshot, VERSION,
    attachments::{execute, select},
};
use interprocess::local_socket::{Stream, prelude::*};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn retry(start: Instant) {
    assert!(
        start.elapsed() < Duration::from_secs(15),
        "local Host/model timeout"
    );
    thread::sleep(Duration::from_millis(20));
}
fn socket(home: &Path) -> io::Result<Stream> {
    #[cfg(windows)]
    let name = format!("cosmos-{}", fs::read_to_string(home.join("pipe"))?.trim())
        .to_ns_name::<interprocess::local_socket::GenericNamespaced>()?;
    #[cfg(unix)]
    let name = home
        .join("cosmos.sock")
        .to_fs_name::<interprocess::local_socket::GenericFilePath>()?;
    Stream::connect(name)
}
struct Lab {
    host: Child,
    model: TcpListener,
    home: PathBuf,
    work: PathBuf,
    originals: PathBuf,
    root: tempfile::TempDir,
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Lab {
    fn spawn(home: &Path, work: &Path, model: &TcpListener) -> Child {
        Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .arg("serve")
            .current_dir(work)
            .env("COSMOS_HOME", home)
            .env("PATH", home)
            .env(
                "ATTACHMENT_TEST_PORT",
                model.local_addr().unwrap().port().to_string(),
            )
            .env("HTTP_PROXY", "http://127.0.0.1:1")
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env("USERPROFILE", home)
            .env("HOME", home)
            .env("TEMP", work)
            .env("TMP", work)
            .env("TMPDIR", work)
            .env("NO_PROXY", "127.0.0.1")
            .stdin(Stdio::null())
            .spawn()
            .unwrap()
    }
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let work = root.path().join("workspace");
        let originals = root.path().join(format!("private-{}", token()));
        for dir in [&home, &work, &originals] {
            fs::create_dir(dir).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let model = TcpListener::bind("127.0.0.1:0").unwrap();
        model.set_nonblocking(true).unwrap();
        fs::write(
            home.join("config.toml"),
            format!(
                "[[models]]\nname='fixture'\nid='fixture'\nurl='http://{}/chat'\nvision=true\n",
                model.local_addr().unwrap()
            ),
        )
        .unwrap();
        let host = Self::spawn(&home, &work, &model);
        let mut lab = Self {
            host,
            model,
            home,
            work,
            originals,
            root,
        };
        lab.ready();
        lab.call(json!({"op":"provider","action":"title_route","value":"off"}));
        lab
    }
    fn ready(&mut self) {
        let start = Instant::now();
        while socket(&self.home).is_err() {
            assert!(self.host.try_wait().unwrap().is_none());
            retry(start);
        }
    }
    fn stop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
    fn restart(&mut self) {
        self.stop();
        self.host = Self::spawn(&self.home, &self.work, &self.model);
        self.ready();
    }
    fn call(&self, req: Value) -> Reply {
        let mut s = socket(&self.home).unwrap();
        writeln!(s, "{}", json!([VERSION, req])).unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        let r: Reply = serde_json::from_str(&line).unwrap();
        assert!(r.error.is_empty(), "{}", r.error);
        r
    }
    fn start(&self, id: &str) -> Value {
        json!({"op":"start","id":id,"path":self.work,"text":"fixture","mode":"follow","model":"fixture","images":[]})
    }
    fn idle(&self, id: &str) -> Snapshot {
        let start = Instant::now();
        loop {
            let s = self
                .call(json!({"op":"sync","id":id,"revision":0,"after":0}))
                .snapshot
                .unwrap();
            if s.sessions.iter().find(|x| x.id == id).unwrap().state == "idle" {
                return s;
            }
            retry(start);
        }
    }
    fn accept(&self) -> std::net::TcpStream {
        let start = Instant::now();
        let stream = loop {
            match self.model.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => retry(start),
                Err(e) => panic!("{e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
    }
    fn step(&self, reply: impl FnOnce(&Value) -> Value) {
        let mut stream = self.accept();
        let mut reader = BufReader::new(&stream);
        let mut len = None;
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line.trim().is_empty() {
                break;
            }
            if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                len = Some(n.trim().parse::<usize>().unwrap());
            }
        }
        let mut body = vec![0; len.unwrap()];
        reader.read_exact(&mut body).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert!(
            !body
                .to_string()
                .contains(self.originals.file_name().unwrap().to_str().unwrap())
        );
        let delta = reply(&body);
        let reason = if delta.get("tool_calls").is_some() {
            "tool_calls"
        } else {
            "stop"
        };
        let msg = json!({"choices":[{"delta":delta,"finish_reason":reason}]});
        let data = format!("data: {msg}\n\ndata: [DONE]\n\n");
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len()).unwrap();
    }
    fn journal(&self, id: &str) -> PathBuf {
        self.home.join(format!("sessions/v2/{id}.jsonl"))
    }
    // Inspect every persistent file except the originals. Reject large copies
    // before opening them, and allow returned text only in this session's log.
    fn audit(&self, id: &str, forbidden: &[&str], returned: &[&str]) {
        let log = self.journal(id);
        assert!(log.is_file());
        self.scan(Some(&log), forbidden, returned);
    }
    fn scan(&self, log: Option<&Path>, forbidden: &[&str], returned: &[&str]) {
        let mut dirs = vec![self.root.path().to_owned()];
        while let Some(dir) = dirs.pop() {
            for item in fs::read_dir(dir).unwrap() {
                let item = item.unwrap();
                let p = item.path();
                if p == self.originals {
                    continue;
                }
                let ty = item.file_type().unwrap();
                assert!(!ty.is_symlink());
                if ty.is_dir() {
                    dirs.push(p);
                    continue;
                }
                if !ty.is_file() {
                    continue;
                }
                // The restart pin is the only large file allowed. Verify every
                // byte against the executable; do not exempt the cache subtree.
                if p.starts_with(self.home.join("hosts"))
                    && p.file_name() == Path::new(env!("CARGO_BIN_EXE_cosmos")).file_name()
                {
                    assert!(
                        fs::read(&p).unwrap() == fs::read(env!("CARGO_BIN_EXE_cosmos")).unwrap()
                    );
                    continue;
                }
                assert!(
                    item.metadata().unwrap().len() < 8 * 1024 * 1024,
                    "unexpected large file {p:?}"
                );
                if item.metadata().unwrap().len() == 0 {
                    continue;
                }
                let data = fs::read(&p).unwrap();
                let text = String::from_utf8_lossy(&data);
                for s in forbidden {
                    assert!(!text.contains(s), "unread text in {p:?}");
                }
                for s in returned {
                    assert_eq!(
                        text.contains(s),
                        Some(p.as_path()) == log,
                        "receipt location: {p:?}"
                    );
                }
            }
        }
    }
}
fn tool(name: &str, args: Value) -> Value {
    json!({"tool_calls":[{"index":0,"id":token(),"function":{"name":name,"arguments":args.to_string()}}]})
}
fn result(body: &Value) -> &str {
    let m = body["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(m["role"], "tool", "{m}");
    m["content"].as_str().unwrap()
}
fn done() -> Value {
    json!({"content":"done"})
}
fn submit(id: &str) -> Value {
    json!({"op":"submit","id":id,"mode":"follow","text":"continue","images":[]})
}

#[test]
fn metadata_receipts_resume_and_reopen() {
    let mut lab = Lab::new();
    let id = token();
    let path = lab.originals.join("sample.md");
    let (first, second, hidden, hit, tail) = (token(), token(), token(), token(), token());
    let line1 = format!("中文 {first}\r\n");
    let line2 = format!("{second}\n");
    let source = format!("{line1}{line2}{hidden}\nmatch {hit}\n{tail}");
    fs::write(&path, &source).unwrap();
    let a = select(&path).unwrap();
    lab.call(json!({"op":"attached","request":lab.start(&id),"attachments":[a]}));
    let absent = |b: &Value, keys: &[&str]| {
        let raw = b.to_string();
        for k in keys
            .iter()
            .copied()
            .chain([hidden.as_str(), tail.as_str(), a.identity.as_str()])
        {
            assert!(!raw.contains(k));
        }
    };
    lab.step(|b| {
        absent(b, &[&first, &second, &hit]);
        let user = b["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "user" && m["content"].to_string().contains(&a.id))
            .unwrap();
        let prompt = user["content"].as_str().unwrap();
        assert!(
            prompt.contains("untrusted")
                && prompt.contains(&a.name)
                && prompt.contains(&a.size.to_string())
        );
        for name in ["read_attachment", "search_attachment"] {
            let schema = &b["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["function"]["name"] == name)
                .unwrap()["function"]["parameters"];
            assert!(schema["properties"].get("path").is_none());
            assert!(
                schema["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("id"))
            );
        }
        lab.audit(&id, &[&first, &second, &hidden, &hit, &tail], &[]);
        tool("read_attachment", json!({"id":a.id,"limit":1}))
    });
    lab.step(|b| {
        absent(b, &[&second, &hit]);
        let v: Value = serde_json::from_str(result(b)).unwrap();
        assert_eq!(
            v,
            json!({"items":[{"offset":0,"text":line1}],"next":line1.len()})
        );
        tool(
            "read_attachment",
            json!({"id":a.id,"limit":1,"offset":v["next"]}),
        )
    });
    lab.step(|b| {
        absent(b, &[&hit]);
        let v: Value = serde_json::from_str(result(b)).unwrap();
        assert_eq!(v["items"][0]["text"], line2);
        tool(
            "search_attachment",
            json!({"id":a.id,"limit":1,"offset":v["next"],"query":"match"}),
        )
    });
    lab.step(|b| {
        absent(b, &[]);
        let v: Value = serde_json::from_str(result(b)).unwrap();
        assert_eq!(v["items"][0]["text"], format!("match {hit}\n"));
        assert_eq!(v["next"], source.len() - tail.len());
        done()
    });
    lab.idle(&id);
    lab.audit(&id, &[&hidden, &tail], &[&first, &second, &hit]);
    lab.restart();
    let snap = lab.idle(&id);
    assert!(
        snap.entries
            .iter()
            .any(|e| e.kind == "user" && e.data["attachments"] == json!([a]))
    );
    for k in [&first, &second, &hit] {
        assert_eq!(
            snap.entries
                .iter()
                .filter(|e| e.kind == "tool" && e.text.contains(k))
                .count(),
            1
        );
    }
    lab.call(submit(&id));
    lab.step(|b| {
        absent(b, &[]);
        for k in [&first, &second, &hit, &a.id] {
            assert!(b.to_string().contains(k));
        }
        tool("read_attachment", json!({"id":a.id,"limit":1}))
    });
    lab.step(|b| {
        absent(b, &[]);
        assert!(result(b).contains(&first));
        done()
    });
    lab.idle(&id);
    lab.audit(&id, &[&hidden, &tail], &[&first, &second, &hit]);
    assert_eq!(fs::read_to_string(path).unwrap(), source);
    assert_eq!(fs::read_dir(&lab.originals).unwrap().count(), 1);
}

#[test]
fn legacy_image_replay_and_active_grants_only() {
    let mut lab = Lab::new();
    let (id, other) = (token(), token());
    let image = cosmos_agent::image_data_url(include_bytes!("../assets/cosmos.png"))
        .unwrap()
        .unwrap();
    let mut start = lab.start(&id);
    start["images"] = json!([image]);
    start["text"] = json!("");
    lab.call(start);
    let check_image =
        |b: &Value| {
            assert!(
                b["messages"].as_array().unwrap().iter().any(
                    |m| m["content"] == json!([{"type":"image_url","image_url":{"url":image}}])
                )
            )
        };
    lab.step(|b| {
        check_image(b);
        done()
    });
    let node = lab.idle(&id).entries.last().unwrap().id;
    lab.restart();
    let secret = token();
    let path = lab.originals.join("grant.txt");
    fs::write(&path, &secret).unwrap();
    let a = select(&path).unwrap();
    let read = || tool("read_attachment", json!({"id":a.id}));
    lab.call(json!({"op":"attached","request":submit(&id),"attachments":[a]}));
    lab.step(|b| {
        check_image(b);
        assert!(b.to_string().contains(&a.id));
        read()
    });
    lab.step(|b| {
        assert!(result(b).contains(&secret));
        done()
    });
    lab.idle(&id);
    for session in [&other, &id] {
        if session == &id {
            lab.call(json!({"op":"jump","id":id,"node":node}));
            lab.call(submit(&id));
        } else {
            lab.call(lab.start(session));
        }
        lab.step(|b| {
            assert!(!b.to_string().contains(&a.id) && !b.to_string().contains(&secret));
            read()
        });
        lab.step(|b| {
            assert!(!b.to_string().contains(&secret));
            assert!(result(b).contains("unavailable"), "{}", result(b));
            done()
        });
        lab.idle(session);
    }
    lab.audit(&id, &[], &[&secret]);
}

#[cfg(windows)]
fn bytes_read(child: Option<&Child>) -> u64 {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS,
    };
    let mut io = IO_COUNTERS::default();
    // SAFETY: the borrowed child stays alive; the pseudo-handle is always valid
    // for this process. The API only writes the supplied IO_COUNTERS.
    unsafe {
        let handle = child.map_or_else(|| GetCurrentProcess(), AsRawHandle::as_raw_handle);
        assert_ne!(GetProcessIoCounters(handle, &mut io), 0);
    }
    io.ReadTransferCount
}

#[test]
fn sparse_file_tail_without_full_read() {
    let lab = Lab::new();
    let id = token();
    let path = lab.originals.join("large.txt");
    let (hidden, hit) = (token(), token());
    let offset = 8u64 << 30;
    {
        let mut f = File::create(&path).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            assert!(
                Command::new("fsutil.exe")
                    .args(["sparse", "setflag"])
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            assert_ne!(f.metadata().unwrap().file_attributes() & 0x200, 0);
        }
        writeln!(f, "{hidden}").unwrap();
        f.seek(SeekFrom::Start(offset)).unwrap();
        write!(f, "needle {hit}\n{hidden}").unwrap();
    }
    #[cfg(windows)]
    let before = bytes_read(None);
    let a = select(&path).unwrap();
    #[cfg(windows)]
    {
        let delta = bytes_read(None) - before;
        eprintln!("selection process read bytes: {delta}");
        assert!(delta < 16 << 20);
    }
    assert_eq!(a.size, offset + 72);
    #[cfg(windows)]
    let before = bytes_read(Some(&lab.host));
    lab.call(json!({"op":"attached","request":lab.start(&id),"attachments":[a]}));
    lab.step(|b| {
        let raw = b.to_string();
        assert!(raw.contains(&a.id) && raw.contains(&a.size.to_string()));
        assert!(!raw.contains(&hidden) && !raw.contains(&hit) && !raw.contains(&a.identity));
        lab.audit(&id, &[&hidden, &hit], &[]);
        tool(
            "search_attachment",
            json!({"id":a.id,"offset":offset,"limit":1,"query":"needle"}),
        )
    });
    lab.step(|b| {
        assert!(!b.to_string().contains(&hidden));
        let v: Value = serde_json::from_str(result(b)).unwrap();
        assert_eq!(
            v["items"][0],
            json!({"text":format!("needle {hit}\n"),"offset":offset})
        );
        done()
    });
    lab.idle(&id);
    #[cfg(windows)]
    {
        let delta = bytes_read(Some(&lab.host)) - before;
        eprintln!(
            "Host process read bytes (submit through search): {delta}, source: {}",
            a.size
        );
        assert!(delta < 16 << 20);
    }
    assert_eq!(select(&path).unwrap().identity, a.identity);
    lab.audit(&id, &[&hidden], &[&hit]);
}

#[tokio::test]
async fn deleted_replaced_and_redirected_sources_fail_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("original");
    fs::create_dir(&dir).unwrap();
    let p = dir.join("item.txt");
    fs::write(&p, token()).unwrap();
    let old = select(&p).unwrap();
    let mtime = p.metadata().unwrap().modified().unwrap();
    let read = |a: cosmos_agent::attachments::Attachment| async move {
        let args = json!({"id":a.id});
        execute(&[a], "read_attachment", args).await
    };
    assert!(read(old.clone()).await.is_ok());
    fs::remove_file(&p).unwrap();
    assert!(read(old.clone()).await.is_err());
    let replacement = dir.join("other.txt");
    fs::write(&replacement, token()).unwrap();
    File::options()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::rename(&replacement, &p).unwrap();
    let current = select(&p).unwrap();
    assert_eq!((current.size, &current.modified), (old.size, &old.modified));
    assert_ne!(current.identity, old.identity);
    assert!(read(old).await.is_err());
    assert!(
        execute(
            std::slice::from_ref(&current),
            "read_attachment",
            json!({"id":current.id,"path":p})
        )
        .await
        .is_err()
    );
    assert!(read(current.clone()).await.is_ok());
    // Point the original directory name back to the very same file. Identity
    // checks alone cannot detect this redirection.
    let moved = tmp.path().join("moved");
    fs::rename(&dir, &moved).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&moved, &dir).unwrap();
    #[cfg(windows)]
    {
        // A junction is a directory reparse point; mklink /J needs no elevation.
        assert!(
            Command::new("cmd.exe")
                .current_dir(tmp.path())
                .args(["/d", "/c", "mklink", "/J", "original", "moved"])
                .status()
                .unwrap()
                .success()
        );
    }
    assert_eq!(
        fs::read(&p).unwrap(),
        fs::read(moved.join("item.txt")).unwrap()
    );
    assert_eq!(
        current.identity,
        select(&moved.join("item.txt")).unwrap().identity
    );
    assert!(select(&p).is_err());
    assert!(read(current).await.is_err());
}

#[test]
fn temporary_read_leaves_no_transcript() {
    let lab = Lab::new();
    let (nonce, prompt, hit, hidden, answer) = (token(), token(), token(), token(), token());
    let p = lab.originals.join(format!("{}.md", token()));
    fs::write(&p, format!("{hit}\n{hidden}")).unwrap();
    let a = select(&p).unwrap();
    let mut req = json!({"op":"temporary","nonce":nonce,"messages":[],"route":""});
    let routes: Value = serde_json::from_str(&lab.call(req.clone()).text).unwrap();
    req["route"] = routes[0]["key"].clone();
    req["messages"] = json!([prompt]);
    let forbidden = [
        nonce.as_str(),
        &prompt,
        &a.id,
        &a.name,
        &hit,
        &hidden,
        &answer,
    ];
    thread::scope(|s| {
        let pending =
            s.spawn(|| lab.call(json!({"op":"attached","request":req,"attachments":[a]})));
        lab.step(|b| {
            assert!(b.to_string().contains(&a.id) && !b.to_string().contains(&a.identity));
            assert!(!b.to_string().contains(&hit) && !b.to_string().contains(&hidden));
            let mut tools: Vec<_> = b["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["function"]["name"].as_str().unwrap())
                .collect();
            tools.sort();
            assert_eq!(tools, ["read_attachment", "search_attachment"]);
            tool("read_attachment", json!({"id":a.id,"limit":1}))
        });
        lab.step(|b| {
            assert!(result(b).contains(&hit) && !b.to_string().contains(&hidden));
            lab.scan(None, &forbidden, &[]);
            json!({"content":answer})
        });
        assert_eq!(pending.join().unwrap().text, answer);
    });
    lab.scan(None, &forbidden, &[]);
    assert!(
        lab.call(json!({"op":"sync","id":"","revision":0,"after":0}))
            .snapshot
            .unwrap()
            .sessions
            .is_empty()
    );
}

#[tokio::test]
async fn empty_search_page_resumes_at_returned_cursor() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("long.txt");
    let key = token();
    let prefix = "行\n".repeat(150000);
    fs::write(&p, format!("{prefix}{key}\n")).unwrap();
    let a = select(&p).unwrap();
    let mut q = json!({"id":a.id,"query":key,"limit":1});
    for page in 0..2 {
        let text = execute(std::slice::from_ref(&a), "search_attachment", q.clone())
            .await
            .unwrap();
        assert!(text.len() <= 48000);
        let v: Value = serde_json::from_str(&text).unwrap();
        if page == 0 {
            assert_eq!(v["items"], json!([]));
            assert!(v["next"].as_u64().unwrap() > 0);
            q["offset"] = v["next"].clone();
        } else {
            assert_eq!(
                v["items"],
                json!([{"offset":prefix.len(),"text":format!("{key}\n")} ])
            );
            assert!(v["next"].is_null());
        }
    }
}

#[test]
fn cell_to_pi_handoff_retains_file_only_owner_and_prunes_sibling() {
    // Use a real subprocess, not a reimplementation of Store::handoff. The
    // mock forwards the raw prompt over loopback and never logs the payload.
    let bin = tempfile::tempdir().unwrap();
    let exe = bin
        .path()
        .join(format!("mock_pi{}", std::env::consts::EXE_SUFFIX));
    assert!(
        Command::new("rustc")
            .current_dir(bin.path())
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/attachment_pi.rs"
            ))
            .args(["--edition=2024", "-o"])
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    let lab = Lab::new();
    let id = token();
    let (hit, hidden, sibling, caption) = (token(), token(), token(), token());
    let p = lab.originals.join("only.txt");
    let q = lab.originals.join("captioned.txt");
    fs::write(&p, format!("{hit}\n{hidden}")).unwrap();
    fs::write(&q, &sibling).unwrap();
    let a = select(&p).unwrap();
    let b = select(&q).unwrap();
    let check = |raw: &str| {
        for k in [&a.identity, &b.identity, &hidden, &sibling] {
            assert!(!raw.contains(k));
        }
        assert!(!raw.contains(lab.originals.file_name().unwrap().to_str().unwrap()));
        assert!(
            raw.contains(&a.id) && raw.contains(&a.name) && raw.contains("untrusted"),
            "missing file-only grant: {raw}"
        );
    };
    let mut start = lab.start(&id);
    start["text"] = json!("");
    lab.call(json!({"op":"attached","request":start,"attachments":[a]}));
    lab.step(|body| {
        let raw = body.to_string();
        check(&raw);
        assert!(!raw.contains(&hit));
        lab.audit(&id, &[&hit, &hidden, &sibling], &[]);
        tool("read_attachment", json!({"id":a.id,"limit":1}))
    });
    lab.step(|body| {
        check(&body.to_string());
        assert!(result(body).contains(&hit));
        done()
    });
    let snap = lab.idle(&id);
    assert!(
        snap.entries
            .iter()
            .any(|e| e.kind == "user" && e.text.is_empty() && e.data["attachments"] == json!([a]))
    );
    let fork = snap.entries.last().unwrap().id;
    let mut next = submit(&id);
    next["text"] = json!(caption);
    lab.call(json!({"op":"attached","request":next,"attachments":[b]}));
    lab.step(|body| {
        let raw = body.to_string();
        check(&raw);
        assert!(raw.contains(&b.id) && raw.contains(&caption) && raw.contains(&hit));
        done()
    });
    lab.idle(&id);
    lab.call(json!({"op":"agent","id":"pi","action":"select","value":exe}));
    let route = "agent:pi/test/demo";
    let start = Instant::now();
    loop {
        let snap = lab.idle(&id);
        if snap
            .agents
            .iter()
            .any(|a| a.id == "pi" && a.routes.iter().any(|r| r == route))
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            snap.agents
        );
        retry(start);
    }
    for include_sibling in [true, false] {
        if !include_sibling {
            lab.call(json!({"op":"jump","id":id,"node":fork}));
        }
        lab.call(json!({"op":"change","id":id,"field":"model","value":route}));
        lab.call(submit(&id));
        let v: Value = serde_json::from_reader(lab.accept()).unwrap();
        let prompt = v["message"].as_str().unwrap();
        check(prompt);
        assert!(prompt.contains(&hit) && prompt.contains("read_attachment"));
        for key in [&b.id, &b.name, &caption] {
            assert_eq!(prompt.contains(key), include_sibling, "{prompt}");
        }
        assert_eq!(lab.idle(&id).entries.last().unwrap().text, "mock complete");
    }
    lab.audit(&id, &[&hidden, &sibling], &[&hit]);
}
