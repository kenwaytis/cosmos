//! Each target gets its own executable image and private profile. Never load or
//! stop a developer's installed Host, even when tests run concurrently.
#![cfg(windows)]

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const CLI: &str = env!("CARGO_BIN_EXE_cosmos");

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn maintain(target: &Path, profile: &Path, action: &str, expected: i32) {
    let output = Command::new(CLI)
        .args(["__maintenance", action])
        .arg(target)
        .env("COSMOS_HOME", profile)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(expected), "{output:?}");
}

#[test]
fn no_bootstrap_and_no_cross_install_shutdown() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("旧 Cosmos");
    let home = root.path().join("profile");
    fs::create_dir(&app).unwrap();
    let exe = app.join("cosmos.exe");
    fs::copy(CLI, &exe).unwrap();
    maintain(&app, &home, "prepare", 0);
    assert!(!home.exists());

    // Even if the profile's pipe points to a real Host, it cannot authorize
    // shutting down a different image to resolve an unrelated file lock.
    let mut other = Server(
        Command::new(CLI)
            .arg("serve")
            .env("COSMOS_HOME", &home)
            .spawn()
            .unwrap(),
    );
    wait_for_pipe(&home, &mut other);
    let lock = fs::File::open(&exe).unwrap();
    for action in ["prepare", "force"] {
        maintain(&app, &home, action, 1);
        assert!(other.0.try_wait().unwrap().is_none());
    }
    drop(lock);
    maintain(&app, &home, "prepare", 0);
    assert!(other.0.try_wait().unwrap().is_none());
    let help = Command::new(CLI)
        .arg("--help")
        .env("COSMOS_HOME", &home)
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(!String::from_utf8_lossy(&help.stdout).contains("__maintenance"));
}

fn wait_for_pipe(home: &Path, server: &mut Server) {
    let start = Instant::now();
    while !home.join("pipe").exists() || !home.join("sessions/v2").exists() {
        assert!(server.0.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn idle_exits_busy_waits_and_force_cancels_normally() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let home = app.join("profile");
    let exe = app.join("cosmos.exe");
    fs::copy(CLI, &exe).unwrap();
    let cli = |args: &[&str]| {
        let out = Command::new(&exe)
            .args(args)
            .env("COSMOS_HOME", &home)
            .current_dir(app)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    for busy in [false, true] {
        let mut server = Server(
            Command::new(&exe)
                .arg("serve")
                .env("COSMOS_HOME", &home)
                .spawn()
                .unwrap(),
        );
        wait_for_pipe(&home, &mut server);
        let id = cli(&["new"]);
        if busy {
            cli(&["shell", &id, "Start-Sleep 45"]);
            // Desktop's atomic gate must reject active work even if a prior
            // snapshot looked idle. Use this exact fixture pipe, no bootstrap.
            {
                use interprocess::local_socket::{GenericNamespaced, Stream, prelude::*};
                use std::io::Write;
                let key = fs::read_to_string(home.join("pipe")).unwrap();
                let name = format!("cosmos-{key}")
                    .to_ns_name::<GenericNamespaced>()
                    .unwrap();
                let mut pipe = Stream::connect(name).unwrap();
                let req = (
                    cosmos_agent::VERSION,
                    cosmos_agent::Request::UpgradeShutdown,
                );
                writeln!(pipe, "{}", serde_json::to_string(&req).unwrap()).unwrap();
                let line = BufReader::new(pipe).lines().next().unwrap().unwrap();
                let reply: cosmos_agent::Reply = serde_json::from_str(&line).unwrap();
                assert!(!reply.error.is_empty());
            }
            for action in ["prepare", "close"] {
                maintain(app, &home, action, 11);
                assert!(server.0.try_wait().unwrap().is_none());
            }
            maintain(app, &home, "force", 0);
            let journal = fs::read_to_string(home.join(format!("sessions/v2/{id}.jsonl"))).unwrap();
            assert!(journal.contains(r#""state":"stopped""#));
        } else {
            maintain(app, &home, "prepare", 0);
        }
        assert!(server.0.try_wait().unwrap().unwrap().success());
        fs::remove_file(home.join("pipe")).unwrap();
    }
}

#[test]
fn only_force_can_terminate_an_unresponsive_pipe_owner() {
    use interprocess::local_socket::{GenericNamespaced, ListenerOptions, prelude::*};
    // Run a copy of this test binary in the fixture directory. It owns a real
    // local pipe but deliberately never replies or starts an actual task.
    if let Some(key) = std::env::var_os("COSMOS_TEST_STALLED_PIPE") {
        let name = key.to_ns_name::<GenericNamespaced>().unwrap();
        let server = ListenerOptions::new().name(name).create_sync().unwrap();
        println!("listening");
        let _probe = server.accept().unwrap();
        let _force = server.accept().unwrap();
        thread::sleep(Duration::from_secs(30));
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let exe = root.path().join("cosmos.exe");
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let key = uuid::Uuid::new_v4().to_string();
    fs::write(root.path().join("pipe"), &key).unwrap();
    let mut server = Server(
        Command::new(exe)
            .args(["--nocapture", "only_force_can_terminate"])
            .env("COSMOS_TEST_STALLED_PIPE", format!("cosmos-{key}"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = BufReader::new(server.0.stdout.take().unwrap());
    assert!(
        stdout
            .lines()
            .any(|line| line.unwrap().contains("listening"))
    );
    maintain(root.path(), root.path(), "prepare", 12);
    assert!(server.0.try_wait().unwrap().is_none());
    let start = Instant::now();
    maintain(root.path(), root.path(), "force", 0);
    assert!(start.elapsed() >= Duration::from_secs(10));
    assert_eq!(server.0.wait().unwrap().code(), Some(1));
}

#[tokio::test]
async fn saturated_pipe_does_not_trap_runtime_drop() -> anyhow::Result<()> {
    use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
    let root = tempfile::tempdir()?;
    let key = uuid::Uuid::new_v4().to_string();
    fs::write(root.path().join("pipe"), &key)?;
    let path = format!(r"\\.\pipe\cosmos-{key}");
    let server = ServerOptions::new().max_instances(1).create(&path)?;
    let _client = ClientOptions::new().open(&path)?;
    server.connect().await?;
    let writer = fs::File::create(root.path().join("daemon.lock"))?;
    writer.lock()?;
    let mut probe = Server(
        Command::new(CLI)
            .arg("ls")
            .env("COSMOS_HOME", root.path())
            .spawn()?,
    );
    let start = Instant::now();
    while probe.0.try_wait()?.is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "busy pipe trapped CLI"
        );
        thread::sleep(Duration::from_millis(50));
    }
    assert!(!probe.0.wait()?.success());
    assert_eq!(fs::read_to_string(root.path().join("pipe"))?, key);
    Ok(())
}
