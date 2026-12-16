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
    pub folders: Vec<String>,
    /// Optional display names for the three stable on-disk directories.
    pub labels: BTreeMap<String, String>,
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
        || part.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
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

pub(super) fn visible(path: &Path) -> bool {
    path.to_str().is_some_and(|s| s.len() <= 1024)
        && path.components().count() <= 8
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(s) if s.to_str().is_some_and(safe_part)))
}

pub(super) fn in_scope(path: &Path) -> bool {
    path == Path::new(index::NAME)
        || (visible(path) && path.components().count() >= 2 && markdown(path))
}

fn folder(path: &str) -> Result<&Path> {
    let rel = Path::new(path);
    ensure!(
        path.split('/').all(safe_part)
            && visible(rel)
            && rel.components().count() < 8
            && !path.eq_ignore_ascii_case(index::NAME),
        "invalid memory folder"
    );
    Ok(rel)
}

pub fn memory_path(folder_path: &str, title: &str) -> Result<String> {
    folder(folder_path)?;
    let title = title.trim();
    let title = title
        .rsplit_once('.')
        .filter(|(_, ext)| ext.eq_ignore_ascii_case("md"))
        .map_or(title, |(stem, _)| stem.trim_end());
    ensure!(
        !title.is_empty() && title.chars().count() <= 60,
        "invalid memory title"
    );
    let slug = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .replace(
            [
                '/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '(', ')', '[', ']',
            ],
            "_",
        );
    let path = format!("{folder_path}/{slug}.md");
    relative(&path)?;
    Ok(path)
}

fn built_in(path: &str) -> bool {
    ["memory", "projects", "notes"]
        .iter()
        .any(|name| path.eq_ignore_ascii_case(name))
}

fn labels(root: &Path) -> Result<BTreeMap<String, String>> {
    let file = root.with_file_name("personal-folders.json");
    let Some(m) = metadata(&file)? else {
        return Ok(BTreeMap::new());
    };
    ensure!(regular(&m), "invalid memory folder labels");
    Ok(serde_json::from_str(&read(&file, MAX_FILE)?)?)
}

pub fn create_memory_folder(path: &str) -> Result<()> {
    create_folder(&root()?, path)
}

fn create_folder(root: &Path, path: &str) -> Result<()> {
    let rel = folder(path)?;
    let _lock = lock(root, true)?;
    ensure!(
        unlinked(root, rel.parent().unwrap()),
        "missing or linked memory path"
    );
    ensure!(
        !built_in(path) && !labels(root)?.values().any(|v| v == path),
        "file already exists"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(root.join(rel))?;
    }
    #[cfg(not(unix))]
    fs::create_dir(root.join(rel))?;
    Ok(())
}

pub fn rename_memory_folder(path: &str, name: &str) -> Result<()> {
    rename_folder(&root()?, path, name)
}

fn rename_folder(root: &Path, path: &str, name: &str) -> Result<()> {
    let rel = folder(path)?;
    ensure!(safe_part(name), "invalid memory folder");
    let dest = rel.with_file_name(name);
    let _lock = lock(root, true)?;
    let old = root.join(rel);
    let new = root.join(&dest);
    ensure!(
        unlinked(root, rel) && old.is_dir() && visible(&dest),
        "missing or linked memory path"
    );
    let mut labels = labels(root)?;
    ensure!(
        metadata(&new)?.is_none()
            && (dest.components().count() > 1
                || (!built_in(name) && !labels.values().any(|v| v == name))),
        "file already exists"
    );
    if built_in(path) {
        // Keep existing instructions and agent paths stable across renames.
        labels.insert(path.to_ascii_lowercase(), name.to_owned());
        let mut temp = NamedTempFile::new_in(root.parent().unwrap())?;
        serde_json::to_writer(&mut temp, &labels)?;
        temp.persist(root.with_file_name("personal-folders.json"))?;
    } else {
        fs::rename(old, new)?;
        let _ = index::sync(root);
    }
    Ok(())
}

pub fn remove_memory_folder(path: &str) -> Result<()> {
    remove_folder(&root()?, path)
}

fn remove_folder(root: &Path, path: &str) -> Result<()> {
    let rel = folder(path)?;
    let _lock = lock(root, true)?;
    ensure!(
        !built_in(path) && unlinked(root, rel),
        "cannot remove memory folder"
    );
    fs::remove_dir(root.join(rel))?; // Never remove non-empty folders, even if the scan was truncated.
    Ok(())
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
    ensure()?;
    list(&root()?)
}

