//! Personal workspace bootstrap and best-effort, local Markdown undo. The OS
//! account is trusted; a snapshot is not a filesystem transaction or sandbox.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

mod index;
mod memory;
pub(crate) use memory::search;
pub use memory::{
    MemoryFile, MemoryList, create_memory_folder, delete_memory, list_memory, memory_path,
    move_memory, read_memory, remove_memory_folder, rename_memory_folder, save_memory, undo_memory,
};

const RULES: &str = r#"# Personal Agent

Personal conversations share this directory, not their full histories. Keep private information local. Use workspace/ for tasks and deliverables, separate from memory and skills. Delegate registered project work by default.

Keep SOUL.md (your voice), USER.md (the user's preferences), MEMORY.md (a short index) and detailed notes current as you learn. Respect corrections and requests to forget. Never edit AGENTS.md without explicit user authorization.
"#;
const SOUL: &str = "# SOUL\n\nWarm, candid and curious. Exercise independent judgment. Adapt to the user's language and the moment.\n";
const USER: &str = "# User\n\n## Communication preferences\n\n## Working together\n";
const MEMORY: &str =
    "# Memory\n\n## Stable preferences\n\n## Project links\n\n## Reusable lessons\n";
const DIRS: &[&str] = &[
    "workspace",
    "memory",
    "projects",
    "notes",
    ".agents",
    ".agents/skills",
];
const MAX_FILE: usize = 128 * 1024;
const MAX_TOTAL: usize = 2 * 1024 * 1024;
const MAX_CHANGES: usize = 32;
const KEEP: usize = 128;
static BACKUPS: Mutex<()> = Mutex::new(());

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(!m.is_symlink(), "refusing link: {}", path.display());
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "refusing reparse point: {}",
            path.display()
        );
    }
    Ok(Some(m))
}

fn directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(path)
        && e.kind() != ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    ensure!(
        metadata(path)?.is_some_and(|m| m.is_dir()),
        "not a directory: {}",
        path.display()
    );
    Ok(())
}

fn seed(root: &Path, name: &str, body: &str) -> Result<()> {
    let file = root.join(name);
    if metadata(&file)?.is_none() {
        let mut temp = NamedTempFile::new_in(root)?;
        temp.write_all(body.as_bytes())?;
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&file)
            && e.error.kind() != ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
    }
    ensure!(
        metadata(&file)?.is_some_and(|m| m.is_file()),
        "invalid {name}"
    );
    Ok(())
}

pub(crate) fn identity(root: &Path) -> Option<Value> {
    if root.file_name()? != "personal" {
        return None;
    }
    let text = read(&root.with_file_name("personal-identity.json"), 8192).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    (value["schema"] == 1).then_some(value)
}

fn migrate(root: &Path) -> Result<()> {
    let backup = root.with_file_name("personal-backup-0.10");
    directory(&backup)?;
    let complete =
        || -> Result<bool> { Ok(metadata(&backup.join("complete"))?.is_some_and(|m| m.is_file())) };
    if complete()? {
        return Ok(());
    }
    // Desktop profile inspection can race Host startup. Serialize just the
    // first migration, not later turns or interactive memory edits.
    seed(&backup, "migration.lock", "")?;
    let migration = fs::File::options()
        .read(true)
        .write(true)
        .open(backup.join("migration.lock"))?;
    migration.lock()?;
    if complete()? {
        return Ok(());
    }

    let _lock = memory::lock(root, true)?;
    // Only exact shipped templates are ours to replace. Back up outside the
    // indexed tree and check the contents again immediately before replacing.
    let rules = Path::new("AGENTS.md");
    if let Some(meta) = metadata(&root.join(rules))?
        && meta.is_file()
        && meta.len() <= MAX_FILE as u64
    {
        let old = read(&root.join(rules), MAX_FILE)?;
        let hash = crate::context::fingerprint(&old);
        if matches!(
            hash.as_str(),
            "rOQzcor2WqgzRO4eE17k9F8kII5e/ypG5QmXdruXdYQ=" | // 0.8
            "qkqvDUJhHPo/4i/LPguF61t5JnBY7dQbfUMz0LATZQI=" | // 0.9
            "OySEod4veH7neV2H8yj8ruxSsZWnaDyA2x7w2XZlCKk="
        ) {
            seed(&backup, "AGENTS.md", &old)?;
            ensure!(
                read(&backup.join(rules), MAX_FILE)? == old,
                "conflicting personal rules backup"
            );
            apply(root, rules, Some(&hash), Some(RULES), false)?;
        }
    }
    // Leave identity intact for desktop compatibility; never reapply its
    // legacy style after a user edits or resets SOUL.md.
    if let Some(config) = identity(root) {
        let style = match config["style"].as_str() {
            Some("brief") => "Prefer concise replies.",
            Some("detailed") => "Prefer more detailed explanations.",
            _ => "",
        };
        if !style.is_empty() {
            seed(root, "SOUL.md", &format!("{SOUL}\n{style}\n"))?;
        }
    }
    seed(&backup, "complete", "0.10\n")
}

