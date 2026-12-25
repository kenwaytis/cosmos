//! Host identity shared by native Desktop, CLI and static SSH builds. Use paths
//! relative to the package, not git metadata, timestamps or the checkout root.
use ring::digest::{Context, SHA256};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn children(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(root.join(dir))
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| !e.file_type().unwrap().is_symlink())
        .map(|e| dir.join(e.file_name()))
        .collect();
    entries.sort();
    entries
}

fn fingerprint(root: &Path, path: &Path, hash: &mut Context) {
    let file = root.join(path);
    if file.is_dir() {
        for entry in children(root, path) {
            fingerprint(root, &entry, hash);
        }
    } else {
        let bytes = fs::read(file).unwrap();
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        hash.update(path.to_str().unwrap().replace('\\', "/").as_bytes());
        hash.update(&[0]);
        hash.update(text.as_bytes());
        hash.update(&[0]);
    }
}

pub fn host_id(root: &Path, mut watch: impl FnMut(&Path)) -> u64 {
    // Watching src itself would recursively invalidate the library on UI edits.
    // New top-level modules are picked up when their declaring source changes.
    let mut hash = Context::new(&SHA256);
    let sources = children(root, Path::new("src"));
    let inputs = [
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "config.example.toml",
    ];
    for path in sources
        .iter()
        .map(PathBuf::as_path)
        .filter(|p| *p != Path::new("src/desktop"))
        .chain(inputs.map(Path::new))
    {
        watch(path);
        fingerprint(root, path, &mut hash);
    }
    u64::from_be_bytes(hash.finish().as_ref()[..8].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_edits_neither_invalidate_nor_change_host_identity() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("src/desktop")).unwrap();
        fs::create_dir_all(root.join("src/transport")).unwrap();
        let inputs = [
            "src/transport/ssh.rs",
            "src/lib.rs",
            "src/main.rs",
            "src/peer.mjs",
            "Cargo.toml",
            "Cargo.lock",
            "build.rs",
            "config.example.toml",
        ];
        for path in inputs {
            fs::write(root.join(path), "original\n").unwrap();
        }
        let ui = Path::new("src/desktop/main.rs");
        fs::write(root.join(ui), "title").unwrap();
        let mut watched = Vec::new();
        let initial = host_id(root, |path| watched.push(path.to_owned()));
        assert!(!watched.iter().any(|p| ui.starts_with(p)));
        let current = || host_id(root, |_| {});
        fs::write(root.join(ui), "another title").unwrap();
        assert_eq!(current(), initial);
        for path in inputs {
            assert!(
                watched.iter().any(|p| Path::new(path).starts_with(p)),
                "{path}"
            );
            fs::write(root.join(path), "changed\n").unwrap();
            assert_ne!(current(), initial, "{path}");
            fs::write(root.join(path), "original\r\n").unwrap();
            assert_eq!(current(), initial, "{path}");
        }
    }
}
