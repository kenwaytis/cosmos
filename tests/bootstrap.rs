//! Exercise the actual remote scripts in native CI without a network or SSH keys.
#![cfg(any(target_os = "linux", all(windows, target_arch = "x86_64")))]

use cosmos_agent::{Reply, Request, VERSION};
use ring::digest::{SHA256, digest};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
fn interrupted_install_and_repair() {
    exercise_bootstrap(false);
}

#[cfg(target_os = "linux")]
#[test]
fn nixos_without_login_path() {
    exercise_bootstrap(true);
}

fn exercise_bootstrap(nixos: bool) {
    #[cfg(windows)]
    let _ = nixos;
    // The Windows runner's shared temp directory need not have a private ACL.
    #[cfg(windows)]
    let temp = tempfile::tempdir_in(dirs::home_dir().unwrap()).unwrap();
    #[cfg(not(windows))]
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("private profile");
    let bin = fs::read(env!("CARGO_BIN_EXE_cosmos")).unwrap();
    let arch = std::env::consts::ARCH;
    let version = env!("CARGO_PKG_VERSION");
    let sha: String = digest(&SHA256, &bin)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let dir = profile.join(format!("hosts/{arch}/v{version}-{sha}"));
    let installed = dir.join(if cfg!(windows) {
        "cosmos.exe"
    } else {
        "cosmos"
    });
    #[cfg(target_os = "linux")]
    let (script, path) = {
        let script = include_str!("../src/transport/bootstrap.sh");
        // Model a system profile with coreutils but no FHS directories on PATH.
        let system = temp.path().join("current system/bin");
        if nixos {
            fs::create_dir_all(&system).unwrap();
            let path = std::env::var_os("PATH").unwrap();
            for tool in [
                "uname",
                "mkdir",
                "stat",
                "id",
                "sha256sum",
                "mktemp",
                "rm",
                "head",
                "chmod",
                "mv",
            ] {
                let src = std::env::split_paths(&path)
                    .map(|p| p.join(tool))
                    .find(|p| p.is_file())
                    .unwrap();
                std::os::unix::fs::symlink(src, system.join(tool)).unwrap();
            }
            (
                script.replace("/run/current-system/sw/bin", system.to_str().unwrap()),
                "",
            )
        } else {
            (script.to_owned(), "/usr/bin:/bin")
        }
    };
    let start = |mode: &str| {
        #[cfg(windows)]
        let mut cmd = Command::new("powershell.exe");
        #[cfg(windows)]
        cmd.args(["-NoLogo", "-NoProfile", "-Command", "-"]);
        #[cfg(not(windows))]
        let mut cmd = Command::new("/bin/sh");
        #[cfg(not(windows))]
        cmd.args(["-c", &script])
            .env("HOME", temp.path())
            .env("PATH", path);
        let mut child = cmd
            .env("COSMOS_HOME", &profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map(Result::unwrap);
        let mut stdin = child.stdin.take().unwrap();
        #[cfg(windows)]
        writeln!(stdin, "{}", include_str!("../src/transport/bootstrap.ps1")).unwrap();
        assert_eq!(lines.next().unwrap(), "cosmos-ssh-1");
        let platform = lines.next().unwrap();
        if cfg!(windows) {
            assert_eq!(platform, "Windows AMD64");
        } else {
            assert!(platform.starts_with("Linux "));
        }
        writeln!(stdin, "{arch} {version} {VERSION} release {mode}").unwrap();
        (child, stdin, lines)
    };
    let attempt = |upload: Option<&[u8]>| {
        let (mut child, mut stdin, mut lines) = start("relay");
        if let Some(bytes) = upload {
            assert_eq!(lines.next().unwrap(), "need");
            writeln!(stdin, "{} {sha}", bin.len()).unwrap();
            assert_eq!(lines.next().unwrap(), "upload");
            if cfg!(windows) {
                use base64::{Engine, engine::general_purpose::STANDARD};
                for chunk in bytes.chunks(24 * 1024) {
                    writeln!(stdin, "{}", STANDARD.encode(chunk)).unwrap();
                }
            } else {
                stdin.write_all(bytes).unwrap();
            }
            if bytes != bin {
                drop(stdin);
                assert_eq!(lines.next().unwrap(), "corrupt");
                assert!(!child.wait().unwrap().success());
                assert!(!installed.exists());
                assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
                return;
            }
        }
        assert_eq!(lines.next().unwrap(), "__managed-connect");
        assert_eq!(lines.next().unwrap(), "ready");
        if upload.is_none() {
            for mode in ["probe", "apply"] {
                let (mut manager, input, mut replies) = start(mode);
                assert_eq!(replies.next().unwrap(), "__managed-connect");
                let status: cosmos_agent::transport::RemoteStatus =
                    serde_json::from_str(&replies.next().unwrap()).unwrap();
                assert_eq!(status.version, version);
                assert!(status.managed && status.compatible && !status.pending && !status.updated);
                drop(input);
                assert!(manager.wait().unwrap().success());
            }
        }
        // Management must not steal, replace or invalidate the existing relay.
        for req in [Request::sync(""), Request::Shutdown] {
            writeln!(stdin, "{}", serde_json::to_string(&(VERSION, req)).unwrap()).unwrap();
            let reply: Reply = serde_json::from_str(&lines.next().unwrap()).unwrap();
            assert!(reply.error.is_empty(), "{}", reply.error);
            if reply.snapshot.is_some() {
                assert_eq!(reply.host_version, version);
            }
        }
        drop(stdin);
        assert!(child.wait().unwrap().success());
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(fs::read(&installed).unwrap(), bin);
    };
    attempt(Some(&bin[..2048]));
    attempt(Some(&vec![0; bin.len()]));
    attempt(Some(&bin));
    let config = fs::read(profile.join("config.toml")).unwrap();
    attempt(None);
    fs::remove_file(&installed).unwrap();
    fs::write(&installed, b"damaged").unwrap();
    attempt(Some(&bin));
    assert_eq!(fs::read(profile.join("config.toml")).unwrap(), config);
}
