//! Stage only the two expected binaries, on the destination filesystem. The
//! temporary copy of Desktop can finish the swap after Windows releases the UI.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use tempfile::TempDir;

const SETUP: &str = "cosmos-windows-x64-setup.exe";
const PREFIX: &str = ".cosmos-update-";
const MAX: u64 = 512 << 20;
fn binaries() -> [&'static str; 2] {
    if cfg!(windows) {
        ["cosmos.exe", "cosmos-desktop.exe"]
    } else {
        ["cosmos", "cosmos-desktop"]
    }
}
fn base() -> Result<PathBuf> {
    let exe = env::current_exe()?;
    ensure!(exe.ends_with(binaries()[1]), "Unsupported Desktop filename");
    let dir = exe.parent().context("No install directory")?;
    for name in binaries() {
        ensure!(
            dir.join(name).symlink_metadata()?.is_file(),
            "Expected a regular file: {name}"
        );
    }
    Ok(dir.into())
}
fn installed(dir: &Path) -> bool {
    dir.join("unins000.dat").is_file() && dir.join("unins000.exe").is_file()
}

#[cfg(windows)]
pub(crate) fn installed_desktop() -> bool {
    base().is_ok_and(|dir| installed(&dir))
}

pub fn destination() -> Result<(&'static str, TempDir)> {
    let dir = base()?;
    let asset = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => "cosmos-linux-x86_64-gnu.tar.gz",
        ("macos", "aarch64") => "cosmos-macos-arm64.tar.gz",
        ("windows", "x86_64") if installed(&dir) => SETUP,
        ("windows", "x86_64") => "cosmos-windows-x64.zip",
        _ => bail!("Unsupported Desktop platform"),
    };
    let stage = tempfile::Builder::new()
        .prefix(PREFIX)
        .tempdir_in(dir)
        .context("Installation directory not writable")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(stage.path(), fs::Permissions::from_mode(0o700))?;
    }
    Ok((asset, stage))
}
fn extract(dir: &Path, name: &str, size: u64, reader: impl Read) -> Result<()> {
    ensure!((1..=MAX).contains(&size), "Invalid executable size");
    let mut out = File::create_new(dir.join(name))?;
    ensure!(
        io::copy(&mut reader.take(size + 1), &mut out)? == size,
        "Incomplete executable"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        out.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    out.sync_all()?;
    Ok(())
}
fn unpack(dir: &Path, asset: &str, bytes: &[u8]) -> Result<()> {
    if asset == SETUP {
        return extract(dir, SETUP, bytes.len() as u64, bytes);
    }
    if asset.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(io::Cursor::new(bytes))?;
        for name in binaries() {
            let entry = zip.by_name(name)?;
            ensure!(entry.is_file() && !entry.is_symlink(), "Invalid ZIP entry");
            extract(dir, name, entry.size(), entry)?;
        }
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes).take(2 * MAX));
        for entry in tar.entries()? {
            let entry = entry?;
            if let Some(name) = binaries()
                .into_iter()
                .find(|n| entry.path_bytes().as_ref() == n.as_bytes())
            {
                ensure!(entry.header().entry_type().is_file(), "Invalid tar entry");
                extract(dir, name, entry.size(), entry)?;
            }
        }
        ensure!(
            binaries().iter().all(|n| dir.join(n).is_file()),
            "Missing executable"
        );
    }
    Ok(())
}

// Pin the extracted payload as well as the release archive: the user can leave
// a downloaded update staged for hours before choosing Restart.
fn fingerprint(stage: &Path, setup: bool) -> Result<String> {
    let mut hashes = String::new();
    let names = binaries();
    for name in if setup { &[SETUP][..] } else { &names[..] } {
        let path = stage.join(name);
        ensure!(path.symlink_metadata()?.is_file(), "Invalid staged file");
        let mut file = File::open(path)?;
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buf = [0; 65536];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        for byte in hash.finish().as_ref() {
            use std::fmt::Write;
            write!(hashes, "{byte:02x}")?;
        }
    }
    Ok(hashes)
}

