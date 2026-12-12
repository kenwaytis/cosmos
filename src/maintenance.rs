//! Runs from Setup's temporary directory, never from the image being replaced.
use anyhow::{Context, Result, ensure};
use cosmos_agent::{
    Request,
    transport::{Client, Rejected},
};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WAIT_OBJECT_0},
    System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    },
};

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum Action {
    Prepare,
    Close,
    Force,
}

// Contract with scripts/cosmos.iss. Errors (including unknown owners) block setup.
pub enum Status {
    Ready = 0,
    Desktop = 10,
    Busy = 11,
    Unresponsive = 12,
}

const PROBE: Duration = Duration::from_secs(3);
const GRACE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(100);

// Opening without create/truncate checks both mapped images and unrelated locks.
fn released(path: &Path) -> bool {
    match OpenOptions::new().write(true).share_mode(0).open(path) {
        Ok(_) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

async fn wait_released(path: &Path) {
    while !released(path) {
        sleep(POLL).await;
    }
}

fn verified_process(pid: u32, image: &Path, access: u32) -> Result<OwnedHandle> {
    let mut name = vec![0u16; 32768];
    let mut len = name.len() as u32;
    // SAFETY: OpenProcess returns a new, owned handle or NULL. The buffer has
    // len writable UTF-16 units and the handle stays alive throughout the query.
    let process = unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | access, 0, pid);
        if raw.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        let process = OwnedHandle::from_raw_handle(raw);
        if QueryFullProcessImageNameW(raw, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut len) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        process
    };
    let actual = PathBuf::from(OsString::from_wide(&name[..len as usize]));
    ensure!(
        actual.canonicalize()? == image,
        "process belongs to another installation"
    );
    Ok(process)
}

fn close_desktop(image: &PathBuf) -> Result<()> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows is synchronous, and data borrows the caller's path.
        unsafe {
            let image = &*(data as *const PathBuf);
            let mut pid = 0;
            if IsWindowVisible(hwnd) != 0
                && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && let Ok(_owner) = verified_process(pid, image, 0)
            {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    // SAFETY: visit never retains the pointer or stops enumeration.
    if unsafe { EnumWindows(Some(visit), std::ptr::from_ref(image) as LPARAM) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

struct Host {
    client: Client,
    process: OwnedHandle,
}

impl Host {
    async fn connect(image: &Path, force: bool) -> Result<Self> {
        let (client, pid) = timeout(PROBE, Client::existing_local()).await??;
        let access = PROCESS_SYNCHRONIZE | if force { PROCESS_TERMINATE } else { 0 };
        // Check the kernel-reported pipe server, not PATH, a PID file or a process name.
        let process = verified_process(pid, image, access)?;
        Ok(Self { client, process })
    }

    async fn running(&mut self) -> Result<Vec<String>> {
        let snapshot = self
            .client
            .call(Request::sync(""))
            .await?
            .snapshot
            .context("missing Host snapshot")?;
        Ok(snapshot
            .sessions
            .into_iter()
            .filter(|s| s.state == "running")
            .map(|s| s.id)
            .collect())
    }

    fn exited(&self) -> bool {
        // SAFETY: process is an owned handle opened with SYNCHRONIZE.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }

    async fn stop(&mut self, force: bool) -> Result<Status> {
        if force {
            for id in self.running().await? {
                // A session may have finished since the snapshot. Shutdown below
                // is the authority on whether all workers have actually stopped.
                if let Err(e) = self.client.call(Request::Stop { id }).await
                    && !e.is::<Rejected>()
                {
                    return Err(e);
                }
            }
        }
        loop {
            match self.client.call(Request::Shutdown).await {
                Ok(_) => break,
                Err(e) if e.is::<Rejected>() => {
                    if !force {
                        return Ok(Status::Busy);
                    }
                    sleep(POLL).await;
                }
                Err(e) => return Err(e),
            }
        }
        while !self.exited() {
            sleep(POLL).await;
        }
        Ok(Status::Ready)
    }

    async fn shutdown(&mut self, force: bool) -> Result<Status> {
        match timeout(GRACE, self.stop(force)).await {
            Ok(result) => result,
            Err(_) if !force => Ok(Status::Unresponsive),
            Err(_) => {
                // SAFETY: same verified pipe-server handle held since connection;
                // never reopen by PID (which could now identify another process).
                if !self.exited()
                    && unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } == 0
                {
                    return Err(io::Error::last_os_error().into());
                }
                Ok(Status::Ready)
            }
        }
    }
}

pub async fn prepare(action: Action, directory: &Path) -> Result<Status> {
    let dir = fs::canonicalize(directory)?;
    let desktop = dir.join("cosmos-desktop.exe");
    let cli = dir.join("cosmos.exe");
    let force = action == Action::Force;
    let mut host = if released(&cli) {
        None
    } else {
        Some(Host::connect(&cli, force).await?)
    };
    // Inspect before closing the UI: a running turn may need a user answer.
    if !force && let Some(h) = &mut host {
        match timeout(PROBE, h.running()).await {
            Ok(Ok(runs)) if runs.is_empty() => (),
            Ok(Err(e)) => return Err(e),
            Ok(_) => return Ok(Status::Busy),
            Err(_) => return Ok(Status::Unresponsive),
        }
    }
    if !released(&desktop) {
        if action == Action::Prepare {
            return Ok(Status::Desktop);
        }
        close_desktop(&desktop)?;
        timeout(GRACE, wait_released(&desktop))
            .await
            .context("Desktop still open")?;
    }
    if let Some(mut h) = host {
        match h.shutdown(force).await? {
            Status::Ready => (),
            other => return Ok(other),
        }
    }
    // A CLI, another profile, or a newly launched Desktop can still hold a file.
    timeout(PROBE, wait_released(&cli))
        .await
        .context("CLI still in use")?;
    ensure!(released(&desktop) && released(&cli), "Cosmos restarted");
    Ok(Status::Ready)
}
