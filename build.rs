// Fingerprint the shared sources rather than git HEAD (also works in archives,
// dirty trees and across the native Desktop and static SSH build jobs).
fn fingerprint(path: &std::path::Path, hash: &mut ring::digest::Context) {
    if path.is_dir() {
        let mut entries: Vec<_> = std::fs::read_dir(path)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for entry in entries {
            if !entry.is_symlink() {
                fingerprint(&entry, hash);
            }
        }
    } else {
        let bytes = std::fs::read(path).unwrap();
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        hash.update(path.to_str().unwrap().replace('\\', "/").as_bytes());
        hash.update(&[0]);
        hash.update(text.as_bytes());
        hash.update(&[0]);
    }
}
fn main() {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for path in [
        "src",
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "config.example.toml",
    ] {
        println!("cargo:rerun-if-changed={path}");
        fingerprint(path.as_ref(), &mut hash);
    }
    let digest = hash.finish();
    let id = u64::from_be_bytes(digest.as_ref()[..8].try_into().unwrap());
    println!("cargo:rustc-env=COSMOS_BUILD_ID={id:016x}");
    println!("cargo:rerun-if-changed=assets/cosmos.rc");
    println!("cargo:rerun-if-changed=assets/cosmos.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // PE has four 16-bit fields. Keep the full SemVer in the string table.
        let revision = match env!("CARGO_PKG_VERSION_PRE").split_once('.') {
            None if env!("CARGO_PKG_VERSION_PRE").is_empty() => 65535,
            Some((stage, number)) => {
                let base = match stage {
                    "alpha" => 0,
                    "beta" => 20000,
                    "rc" => 40000,
                    _ => panic!("expected alpha.N, beta.N or rc.N"),
                };
                let n: u16 = number.parse().expect("numeric prerelease counter");
                assert!(n < 20000);
                base + n
            }
            _ => panic!("expected alpha.N, beta.N or rc.N"),
        };
        let numeric = format!(
            "{},{},{},{revision}",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        );
        let rc = include_str!("assets/cosmos.rc")
            .replace("COSMOS_NUMERIC", &numeric)
            .replace("COSMOS_SEMVER", env!("CARGO_PKG_VERSION"));
        let file = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("cosmos.rc");
        std::fs::write(&file, rc).unwrap();
        embed_resource::compile_for(file, ["cosmos", "cosmos-desktop"], embed_resource::NONE)
            .manifest_optional()
            .expect("compile Cosmos application resources");
    }
}
