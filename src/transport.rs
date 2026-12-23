//! One ordered stream per client. SSH only carries frames; it never owns a turn.
mod agent_transfer;
pub(crate) mod attachment;
mod release;
pub use release::available_update;
#[cfg(feature = "desktop")]
pub use release::desktop_package;
mod manager;
mod ssh;
use crate::{engine::Engine, *};
use interprocess::local_socket::{
    ListenerOptions, Name,
    tokio::{Stream, prelude::*},
};
#[cfg(any(target_os = "linux", windows))]
pub use manager::run_manager;
pub use manager::{RemoteStatus, UpdatePolicy, manage_remote};
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::{Duration, sleep, timeout},
};
use tokio_util::sync::CancellationToken;

fn endpoint() -> Result<Name<'static>> {
    #[cfg(windows)]
    {
        use interprocess::local_socket::GenericNamespaced;
        let key = fs::read_to_string(home().join("pipe"))?;
        Ok(format!("cosmos-{}", key.trim()).to_ns_name::<GenericNamespaced>()?)
    }
    #[cfg(unix)]
    {
        use interprocess::local_socket::GenericFilePath;
        Ok(home().join("cosmos.sock").to_fs_name::<GenericFilePath>()?)
    }
}
#[cfg(unix)]
async fn dial() -> Result<Stream> {
    Ok(Stream::connect(endpoint()?).await?)
}

