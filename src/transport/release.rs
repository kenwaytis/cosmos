//! Consume scripts/package.ps1 assets on the client, never on the SSH target.
use super::*;
use ring::digest::{SHA256, digest};
use std::io::Read;

pub(super) const PACKAGE: &str = env!("CARGO_PKG_VERSION");
const MAX: u64 = 128 << 20;

pub(super) fn sha256(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(super) fn platform(line: &str) -> Result<&'static str> {
    match line {
        "Linux x86_64" | "Linux amd64" => Ok("x86_64"),
        "Linux aarch64" | "Linux arm64" => Ok("aarch64"),
        _ => anyhow::bail!(
            "Unsupported SSH platform (expected Linux x86_64 or ARM64); set hosts.binary for a manual installation: {}",
            clip(line, 80)
        ),
    }
}

fn unpack(name: &str, sums: &str, archive: &[u8]) -> Result<Vec<u8>> {
    let mut hashes = sums.lines().filter_map(|line| {
        let (hash, file) = line.split_once("  ")?;
        (file == name).then_some(hash)
    });
    ensure!(
        hashes.next() == Some(sha256(archive).as_str()) && hashes.next().is_none(),
        "Invalid SHA256SUMS or damaged Cosmos download"
    );
    // Only read the regular file, never extract paths, permissions or symlinks.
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

async fn get(http: &reqwest::Client, file: &str, max: u64) -> Result<Vec<u8>> {
    let url = format!("https://github.com/kenwaytis/cosmos/releases/download/v{PACKAGE}/{file}");
    let mut response = http
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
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
    }
    Ok(bytes)
}

pub(super) async fn download(arch: &str) -> Result<Vec<u8>> {
    let http = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(120))
        .build()?;
    let name = format!("cosmos-linux-{arch}-musl.tar.gz");
    let sums = get(&http, "SHA256SUMS", 65536).await?;
    let archive = get(&http, &name, MAX).await?;
    tokio::task::spawn_blocking(move || unpack(&name, std::str::from_utf8(&sums)?, &archive))
        .await?
}

/// Explicit opt-in for testing release builds before publication. Debug clients
/// default to the cross-build tree next to target/debug, never the process cwd.
pub(super) async fn development(arch: &str) -> Result<Option<Vec<u8>>> {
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
    let file = root.join(format!("{arch}-unknown-linux-musl/release/cosmos"));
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
    fn only_release_platforms() {
        assert_eq!(platform("Linux arm64").unwrap(), "aarch64");
        assert_eq!(platform("Linux x86_64").unwrap(), "x86_64");
        assert!(platform("Darwin arm64").is_err());
        assert!(platform("Linux x86_64;command").is_err());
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
