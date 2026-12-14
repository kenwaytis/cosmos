//! Probe the remote shell, then keep bootstrap, upload and relay on one SSH stream.
use super::{release::*, *};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::io::AsyncReadExt;

const CONNECT: &str = "Connecting to remote host…";
const CHECK: &str = "Checking remote environment…";
const FETCH: &str = "Getting Cosmos…";
const DEPLOY: &str = "Deploying remote Host…";
const START: &str = "Starting remote Host…";
const HANDSHAKE: &str = "Establishing connection…";

fn ssh(h: &Host) -> Command {
    let mut cmd = Command::new("ssh");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    if let Some(config) = &h.ssh_config {
        cmd.arg("-F").arg(config);
    }
    cmd.args([
        "-T",
        "-oBatchMode=yes",
        "-oConnectTimeout=8",
        "-oServerAliveInterval=15",
        "-oServerAliveCountMax=2",
        "--",
        &h.ssh,
    ])
    .kill_on_drop(true);
    cmd
}

fn diagnostic(bytes: &[u8]) -> String {
    // Chinese Windows PowerShell can write the OEM code page instead of UTF-8.
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim().to_owned(),
        Err(_) => encoding_rs::GBK.decode(bytes).0.trim().to_owned(),
    }
}

// Keep early diagnostics bounded, but drain both pipes even for verbose SSH clients.
async fn read_prefix(mut stream: impl AsyncRead + Unpin) -> String {
    let mut bytes = vec![];
    let _ = (&mut stream).take(4096).read_to_end(&mut bytes).await;
    let _ = tokio::io::copy(&mut stream, &mut tokio::io::sink()).await;
    diagnostic(&bytes)
}

async fn windows_shell(h: &Host) -> Result<bool> {
    // A missing uname is a hint, not proof: bootstrap must still report Windows AMD64.
    let mut child = ssh(h)
        .arg("uname -sm")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Cannot start OpenSSH; install the ssh client")?;
    let (status, line, error) = timeout(Duration::from_secs(20), async {
        let stdout = read_prefix(child.stdout.take().unwrap());
        let stderr = read_prefix(child.stderr.take().unwrap());
        tokio::join!(child.wait(), stdout, stderr)
    })
    .await
    .context("SSH setup timed out")?;
    let status = status?;
    ensure!(
        status.code() != Some(255),
        "Cannot connect over SSH; check the address, host key and key login: {error}"
    );
    if !status.success()
        || line.starts_with("MINGW")
        || line.starts_with("MSYS")
        || line.starts_with("CYGWIN")
    {
        return Ok(true);
    }
    platform(&line)?;
    Ok(false)
}

