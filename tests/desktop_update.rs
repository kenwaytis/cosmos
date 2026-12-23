//! Exercise the real helper without touching the developer's profile or installation.
#![cfg(feature = "desktop")]
use std::{fs, process::Command, thread::sleep, time::Duration};

#[cfg(unix)]
#[test]
fn portable_upgrade_waits_for_exit_and_relaunches() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let stage = root.join(".cosmos-update-test");
    fs::create_dir(&stage)?;
    fs::copy(env!("CARGO_BIN_EXE_cosmos-desktop"), stage.join("apply"))?;
    let exit = fs::File::create(stage.join("exit.lock"))?;
    exit.lock()?;
    for name in ["cosmos", "cosmos-desktop"] {
        fs::write(root.join(name), b"old")?;
    }
    fs::write(stage.join("cosmos"), b"new")?;
    fs::write(
        stage.join("cosmos-desktop"),
        b"#!/bin/sh\ncat ./cosmos > restarted\n",
    )?;
    fs::set_permissions(
        stage.join("cosmos-desktop"),
        fs::Permissions::from_mode(0o755),
    )?;
    let mut hashes = String::new();
    for name in ["cosmos", "cosmos-desktop"] {
        for byte in
            ring::digest::digest(&ring::digest::SHA256, &fs::read(stage.join(name))?).as_ref()
        {
            use std::fmt::Write;
            write!(hashes, "{byte:02x}")?;
        }
    }
    let mut helper = Command::new(stage.join("apply"))
        .current_dir(root)
        .arg("--apply-update")
        .arg(hashes)
        .env("COSMOS_HOME", root)
        .spawn()?;
    sleep(Duration::from_millis(300));
    assert_eq!(fs::read(root.join("cosmos"))?, b"old");
    fs::File::create(stage.join("commit"))?;
    drop(exit);
    assert!(helper.wait()?.success());
    for _ in 0..100 {
        if fs::read(root.join("restarted")).is_ok_and(|bytes| bytes == b"new") {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read(root.join("restarted"))?, b"new");
    assert!(!stage.exists());
    Ok(())
}

// Reuse this test executable as a tiny Desktop that reports the relaunch
// environment. The helper itself is the actual GUI binary, not a mock.
#[cfg(windows)]
#[test]
fn windows_update_handoff() -> anyhow::Result<()> {
    use std::{env, time::Instant};
    if env::var_os("COSMOS_TEST_RESTART").is_some() {
        fs::write(
            "restarted",
            env::var("COSMOS_UPDATE_ERROR").unwrap_or_default(),
        )?;
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let cli = dir.join("cosmos.exe");
    let desktop = dir.join("cosmos-desktop.exe");
    fs::write(&cli, "old")?;
    fs::copy(env::current_exe()?, &desktop)?;
    let log = dir.join("update.log");
    fs::write(&log, vec![b'x'; 140 * 1024])?;
    for mode in ["locked", "cancel", "setup", "rollback", "retry"] {
        let stage = dir.join(format!(".cosmos-update-{mode}"));
        fs::create_dir(&stage)?;
        let helper = stage.join("apply.exe");
        fs::copy(env!("CARGO_BIN_EXE_cosmos-desktop"), &helper)?;
        let exit = fs::File::create(stage.join("exit.lock"))?;
        exit.lock()?;
        let writer = fs::File::create(dir.join("daemon.lock"))?;
        if mode == "locked" {
            writer.lock()?;
        }
        let mut hashes = String::new();
        let files = if mode == "setup" {
            // A real executable that rejects the Inno arguments with a nonzero code.
            let setup = stage.join("cosmos-windows-x64-setup.exe");
            fs::copy(
                std::path::PathBuf::from(env::var_os("SystemRoot").unwrap())
                    .join("System32/where.exe"),
                &setup,
            )?;
            vec![setup]
        } else {
            let new = stage.join("cosmos-desktop.exe");
            if mode == "rollback" {
                fs::write(&new, b"invalid executable")?;
            } else {
                fs::copy(&desktop, &new)?;
            }
            let payload = stage.join("cosmos.exe");
            fs::write(&payload, "new")?;
            vec![payload, new]
        };
        for path in files {
            for byte in ring::digest::digest(&ring::digest::SHA256, &fs::read(path)?).as_ref() {
                use std::fmt::Write;
                write!(hashes, "{byte:02x}")?;
            }
        }
        let mut child = Command::new(helper)
            .arg("--apply-update")
            .arg(hashes)
            .env("COSMOS_HOME", dir)
            .env("COSMOS_TEST_RESTART", "1")
            .current_dir(dir)
            .spawn()?;
        let started = Instant::now();
        while !stage.join("reserved").exists() && child.try_wait()?.is_none() {
            if started.elapsed() > Duration::from_secs(20) {
                let _ = child.kill();
                anyhow::bail!("{mode} helper timed out");
            }
            sleep(Duration::from_millis(50));
        }
        assert_eq!(fs::read(&cli)?, b"old");
        if mode == "locked" {
            assert!(!child.wait()?.success());
            assert!(fs::read_to_string(&log)?.contains("lock.failed_ms"));
            continue;
        }
        assert!(matches!(
            writer.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        if mode != "cancel" {
            fs::File::create(stage.join("commit"))?;
        }
        drop(exit);
        while child.try_wait()?.is_none() {
            if started.elapsed() > Duration::from_secs(20) {
                let _ = child.kill();
                anyhow::bail!("{mode} helper timed out");
            }
            sleep(Duration::from_millis(50));
        }
        assert_eq!(child.wait()?.success(), mode != "cancel");
        let marker = dir.join("restarted");
        if mode == "cancel" {
            assert!(!marker.exists());
            continue;
        }
        while !marker.exists() || fs::File::options().write(true).open(&desktop).is_err() {
            assert!(started.elapsed() < Duration::from_secs(20));
            sleep(Duration::from_millis(50));
        }
        assert_eq!(fs::read(&marker)?.is_empty(), mode == "retry");
        fs::remove_file(marker)?;
    }
    assert_eq!(fs::read(cli)?, b"new");
    let text = fs::read_to_string(log)?;
    assert!(text.len() < 128 * 1024 && !text.contains(dir.to_str().unwrap()));
    assert!(text.contains("setup.exit") && text.contains("portable.restored"));
    Ok(())
}
