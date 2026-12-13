//! A single OpenSSH process for probe, optional upload and the existing relay.
use super::{release::*, *};
use tokio::io::AsyncReadExt;

const CONNECT: &str = "Connecting to remote host…";
const CHECK: &str = "Checking remote environment…";
const FETCH: &str = "Getting Cosmos…";
const DEPLOY: &str = "Deploying remote Host…";
const START: &str = "Starting remote Host…";
const HANDSHAKE: &str = "Establishing connection…";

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
        let command = if automatic {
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
        let mut cmd = Command::new("ssh");
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        if let Some(config) = &h.ssh_config {
            cmd.arg("-F").arg(config);
        }
        let mut child = cmd
            .args([
                "-T",
                "-oBatchMode=yes",
                "-oConnectTimeout=8",
                "-oServerAliveInterval=15",
                "-oServerAliveCountMax=2",
                "--",
                &h.ssh,
                &command,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("Cannot start OpenSSH; install the ssh client")?;

        // Drain continuously (ssh warnings must not stall the stream), keeping
        // just a bounded diagnostic on early exit.
        let mut stderr = child.stderr.take().unwrap();
        let diagnostic = tokio::spawn(async move {
            let mut bytes = vec![];
            let _ = (&mut stderr).take(4096).read_to_end(&mut bytes).await;
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
            String::from_utf8_lossy(&bytes).trim().to_owned()
        });
        let mut client = Self {
            input: BufReader::new(Box::new(child.stdout.take().unwrap())),
            output: Box::new(child.stdin.take().unwrap()),
            _ssh: Some(child),
            stderr: Some(diagnostic),
        };
        if automatic {
            timeout(Duration::from_secs(360), client.bootstrap(&progress))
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
            "no-sha256" => anyhow::bail!("Remote Linux host needs sha256sum"),
            "corrupt" => anyhow::bail!("Remote Host checksum mismatch; retry the transfer"),
            "incompatible" => anyhow::bail!(
                "Host version or protocol mismatch; check execution permissions and build"
            ),
            status => Ok(status.to_owned()),
        }
    }
    async fn bootstrap(&mut self, progress: impl Fn(&'static str)) -> Result<()> {
        ensure!(
            self.status()
                .await
                .context("Cannot connect over SSH; check the address, host key and key login")?
                == "cosmos-ssh-1",
            "Unexpected SSH login banner; disable non-interactive output"
        );
        progress(CHECK);
        let arch = platform(&self.status().await?)?;
        let dev = development(arch).await?;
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
                    None => download(arch).await.with_context(|| format!("Cannot install Cosmos v{PACKAGE} for Linux {arch} from GitHub; no fallback release will be used"))?,
                };
                progress(DEPLOY);
                timeout(Duration::from_secs(180), self.upload(&bytes))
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
    async fn upload(&mut self, bytes: &[u8]) -> Result<()> {
        self.output
            .write_all(format!("{} {}\n", bytes.len(), sha256(bytes)).as_bytes())
            .await?;
        ensure!(
            self.status().await? == "upload",
            "Remote installation directory unavailable"
        );
        self.output
            .write_all(bytes)
            .await
            .context("Host transfer interrupted; check SSH and retry")?;
        ensure!(
            self.status().await? == "__managed-connect",
            "Remote installation failed"
        );
        Ok(())
    }
}

// The relay and the daemon are distinct processes. Only replace an older
// managed peer in this profile, and only via the engine's idle-only Shutdown.
#[cfg(target_os = "linux")]
fn upgrade(old: &std::path::Path, new: &std::path::Path, root: &std::path::Path) -> bool {
    fn build(path: &std::path::Path, root: &std::path::Path) -> Option<(semver::Version, bool)> {
        let dir = path.parent()?;
        if dir.parent()? != root.join(std::env::consts::ARCH) || path.file_name()? != "cosmos" {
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
pub(super) async fn refresh(socket: Stream) -> Result<Stream> {
    let exe = std::env::current_exe()?;
    let root = home().canonicalize()?.join("hosts");
    let peer = |s: &Stream| {
        let pid = s.peer_creds().ok()?.pid()?;
        fs::read_link(format!("/proc/{pid}/exe")).ok()
    };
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn only_upgrade_older_managed_peers() {
        let root = PathBuf::from("profile/hosts");
        let bin = |v: &str| {
            root.join(std::env::consts::ARCH)
                .join(format!("{v}-{}", "a".repeat(64)))
                .join("cosmos")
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
