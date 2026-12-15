//! Consume scripts/package.ps1 assets on the client, never on the SSH target.
use super::*;
use ring::digest::{SHA256, digest};
use std::io::Read;

pub(super) const PACKAGE: &str = env!("CARGO_PKG_VERSION");
const MAX: u64 = 128 << 20;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

// Discovery never selects a Host for SSH deployment. Candidates
// track their own release line until GA; both channels see newer stable builds.
fn candidate(current: &semver::Version, release: Release) -> Option<semver::Version> {
    let v = semver::Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    if release.draft || release.prerelease == v.pre.is_empty() || !v.cmp_precedence(current).is_gt()
    {
        return None;
    }
    let same_line = (v.major, v.minor, v.patch) == (current.major, current.minor, current.patch);
    (v.pre.is_empty() || (!current.pre.is_empty() && same_line)).then_some(v)
}

pub async fn available_update() -> Result<Option<String>> {
    let current = semver::Version::parse(PACKAGE)?;
    let http = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("Cosmos/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .build()?;
    let mut best = None;
    for page in 1.. {
        let releases: Vec<Release> = http
            .get(format!(
                "https://api.github.com/repos/kenwaytis/cosmos/releases?per_page=100&page={page}"
            ))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let last = releases.len() < 100;
        best = releases
            .into_iter()
            .filter_map(|r| candidate(&current, r))
            .chain(best)
            .max();
        if last {
            return Ok(best.map(|v| v.to_string()));
        }
    }
    unreachable!()
}

pub(super) fn sha256(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Linux(&'static str),
    Windows,
}

impl Target {
    pub(super) fn arch(self) -> &'static str {
        match self {
            Self::Linux(arch) => arch,
            Self::Windows => "x86_64",
        }
    }
    pub(super) fn archive(self) -> String {
        match self {
            Self::Linux(arch) => format!("cosmos-linux-{arch}-musl.tar.gz"),
            Self::Windows => "cosmos-windows-x64.zip".into(),
        }
    }
}

pub(super) fn platform(line: &str) -> Result<Target> {
    match line {
        "Linux x86_64" | "Linux amd64" => Ok(Target::Linux("x86_64")),
        "Linux aarch64" | "Linux arm64" => Ok(Target::Linux("aarch64")),
        "Windows AMD64" => Ok(Target::Windows),
        _ => anyhow::bail!(
            "Unsupported SSH platform (expected Linux x86_64/ARM64 or Windows x64); set hosts.binary for a manual installation: {}",
            clip(line, 80)
        ),
    }
}

fn verify(name: &str, sums: &str, archive: &[u8]) -> Result<()> {
    let mut hashes = sums.lines().filter_map(|line| {
        let (hash, file) = line.split_once("  ")?;
        (file == name).then_some(hash)
    });
    ensure!(
        hashes.next() == Some(sha256(archive).as_str()) && hashes.next().is_none(),
        "Invalid SHA256SUMS or damaged Cosmos download"
    );
    Ok(())
}
fn unpack(name: &str, sums: &str, archive: &[u8]) -> Result<Vec<u8>> {
    verify(name, sums, archive)?;
    // Only read the regular file, never extract paths, permissions or symlinks.
    if name == Target::Windows.archive() {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))?;
        let entry = zip.by_name("cosmos.exe")?;
        let size = entry.size();
        ensure!(
            entry.is_file() && (1..=MAX).contains(&size),
            "Invalid Cosmos ZIP entry"
        );
        let mut bin = Vec::new();
        entry.take(size + 1).read_to_end(&mut bin)?;
        ensure!(bin.len() as u64 == size, "Invalid Cosmos executable size");
        return Ok(bin);
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive).take(MAX));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path_bytes().as_ref() == b"cosmos" {
            let size = entry.size();
            ensure!(
                entry.header().entry_type().is_file() && (1..=MAX).contains(&size),
                "Invalid Cosmos archive entry"
            );
            let mut bin = Vec::new();
            entry.read_to_end(&mut bin)?;
            ensure!(bin.len() as u64 == size, "Incomplete Cosmos archive");
            return Ok(bin);
        }
    }
    anyhow::bail!("Missing cosmos in Linux archive")
}

async fn get(
    http: &reqwest::Client,
    version: &str,
    file: &str,
    max: u64,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>> {
    let url = format!("https://github.com/kenwaytis/cosmos/releases/download/v{version}/{file}");
    let mut response = http
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(reqwest::Error::without_url)
        .with_context(|| format!("Missing or inaccessible release/asset: v{version}/{file}"))?;
    let total = response.content_length();
    ensure!(total.is_none_or(|n| n <= max), "Oversized release asset");
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        ensure!(
            (bytes.len() + chunk.len()) as u64 <= max,
            "Oversized release asset"
        );
        bytes.extend_from_slice(&chunk);
        progress(bytes.len() as u64, total);
    }
    Ok(bytes)
}