pub struct Stage {
    dir: TempDir,
    hashes: String,
}
impl Stage {
    pub fn prepare(stage: TempDir, asset: &str, bytes: &[u8]) -> Result<Self> {
        unpack(stage.path(), asset, bytes)?;
        let helper = stage.path().join(helper_name());
        fs::copy(env::current_exe()?, helper)?;
        Ok(Self {
            hashes: fingerprint(stage.path(), asset == SETUP)?,
            dir: stage,
        })
    }
    pub fn launch(self) -> Result<()> {
        let guard = File::create_new(self.dir.path().join("exit.lock"))?;
        guard.lock()?;
        Command::new(self.dir.path().join(helper_name()))
            .arg("--apply-update")
            .arg(self.hashes)
            .spawn()?;
        // The kernel releases this lock at process exit, not at window close.
        std::mem::forget(guard);
        let _ = self.dir.keep();
        Ok(())
    }
}
fn helper_name() -> &'static str {
    if cfg!(windows) { "apply.exe" } else { "apply" }
}
fn wait_lock(lock: &File) -> Result<()> {
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e.into()),
        }
    }
}
fn swap(dir: &Path, stage: &Path) -> Result<()> {
    let mut moved = Vec::new();
    let result = (|| -> Result<()> {
        for name in binaries() {
            let target = dir.join(name);
            let backup = stage.join(format!("old-{name}"));
            fs::rename(&target, &backup)?;
            moved.push((target.clone(), backup));
            fs::rename(stage.join(name), target)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for (target, backup) in moved.into_iter().rev() {
            fs::rename(backup, target).context("Could not restore Cosmos; backups retained")?;
        }
        return Err(error);
    }
    Ok(())
}
fn install(dir: &Path, stage: &Path, hashes: &str) -> Result<()> {
    let setup = cfg!(windows) && hashes.len() == 64;
    ensure!(
        fingerprint(stage, setup)? == hashes,
        "Staged update checksum mismatch"
    );
    let lock = File::create(cosmos_agent::home().join("daemon.lock"))?;
    wait_lock(&lock)?;
    if setup {
        let path = dir
            .to_str()
            .context("Invalid install path")?
            .trim_start_matches(r"\\?\");
        let status = Command::new(stage.join(SETUP))
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"])
            .arg(format!("/DIR={path}"))
            .status()?;
        ensure!(status.success(), "Setup failed: {status}");
    } else {
        swap(dir, stage)?;
        #[cfg(windows)]
        notify_desktop_changed(dir);
    }
    Ok(())
}
// Setup notifies the Shell itself. ZIP updates replace the same path in place.
#[cfg(windows)]
fn notify_desktop_changed(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW, SHChangeNotify,
    };
    let path: Vec<u16> = dir
        .join(binaries()[1])
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: SHCNF_PATHW takes a live, NUL-terminated wide path and no second item.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM as i32,
            SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
            path.as_ptr().cast(),
            std::ptr::null(),
        );
    }
}

fn apply() -> Result<()> {
    let exe = env::current_exe()?;
    let stage = exe.parent().context("No staging directory")?;
    ensure!(
        exe.ends_with(helper_name())
            && stage
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(PREFIX)),
        "Not a staged helper"
    );
    let dir = stage.parent().context("No destination")?;
    wait_lock(&File::open(stage.join("exit.lock"))?)?;
    let hashes = env::args().nth(2).context("Missing update checksum")?;
    let result = install(dir, stage, &hashes);
    let mut restart = Command::new(dir.join(binaries()[1]));
    restart.env_remove("COSMOS_UPDATE_ERROR");
    if let Err(e) = &result {
        restart.env("COSMOS_UPDATE_ERROR", format!("{e:#}"));
    }
    #[cfg(windows)]
    if result.is_ok() {
        restart.env("COSMOS_UPDATE_CLEANUP", stage.file_name().unwrap());
    }
    if let Err(e) = restart.spawn() {
        if result.is_err() || hashes.len() != 128 {
            return Err(e.into());
        }
        for name in binaries() {
            fs::rename(stage.join(format!("old-{name}")), dir.join(name))?;
        }
        #[cfg(windows)]
        notify_desktop_changed(dir);
        restart
            .env_remove("COSMOS_UPDATE_CLEANUP")
            .env("COSMOS_UPDATE_ERROR", e.to_string())
            .spawn()?;
    }
    if result.is_ok() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}
