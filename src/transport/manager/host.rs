use super::*;
use std::path::Path;
// The relay and the daemon are distinct processes. Only replace an older
// managed peer in this profile, and only via the engine's idle-only Shutdown.
const BINARY: &str = if cfg!(windows) {
    "cosmos.exe"
} else {
    "cosmos"
};

fn build(path: &std::path::Path, root: &std::path::Path) -> Option<(semver::Version, bool)> {
    let dir = path.parent()?;
    if dir.parent()? != root.join(std::env::consts::ARCH) || path.file_name()? != BINARY {
        return None;
    }
    let (tag, sha) = dir.file_name()?.to_str()?.rsplit_once('-')?;
    if sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = tag.strip_prefix('v').or_else(|| tag.strip_prefix("dev-"))?;
    Some((v.parse().ok()?, tag.starts_with("dev-")))
}
fn upgrade(old: &std::path::Path, new: &std::path::Path, root: &std::path::Path) -> bool {
    match (build(old, root), build(new, root)) {
        (Some((a, dev)), Some((b, next_dev))) => {
            a.cmp_precedence(&b).is_lt() || (a == b && dev && !next_dev)
        }
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn peer(s: &Stream) -> Option<PathBuf> {
    let pid = s.peer_creds().ok()?.pid()?;
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(windows)]
fn peer(s: &Stream) -> Option<PathBuf> {
    use std::os::windows::{
        ffi::OsStringExt,
        io::{FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    let pid = s.peer_creds().ok()?.pid()?;
    let mut name = vec![0u16; 32768];
    let mut len = name.len() as u32;
    // SAFETY: query only the kernel-reported pipe server. The handle outlives
    // the call and len is the writable capacity in UTF-16 code units.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return None;
        }
        let _handle = OwnedHandle::from_raw_handle(raw);
        if QueryFullProcessImageNameW(raw, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
    }
    PathBuf::from(std::ffi::OsString::from_wide(&name[..len as usize]))
        .canonicalize()
        .ok()
}

// Only a single filename is persisted. Never launch an arbitrary path supplied
// by the marker, nor follow links from it out of the private profile.
fn root() -> Result<PathBuf> {
    Ok(home().canonicalize()?.join("hosts"))
}
fn arch(root: &Path) -> PathBuf {
    root.join(std::env::consts::ARCH)
}
fn verified(bin: &Path, root: &Path) -> Result<semver::Version> {
    let (version, _) = build(bin, root).context("Not a managed Host")?;
    ensure!(bin.canonicalize()? == bin, "Invalid managed Host path");
    let name = bin.parent().unwrap().file_name().unwrap().to_str().unwrap();
    ensure!(
        name.ends_with(&release::sha256(&fs::read(bin)?)),
        "Managed Host checksum mismatch"
    );
    Ok(version)
}
fn active(root: &Path) -> Result<Option<PathBuf>> {
    let marker = arch(root).join("active");
    if !marker.try_exists()? {
        return Ok(None);
    }
    let name = fs::read_to_string(marker)?;
    let bin = arch(root).join(&name).join(BINARY);
    ensure!(
        Path::new(&name).file_name() == Some(name.as_ref()) && build(&bin, root).is_some(),
        "Invalid active Host marker"
    );
    Ok(Some(bin))
}
fn remember(root: &Path, bin: &Path) -> Result<()> {
    pin(root, bin, false)
}
fn pin(root: &Path, bin: &Path, local: bool) -> Result<()> {
    use std::io::Write;
    ensure!(build(bin, root).is_some(), "Invalid managed Host");
    if let Some(old) = active(root)? {
        if old == bin {
            return Ok(());
        }
        ensure!(
            upgrade(&old, bin, root)
                || (local && build(&old, root).unwrap().0 == build(bin, root).unwrap().0),
            "Refusing managed Host downgrade"
        );
    }
    let mut temp = tempfile::NamedTempFile::new_in(arch(root))?;
    temp.write_all(
        bin.parent()
            .unwrap()
            .file_name()
            .unwrap()
            .as_encoded_bytes(),
    )?;
    temp.as_file().sync_all()?;
    temp.persist(arch(root).join("active"))?;
    #[cfg(unix)]
    fs::File::open(arch(root))?.sync_all()?;
    Ok(())
}
// Old relays understand only a digest-named executable and `active`. Publish
// an immutable copy, never a symlink back into an upgradeable installation.
pub(in crate::transport) fn stage_local(bin: &Path) -> Result<PathBuf> {
    use std::io::Write;
    let root = root()?;
    let bytes = fs::read(bin)?;
    let name = format!("v{PACKAGE}-{}", release::sha256(&bytes));
    let dir = arch(&root).join(name);
    for path in [&root, &arch(&root), &dir] {
        if let Err(e) = fs::create_dir(path)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        ensure!(
            path.canonicalize()? == *path,
            "Invalid managed Host directory"
        );
    }
    let dest = dir.join(BINARY);
    if !dest.try_exists()? {
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        temp.write_all(&bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&dest)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        #[cfg(unix)]
        fs::File::open(&dir)?.sync_all()?;
    }
    verified(&dest, &root)?;
    Ok(dest)
}
pub(in crate::transport) fn check_floor() -> Result<()> {
    let root = root()?;
    if let Some(old) = active(&root)? {
        ensure!(
            !build(&old, &root)
                .unwrap()
                .0
                .cmp_precedence(&PACKAGE.parse()?)
                .is_gt(),
            "Profile has a newer Host; upgrade the local installation"
        );
    }
    Ok(())
}
/// Called under daemon.lock *before* opening any journal. After this boundary
/// an older release cannot safely infer whether the new writer changed data.
pub(in crate::transport) fn record_writer() -> Result<()> {
    let bin = std::env::current_exe()?.canonicalize()?;
    let root = root()?;
    if build(&bin, &root).is_some() {
        Config::load()?;
        ensure!(
            verified(&bin, &root)?.to_string() == PACKAGE,
            "Wrong managed Host version"
        );
        remember(&root, &bin)?;
    } else {
        Config::load()?;
        check_floor()?;
        pin(&root, &stage_local(&bin)?, true)?;
    }
    Ok(())
}
pub(in crate::transport) async fn switch_lock() -> Result<fs::File> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(home().join("host-update.lock"))?;
    for _ in 0..100 {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => sleep(Duration::from_millis(50)).await,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("Another Host update is in progress")
}
async fn existing() -> Option<Stream> {
    Stream::connect(endpoint().ok()?).await.ok()
}
pub(in crate::transport) async fn writer_gone() -> Result<()> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(home().join("daemon.lock"))?;
    for _ in 0..80 {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) => sleep(Duration::from_millis(50)).await,
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("Host still owns the profile; no replacement started")
}
async fn start(bin: &Path) -> Result<Stream> {
    #[cfg(windows)]
    isolate_stdio();
    launch_binary(bin)?;
    for _ in 0..100 {
        sleep(Duration::from_millis(50)).await;
        if let Some(s) = existing().await {
            return Ok(s);
        }
    }
    anyhow::bail!("Host startup failed; check daemon.log")
}
// Never infer ownership from the relay, a host name or an arbitrary path.
// Only restore the exact managed peer if no newer writer was admitted.
pub(in crate::transport) fn recovery_peer(s: &Stream) -> Option<PathBuf> {
    let root = root().ok()?;
    let bin = peer(s)?;
    (active(&root).ok()?? == bin).then_some(bin)
}
pub(in crate::transport) async fn restore(old: &Path, version: &str) -> Result<()> {
    let root = root()?;
    ensure!(existing().await.is_none(), "A Host is already running");
    writer_gone().await?;
    ensure!(
        active(&root)?.as_deref() == Some(old),
        "New Host already admitted; rollback unsafe"
    );
    ensure!(
        verified(old, &root)?.to_string() == version,
        "Recovery version mismatch"
    );
    health(start(old).await?, old, version).await?;
    Ok(())
}
/// Reconnects first attach to the current owner. If a tunnel is lost during
/// cutover the active marker chooses the last safe writer on the next dial.
pub(in crate::transport) async fn managed_socket() -> Result<Stream> {
    init()?;
    if let Some(s) = existing().await {
        return Ok(s);
    }
    let _lock = switch_lock().await?;
    if let Some(s) = existing().await {
        return Ok(s);
    }
    writer_gone().await?;
    let root = root()?;
    let bin = active(&root)?.unwrap_or(std::env::current_exe()?.canonicalize()?);
    verified(&bin, &root)?;
    Config::load()?;
    start(&bin).await
}

// Wire defaults are deliberately permissive for display. Missing work fields
// must *not* become evidence of idleness for shutdown authorization.
fn work(snapshot: &Snapshot, raw: &serde_json::Value) -> Option<bool> {
    if snapshot.live.question.is_some()
        || !snapshot.queue.is_empty()
        || snapshot
            .agents
            .iter()
            .any(|a| !a.progress.is_empty() && !a.progress.starts_with("Error:"))
        || snapshot.tasks.iter().any(|t| !t.finished())
    {
        return Some(true);
    }
    let rows = raw["sessions"].as_array()?;
    if rows.len() != snapshot.sessions.len() || !raw["agents"].is_array() {
        return None;
    }
    for (s, row) in snapshot.sessions.iter().zip(rows) {
        if s.queued > 0
            || s.worker.is_some()
            || !s.activity.is_empty()
            || matches!(
                s.state.as_str(),
                "running" | "waiting" | "queued" | "paused" | "stopping"
            )
        {
            return Some(true);
        }
        if s.id.is_empty()
            || !s.upgrade_idle()
            || row.get("queued").is_none()
            || row.get("worker").is_none()
            || row.get("activity").is_none()
        {
            return None;
        }
    }
    Some(false)
}
struct Observation {
    matching: bool,
    version: String,
    busy: Option<bool>,
    atomic: bool,
    revision: u64,
}
async fn observe(c: &mut Client) -> Result<Observation> {
    send(&mut c.output, &(VERSION, Request::sync(""))).await?;
    let mut line = String::new();
    c.input.read_line(&mut line).await?;
    let raw: serde_json::Value = serde_json::from_str(&line)?;
    let r: Reply = serde_json::from_str(&line)?;
    ensure!(r.error.is_empty(), "{}", r.error);
    let matching = matches_build(&r);
    let snapshot = r.snapshot.context("No full Host snapshot")?;
    let atomic = r.capabilities.iter().any(|v| v == "upgrade-shutdown-v1");
    // Only audited v4 releases have a known idle-only legacy Shutdown.
    let known = atomic || matches!(r.host_version.as_str(), "0.7.2" | "0.7.3" | "0.8.0");
    let busy = if known {
        work(&snapshot, &raw["snapshot"])
    } else {
        None
    };
    Ok(Observation {
        matching,
        version: r.host_version,
        busy,
        atomic,
        revision: snapshot.revision,
    })
}
async fn health(s: Stream, bin: &Path, version: &str) -> Result<Observation> {
    ensure!(
        peer(&s).as_deref() == Some(bin),
        "Another Host owns this profile"
    );
    let result = observe(&mut Client::from_local(s)).await?;
    ensure!(
        result.version == version,
        "Unexpected Host version after switch"
    );
    Ok(result)
}
async fn inspect(update: bool) -> Result<RemoteStatus> {
    let root = root()?;
    let bin = std::env::current_exe()?.canonicalize()?;
    ensure!(
        verified(&bin, &root)?.to_string() == PACKAGE,
        "Wrong manager version"
    );
    let _lock = switch_lock().await?;
    let s = existing()
        .await
        .context("Host unavailable; cannot verify work state")?;
    let old = peer(&s).unwrap_or_default();
    let tag = build(&old, &root);
    let mut c = Client::from_local(s);
    let mut status = RemoteStatus {
        target: PACKAGE.into(),
        managed: tag.is_some(),
        version: tag.as_ref().map(|(v, _)| v.to_string()).unwrap_or_default(),
        ..Default::default()
    };
    let first = match observe(&mut c).await {
        Ok(o) => o,
        Err(e) => {
            status.detail = format!("Cannot verify remote protocol or work state: {e}");
            return Ok(status);
        }
    };
    let version = semver::Version::parse(&first.version)?;
    status.protocol = VERSION;
    status.version = first.version;
    status.compatible = version >= semver::Version::new(0, 7, 2);
    status.busy = first.busy;
    status.pending = upgrade(&old, &bin, &root);
    if !status.managed {
        status.detail = "User-managed Host; no automatic replacement".into();
        return Ok(status);
    }
    ensure!(tag.unwrap().0 == version, "Managed Host identity mismatch");
    if !status.pending {
        status.detail = if old == bin && !first.matching {
            "Host build or capabilities differ; install a matched build on the target"
        } else if old == bin {
            "Up to date"
        } else {
            "Keeping current Host; no downgrade"
        }
        .into();
        return Ok(status);
    }
    status.detail = match status.busy {
        Some(true) => "Waiting for remote tasks",
        None => "Cannot verify that the Host is idle",
        Some(false) => "Host update available",
    }
    .into();
    // Staging alone is not activation. Pin the current legacy owner as the
    // restart choice, including on Ask/Manual and while a queue is paused.
    if active(&root)?.is_none() && status.compatible {
        verified(&old, &root)?;
        remember(&root, &old)?;
    }
    if !update || !status.compatible || status.busy != Some(false) {
        return Ok(status);
    }

    // Preflight before the final check; keep this exact socket through Shutdown.
    Config::load()?;
    verified(&old, &root)?;
    remember(&root, &old)?;
    let second = observe(&mut c).await?;
    if second.busy != Some(false)
        || second.version != status.version
        || first.revision != second.revision
        || first.atomic != second.atomic
    {
        status.busy = second.busy;
        status.detail = "Host changed during update check; retry later".into();
        return Ok(status);
    }
    let shutdown = if second.atomic {
        Request::UpgradeShutdown
    } else {
        Request::Shutdown
    };
    if let Err(e) = c.call(shutdown).await {
        if e.is::<Rejected>() {
            status.busy = Some(true);
            status.detail = e.to_string();
            return Ok(status);
        }
        return Err(e.context("Shutdown unconfirmed; reconnect to check status"));
    }
    drop(c);
    writer_gone().await?;
    let result = async {
        let current = health(start(&bin).await?, &bin, PACKAGE).await?;
        ensure!(
            current.matching,
            "Unexpected remote build or capabilities after switch"
        );
        Ok::<_, anyhow::Error>(current)
    }
    .await;
    match result {
        Ok(current) => {
            status.updated = true;
            status.pending = false;
            status.version = PACKAGE.into();
            status.busy = current.busy;
            status.detail = "Remote Host updated".into();
        }
        Err(error) => {
            // Only revert before the candidate crossed the journal boundary.
            // Never kill, downgrade a live writer or retry an ambiguous mutation.
            if existing().await.is_some() {
                return Err(error);
            }
            writer_gone().await?;
            if active(&root)?.as_deref() != Some(&old) {
                return Err(error.context("New Host already admitted; rollback unsafe"));
            }
            verified(&old, &root)?;
            let restored = health(start(&old).await?, &old, &status.version).await?;
            status.busy = restored.busy;
            status.detail = format!("Update failed; previous Host restored: {error}");
        }
    }
    Ok(status)
}
/// This subcommand is executed by bootstrap, never by the data relay.
pub async fn run_manager(update: bool) -> Result<()> {
    let status = timeout(Duration::from_secs(18), inspect(update))
        .await
        .context("Host management timed out")??;
    println!("{}", serde_json::to_string(&status)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_or_pending_work_is_not_idle() {
        let mut snapshot = Snapshot::default();
        snapshot.sessions.push(Session {
            id: "s".into(),
            state: "idle".into(),
            ..Default::default()
        });
        let mut raw = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(work(&snapshot, &raw), Some(false));
        raw["sessions"][0].as_object_mut().unwrap().remove("queued");
        assert_eq!(work(&snapshot, &raw), None);
        let state = |s: &Snapshot| work(s, &serde_json::to_value(s).unwrap());
        for name in ["waiting", "queued", "running", "paused", "new-state", ""] {
            snapshot.sessions[0].state = name.into();
            assert_ne!(state(&snapshot), Some(false));
        }
        snapshot.sessions[0].state = "stopped".into();
        snapshot.sessions[0].queued = 1;
        assert_eq!(state(&snapshot), Some(true));
        snapshot.sessions[0].queued = 0;
        snapshot.live.question = Some(1);
        assert_eq!(state(&snapshot), Some(true));
        snapshot.live.question = None;
        snapshot.tasks.push(Task {
            state: "waiting".into(),
            ..Default::default()
        });
        assert_eq!(state(&snapshot), Some(true));
        snapshot.tasks[0].state = "idle".into();
        assert_eq!(state(&snapshot), Some(false));
    }
    #[test]
    fn restart_marker_is_monotonic_and_confined() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let install = |v: &str| {
            let dir = arch(&root).join(format!("v{v}-{}", release::sha256(v.as_bytes())));
            fs::create_dir_all(&dir).unwrap();
            let bin = dir.join(BINARY);
            fs::write(&bin, v).unwrap();
            bin
        };
        let old = install("0.7.2");
        let new = install("0.8.1");
        remember(&root, &old).unwrap();
        // Staging a candidate cannot change the reconnect choice.
        assert_eq!(active(&root).unwrap().unwrap(), old);
        assert_eq!(verified(&old, &root).unwrap().to_string(), "0.7.2");
        remember(&root, &new).unwrap();
        assert!(remember(&root, &old).is_err());
        assert_eq!(active(&root).unwrap().unwrap(), new);
        fs::write(&new, "modified").unwrap();
        assert!(verified(&new, &root).is_err());
        fs::write(arch(&root).join("active"), "../other").unwrap();
        assert!(active(&root).is_err());
    }
    #[test]
    fn only_upgrade_older_managed_peers() {
        let root = PathBuf::from("profile/hosts");
        let bin = |v: &str| {
            root.join(std::env::consts::ARCH)
                .join(format!("{v}-{}", "a".repeat(64)))
                .join(BINARY)
        };
        let rc = bin("v0.6.0-rc.1");
        assert!(upgrade(&bin("v0.5.0"), &rc, &root));
        assert!(upgrade(&rc, &bin("v0.6.0-rc.2"), &root));
        assert!(upgrade(&rc, &bin("v0.6.0"), &root));
        assert!(!upgrade(&bin("v0.6.0"), &rc, &root));
        let current = bin("v0.4.10");
        assert!(upgrade(&bin("v0.4.9"), &current, &root));
        assert!(upgrade(&bin("dev-0.4.10"), &current, &root));
        assert!(!upgrade(&current, &bin("v0.4.9"), &root));
        assert!(!upgrade(&current, &current, &root));
        assert!(!upgrade(
            &PathBuf::from(".local/bin/cosmos"),
            &current,
            &root
        ));
    }
}