// interprocess 2.4's Tokio local socket uses unbounded WaitNamedPipe in a
// blocking worker. Even dropping a timed-out future leaves Runtime::drop
// waiting for that worker. Open once per async retry, never wait in the OS.
#[cfg(windows)]
async fn dial() -> Result<Stream> {
    use std::os::windows::{fs::OpenOptionsExt, io::OwnedHandle};
    use windows_sys::Win32::{
        Foundation::ERROR_PIPE_BUSY, Storage::FileSystem::FILE_FLAG_OVERLAPPED,
    };
    let key = fs::read_to_string(home().join("pipe"))?;
    let path = format!(r"\\.\pipe\cosmos-{}", key.trim());
    for _ in 0..20 {
        match fs::File::options()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(&path)
        {
            Ok(file) => {
                return Ok(Stream::NamedPipe(
                    OwnedHandle::from(file)
                        .try_into()
                        .map_err(|e| anyhow::anyhow!("Cannot attach local pipe: {e:?}"))?,
                ));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                sleep(Duration::from_millis(25)).await
            }
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("Local Host pipe busy; retry when the Host responds")
}

async fn send(out: &mut (impl AsyncWrite + Unpin), msg: &impl Serialize) -> Result<()> {
    send_frame(out, serde_json::to_vec(msg)?).await
}
async fn send_frame(out: &mut (impl AsyncWrite + Unpin), mut b: Vec<u8>) -> Result<()> {
    b.push(b'\n');
    out.write_all(&b).await?;
    out.flush().await?;
    Ok(())
}
async fn serve_one(socket: Stream, engine: Engine) -> Result<()> {
    let mut lines = BufReader::new(&socket).lines();
    let mut channel = attachment::Channel::default();
    while let Some(line) = lines.next_line().await? {
        let result = match serde_json::from_str::<(u32, Request)>(&line) {
            Ok((VERSION, req)) if !channel.active() => engine.handle(req).await,
            _ => channel.receive(&engine, &line).await,
        };
        drop(line);
        let mut reply = result.unwrap_or_else(|e| Reply {
            error: format!("{e:#}"),
            ..Default::default()
        });
        if reply.snapshot.is_some() {
            reply.host_version = release::PACKAGE.into();
            reply.capabilities = vec![
                concat!("build:", env!("COSMOS_BUILD_ID")).into(),
                format!("protocol:{VERSION}"),
                "personal-v1".into(),
                "live-sync-v1".into(),
                "project-directories-v2".into(),
                "upgrade-shutdown-v1".into(),
                attachment::instance().into(),
            ];
        }
        // serve runs on a current-thread executor. A reconnect can carry the
        // entire path; do not stall other clients or hold the projection as
        // well as the encoded frame while waiting for a slow socket.
        let encode_off_thread =
            reply.snapshot.is_some() || reply.patch.as_ref().is_some_and(|p| p.large());
        let encode = move || serde_json::to_vec(&reply);
        let bytes = if encode_off_thread {
            tokio::task::spawn_blocking(encode).await??
        } else {
            encode()?
        };
        send_frame(&mut &socket, bytes).await?;
        if engine.shutdown.is_cancelled() {
            break;
        }
    }
    Ok(())
}
pub async fn daemon() -> Result<()> {
    init()?;
    let lock = fs::File::create(home().join("daemon.lock"))?;
    lock.try_lock().context("a host is already running")?;
    #[cfg(windows)]
    fs::write(home().join("pipe"), uuid::Uuid::new_v4().to_string())?;
    let listener = ListenerOptions::new()
        .name(endpoint()?)
        .try_overwrite(true)
        .create_tokio()?;
    #[cfg(any(target_os = "linux", windows))]
    manager::record_writer()?;
    let engine = Engine::start(lock)?;
    loop {
        tokio::select! {
            _=engine.shutdown.cancelled()=>{sleep(Duration::from_millis(120)).await;break;},
            r=listener.accept()=>{let conn=r?;let e=engine.clone();tokio::spawn(async move{if let Err(err)=serve_one(conn,e).await {eprintln!("client: {err}");}});}
        }
    }
    Ok(())
}
/// The OS can inherit the *original* CLI pipe handles even when Command
/// assigns NUL to the daemon's stdio. Keep only the explicitly duplicated
/// child handles inheritable, otherwise `cosmos ls | ...` hangs on first use.
#[cfg(windows)]
pub fn isolate_stdio() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    for handle in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        // SAFETY: borrowed process handles. A GUI process may have no stdio;
        // SetHandleInformation returns false for absent handles.
        unsafe {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
        }
    }
}
pub const BUILD_INFO: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " build:",
    env!("COSMOS_BUILD_ID")
);
fn matches_build(r: &Reply) -> bool {
    r.host_version == release::PACKAGE
        && [
            concat!("build:", env!("COSMOS_BUILD_ID")),
            "project-directories-v2",
            "upgrade-shutdown-v1",
            "personal-v1",
            &format!("protocol:{VERSION}"),
        ]
        .iter()
        .all(|key| r.capabilities.iter().any(|c| c == key))
}
fn sibling() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(if cfg!(windows) {
        "cosmos.exe"
    } else {
        "cosmos"
    }))
}
/// A local socket is the authority, never an SSH hostname or machine label.
/// The atomic shutdown request is sent over the same stream we inspected.
pub async fn update_local() -> Result<()> {
    timeout(Duration::from_secs(30), switch_local())
        .await
        .context("Local Host update timed out; reconnect and check the running version")?
}
async fn switch_local() -> Result<()> {
    init()?;
    let _lock = manager::switch_lock().await?;
    Config::load()?;
    let bin = sibling()?;
    let info = Command::new(&bin)
        .arg("build-info")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    ensure!(
        info.status.success() && String::from_utf8_lossy(&info.stdout).trim() == BUILD_INFO,
        "Install matching Desktop and CLI builds before restarting the Host"
    );
    #[cfg(any(target_os = "linux", windows))]
    {
        manager::check_floor()?;
        manager::stage_local(&bin)?;
    }
    #[cfg(any(target_os = "linux", windows))]
    let mut recovery = None;
    if let Ok(s) = dial().await {
        #[cfg(any(target_os = "linux", windows))]
        let old = manager::recovery_peer(&s);
        let mut c = Client::from_local(s);
        let r = c.call(Request::sync("")).await?;
        ensure!(
            r.snapshot.is_some() && r.capabilities.iter().any(|v| v == "upgrade-shutdown-v1"),
            "Cannot verify idle-only shutdown; stop this legacy Host manually when idle"
        );
        ensure!(
            !r.host_version
                .parse::<semver::Version>()?
                .cmp_precedence(&release::PACKAGE.parse()?)
                .is_gt(),
            "Refusing local Host downgrade"
        );
        if matches_build(&r) {
            return Ok(());
        }
        #[cfg(any(target_os = "linux", windows))]
        {
            recovery = old.map(|bin| (bin, r.host_version));
        }
        c.call(Request::UpgradeShutdown)
            .await
            .context("Could not restart Host; wait for pending work to finish and retry")?;
    }
    #[cfg(any(target_os = "linux", windows))]
    manager::writer_gone().await?;
    #[cfg(not(any(target_os = "linux", windows)))]
    sleep(Duration::from_millis(300)).await;
    let result = async {
        let mut c = Client::from_local(start_local().await?);
        let r = c.call(Request::sync("")).await?;
        ensure!(
            matches_build(&r),
            "Another Host won startup; check running version and retry when idle"
        );
        Ok::<_, anyhow::Error>(())
    }
    .await;
    #[cfg(any(target_os = "linux", windows))]
    if let Err(error) = &result
        && let Some((old, version)) = recovery
    {
        match manager::restore(&old, &version).await {
            Ok(()) => anyhow::bail!("Update failed; previous Host restored: {error:#}"),
            Err(e) => anyhow::bail!("{error:#}; could not safely restore the previous Host: {e:#}"),
        }
    }
    result
}
fn launch_binary(bin: &std::path::Path) -> Result<()> {
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home().join("daemon.log"))?;
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("serve")
        .current_dir(home().canonicalize()?)
        .env("COSMOS_HOME", home().canonicalize()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x00000008 | 0x00000200);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("starting {}", bin.display()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
async fn local() -> Result<Stream> {
    init()?;
    let _lock = manager::switch_lock().await?;
    start_local().await
}
#[cfg(feature = "desktop")]
pub async fn desktop_update_lock() -> Result<fs::File> {
    manager::switch_lock().await
}

async fn start_local() -> Result<Stream> {
    if let Ok(s) = dial().await {
        return Ok(s);
    }
    // Do not spawn into an installation or an unresponsive writer.
    #[cfg(windows)]
    {
        let writer = fs::File::create(home().join("daemon.lock"))?;
        writer
            .try_lock()
            .context("Local Host is busy or updating; retry when idle")?;
    }
    Config::load()?;
    #[cfg(any(target_os = "linux", windows))]
    manager::check_floor()?;
    #[cfg(windows)]
    isolate_stdio();
    launch_binary(&sibling()?)?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    while tokio::time::Instant::now() < deadline {
        sleep(Duration::from_millis(50)).await;
        if let Ok(s) = dial().await {
            return Ok(s);
        }
    }
    anyhow::bail!(
        "host failed to start; see {}",
        home().join("daemon.log").display()
    )
}
pub async fn bridge(managed: bool) -> Result<()> {
    #[cfg(any(target_os = "linux", windows))]
    let socket = if managed {
        manager::managed_socket().await?
    } else {
        local().await?
    };
    #[cfg(not(any(target_os = "linux", windows)))]
    let socket = local().await?;
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();
    if managed {
        output.write_all(b"ready\n").await?;
        output.flush().await?;
    }
    let mut remote = BufReader::new(&socket).lines();
    while let Some(mut line) = input.next_line().await? {
        line.push('\n');
        (&socket).write_all(line.as_bytes()).await?;
        let mut reply = remote.next_line().await?.context("host exited")?;
        reply.push('\n');
        output.write_all(reply.as_bytes()).await?;
        output.flush().await?;
    }
    Ok(())
}
/// A valid negative reply, unlike an I/O failure with unknown delivery status.
#[derive(Debug)]
pub struct Rejected(String);
impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

pub struct Client {
    personal: bool,
    pub(crate) directories: bool,
    attachment_host: Option<Host>,
    attachment_instance: Option<String>,
    attachment_cancel: CancellationToken,
    input: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
    output: Box<dyn AsyncWrite + Send + Unpin>,
    _ssh: Option<Child>,
    stderr: Option<tokio::task::JoinHandle<String>>,
}
impl Drop for Client {
    fn drop(&mut self) {
        // Control connection replaced: do not transfer its references to the
        // next SSH endpoint, even if the operator reuses the same Host name.
        self.attachment_cancel.cancel();
    }
}
impl Client {
    fn from_local(stream: Stream) -> Self {
        let (r, w) = tokio::io::split(stream);
        Self {
            personal: true,
            directories: true,
            attachment_host: None,
            attachment_instance: None,
            attachment_cancel: CancellationToken::new(),
            input: BufReader::new(Box::new(r)),
            output: Box::new(w),
            _ssh: None,
            stderr: None,
        }
    }
    /// Only probe an existing local daemon. Do not launch a new Host during upgrade.
    #[cfg(feature = "desktop")]
    pub async fn local_for_update() -> Result<Option<Self>> {
        let lock = fs::File::create(home().join("daemon.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(None),
            Err(std::fs::TryLockError::WouldBlock) => Ok(Some(Self::from_local(dial().await?))),
            Err(e) => Err(e.into()),
        }
    }
    /// Installer probes must never initialize a profile, spawn a daemon or use SSH.
    #[cfg(windows)]
    pub async fn existing_local() -> Result<(Self, u32)> {
        let stream = dial().await?;
        let pid = stream
            .peer_creds()?
            .pid()
            .context("missing local Host PID")?;
        Ok((Self::from_local(stream), pid))
    }
    pub async fn call(&mut self, req: Request) -> Result<Reply> {
        // A desktop-local path is never an SSH Host path. Remote attachments
        // require an explicit source-side relay, not the local submission wrapper.
        if self._ssh.is_some()
            && let Request::Attached {
                request,
                attachments,
            } = req
        {
            return self.direct(*request, attachments).await;
        }
        if !self.directories
            && let Request::Coordinate { request } = &req
            && matches!(
                request.name.as_str(),
                "browse_directories" | "search_directories" | "add_workspace"
            )
        {
            return Err(Rejected(
                "Directory tools require a newer remote Host; use manually registered projects"
                    .into(),
            )
            .into());
        }
        // Project registration is an optional Desktop index hint, not a user action.
        if !self.personal && matches!(req, Request::Register { .. }) {
            return Ok(Reply::default());
        }
        if !self.personal
            && matches!(
                req,
                Request::Start { personal: true, .. }
                    | Request::PersonalFolder
                    | Request::UndoMemory { .. }
                    | Request::Coordinate { .. }
            )
        {
            return Err(Rejected("This feature requires a newer remote Host".into()).into());
        }
        self.call_protocol(VERSION, req).await
    }
    async fn call_protocol(&mut self, protocol: u32, req: Request) -> Result<Reply> {
        self.exchange(protocol, req).await
    }
    async fn exchange(&mut self, protocol: u32, req: impl Serialize) -> Result<Reply> {
        let reply = timeout(Duration::from_secs(135), async {
            send(&mut self.output, &(protocol, req)).await?;
            let mut line = String::new();
            if self.input.read_line(&mut line).await? == 0 {
                anyhow::bail!("connection closed. {}", self.ssh_error().await)
            }
            let large = line.len() >= 256 * 1024;
            let decode = move || serde_json::from_str::<Reply>(&line);
            if large {
                tokio::task::spawn_blocking(decode).await?
            } else {
                decode()
            }
            .context("invalid reply; check remote login banner and protocol version")
        })
        .await??;
        if !reply.error.is_empty() {
            return Err(Rejected(reply.error).into());
        }
        Ok(reply)
    }
}
