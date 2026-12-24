//! Cold Host startup with a durable routed queue and a gated native model probe.
#![cfg(unix)]
use anyhow::{Context, Result};
use cosmos_agent::{Pending, Reply, Request, Session, Snapshot, VERSION, delegation::Choice};
use interprocess::local_socket::{GenericFilePath, Stream, prelude::*};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

const ROUTE: &str = "agent:pi/test/demo";

fn seed(home: &Path, id: &str, model: &str, effort: &str) -> Result<()> {
    let session = Session {
        id: id.into(),
        model: model.into(),
        state: "idle".into(),
        path: home.display().to_string(),
        title: "Fixture".into(),
        ..Default::default()
    };
    let header = json!({"version":2,"session":session,"start_hash":"fixture","overrides":{(ROUTE):["high",null]},
        "initialization":{"message":{"role":"user","content":"root"},"fingerprints":{}}});
    let item = Pending {
        id: 1,
        mode: "peer".into(),
        text: json!({"personal":true,"from":"fixture","message_id":id,"message":"work"})
            .to_string(),
        delegation: Some(Box::new(Choice {
            agent: "pi".into(),
            model: ROUTE.into(),
            route: ROUTE.into(),
            effort: Some(effort.into()),
        })),
        ..Default::default()
    };
    let enqueue =
        json!({"seq":1,"at":1,"event":{"enqueue":{"item":item,"images":[],"start":true}}});
    let stop = json!({"seq":2,"at":2,"event":{"state":"stopped"}});
    fs::write(
        home.join(format!("sessions/v2/{id}.jsonl")),
        format!("{header}\n{enqueue}\n{stop}\n"),
    )?;
    Ok(())
}

struct Host(Child);
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn wait(mut probe: impl FnMut() -> bool) {
    let start = Instant::now();
    while !probe() {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "test fixture timed out"
        );
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn routed_queue_distinguishes_cold_catalogue_and_pins_effort() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    fs::set_permissions(home, fs::Permissions::from_mode(0o700))?;
    fs::write(home.join("config.toml"), "cell = false\n")?;
    fs::create_dir_all(home.join("sessions/v2"))?;
    seed(home, "valid", ROUTE, "high")?;
    seed(home, "unsupported", ROUTE, "max")?;
    seed(home, "changed", "agent:pi/", "high")?;
    let pi = home.join("test-pi");
    fs::write(
        &pi,
        r#"#!/bin/sh
if [ "$1" = --version ]; then echo 1.10.0; exit; fi
while read -r msg; do
case "$msg" in
*'get_available_models'*)
 i=0
 while [ ! -f "$COSMOS_HOME/probe-ready" ]; do
  i=$((i+1)); [ "$i" -lt 300 ] || exit 1
  sleep 0.05
 done
 echo '{"id":"models","data":{"models":[{"provider":"test","id":"demo","reasoning":true}]}}';;
*'get_state'*) echo '{"id":"state","data":{}}';;
*'"type":"prompt"'*)
 echo "$*" >> "$COSMOS_HOME/argv"
 echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"done"}]}}'
 echo '{"type":"agent_end"}';;
esac
done
"#,
    )?;
    fs::set_permissions(&pi, fs::Permissions::from_mode(0o700))?;
    fs::create_dir_all(home.join("agents/pi"))?;
    fs::write(
        home.join("agents/pi/state.json"),
        json!({"preference":"custom","custom":pi}).to_string(),
    )?;
    let mut host = Host(
        Command::new(env!("CARGO_BIN_EXE_cosmos"))
            .arg("serve")
            .env("COSMOS_HOME", home)
            .spawn()?,
    );
    let socket = home.join("cosmos.sock");
    let connect = || Stream::connect(socket.as_path().to_fs_name::<GenericFilePath>()?);
    wait(|| {
        assert!(host.0.try_wait().unwrap().is_none(), "fixture Host exited");
        connect().is_ok()
    });
    let call = |req: Request| -> Result<Reply> {
        let mut stream = connect()?;
        writeln!(stream, "{}", json!([VERSION, req]))?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    let snap = |id| -> Snapshot { call(Request::sync(id)).unwrap().snapshot.unwrap() };
    let state = |s: &Snapshot, id: &str| {
        s.sessions
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .state
            .clone()
    };
    let resume = |id: &str| call(Request::Resume { id: id.into() });

    let before = snap("valid");
    assert!(!before.catalog.metadata.contains_key(ROUTE));
    let e = resume("valid")?.error;
    assert!(e.contains("catalog not ready"), "{e}");
    let paused = snap("valid");
    assert_eq!(state(&paused, "valid"), "stopped");
    assert_eq!(paused.queue.len(), 1);
    assert_eq!(paused.queue[0].delegation, before.queue[0].delegation);

    fs::write(home.join("probe-ready"), "")?;
    wait(|| snap("valid").catalog.metadata.contains_key(ROUTE));
    let changed = call(Request::Change {
        id: "valid".into(),
        field: "effort".into(),
        value: "low".into(),
    })?;
    assert!(changed.error.is_empty(), "{}", changed.error);
    assert_eq!(
        snap("valid")
            .sessions
            .iter()
            .find(|s| s.id == "valid")
            .context("fixture session")?
            .effort,
        "low"
    );
    assert!(resume("valid")?.error.is_empty());
    wait(|| state(&snap("valid"), "valid") == "idle");
    let out = snap("valid");
    assert!(out.queue.is_empty());
    assert!(
        out.entries
            .iter()
            .any(|e| e.kind == "peer" && e.data["effort"] == "high")
    );
    let argv = fs::read_to_string(home.join("argv"))?;
    assert!(
        argv.contains("--thinking high") && argv.contains("--model test/demo"),
        "{argv}"
    );

    for id in ["unsupported", "changed"] {
        assert!(resume(id)?.error.is_empty());
        wait(|| state(&snap(id), id) == "failed");
        assert_eq!(snap(id).queue.len(), 1);
    }
    assert_eq!(fs::read_to_string(home.join("argv"))?, argv);
    Ok(())
}
