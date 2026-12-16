//! Local inspector only. No session, project or peer can supply the workspace root.
use super::*;
use crate::context::fingerprint;

#[derive(Clone, Debug)]
pub struct MemoryFile {
    pub path: String,
    pub text: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug)]
pub struct MemoryList {
    pub files: Vec<MemoryFile>,
    /// At least one file was unreadable or the bounded scan was incomplete.
    pub truncated: bool,
}

fn root() -> Result<PathBuf> {
    let home = crate::home().canonicalize()?;
    let root = home.join("personal");
    ensure!(
        metadata(&root)?.is_some_and(|m| m.is_dir()) && root.canonicalize()? == root,
        "invalid personal directory"
    );
    Ok(root)
}

// Explicit unlock matters on Unix: a concurrent fork may briefly retain a
// duplicate descriptor until exec. Closing just our copy would leave a stale
// lock, causing an immediate, independent edit to report a busy workspace.
pub(super) struct Guard(fs::File);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

// Turn snapshots take a shared lock; user mutations, including Host undo,
// fail fast rather than waiting on a running model or a pending approval.
pub(super) fn lock(root: &Path, exclusive: bool) -> Result<Guard> {
    ensure!(
        root.file_name().is_some_and(|s| s == "personal"),
        "invalid workspace"
    );
    let path = root.with_file_name("personal-memory.lock");
    ensure!(
        metadata(&path)?.is_none_or(|m| regular(&m)),
        "invalid memory lock"
    );
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    if exclusive {
        file.try_lock()
            .context("Personal memory is busy; retry after the current turn")?;
    } else {
        file.lock_shared()?;
    }
    Ok(Guard(file))
}

pub(super) fn regular(m: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return false;
        }
    }
    m.is_file()
}