fn initialize(root: &Path) -> Result<()> {
    directory(root)?;
    for dir in DIRS {
        directory(&root.join(dir))?;
    }
    migrate(root)?;
    for (name, body) in [
        ("AGENTS.md", RULES),
        ("MEMORY.md", MEMORY),
        ("SOUL.md", SOUL),
        ("USER.md", USER),
    ] {
        seed(root, name, body)?;
    }
    Ok(())
}

fn workspace() -> Result<PathBuf> {
    let root = std::path::absolute(crate::home().join("personal"))?;
    initialize(&root)?;
    Ok(root)
}

pub fn ensure() -> Result<String> {
    let root = workspace()?;
    // Include existing and externally-created documents on first use, not
    // just after the next edit. A busy workspace is repaired after the turn.
    index::refresh(&root);
    root.into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("invalid personal directory encoding"))
}

// Check intermediate directories too, including junctions on Windows.
pub(crate) fn unlinked(root: &Path, relative: &Path) -> bool {
    let mut path = root.to_owned();
    if !matches!(metadata(root), Ok(Some(m)) if m.is_dir()) {
        return false;
    }
    for part in relative.components() {
        if !matches!(part, Component::Normal(_)) {
            return false;
        }
        path.push(part);
        if !matches!(metadata(&path), Ok(Some(_))) {
            return false;
        }
    }
    true
}

fn read(file: &Path, max: usize) -> Result<String> {
    let m = metadata(file)?.context("missing file")?;
    ensure!(
        m.is_file() && m.len() <= max as u64,
        "invalid or oversized file"
    );
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Do not follow a last-minute substitution of a link or block on a FIFO.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let input = options.open(file)?;
    ensure!(input.metadata()?.is_file(), "invalid file");
    let mut text = String::new();
    input.take(max as u64 + 1).read_to_string(&mut text)?;
    ensure!(text.len() <= max, "oversized file");
    Ok(text)
}

#[derive(Default)]
pub struct Snapshot {
    files: BTreeMap<PathBuf, String>,
    folders: BTreeSet<PathBuf>,
    skipped: BTreeSet<PathBuf>,
    truncated: bool,
    // Keep the shared lock through execution and the final scan, so an edit
    // in another window isn't reported as the agent's own memory change.
    _turn: Option<memory::Guard>,
}

impl Snapshot {
    fn confirms_absence(&self, relative: &Path) -> bool {
        !self.truncated && !relative.ancestors().any(|p| self.skipped.contains(p))
    }
}

fn markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("md"))
}