#[cfg(feature = "desktop")]
pub async fn desktop_package(
    version: &semver::Version,
    name: &str,
    progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>> {
    ensure!(
        version
            .cmp_precedence(&semver::Version::parse(PACKAGE)?)
            .is_gt(),
        "Not a newer release"
    );
    ensure!(
        name.starts_with("cosmos-")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
        "Invalid asset name"
    );
    let http = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(600))
        .build()?;
    let v = version.to_string();
    let sums = get(&http, &v, "SHA256SUMS", 65536, |_, _| {}).await?;
    let bytes = get(&http, &v, name, 256 << 20, progress).await?;
    verify(name, std::str::from_utf8(&sums)?, &bytes)?;
    Ok(bytes)
}

pub(super) async fn download(target: Target) -> Result<Vec<u8>> {
    let http = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(120))
        .build()?;
    let name = target.archive();
    let sums = get(&http, PACKAGE, "SHA256SUMS", 65536, |_, _| {}).await?;
    let archive = get(&http, PACKAGE, &name, MAX, |_, _| {}).await?;
    tokio::task::spawn_blocking(move || unpack(&name, std::str::from_utf8(&sums)?, &archive))
        .await?
}

/// Explicit opt-in for testing release builds before publication. Debug clients
/// default to the cross-build tree next to target/debug, never the process cwd.
pub(super) async fn development(target: Target) -> Result<Option<Vec<u8>>> {
    let root = match std::env::var_os("COSMOS_HOST_DIR") {
        Some(dir) => PathBuf::from(dir),
        None if cfg!(debug_assertions) => std::env::current_exe()?
            .parent()
            .and_then(|p| p.parent())
            .context("Missing Cargo target directory")?
            .to_owned(),
        None => return Ok(None),
    };
    ensure!(root.is_absolute(), "COSMOS_HOST_DIR must be absolute");
    let file = match target {
        Target::Linux(arch) => root.join(format!("{arch}-unknown-linux-musl/release/cosmos")),
        Target::Windows => root.join("x86_64-pc-windows-msvc/release/cosmos.exe"),
    };
    let bytes = tokio::fs::read(&file).await.with_context(|| {
        format!(
            "Build the development Host or set COSMOS_HOST_DIR: {}",
            file.display()
        )
    })?;
    ensure!(
        !bytes.is_empty() && bytes.len() as u64 <= MAX,
        "Invalid development Host size"
    );
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_channels_use_semver_not_publication_order() {
        let allows = |current: &str, tag: &str, prerelease, draft| {
            candidate(
                &current.parse().unwrap(),
                Release {
                    tag_name: tag.into(),
                    prerelease,
                    draft,
                },
            )
            .is_some()
        };
        for stage in ["alpha.1", "beta.1", "rc.1"] {
            let tag = format!("v0.7.0-{stage}");
            assert!(!allows("0.6.0", &tag, true, false));
            assert!(!allows("0.6.0", &tag, false, false));
            assert!(!allows("0.6.0-rc.1", &tag, true, false));
        }
        assert!(allows("0.7.0-alpha.1", "v0.7.0-beta.1", true, false));
        assert!(allows("0.7.0-beta.1", "v0.7.0-rc.1", true, false));
        assert!(allows("0.6.0-rc.1", "v0.6.0-rc.2", true, false));
        assert!(allows("0.6.0-rc.2", "v0.6.0-rc.10", true, false));
        assert!(allows("0.6.0-rc.2", "v0.6.0", false, false));
        assert!(allows("0.6.0", "v0.7.0", false, false));
        assert!(!allows("0.6.0", "v0.7.0", false, true));
        assert!(!allows("0.6.0", "v0.7.0", true, false));
        assert!(!allows("0.6.0", "v0.6.0+rebuild", false, false));
    }
    #[test]
    fn only_release_platforms() {
        assert_eq!(platform("Linux arm64").unwrap().arch(), "aarch64");
        assert_eq!(platform("Linux x86_64").unwrap().arch(), "x86_64");
        assert_eq!(platform("Windows AMD64").unwrap(), Target::Windows);
        assert!(platform("Windows ARM64").is_err());
        assert!(platform("Darwin arm64").is_err());
        assert!(platform("Linux x86_64;command").is_err());
    }
    #[test]
    fn windows_zip_only_reads_the_verified_root_executable() {
        use std::io::{Cursor, Write};
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("nested/cosmos.exe", options).unwrap();
        zip.write_all(b"wrong").unwrap();
        zip.start_file("cosmos.exe", options).unwrap();
        zip.write_all(b"host").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let name = Target::Windows.archive();
        let sums = format!("{}  {name}\n", sha256(&bytes));
        assert_eq!(unpack(&name, &sums, &bytes).unwrap(), b"host");
        assert!(unpack(&name, &sums, &bytes[1..]).is_err());
    }
    #[test]
    fn archive_requires_exact_unique_checksum_and_regular_file() {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            Default::default(),
        ));
        let mut h = tar::Header::new_ustar();
        h.set_size(3);
        tar.append_data(&mut h, "cosmos", &b"bin"[..]).unwrap();
        let archive = tar.into_inner().unwrap().finish().unwrap();
        let sums = format!("{}  host\n", sha256(&archive));
        assert_eq!(unpack("host", &sums, &archive).unwrap(), b"bin");
        assert!(unpack("other", &sums, &archive).is_err());
        assert!(unpack("host", &sums.repeat(2), &archive).is_err());
        assert!(unpack("host", &sums, &archive[1..]).is_err());
    }
}
