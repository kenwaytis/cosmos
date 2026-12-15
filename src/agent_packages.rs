//! Official standalone agent packages. The caller publishes the private staging
//! directory only after `install` succeeds, discarding it on any error.
use anyhow::{Context, Result, bail, ensure};
use ring::digest::{SHA256, digest};
use std::{
    env::consts::{ARCH, EXE_SUFFIX, OS},
    fs,
    io::{self, Cursor, Read},
    path::Path,
    time::Duration,
};

const CLAUDE: &str = "https://downloads.claude.ai/claude-code-releases";
const MAX_DOWNLOAD: usize = 512 << 20;
const MAX_EXPANDED: u64 = 1024 << 20;
const MAX_ENTRIES: usize = 10_000;

pub async fn fetch(url: &str, limit: usize) -> Result<Vec<u8>> {
    crate::engine::managed::fetch(url, limit, fetch_direct(url, limit)).await
}
pub(crate) async fn fetch_direct(url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut response = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("cosmos-agent/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .timeout(Duration::from_secs(if limit <= 4 << 20 { 30 } else { 900 }))
        .build()?
        .get(url)
        .send()
        .await?
        .error_for_status()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "unexpected status {} for {url}",
        response.status()
    );
    let size = response.content_length().unwrap_or_default();
    ensure!(size <= limit as u64, "download exceeds size limit: {url}");
    let mut bytes = Vec::with_capacity(size as usize);
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            chunk.len() <= limit - bytes.len(),
            "download exceeds size limit: {url}"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn github(id: &str) -> Result<(&'static str, &'static str)> {
    match id {
        "codex" => Ok(("openai/codex", "rust-v")),
        "pi" => Ok(("earendil-works/pi", "v")),
        _ => bail!("unsupported agent: {id}"),
    }
}

fn platform(id: &str) -> Result<&'static str> {
    Ok(match (OS, ARCH, id) {
        ("windows", "x86_64", "codex") => "x86_64-pc-windows-msvc",
        ("windows", "x86_64", "claude") => "win32-x64",
        ("windows", "x86_64", "pi") => "windows-x64",
        ("macos", "aarch64", "codex") => "aarch64-apple-darwin",
        ("macos", "aarch64", "claude" | "pi") => "darwin-arm64",
        ("linux", "x86_64", "codex") => "x86_64-unknown-linux-musl",
        ("linux", "aarch64", "codex") => "aarch64-unknown-linux-musl",
        ("linux", "x86_64", "claude") if cfg!(target_env = "musl") => "linux-x64-musl",
        ("linux", "aarch64", "claude") if cfg!(target_env = "musl") => "linux-arm64-musl",
        ("linux", "x86_64", "claude" | "pi") => "linux-x64",
        ("linux", "aarch64", "claude" | "pi") => "linux-arm64",
        _ => bail!("no supported {id} package for {OS}/{ARCH}"),
    })
}

pub async fn latest(id: &str) -> Result<String> {
    platform(id)?;
    let version = if id == "claude" {
        String::from_utf8(fetch(&format!("{CLAUDE}/latest"), 256).await?)?
            .trim()
            .to_owned()
    } else {
        let (repo, prefix) = github(id)?;
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let release: serde_json::Value = serde_json::from_slice(&fetch(&url, 4 << 20).await?)?;
        release["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix(prefix))
            .context("unexpected release tag")?
            .to_owned()
    };
    semver::Version::parse(&version)?;
    Ok(version)
}

async fn package(id: &str, version: &str) -> Result<(String, String)> {
    semver::Version::parse(version)?;
    let target = platform(id)?;
    if id == "claude" {
        let base = format!("{CLAUDE}/{version}");
        let manifest: serde_json::Value =
            serde_json::from_slice(&fetch(&format!("{base}/manifest.json"), 1 << 20).await?)?;
        let entry = &manifest["platforms"][target];
        let binary = format!("claude{EXE_SUFFIX}");
        ensure!(
            manifest["version"] == version && entry["binary"] == binary,
            "no matching Claude Code manifest for {version}/{target}"
        );
        let checksum = entry["checksum"]
            .as_str()
            .context("missing Claude Code SHA256")?;
        return Ok((format!("{base}/{target}/{binary}"), checksum.to_owned()));
    }
    let (repo, prefix) = github(id)?;
    let base = format!("https://github.com/{repo}/releases/download/{prefix}{version}");
    let (name, sums) = match id {
        "codex" => (
            format!("codex-package-{target}.tar.gz"),
            "codex-package_SHA256SUMS",
        ),
        _ if cfg!(windows) => (format!("pi-{target}.zip"), "SHA256SUMS"),
        _ => (format!("pi-{target}.tar.gz"), "SHA256SUMS"),
    };
    let sums = String::from_utf8(fetch(&format!("{base}/{sums}"), 1 << 20).await?)?;
    let checksum = sums
        .lines()
        .find_map(|line| {
            let (hash, file) = line.split_once("  ")?;
            (file == name).then_some(hash)
        })
        .with_context(|| format!("missing official SHA256 for {name}"))?;
    Ok((format!("{base}/{name}"), checksum.to_owned()))
}

pub async fn install(id: &str, version: &str, dir: &Path) -> Result<()> {
    let (url, checksum) = package(id, version).await?;
    ensure!(
        checksum.len() == 64 && checksum.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid SHA256 for {url}"
    );
    let bytes = fetch(&url, MAX_DOWNLOAD).await?;
    let dir = dir.to_owned();
    let id = id.to_owned();
    tokio::task::spawn_blocking(move || {
        let actual: String = digest(&SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        ensure!(
            actual.eq_ignore_ascii_case(&checksum),
            "SHA256 mismatch for {url}"
        );
        ensure!(
            dir.symlink_metadata()?.is_dir() && dir.read_dir()?.next().is_none(),
            "expected empty staging directory"
        );
        let mut output = Output {
            dir: &dir,
            remaining: MAX_EXPANDED,
        };
        let exe = format!("{id}{EXE_SUFFIX}");
        match id.as_str() {
            "claude" => output.file(&exe, bytes.len() as u64, true, &bytes[..])?,
            "pi" if cfg!(windows) => output.zip(&bytes)?,
            _ => output.tar_gz(&bytes, id == "pi")?,
        }
        let entry = if id == "codex" {
            dir.join("bin").join(exe)
        } else {
            dir.join(exe)
        };
        ensure!(
            entry.is_file() && entry.metadata()?.len() > 0,
            "missing executable {}",
            entry.display()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                entry.metadata()?.permissions().mode() & 0o100 != 0,
                "non-executable package entry"
            );
        }
        Ok(())
    })
    .await?
}

// Never unpack links, restore archive permissions, or overwrite existing files.
// Reject both Unix and Windows path escapes, alternate streams and device names.
fn safe_name(name: &str) -> bool {
    name.len() <= 4096
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name.split('/').all(|part| {
            if part.is_empty() || part.ends_with([' ', '.']) {
                return false;
            }
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_ascii_uppercase();
            !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) && !["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
        })
}

struct Output<'a> {
    dir: &'a Path,
    remaining: u64,
}

