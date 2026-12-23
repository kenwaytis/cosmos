//! SSH management is a separate process and stream, never a frame on the
//! user's relay. A failed management operation cannot consume a data reply.
use super::{release::PACKAGE, *};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePolicy {
    #[default]
    Auto,
    Ask,
    Manual,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteStatus {
    pub version: String,
    pub target: String,
    pub protocol: u32,
    pub managed: bool,
    pub compatible: bool,
    pub busy: Option<bool>,
    pub pending: bool,
    pub updated: bool,
    pub detail: String,
}

/// `now` authorizes an attempt, not interruption. Even an approved switch
/// requires verified ownership, a full idle snapshot and the Host's final gate.
pub async fn manage_remote(host: &Host, policy: UpdatePolicy, now: bool) -> Result<RemoteStatus> {
    ensure!(!host.ssh.is_empty(), "Select an SSH Host");
    ensure!(
        host.binary.is_empty(),
        "Custom binaries are managed by their owner"
    );
    let mode = if now || policy == UpdatePolicy::Auto {
        "apply"
    } else {
        "probe"
    };
    let mut channel = Client::open(host, |_| {}, mode).await?;
    let status: RemoteStatus = serde_json::from_str(&channel.status().await?)
        .context("Invalid remote management response")?;
    ensure!(
        status.target == PACKAGE,
        "Unexpected remote manager version"
    );
    Ok(status)
}

#[cfg(any(target_os = "linux", windows))]
mod host;
#[cfg(any(target_os = "linux", windows))]
pub use host::run_manager;
#[cfg(any(target_os = "linux", windows))]
pub(super) use host::{
    check_floor, managed_socket, record_writer, recovery_peer, restore, stage_local, writer_gone,
};

pub(super) async fn switch_lock() -> Result<fs::File> {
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