pub fn capture(path: &str) -> Snapshot {
    let root = Path::new(path);
    // Resuming an older journal can bypass Request::Start entirely.
    if root.file_name().is_some_and(|name| name == "personal")
        && let Err(error) = initialize(root)
    {
        eprintln!("Personal workspace initialization: {error:#}");
    }
    let turn = memory::lock(root, false).ok();
    Snapshot {
        _turn: turn,
        ..scan(root, Scan::Turn)
    }
}

#[derive(PartialEq)]
enum Scan {
    Turn,
    Documents,
    Links,
}

fn scan(root: &Path, mode: Scan) -> Snapshot {
    let managed = mode != Scan::Turn;
    let mut result = Snapshot::default();
    let mut pending = vec![PathBuf::new()];
    let mut budget = MAX_TOTAL;
    let mut visited = 0;
    while let Some(dir) = pending.pop() {
        let base = root.join(&dir);
        if !unlinked(root, &dir) {
            result.skipped.insert(dir);
            continue;
        }
        let Ok(children) = fs::read_dir(&base) else {
            result.skipped.insert(dir);
            continue;
        };
        for entry in children {
            visited += 1;
            if visited > 2048 || result.files.len() >= 256 {
                result.truncated = true;
                return result;
            }
            let Ok(entry) = entry else {
                result.skipped.insert(dir.clone());
                continue;
            };
            let name = entry.file_name();
            let relative = dir.join(&name);
            if name.to_str().is_none() || relative.as_os_str().len() > 1024 {
                continue;
            }
            if memory::task_path(&relative) || (managed && !memory::visible(&relative)) {
                continue;
            }
            let Ok(Some(m)) = metadata(&entry.path()) else {
                result.skipped.insert(relative);
                continue;
            };
            if m.is_dir() {
                if relative.components().count() < 8
                    && (!name.to_string_lossy().starts_with('.')
                        || relative == Path::new(".agents"))
                {
                    if mode == Scan::Documents {
                        result.folders.insert(relative.clone());
                    }
                    pending.push(relative);
                }
            } else if markdown(&relative) && (!managed || memory::in_scope(&relative)) {
                if managed && !memory::regular(&m) {
                    result.skipped.insert(relative);
                    continue;
                }
                if mode == Scan::Links {
                    // Never read all document bodies just to update the index.
                    if m.len() <= MAX_FILE as u64 {
                        result.files.insert(relative, String::new());
                    }
                    continue;
                }
                match read(&entry.path(), budget.min(MAX_FILE)) {
                    Ok(text) => {
                        budget -= text.len();
                        let text = if relative == Path::new(index::NAME) {
                            index::handwritten(text)
                        } else {
                            text
                        };
                        result.files.insert(relative, text);
                    }
                    Err(_) => {
                        result.skipped.insert(relative);
                    }
                }
            }
        }
    }
    result
}

#[derive(Serialize, Deserialize)]
struct Backup {
    relative: PathBuf,
    before: Option<String>,
    after_hash: Option<String>,
    // Only an explicit inspector move has a source to restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved_from: Option<PathBuf>,
}