impl Output<'_> {
    fn file(&mut self, name: &str, size: u64, executable: bool, reader: impl Read) -> Result<()> {
        #[cfg(not(unix))]
        let _ = executable;
        ensure!(safe_name(name), "unsafe package path: {name:?}");
        ensure!(size <= self.remaining, "expanded package too large");
        self.remaining -= size;
        let path = self.dir.join(name);
        fs::create_dir_all(path.parent().context("missing parent")?)?;
        let mut file = fs::File::create_new(&path)?;
        ensure!(
            io::copy(&mut reader.take(size + 1), &mut file)? == size,
            "wrong size: {name}"
        );
        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    fn tar_gz(&mut self, data: &[u8], pi: bool) -> Result<()> {
        let stream = flate2::read::GzDecoder::new(data).take(MAX_EXPANDED);
        let mut archive = tar::Archive::new(stream);
        for (index, entry) in archive.entries()?.enumerate() {
            ensure!(index < MAX_ENTRIES, "too many tar entries");
            let entry = entry?;
            let kind = entry.header().entry_type();
            if kind.is_dir() {
                continue;
            }
            ensure!(kind.is_file(), "unsupported tar entry type");
            let name = entry.path_bytes().into_owned();
            let name = std::str::from_utf8(&name)?;
            let name = if pi {
                name.strip_prefix("pi/")
                    .context("unexpected Pi archive layout")?
            } else {
                name
            };
            self.file(
                name,
                entry.size(),
                entry.header().mode()? & 0o111 != 0,
                entry,
            )?;
        }
        Ok(())
    }

    fn zip(&mut self, data: &[u8]) -> Result<()> {
        let mut archive = zip::ZipArchive::new(Cursor::new(data))?;
        ensure!(archive.len() <= MAX_ENTRIES, "too many zip entries");
        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            ensure!(!entry.is_symlink(), "unsupported zip link");
            if entry.is_dir() {
                continue;
            }
            ensure!(
                matches!(entry.unix_mode().unwrap_or(0) & 0o170000, 0 | 0o100000),
                "unsupported zip entry type"
            );
            let name = entry.name()?.into_owned();
            self.file(&name, entry.size(), false, entry)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_paths_on_every_host() {
        for path in [
            "",
            "../agent",
            "pi/../agent",
            "/tmp/pi",
            r"C:\pi",
            "D:pi",
            r"a\..\pi",
            "x//y",
            "pi:stream",
            "NUL.txt",
            "a/LpT1",
            "a/.. /x",
            "a/b.",
        ] {
            assert!(!safe_name(path), "{path}");
        }
        assert!(safe_name("codex-resources/voice/lib/libgio-2.0.so.0"));
    }

    #[test]
    fn never_overwrites_or_exceeds_budget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut output = Output {
            dir: dir.path(),
            remaining: 2,
        };
        output.file("bin/pi", 1, true, &b"a"[..])?;
        assert!(output.file("new", 2, false, &b"bb"[..]).is_err());
        assert!(output.file("bin/pi", 1, true, &b"b"[..]).is_err());
        assert_eq!(fs::read(dir.path().join("bin/pi"))?, b"a");
        Ok(())
    }

    #[test]
    fn rejects_archive_links() -> Result<()> {
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gzip);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        tar.append_link(&mut header, "pi/link", "../outside")?;
        let data = tar.into_inner()?.finish()?;
        let dir = tempfile::tempdir()?;
        let mut output = Output {
            dir: dir.path(),
            remaining: MAX_EXPANDED,
        };
        assert!(output.tar_gz(&data, true).is_err());
        assert!(dir.path().read_dir()?.next().is_none());
        Ok(())
    }
}