pub fn run_helper() -> bool {
    #[cfg(windows)]
    if let Ok(name) = env::var("COSMOS_UPDATE_CLEANUP")
        && name.starts_with(PREFIX)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        && let Ok(dir) = base()
    {
        // The running image is the only file the Windows helper cannot unlink.
        std::thread::spawn(move || {
            let path = dir.join(name);
            for _ in 0..40 {
                if fs::remove_file(path.join(helper_name())).is_ok() {
                    let _ = fs::remove_dir(path);
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
    if env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("--apply-update")) {
        return false;
    }
    if let Err(e) = apply() {
        eprintln!("Cosmos update: {e:#}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_setup_installs_share_the_start_menu_identity() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        assert!(!installed(dir));
        File::create(dir.join("unins000.exe"))?;
        assert!(!installed(dir));
        File::create(dir.join("unins000.dat"))?;
        assert!(installed(dir));
        Ok(())
    }

    #[test]
    fn changed_payload_is_rejected_before_swap() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        for name in binaries() {
            fs::write(stage.path().join(name), b"verified")?;
        }
        let hashes = fingerprint(stage.path(), false)?;
        fs::write(stage.path().join(binaries()[1]), b"changed")?;
        assert!(
            install(root.path(), stage.path(), &hashes)
                .unwrap_err()
                .to_string()
                .contains("checksum mismatch")
        );
        Ok(())
    }
    #[test]
    fn failed_second_replacement_restores_both_programs() -> Result<()> {
        let root = tempfile::tempdir()?;
        let stage = tempfile::tempdir_in(root.path())?;
        for name in binaries() {
            fs::write(root.path().join(name), b"before")?;
        }
        fs::write(stage.path().join(binaries()[0]), b"after")?;
        assert!(swap(root.path(), stage.path()).is_err());
        for name in binaries() {
            assert_eq!(fs::read(root.path().join(name))?, b"before");
        }
        Ok(())
    }
    #[test]
    fn only_regular_root_programs_are_staged() -> Result<()> {
        let archive = |names: &[&str]| -> Result<Vec<u8>> {
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
                Vec::new(),
                Default::default(),
            ));
            for name in names {
                let mut h = tar::Header::new_ustar();
                h.set_size(3);
                tar.append_data(&mut h, name, &b"new"[..])?;
            }
            Ok(tar.into_inner()?.finish()?)
        };
        let [cli, desktop] = binaries();
        for (names, valid) in [
            (vec![cli, desktop, "config.toml"], true),
            (vec![cli], false),
            (vec![desktop, cli, cli], false),
        ] {
            let dir = tempfile::tempdir()?;
            assert_eq!(
                unpack(dir.path(), "pkg.tar.gz", &archive(&names)?).is_ok(),
                valid
            );
            assert!(!dir.path().join("config.toml").exists());
        }
        Ok(())
    }
    #[test]
    fn zip_requires_both_binaries() -> Result<()> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for name in binaries() {
            zip.start_file(name, zip::write::SimpleFileOptions::default())?;
            zip.write_all(name.as_bytes())?;
        }
        let dir = tempfile::tempdir()?;
        unpack(dir.path(), "pkg.zip", &zip.finish()?.into_inner())?;
        for name in binaries() {
            assert_eq!(fs::read_to_string(dir.path().join(name))?, name);
        }
        Ok(())
    }
}