fn archive(root: &Path) -> Result<PathBuf> {
    ensure!(
        root.file_name().is_some_and(|s| s == "personal")
            && metadata(root)?.is_some_and(|m| m.is_dir()),
        "invalid personal directory"
    );
    let dir = root.with_file_name("personal-undo");
    directory(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            fs::metadata(&dir)?.permissions().mode() & 0o077 == 0,
            "undo directory must be private"
        );
    }
    Ok(dir)
}
fn valid(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}
fn reserve(dir: &Path, count: usize) -> Result<()> {
    let mut files = vec![];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && valid(&entry.file_name().to_string_lossy()) {
            files.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    files.sort_unstable();
    let remove = (files.len() + count).saturating_sub(KEEP);
    for (_, path) in files.into_iter().take(remove) {
        fs::remove_file(path)?;
    }
    Ok(())
}

pub fn changes(path: &str, before: Snapshot) -> Vec<Value> {
    let after = scan(Path::new(path), Scan::Turn);
    // Never infer creation/deletion from an unreadable or truncated scan.
    let mut updates = Vec::new();
    for relative in before.files.keys().chain(
        after
            .files
            .keys()
            .filter(|p| !before.files.contains_key(*p)),
    ) {
        let old = before.files.get(relative);
        let new = after.files.get(relative);
        if old == new
            || (old.is_none() && !before.confirms_absence(relative))
            || (new.is_none() && !after.confirms_absence(relative))
        {
            continue;
        }
        let action = match (old, new) {
            (None, _) => "Created",
            (_, None) => "Deleted",
            _ => "Modified",
        };
        let patch = similar::TextDiff::configure()
            .timeout(Duration::from_millis(10))
            .diff_lines(
                old.map_or("", String::as_str),
                new.map_or("", String::as_str),
            )
            .unified_diff()
            .context_radius(1)
            .to_string();
        let backup = Backup {
            relative: relative.clone(),
            moved_from: None,
            before: old.cloned(),
            after_hash: new.map(|s| crate::context::fingerprint(s)),
        };
        updates.push((backup, format!("{action}\n{}", crate::clip(&patch, 4096))));
        if updates.len() == MAX_CHANGES {
            break;
        }
    }
    // External tools may create, move or remove documents during the turn.
    // Only the last overlapping turn can take an exclusive lock. Always
    // reconcile then, even if that particular turn saw no document changes.
    drop(before);
    let root = Path::new(path);
    index::refresh(root);
    if updates.is_empty() {
        return vec![];
    }
    let _guard = BACKUPS.lock().unwrap();
    let Ok(dir) = archive(root) else {
        return vec![];
    };
    if reserve(&dir, updates.len()).is_err() {
        return vec![];
    }
    updates
        .into_iter()
        .filter_map(|(backup, diff)| {
            let key = record(&dir, &backup).ok()?;
            Some(json!({"path":backup.relative,"diff":diff,"undo":key}))
        })
        .collect()
}

fn record(dir: &Path, backup: &Backup) -> Result<String> {
    let key = Uuid::new_v4().simple().to_string();
    let mut temp = NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, backup)?;
    temp.persist_noclobber(dir.join(&key))?;
    Ok(key)
}

pub fn undo(path: &str, key: &str) -> Result<()> {
    revert(Path::new(path), key, false)
}

fn revert(root: &Path, key: &str, managed: bool) -> Result<()> {
    ensure!(valid(key), "invalid undo key");
    let _lock = memory::lock(root, true)?;
    let _guard = BACKUPS.lock().unwrap();
    let record = archive(root)?.join(key);
    let backup: Backup =
        serde_json::from_str(&read(&record, MAX_FILE * 7).context("undo unavailable or expired")?)?;
    let relative = backup.relative;
    ensure!(
        markdown(&relative)
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            && !relative.to_string_lossy().contains(':'),
        "invalid undo path"
    );
    if managed {
        ensure!(
            memory::in_scope(&relative)
                && (relative != Path::new("MEMORY.md") || backup.before.is_some()),
            "invalid memory backup"
        );
    }
    if let Some(source) = backup.moved_from {
        memory::relocate(
            root,
            &relative,
            backup.after_hash.as_deref().context("invalid move")?,
            &source,
            backup.before.as_deref().context("invalid move")?,
        )?;
    } else if relative == Path::new(index::NAME) {
        index::edit(
            root,
            backup.after_hash.as_deref(),
            backup
                .before
                .as_deref()
                .context("the memory index can only be edited")?,
        )?;
    } else {
        apply(
            root,
            &relative,
            backup.after_hash.as_deref(),
            backup.before.as_deref(),
            managed,
        )?;
    }
    if relative != Path::new(index::NAME) {
        let _ = index::sync(root);
    }
    fs::remove_file(record)?;
    Ok(())
}

