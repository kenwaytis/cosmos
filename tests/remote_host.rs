//! Two real managed executables, one private profile, no SSH server or model.
//! Set COSMOS_TEST_HOST_072 to a locally built v0.7.2 executable for the
//! legacy Shutdown path. CI uses dev -> release to exercise the atomic gate.
#![cfg(any(target_os = "linux", windows))]
use cosmos_agent::{Reply, transport::RemoteStatus};
use ring::digest::{SHA256, digest};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

fn install(arch: &Path, tag: &str, source: &Path) -> PathBuf {
    let sha: String = digest(&SHA256, &fs::read(source).unwrap())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let dir = arch.join(format!("{tag}-{sha}"));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(if cfg!(windows) {
        "cosmos.exe"
    } else {
        "cosmos"
    });
    fs::copy(source, &path).unwrap();
    path
}
fn output(cmd: &mut Command) -> String {
    let o = cmd.output().unwrap();
    assert!(
        o.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap().trim().into()
}
#[test]
fn managed_cutover_preserves_queue_and_single_writer() {
    let profile = tempfile::tempdir().unwrap();
    let home = profile.path();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(home, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let arch = home.join("hosts").join(std::env::consts::ARCH);
    let exe = Path::new(env!("CARGO_BIN_EXE_cosmos"));
    let version = env!("CARGO_PKG_VERSION");
    let new = install(&arch, &format!("v{version}"), exe);
    let old = if let Some(path) = std::env::var_os("COSMOS_TEST_HOST_072") {
        install(&arch, "v0.7.2", Path::new(&path))
    } else {
        install(&arch, &format!("dev-{version}"), exe)
    };
    let command = |bin: &Path| {
        let mut cmd = Command::new(bin);
        cmd.env("COSMOS_HOME", home)
            .current_dir(home)
            .stdin(Stdio::null());
        cmd
    };
    let cli = |args: &[&str]| output(command(&new).args(args));
    let check = |update: bool| {
        let mut cmd = command(&new);
        cmd.arg("__host-manager");
        if update {
            cmd.arg("--update");
        }
        serde_json::from_str::<RemoteStatus>(&output(&mut cmd)).unwrap()
    };
    let id = output(command(&old).arg("new"));
    struct Cleanup<'a>(&'a Path, &'a Path);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = Command::new(self.0)
                .env("COSMOS_HOME", self.1)
                .arg("shutdown")
                .output();
            thread::sleep(Duration::from_millis(350));
        }
    }
    let _cleanup = Cleanup(&new, home);
    let available = check(false);
    assert!(
        available.pending && available.compatible && available.managed && !available.updated,
        "{available:?}"
    );
    assert_eq!(available.busy, Some(false));
    cli(&[
        "shell",
        &id,
        if cfg!(windows) {
            "Start-Sleep 30"
        } else {
            "sleep 30"
        },
    ]);
    cli(&["shell", &id, "echo resumed"]);
    let busy = check(true);
    assert_eq!(busy.busy, Some(true));
    assert!(!busy.updated);
    cli(&["stop", &id]);
    let _ = command(&new).args(["watch", &id]).output().unwrap();
    let paused = check(true);
    assert_eq!(paused.busy, Some(true));
    assert!(!paused.updated);
    cli(&["resume", &id]);
    assert!(cli(&["watch", &id]).contains("resumed"));
    let config = home.join("config.toml");
    let saved = fs::read(&config).unwrap();
    fs::write(&config, "not valid TOML").unwrap();
    let failed = command(&new)
        .args(["__host-manager", "--update"])
        .output()
        .unwrap();
    fs::write(&config, saved).unwrap();
    assert!(!failed.status.success());
    assert!(check(false).pending, "preflight must not stop the old Host");
    let (a, b) = thread::scope(|s| {
        let a = s.spawn(|| check(true));
        let b = check(true);
        (a.join().unwrap(), b)
    });
    assert_ne!(a.updated, b.updated, "{a:?} {b:?}");
    for status in [a, b] {
        assert!(!status.pending && status.version == version, "{status:?}");
    }
    assert_eq!(
        fs::read_to_string(arch.join("active")).unwrap(),
        new.parent().unwrap().file_name().unwrap().to_str().unwrap()
    );
    let snapshot = serde_json::from_str::<Reply>(&cli(&["show", &id, "--json"]))
        .unwrap()
        .snapshot
        .unwrap();
    assert!(snapshot.queue.is_empty());
    assert_eq!(snapshot.sessions.len(), 1);
}
