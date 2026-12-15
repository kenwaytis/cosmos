//! One ordered stream per client. SSH only carries frames; it never owns a turn.
mod agent_transfer;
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
async fn send(out: &mut (impl AsyncWrite + Unpin), msg: &impl Serialize) -> Result<()> {
    let mut b = serde_json::to_vec(msg)?;
    b.push(b'\n');
    out.write_all(&b).await?;
    out.flush().await?;
    Ok(())
}
async fn serve_one(socket: Stream, engine: Engine) -> Result<()> {
    let mut lines = BufReader::new(&socket).lines();
    while let Some(line) = lines.next_line().await? {
        let mut reply = match serde_json::from_str::<(u32, Request)>(&line) {
            Ok((VERSION, req)) => engine.handle(req).await.unwrap_or_else(|e| Reply {
                error: format!("{e:#}"),
                ..Default::default()
            }),
            _ => Reply {
                error: "Protocol mismatch. Update cosmos on both hosts.".into(),
                ..Default::default()
            },
        };
        if reply.snapshot.is_some() {
            reply.host_version = release::PACKAGE.into();
            reply.capabilities = vec!["personal-v1".into(), "upgrade-shutdown-v1".into()];
        }
        send(&mut &socket, &reply).await?;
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
fn launch() -> Result<()> {
    #[cfg(windows)]
    isolate_stdio();
    let bin = std::env::current_exe()?.with_file_name(if cfg!(windows) {
        "cosmos.exe"
    } else {
        "cosmos"
    });
    launch_binary(&bin)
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
    if let Ok(name) = endpoint()
        && let Ok(s) = Stream::connect(name).await
    {
        return Ok(s);
    }
    Config::load()?;
    launch()?;
    for _ in 0..80 {
        sleep(Duration::from_millis(50)).await;
        if let Ok(name) = endpoint()
            && let Ok(s) = Stream::connect(name).await
        {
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
    input: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
    output: Box<dyn AsyncWrite + Send + Unpin>,
    _ssh: Option<Child>,
    stderr: Option<tokio::task::JoinHandle<String>>,
}
impl Client {
    fn from_local(stream: Stream) -> Self {
        let (r, w) = tokio::io::split(stream);
        Self {
            personal: true,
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
            Err(std::fs::TryLockError::WouldBlock) => {
                Ok(Some(Self::from_local(Stream::connect(endpoint()?).await?)))
            }
            Err(e) => Err(e.into()),
        }
    }
    /// Installer probes must never initialize a profile, spawn a daemon or use SSH.
    #[cfg(windows)]
    pub async fn existing_local() -> Result<(Self, u32)> {
        let stream = Stream::connect(endpoint()?).await?;
        let pid = stream
            .peer_creds()?
            .pid()
            .context("missing local Host PID")?;
        Ok((Self::from_local(stream), pid))
    }
    pub async fn call(&mut self, req: Request) -> Result<Reply> {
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
        let reply = timeout(Duration::from_secs(135), async {
            send(&mut self.output, &(protocol, req)).await?;
            let mut line = String::new();
            if self.input.read_line(&mut line).await? == 0 {
                anyhow::bail!("connection closed. {}", self.ssh_error().await)
            }
            serde_json::from_str::<Reply>(&line)
                .context("invalid reply; check remote login banner and protocol version")
        })
        .await??;
        if !reply.error.is_empty() {
            return Err(Rejected(reply.error).into());
        }
        Ok(reply)
    }
}
