//! Exercise the real helper without touching the developer's profile or installation.
#![cfg(all(feature = "desktop", unix))]
use std::{fs, os::unix::fs::PermissionsExt, process::Command, thread::sleep, time::Duration};

#[test]
fn portable_upgrade_waits_for_exit_and_relaunches() -> anyhow::Result<()> {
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
