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

// A non-interactive NixOS shell may have neither a login PATH nor /usr/bin/uname.
// Keep the common probe first; cmd.exe also understands || and fails both commands.
const PLATFORM_PROBE: &str = "uname -sm || /run/current-system/sw/bin/uname -sm";

async fn windows_shell(h: &Host) -> Result<bool> {
    // A missing uname is a hint, not proof: bootstrap must still report Windows AMD64.
    let mut child = ssh(h)
        .arg(PLATFORM_PROBE)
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
        let mut client = if h.ssh.is_empty() {
            Self::from_local(local().await?)
        } else {
            let c = Self::open(h, &progress, "relay").await?;
            progress(HANDSHAKE);
            c
        };
        // The relay can be newer than the daemon. A valid v4 Sync round trip,
        // not package equality or a relay banner, establishes compatibility.
        let reply = timeout(Duration::from_secs(25), client.call(Request::sync("")))
            .await
            .context("Host handshake timed out")?
            .with_context(|| {
                format!("Host handshake failed (protocol {VERSION}); check Host management")
            })?;
        ensure!(
            reply.snapshot.is_some(),
            "Missing Host snapshot during handshake"
        );
        let version =
            semver::Version::parse(&reply.host_version).context("Unknown Host version")?;
        if !matches_build(&reply) {
            eprintln!(
                "Cosmos: {} Host v{} differs from {BUILD_INFO} ({}); check Settings → Updates{}",
                if h.ssh.is_empty() { "local" } else { "SSH" },
                reply.host_version,
                reply
                    .capabilities
                    .iter()
                    .find(|v| v.starts_with("build:"))
                    .map(String::as_str)
                    .unwrap_or("unknown build"),
                if h.ssh.is_empty() {
                    " or run cosmos update-host"
                } else {
                    ""
                }
            );
        }
        if !h.ssh.is_empty() {
            client.attachment_instance = reply
                .capabilities
                .iter()
                .find(|c| c.starts_with("attachment-v1:"))
                .cloned();
        }
        client.directories = reply
            .capabilities
            .iter()
            .any(|c| c == "project-directories-v2");
        client.personal =
            reply.capabilities.iter().any(|c| c == "personal-v1") || reply.host_version == "0.8.0";
        ensure!(
            version >= semver::Version::new(0, 7, 2),
            "Unsupported Host v{version}"
        );
        Ok(client)
    }
    pub(super) async fn open(
        h: &Host,
        progress: impl Fn(&'static str),
        mode: &str,
    ) -> Result<Self> {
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
            personal: false,
            directories: false,
            attachment_host: Some(h.clone()),
            attachment_instance: None,
            attachment_cancel: CancellationToken::new(),
            input: BufReader::new(Box::new(child.stdout.take().unwrap())),
            output: Box::new(child.stdin.take().unwrap()),
            _ssh: Some(child),
            stderr: Some(diagnostic),
        };
        if automatic {
            timeout(
                Duration::from_secs(360),
                client.bootstrap(windows, &progress, mode),
            )
            .await
            .context("SSH setup timed out")??;
        }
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
    pub(super) async fn status(&mut self) -> Result<String> {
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
    async fn bootstrap(
        &mut self,
        windows: bool,
        progress: impl Fn(&'static str),
        mode: &str,
    ) -> Result<()> {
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
            .write_all(format!("{arch} {PACKAGE} {VERSION} {source} {mode}\n").as_bytes())
            .await?;
        match self.status().await?.as_str() {
            "connect" if mode == "relay" => return Ok(()),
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
        if mode != "relay" {
            return Ok(());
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

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    fn probe_without_login_path_selects_musl() {
        for arch in ["x86_64", "aarch64"] {
            let probe = PLATFORM_PROBE.replace(
                "/run/current-system/sw/bin/uname -sm",
                &format!("echo Linux {arch}"),
            );
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &probe])
                .env("PATH", "/nonexistent")
                .output()
                .unwrap();
            assert!(out.status.success());
            let target = platform(&diagnostic(&out.stdout)).unwrap();
            assert_eq!(target.archive(), format!("cosmos-linux-{arch}-musl.tar.gz"));
        }
    }
    #[test]
    fn ssh_diagnostics_preserve_utf8_and_decode_chinese_windows_errors() {
        assert_eq!(diagnostic("错误\r\n".as_bytes()), "错误");
        assert_eq!(diagnostic(b"\xb4\xed\xce\xf3\r\n"), "错误");
    }
}