// Avoid platform-specific interpretation of device names, ADS, aliases and
// separators. Check raw components before Path can normalize them away.
fn safe_part(part: &str) -> bool {
    if part.is_empty()
        || part.starts_with('.')
        || part.eq_ignore_ascii_case("AGENTS.md")
        || part.eq_ignore_ascii_case("SKILL.md")
        || part.ends_with(['.', ' '])
        || part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
        || part.chars().any(char::is_control)
    {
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
        stem.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

pub(super) fn in_scope(path: &Path) -> bool {
    let mut parts = path.iter().filter_map(|s| s.to_str());
    path == Path::new("MEMORY.md")
        || (path.to_str().is_some()
            && path.as_os_str().len() <= 1024
            && matches!(parts.next(), Some("memory" | "projects" | "notes"))
            && path.components().count() <= 8
            && parts.all(safe_part))
}

fn relative(path: &str) -> Result<&Path> {
    let rel = Path::new(path);
    ensure!(
        path.len() <= 1024 && path.split('/').all(safe_part) && markdown(rel) && in_scope(rel),
        "invalid personal Markdown path"
    );
    Ok(rel)
}

pub(super) fn check(root: &Path, rel: &Path) -> Result<()> {
    ensure!(unlinked(root, rel), "missing or linked memory path");
    let file = root.join(rel);
    ensure!(
        metadata(&file)?.as_ref().is_some_and(regular)
            && file.canonicalize()?.starts_with(root.canonicalize()?),
        "invalid memory file"
    );
    Ok(())
}

impl MemoryFile {
    fn new(path: String, text: String) -> Self {
        Self {
            path,
            fingerprint: fingerprint(&text),
            text,
        }
    }
}

pub fn list_memory() -> Result<MemoryList> {
    list(&root()?)
}

fn list(root: &Path) -> Result<MemoryList> {
    let snapshot = scan(root, true);
    ensure!(
        !snapshot.skipped.contains(Path::new("")),
        "cannot read personal directory"
    );
    Ok(MemoryList {
        truncated: snapshot.truncated || !snapshot.skipped.is_empty(),
        files: snapshot
            .files
            .into_iter()
            .map(|(path, text)| MemoryFile::new(path.to_string_lossy().replace('\\', "/"), text))
            .collect(),
    })
}

pub fn read_memory(path: &str) -> Result<MemoryFile> {
    load(&root()?, path)
}

fn load(root: &Path, path: &str) -> Result<MemoryFile> {
    let rel = relative(path)?;
    check(root, rel)?;
    Ok(MemoryFile::new(
        path.to_owned(),
        read(&root.join(rel), MAX_FILE)?,
    ))
}

/// `None` means create only. Return the single-use undo key on success.
pub fn save_memory(path: &str, expected: Option<&str>, text: &str) -> Result<String> {
    update(&root()?, path, expected, Some(text))
}

pub fn delete_memory(path: &str, expected: &str) -> Result<String> {
    update(&root()?, path, Some(expected), None)
}

pub fn undo_memory(key: &str) -> Result<()> {
    revert(&root()?, key, true)
}

fn update(root: &Path, path: &str, expected: Option<&str>, text: Option<&str>) -> Result<String> {
    let rel = relative(path)?;
    ensure!(
        path != "MEMORY.md" || (expected.is_some() && text.is_some()),
        "the memory index can only be edited"
    );
    ensure!(
        text.is_none_or(|s| s.len() <= MAX_FILE),
        "oversized memory file"
    );
    let _lock = lock(root, true)?;
    let before = if let Some(hash) = expected {
        let current = load(root, path)?;
        ensure!(
            current.fingerprint == hash,
            "file changed; reload before editing"
        );
        Some(current.text)
    } else {
        let mut target = root.to_owned();
        for part in rel.iter() {
            target.push(part);
            match metadata(&target)? {
                None => break,
                Some(m) => ensure!(
                    m.is_dir() && target != root.join(rel),
                    "file already exists"
                ),
            }
        }
        None
    };
    ensure!(before.as_deref() != text, "no changes");
    // Write the undo record first. Never depend on a later whole-workspace
    // diff, which may be truncated or polluted by unrelated external edits.
    let _guard = BACKUPS.lock().unwrap();
    let dir = archive(root)?;
    reserve(&dir, 1)?;
    let key = record(
        &dir,
        &Backup {
            relative: rel.to_owned(),
            before,
            after_hash: text.map(fingerprint),
        },
    )?;
    if let Err(e) = apply(root, rel, expected, text, true) {
        let _ = fs::remove_file(dir.join(&key));
        return Err(e);
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_round_trip_and_reject_stale_edits() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let path = "projects/云/README.MD";
        let create = update(&root, path, None, Some("original"))?;
        assert!(update(&root, path, None, Some("replace")).is_err());
        let list = list(&root)?;
        assert!(!list.truncated);
        assert_eq!(list.files.len(), 2);
        assert_eq!(list.files[0].path, "MEMORY.md");
        assert_eq!(list.files[1].path, path);
        let old = Some(list.files[1].fingerprint.as_str());
        let edit = update(&root, path, old, Some("edited"))?;
        assert!(update(&root, path, old, Some("stale")).is_err());
        assert!(update(&root, path, old, None).is_err());
        assert!(revert(&root, &create, true).is_err());
        assert_eq!(fs::read_to_string(root.join(path))?, "edited");
        let delete = update(&root, path, Some(&fingerprint("edited")), None)?;
        assert!(!root.join(path).exists());
        fs::write(root.join(path), "external")?;
        assert!(revert(&root, &delete, true).is_err());
        assert_eq!(fs::read_to_string(root.join(path))?, "external");
        fs::remove_file(root.join(path))?;
        revert(&root, &delete, true)?;
        revert(&root, &edit, true)?;
        assert_eq!(load(&root, path)?.text, "original");
        revert(&root, &create, true)?;
        assert!(!root.join(path).exists());
        assert!(revert(&root, &create, true).is_err());
        Ok(())
    }

    #[test]
    fn only_managed_markdown_and_no_index_removal() -> Result<()> {
        for path in [
            "AGENTS.md",
            "memory/agents.MD",
            "notes/SKILL.md",
            "extra.md",
            ".agents/skills/custom/SKILL.md",
            "memory/../AGENTS.md",
            "notes/.secret.md",
            "notes//demo.md",
            "notes/./demo.md",
            "notes/abc.md/",
            "notes/LPT1.md",
            "projects/a./foo.md",
            "notes/abc:stream.md",
            "notes/foo.txt",
            "notes/\\file.md",
            "/notes/file.md",
            "C:/projects/file.md",
            "notes/a/b/c/d/e/f/g/h.md",
        ] {
            assert!(relative(path).is_err(), "{path}");
        }
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let hash = fingerprint(MEMORY);
        assert!(update(&root, "MEMORY.md", Some(&hash), None).is_err());
        assert!(update(&root, "MEMORY.md", None, Some("create")).is_err());
        let key = update(&root, "MEMORY.md", Some(&hash), Some("edited"))?;
        revert(&root, &key, true)?;
        assert_eq!(fs::read_to_string(root.join("MEMORY.md"))?, MEMORY);
        assert_eq!(fs::read_to_string(root.join("AGENTS.md"))?, RULES);
        let path = root.to_str().unwrap();
        let before = capture(path);
        fs::write(root.join("AGENTS.md"), "custom rules")?;
        let actions = changes(path, before);
        let key = actions[0]["undo"].as_str().unwrap();
        assert!(revert(&root, key, true).is_err());
        assert_eq!(fs::read_to_string(root.join("AGENTS.md"))?, "custom rules");
        undo(path, key)?;
        Ok(())
    }

    #[test]
    fn never_loses_unreadable_or_unbacked_data() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let big = "x".repeat(MAX_FILE + 1);
        assert!(update(&root, "notes/big.md", None, Some(&big)).is_err());
        fs::write(root.join("notes/big.md"), &big)?;
        fs::write(root.join("memory/binary.md"), [0xff])?;
        let files = list(&root)?;
        assert!(files.truncated);
        assert_eq!(files.files.len(), 1);
        assert!(load(&root, "memory/binary.md").is_err());
        assert!(update(&root, "notes/big.md", Some(&fingerprint(&big)), None).is_err());
        fs::write(profile.path().join("personal-undo"), "not a directory")?;
        assert!(update(&root, "MEMORY.md", Some(&fingerprint(MEMORY)), Some("new")).is_err());
        assert_eq!(fs::read_to_string(root.join("MEMORY.md"))?, MEMORY);
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn inherited_descriptor_does_not_extend_a_completed_turn() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("personal");
        initialize(&root)?;
        let turn = lock(&root, false)?;
        let _child = turn.0.try_clone()?;
        assert!(lock(&root, true).is_err());
        drop(turn);
        let _write = lock(&root, true)?;
        Ok(())
    }
    #[test]
    fn active_turns_block_mutations_but_not_each_other() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let key = update(&root, "notes/item.md", None, Some("initial"))?;
        let path = root.to_str().unwrap();
        let first = capture(path);
        let second = capture(path);
        assert!(changes(path, first).is_empty());
        assert!(update(&root, "notes/item.md", Some(&fingerprint("initial")), None).is_err());
        assert!(revert(&root, &key, true).is_err());
        assert!(changes(path, second).is_empty());
        revert(&root, &key, true)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_files_and_directories() -> Result<()> {
        use std::os::unix::fs::symlink;
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let outside = profile.path().join("outside.md");
        fs::write(&outside, "private")?;
        symlink(&outside, root.join("notes/sym.md"))?;
        fs::hard_link(&outside, root.join("notes/hard.md"))?;
        symlink(profile.path(), root.join("memory/linked"))?;
        for path in ["notes/sym.md", "notes/hard.md", "memory/linked/outside.md"] {
            assert!(load(&root, path).is_err());
            assert!(update(&root, path, Some(&fingerprint("private")), Some("replace")).is_err());
            assert!(update(&root, path, Some(&fingerprint("private")), None).is_err());
        }
        assert!(update(&root, "memory/linked/new.md", None, Some("new")).is_err());
        assert!(!profile.path().join("new.md").exists());
        assert_eq!(list(&root)?.files.len(), 1);
        assert_eq!(fs::read_to_string(&outside)?, "private");
        Ok(())
    }
}