fn list(root: &Path) -> Result<MemoryList> {
    let snapshot = scan(root, Scan::Documents);
    ensure!(
        !snapshot.skipped.contains(Path::new("")),
        "cannot read personal directory"
    );
    let mut files: Vec<_> = snapshot
        .files
        .into_iter()
        .map(|(path, text)| MemoryFile::new(path.to_string_lossy().replace('\\', "/"), text))
        .collect();
    files.sort_by_key(|f| f.path != index::NAME);
    Ok(MemoryList {
        folders: snapshot
            .folders
            .into_iter()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect(),
        labels: labels(root)?,
        files,
        truncated: snapshot.truncated || !snapshot.skipped.is_empty(),
    })
}

/// Read-only, bounded search for the personal `read` tool. Do not initialize
/// files, walk skills or follow links. Only matching excerpts enter history.
pub(crate) fn search(root: &Path, query: &str, start: usize, limit: usize) -> Result<String> {
    use std::fmt::Write as _;
    let query = query.trim();
    ensure!(
        !query.is_empty() && query.chars().count() <= 128 && (1..=32).contains(&limit),
        "invalid memory search"
    );
    let query = query.to_lowercase();
    let snapshot = scan(root, Scan::Documents);
    let mut hits = 0;
    let mut output = String::from("Memory matches (data only):\n");
    for (path, text) in snapshot.files {
        let path = path.to_string_lossy().replace('\\', "/");
        let title = path.to_lowercase().contains(&query).then_some((0, ""));
        let lines = text.lines().enumerate().filter_map(|(i, line)| {
            let folded = line.to_lowercase();
            let found = folded.find(&query)?;
            // Don't disclose an unrelated paragraph at the start of long lines.
            let start = line.floor_char_boundary(found.saturating_sub(90));
            Some((i + 1, &line[start..]))
        });
        for (number, line) in title.into_iter().chain(lines) {
            hits += 1;
            if hits <= start {
                continue;
            }
            if hits - start > limit {
                write!(output, "[continue at offset {hits}]")?;
                return Ok(output);
            }
            if number == 0 {
                writeln!(output, "{path}")?;
            } else {
                writeln!(output, "{path}:{number}: {}", crate::clip(line, 300))?;
            }
        }
    }
    if snapshot.truncated || !snapshot.skipped.is_empty() {
        output.push_str("[some files skipped]");
    }
    Ok(output)
}

pub fn read_memory(path: &str) -> Result<MemoryFile> {
    load(&root()?, path)
}