impl Client {
    pub async fn connect(h: &Host) -> Result<Self> {
        Self::connect_with(h, |_| {}).await
    }
    pub async fn connect_with(h: &Host, progress: impl Fn(&'static str)) -> Result<Self> {
        if h.ssh.is_empty() {
            return Ok(Self::from_local(local().await?));
        }
        progress(CONNECT);
        let automatic = h.binary.is_empty();
        let windows = automatic && windows_shell(h).await?;
        let command = if windows {
            "powershell.exe -NoLogo -NoProfile -Command -".into()
        } else if automatic {
            let script = include_str!("bootstrap.sh")
                .replace('\r', "")
                .replace('\'', "'\\''");
            format!("/bin/sh -c '{script}'")
        } else {
            ensure!(
                h.binary
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_./-~".contains(&b)),
                "remote binary must be a simple path"
            );
            format!("{} connect", h.binary)
        };
        let mut child = ssh(h)
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Cannot start OpenSSH; install the ssh client")?;

        let diagnostic = tokio::spawn(read_prefix(child.stderr.take().unwrap()));
        let mut client = Self {
            input: BufReader::new(Box::new(child.stdout.take().unwrap())),
            output: Box::new(child.stdin.take().unwrap()),
            _ssh: Some(child),
            stderr: Some(diagnostic),
        };
        if automatic {
            timeout(
                Duration::from_secs(360),
                client.bootstrap(windows, &progress),
            )
            .await
            .context("SSH setup timed out")??;
        }
        progress(HANDSHAKE);
        // A real, read-only round trip through the relay to the daemon, before
        // the first potentially mutating request. Check the daemon, not just the relay.
        let reply = timeout(Duration::from_secs(25), client.call(Request::sync("")))
            .await
            .context("Remote Host handshake timed out")?
            .with_context(|| format!("Remote Host handshake failed; expected Cosmos v{PACKAGE} protocol {VERSION}. Wait for active tasks, then stop any older Host with its own `cosmos shutdown` and retry"))?;
        ensure!(
            reply.host_version == PACKAGE,
            "Remote Host version mismatch: expected v{PACKAGE}, got '{}'. Wait for tasks to finish, stop the old Host and reconnect.",
            reply.host_version
        );
        ensure!(
            reply.snapshot.is_some(),
            "Missing Host snapshot during handshake"
        );
        Ok(client)
    }
    pub(super) async fn ssh_error(&mut self) -> String {
        if let Some(task) = self.stderr.take()
            && let Ok(Ok(s)) = timeout(Duration::from_secs(1), task).await
        {
            return s;
        }
        String::new()
    }
    async fn status(&mut self) -> Result<String> {
        let mut line = String::new();
        timeout(
            Duration::from_secs(20),
            (&mut self.input).take(4096).read_line(&mut line),
        )
        .await
        .context("SSH setup timed out")??;
        match line.trim() {
            "" => {
                let detail = self.ssh_error().await;
                ensure!(!detail.is_empty(), "SSH connection closed");
                anyhow::bail!("SSH connection closed: {detail}")
            }
            "private" => {
                anyhow::bail!("Remote COSMOS_HOME must be private and owned by the SSH user (0700)")
            }
            "windows-private" => {
                anyhow::bail!("Windows Cosmos directories must be private and not junctions")
            }
            "no-sha256" => anyhow::bail!("Remote Linux host needs sha256sum"),
            "corrupt" => anyhow::bail!("Remote Host checksum mismatch; retry the transfer"),
            "incompatible" => anyhow::bail!(
                "Host version or protocol mismatch; check execution permissions and build"
            ),
            status => Ok(status.to_owned()),
        }
    }
    async fn bootstrap(&mut self, windows: bool, progress: impl Fn(&'static str)) -> Result<()> {
        progress(CHECK);
        if windows {
            // -Command - consumes one complete script block and a blank line.
            self.output
                .write_all(include_bytes!("bootstrap.ps1"))
                .await?;
            self.output.write_all(b"\n").await?;
        }
        ensure!(
            self.status().await.context("Cannot start SSH bootstrap; check /bin/sh on Linux or Windows PowerShell on Windows")?
                == "cosmos-ssh-1",
            "Unexpected SSH login banner; disable non-interactive output"
        );
        let target = platform(&self.status().await?)?;
        ensure!(
            windows == (target == Target::Windows),
            "SSH platform changed during setup"
        );
        let arch = target.arch();
        let dev = development(target).await?;
        let source = dev
            .as_deref()
            .map(sha256)
            .unwrap_or_else(|| "release".into());
        self.output
            .write_all(format!("{arch} {PACKAGE} {VERSION} {source}\n").as_bytes())
            .await?;
        match self.status().await?.as_str() {
            "connect" => return Ok(()),
            "__managed-connect" => (),
            "need" => {
                progress(FETCH);
                let bytes = match dev {
                    Some(bytes) => bytes,
                    None => download(target).await.with_context(|| format!("Cannot install Cosmos v{PACKAGE} ({}) from GitHub; no fallback release will be used", target.archive()))?,
                };
                progress(DEPLOY);
                timeout(Duration::from_secs(180), self.upload(&bytes, windows))
                    .await
                    .context("Host transfer timed out")?
                    .context("Cannot deploy remote Host; check disk space and permissions")?;
            }
            _ => anyhow::bail!("Unexpected SSH probe response"),
        }
        progress(START);
        ensure!(
            self.status()
                .await
                .context("Cannot start remote Host; check configuration and daemon.log")?
                == "ready",
            "Invalid Host startup response"
        );
        Ok(())
    }
    async fn upload(&mut self, bytes: &[u8], windows: bool) -> Result<()> {
        self.output
            .write_all(format!("{} {}\n", bytes.len(), sha256(bytes)).as_bytes())
            .await?;
        ensure!(
            self.status().await? == "upload",
            "Remote installation directory unavailable"
        );
        if windows {
            // Keep the PowerShell prelude ASCII; only the native relay handles NDJSON.
            for chunk in bytes.chunks(24 * 1024) {
                self.output
                    .write_all(STANDARD.encode(chunk).as_bytes())
                    .await?;
                self.output.write_all(b"\n").await?;
            }
        } else {
            self.output
                .write_all(bytes)
                .await
                .context("Host transfer interrupted; check SSH and retry")?;
        }
        ensure!(
            self.status().await? == "__managed-connect",
            "Remote installation failed"
        );
        Ok(())
    }
}

// The relay and the daemon are distinct processes. Only replace an older
// managed peer in this profile, and only via the engine's idle-only Shutdown.
#[cfg(any(target_os = "linux", windows))]
const BINARY: &str = if cfg!(windows) {
    "cosmos.exe"
} else {
    "cosmos"
};

#[cfg(any(target_os = "linux", windows))]
fn upgrade(old: &std::path::Path, new: &std::path::Path, root: &std::path::Path) -> bool {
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
    match (build(old, root), build(new, root)) {
        (Some((a, dev)), Some((b, _))) => a < b || (a == b && dev && old != new),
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

#[cfg(any(target_os = "linux", windows))]
pub(super) async fn refresh(socket: Stream) -> Result<Stream> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let root = home().canonicalize()?.join("hosts");
    if !peer(&socket).is_some_and(|old| upgrade(&old, &exe, &root)) {
        return Ok(socket);
    }
    let mut client = Client::from_local(socket);
    let mut result = client.call(Request::Shutdown).await;
    // v3 has the same idle-only Shutdown. Retry only a definite protocol
    // rejection from an older managed peer, never a busy or lost reply.
    if let Err(e) = &result
        && e.downcast_ref::<Rejected>()
            .is_some_and(|r| r.0.starts_with("Protocol mismatch."))
    {
        result = client.call_protocol(3, Request::Shutdown).await;
    }
    match result {
        Ok(_) => {
            drop(client);
            // Shutdown acknowledges before dropping the socket and lock.
            let lock = fs::File::open(home().join("daemon.lock"))?;
            for _ in 0..80 {
                sleep(Duration::from_millis(50)).await;
                if lock.try_lock().is_ok() {
                    break;
                }
                // A concurrent relay may already have started the next Host.
                if let Ok(s) = Stream::connect(endpoint()?).await
                    && peer(&s).as_ref() == Some(&exe)
                {
                    return Ok(s);
                }
            }
        }
        Err(e) if e.is::<Rejected>() => { /* Busy or incompatible: never force. */ }
        Err(e) => return Err(e),
    }
    local().await
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;
    #[test]
    fn ssh_diagnostics_preserve_utf8_and_decode_chinese_windows_errors() {
        assert_eq!(diagnostic("错误\r\n".as_bytes()), "错误");
        assert_eq!(diagnostic(b"\xb4\xed\xce\xf3\r\n"), "错误");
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