fn apply(
    root: &Path,
    relative: &Path,
    expected: Option<&str>,
    text: Option<&str>,
    managed: bool,
) -> Result<()> {
    ensure!(
        relative
            .components()
            .all(|c| matches!(c, Component::Normal(_))),
        "invalid memory path"
    );
    let mut parent = root.to_owned();
    for part in relative.parent().context("invalid path")?.components() {
        parent.push(part);
        if expected.is_none() {
            directory(&parent)?;
        } else {
            ensure!(
                metadata(&parent)?.is_some_and(|m| m.is_dir()),
                "directory changed"
            );
        }
    }
    let target = root.join(relative);
    let mut staged = None;
    if let Some(text) = text {
        ensure!(text.len() <= MAX_FILE, "oversized backup");
        let mut temp = NamedTempFile::new_in(parent)?;
        temp.write_all(text.as_bytes())?;
        staged = Some(temp);
    }
    if let Some(hash) = expected {
        if managed {
            memory::check(root, relative)?;
        }
        ensure!(
            crate::context::fingerprint(&read(&target, MAX_FILE)?) == hash,
            "file changed since this update; refusing to overwrite it"
        );
        if let Some(temp) = staged {
            temp.persist(target)?;
        } else {
            fs::remove_file(target)?;
        }
    } else {
        staged
            .context("invalid backup")?
            .persist_noclobber(target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: &str = include_str!("../tests/fixtures/legacy-personal-rules.md");

    #[test]
    fn legacy_rules_and_style_migrate_once_even_after_interruption() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        directory(&root)?;
        let rules = root.join("AGENTS.md");
        let identity = profile.path().join("personal-identity.json");
        let config = r#"{"schema":1,"display_name":"Star","style":"brief"}"#;
        fs::write(&identity, config)?;
        fs::write(&rules, LEGACY)?;
        fs::write(root.join("MEMORY.md"), "original index")?;
        let backup = profile.path().join("personal-backup-0.10");
        directory(&backup)?;
        fs::write(backup.join("AGENTS.md"), "unrelated")?;
        assert!(initialize(&root).is_err());
        assert_eq!(fs::read_to_string(&rules)?, LEGACY);
        fs::write(backup.join("AGENTS.md"), LEGACY)?;
        initialize(&root)?;
        assert_eq!(fs::read_to_string(&rules)?, RULES);
        assert_eq!(fs::read_to_string(backup.join("AGENTS.md"))?, LEGACY);
        assert_eq!(fs::read_to_string(&identity)?, config);
        assert_eq!(
            fs::read_to_string(root.join("MEMORY.md"))?,
            "original index"
        );
        let soul = root.join("SOUL.md");
        assert!(fs::read_to_string(&soul)?.contains("concise"));
        fs::remove_file(&soul)?;
        fs::write(&rules, LEGACY)?; // intentional restore after migration
        initialize(&root)?;
        assert_eq!(fs::read_to_string(&rules)?, LEGACY);
        assert_eq!(fs::read_to_string(soul)?, SOUL);
        Ok(())
    }

    #[test]
    fn custom_rules_and_profiles_survive_first_use() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        directory(&root)?;
        let rules = format!("{LEGACY}custom");
        fs::write(root.join("AGENTS.md"), &rules)?;
        fs::write(root.join("USER.md"), "custom profile")?;
        fs::write(root.join("SOUL.md"), "custom voice")?;
        fs::write(
            profile.path().join("personal-identity.json"),
            r#"{"schema":1,"style":"detailed"}"#,
        )?;
        initialize(&root)?;
        assert_eq!(fs::read_to_string(root.join("AGENTS.md"))?, rules);
        assert_eq!(fs::read_to_string(root.join("SOUL.md"))?, "custom voice");
        assert_eq!(fs::read_to_string(root.join("USER.md"))?, "custom profile");
        Ok(())
    }

    #[test]
    fn task_output_is_not_memory_but_personality_changes_are_undoable() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        let path = root.to_str().unwrap();
        let before = capture(path);
        fs::write(root.join("workspace/report.md"), "task-only content")?;
        fs::write(root.join("SOUL.md"), "new voice")?;
        let updates = changes(path, before);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0]["path"], "SOUL.md");
        assert!(!fs::read_to_string(root.join("MEMORY.md"))?.contains("report.md"));
        assert!(!search(&root, "task-only", 0, 5)?.contains("task-only content"));
        assert!(memory_path("Workspace", "other").is_err());
        assert!(memory_path("notes/workspace", "other").is_ok());
        undo(path, updates[0]["undo"].as_str().unwrap())?;
        assert_eq!(fs::read_to_string(root.join("SOUL.md"))?, SOUL);
        Ok(())
    }

    #[test]
    fn initialize_fills_gaps_without_replacing_edits() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        fs::write(root.join("AGENTS.md"), "custom rules")?;
        fs::remove_file(root.join("MEMORY.md"))?;
        initialize(&root)?;
        assert_eq!(fs::read_to_string(root.join("AGENTS.md"))?, "custom rules");
        assert_eq!(fs::read_to_string(root.join("MEMORY.md"))?, MEMORY);
        assert!(DIRS.iter().all(|d| root.join(d).is_dir()));
        Ok(())
    }

    #[test]
    fn undo_checks_current_contents_and_never_clobbers_recreated_files() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let path = root.to_str().unwrap();
        let memory = root.join("MEMORY.md");
        let note = root.join("notes/demo.md");
        let before = capture(path);
        fs::write(&memory, "new version")?;
        fs::write(&note, "note")?;
        let updates = changes(path, before);
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0]["path"], "MEMORY.md");
        assert!(
            updates[0]["diff"]
                .as_str()
                .unwrap()
                .contains("+new version")
        );
        let key = updates[0]["undo"].as_str().unwrap();
        fs::write(&memory, "user edit")?;
        assert!(undo(path, key).is_err());
        assert_eq!(fs::read_to_string(&memory)?, "user edit");
        fs::write(&memory, "new version")?;
        undo(path, key)?;
        assert_eq!(index::handwritten(fs::read_to_string(&memory)?), MEMORY);
        assert!(undo(path, key).is_err());
        undo(path, updates[1]["undo"].as_str().unwrap())?;
        assert!(!note.exists());
        let before = capture(path);
        fs::remove_file(&memory)?;
        let updates = changes(path, before);
        let key = updates[0]["undo"].as_str().unwrap();
        fs::write(&memory, "replacement")?;
        assert!(undo(path, key).is_err());
        assert_eq!(fs::read_to_string(&memory)?, "replacement");
        fs::remove_file(&memory)?;
        undo(path, key)?;
        assert_eq!(index::handwritten(fs::read_to_string(&memory)?), MEMORY);
        assert!(undo(path, "../AGENTS.md").is_err());
        Ok(())
    }

    #[test]
    fn oversized_files_are_not_treated_as_deletions() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let path = root.to_str().unwrap();
        let before = capture(path);
        fs::write(root.join("MEMORY.md"), "a".repeat(MAX_FILE + 1))?;
        fs::write(root.join("notes/other.md"), "still tracked")?;
        let updates = changes(path, before);
        assert_eq!(updates.len(), 1);
        assert_eq!(
            updates[0]["diff"].as_str().unwrap().lines().next(),
            Some("Created")
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn undo_rejects_linked_parent() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let path = root.to_str().unwrap();
        let before = capture(path);
        fs::write(root.join("notes/test.md"), "text")?;
        let updates = changes(path, before);
        let outside = profile.path().join("outside");
        fs::rename(root.join("notes"), &outside)?;
        std::os::unix::fs::symlink(&outside, root.join("notes"))?;
        assert!(undo(path, updates[0]["undo"].as_str().unwrap()).is_err());
        assert!(outside.join("test.md").exists());
        assert!(initialize(&root).is_err());
        Ok(())
    }
}