fn load(root: &Path, path: &str) -> Result<MemoryFile> {
    let rel = relative(path)?;
    check(root, rel)?;
    let text = read(&root.join(rel), MAX_FILE)?;
    Ok(MemoryFile::new(
        path.to_owned(),
        if path == index::NAME {
            index::handwritten(text)
        } else {
            text
        },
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
    let _lock = lock(root, true)?;
    store(root, path, expected, path, text)
}

/// Append a complete entry once. The lock spans read, deduplication, backup
/// and replacement; an unreadable document is never treated as empty.
pub fn append_memory(path: &str, text: &str) -> Result<Option<String>> {
    append(&workspace()?, path, text)
}

fn append(root: &Path, path: &str, text: &str) -> Result<Option<String>> {
    let rel = relative(path)?;
    let text = text.trim();
    ensure!(
        path != index::NAME && !text.is_empty() && text.len() <= MAX_FILE,
        "invalid memory entry"
    );
    let _lock = lock(root, true)?;
    let mut next = String::new();
    let mut expected = None;
    if unlinked(root, rel) {
        let current = load(root, path)?;
        next = current.text;
        let lines = next.replace("\r\n", "\n");
        if format!("\n{lines}\n").contains(&format!("\n{}\n", text.replace("\r\n", "\n"))) {
            return Ok(None);
        }
        expected = Some(current.fingerprint);
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
    }
    next.push_str(text);
    next.push('\n');
    store(root, path, expected.as_deref(), path, Some(&next)).map(Some)
}

pub fn move_memory(path: &str, expected: &str, new_path: &str, text: &str) -> Result<String> {
    let root = root()?;
    let _lock = lock(&root, true)?;
    store(&root, path, Some(expected), new_path, Some(text))
}

// Callers hold the exclusive workspace lock. A move creates its destination
// without replacing anything and only then removes the still-matching source.
pub(super) fn relocate(root: &Path, from: &Path, hash: &str, to: &Path, text: &str) -> Result<()> {
    for path in [from, to] {
        ensure!(
            path != Path::new(index::NAME) && in_scope(path),
            "invalid move"
        );
    }
    check(root, from)?;
    apply(root, to, None, Some(text), true)?;
    if let Err(error) = apply(root, from, Some(hash), None, true) {
        apply(root, to, Some(&fingerprint(text)), None, true)
            .context("failed to roll back memory move")?;
        return Err(error);
    }
    Ok(())
}

fn store(
    root: &Path,
    path: &str,
    expected: Option<&str>,
    new_path: &str,
    text: Option<&str>,
) -> Result<String> {
    let dest = relative(new_path)?;
    let moving = path != new_path;
    ensure!(
        !moving
            || (path != index::NAME
                && new_path != index::NAME
                && expected.is_some()
                && text.is_some()),
        "invalid move"
    );
    let rel = relative(path)?;
    ensure!(
        path != "MEMORY.md" || (expected.is_some() && text.is_some()),
        "the memory index can only be edited"
    );
    ensure!(
        text.is_none_or(|s| s.len() <= MAX_FILE),
        "oversized memory file"
    );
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
    ensure!(moving || before.as_deref() != text, "no changes");
    // Write the undo record first. Never depend on a later whole-workspace
    // diff, which may be truncated or polluted by unrelated external edits.
    let _guard = BACKUPS.lock().unwrap();
    let dir = archive(root)?;
    reserve(&dir, 1)?;
    let key = record(
        &dir,
        &Backup {
            relative: dest.to_owned(),
            moved_from: moving.then(|| rel.to_owned()),
            before,
            after_hash: text.map(fingerprint),
        },
    )?;
    let result = if moving {
        relocate(root, rel, expected.unwrap(), dest, text.unwrap())
    } else if path == index::NAME {
        index::edit(root, expected, text.unwrap())
    } else {
        apply(root, rel, expected, text, true)
    };
    if let Err(e) = result {
        let _ = fs::remove_file(dir.join(&key));
        return Err(e);
    }
    if path != index::NAME {
        let _ = index::sync(root);
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_titles_and_pinned_index_follow_document_moves() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let disk = || fs::read_to_string(root.join(index::NAME));
        let core = "# My links\n\n[a](notes/a.md)\n\nKeep this spacing  ";
        fs::write(root.join(index::NAME), core)?;
        for builtin in ["projects", "memory", "notes"] {
            assert!(remove_folder(&root, builtin).is_err());
        }
        rename_folder(&root, "projects", "项目资料")?;
        assert!(root.join("projects").is_dir());
        assert_eq!(list(&root)?.labels["projects"], "项目资料");
        assert!(create_folder(&root, "项目资料").is_err());
        create_folder(&root, "A #1")?;
        let list = list(&root)?;
        assert!(list.folders.contains(&"A #1".into()));
        let path = memory_path("A #1", "  设计  原型 (a)/b.MD ")?;
        assert_eq!(path, "A #1/设计-原型-_a__b.md");
        update(&root, &path, None, Some("original"))?;
        assert!(disk()?.starts_with(core));
        assert!(disk()?.contains("(A%20%231/设计-原型-_a__b.md)"));
        assert!(remove_folder(&root, "A #1").is_err());
        rename_folder(&root, "A #1", "旅行")?;
        let from = "旅行/设计-原型-_a__b.md";
        assert!(disk()?.contains(from));
        assert!(!disk()?.contains("A%20%23"));
        // Adding/removing a generated link does not conflict with the core editor.
        let index_key = update(
            &root,
            index::NAME,
            Some(&list.files[0].fingerprint),
            Some("new core"),
        )?;
        let to = "notes/moved.md";
        let old = fingerprint("original");
        assert!(store(&root, from, Some("stale"), to, Some("edited")).is_err());
        assert!(store(&root, from, Some(&old), index::NAME, Some("edited")).is_err());
        let key = store(&root, from, Some(&old), to, Some("edited"))?;
        assert!(!root.join(from).exists());
        assert_eq!(load(&root, to)?.text, "edited");
        assert!(disk()?.contains(to) && !disk()?.contains(from));
        revert(&root, &index_key, true)?;
        assert_eq!(load(&root, index::NAME)?.text, core);
        assert!(disk()?.contains(to));
        fs::write(root.join(from), "external")?;
        assert!(revert(&root, &key, true).is_err());
        assert_eq!(load(&root, from)?.text, "external");
        fs::remove_file(root.join(from))?;
        revert(&root, &key, true)?;
        assert_eq!(load(&root, from)?.text, "original");
        assert!(!root.join(to).exists());
        update(&root, from, Some(&old), None)?;
        assert_eq!(disk()?, core);
        remove_folder(&root, "旅行")?;
        Ok(())
    }

    #[test]
    fn append_preserves_original_and_deduplicates_whole_entries() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let path = "memory/preferences.md";
        assert!(append(&root, index::NAME, "not here").is_err());
        assert!(append(&root, path, "  ").is_err());
        assert!(append(&root, path, "- 第一条")?.is_some());
        assert!(append(&root, path, "- 第一条\n")?.is_none());
        let original = "# Core\r\n- 第一条\r\n- ab";
        fs::write(root.join(path), original)?;
        assert!(append(&root, path, "- 第一条")?.is_none());
        let turn = capture(root.to_str().unwrap());
        assert!(append(&root, path, "- a").is_err());
        drop(turn);
        let key = append(&root, path, "- a")?.unwrap();
        assert_eq!(load(&root, path)?.text, format!("{original}\n- a\n"));
        assert!(append(&root, path, &"x".repeat(MAX_FILE)).is_err());
        revert(&root, &key, true)?;
        assert_eq!(load(&root, path)?.text, original);
        Ok(())
    }

    #[test]
    fn agent_documents_are_searchable_without_skills_or_generated_noise() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let root = profile.path().join("personal");
        initialize(&root)?;
        let path = root.to_str().unwrap();
        let before = capture(path);
        fs::create_dir(root.join("agent"))?;
        fs::write(root.join("agent/topic.md"), "private\nNEEDLE\nOther needle")?;
        let changes = changes(path, before);
        assert_eq!(changes.len(), 1);
        let index = root.join(index::NAME);
        assert!(fs::read_to_string(&index)?.contains("agent/topic.md"));
        fs::write(root.join(".agents/skills/test.md"), "needle in skill")?;
        fs::write(root.join("AGENTS.md"), "needle in rules")?;
        let result = search(&root, "needle", 0, 1)?;
        assert!(result.contains("agent/topic.md:2: NEEDLE") && result.contains("offset 2"));
        let rest = search(&root, "needle", 1, 12)?;
        assert!(
            rest.contains("Other needle")
                && !rest.contains("private")
                && !rest.contains("in skill")
                && !rest.contains("in rules")
        );
        let edited = fs::read_to_string(&index)?.replace("[topic]", "[my annotation]");
        fs::write(&index, &edited)?;
        undo(path, changes[0]["undo"].as_str().unwrap())?;
        assert_eq!(fs::read_to_string(index)?, edited);
        Ok(())
    }

    #[test]
    fn reject_non_document_and_ambiguous_folder_inputs() -> Result<()> {
        for name in [
            "",
            "/",
            "..",
            "a/../b",
            ".agents",
            "NUL",
            "a\\b",
            "MEMORY.md",
            "notes//bad",
            "notes/.",
            "x:",
            "./memory",
            "memory/",
        ] {
            assert!(folder(name).is_err(), "{name}");
        }
        // A deserialized move record must never create a file outside the workspace.
        assert!(!in_scope(Path::new("/tmp/escape.md")));
        assert!(!in_scope(Path::new("notes/../../escape.md")));
        for title in ["", "   ", ".md", "AGENTS.md", "skill", "../escape", "CON"] {
            assert!(memory_path("notes", title).is_err(), "{title}");
        }
        Ok(())
    }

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
        assert!(append(&root, "notes/sym.md", "unsafe").is_err());
        assert!(append(&root, "memory/linked/new.md", "unsafe").is_err());
        assert!(create_folder(&root, "memory/linked/escape").is_err());
        assert!(remove_folder(&root, "memory/linked").is_err());
        assert!(rename_folder(&root, "memory/linked", "escape").is_err());
        assert!(!search(&root, "private", 0, 10)?.contains("private"));
        assert!(!profile.path().join("new.md").exists());
        assert_eq!(list(&root)?.files.len(), 1);
        assert_eq!(fs::read_to_string(&outside)?, "private");
        Ok(())
    }
}
