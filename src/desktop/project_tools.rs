//! Local-only project data. All filesystem and Git work runs off the UI thread.
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Default)]
pub struct Snapshot {
    pub files: Vec<File>,
    pub errors: Vec<String>,
    pub repo: Option<Repo>,
    pub git_notice: Option<&'static str>,
}
pub struct File {
    pub path: PathBuf,
    pub depth: usize,
    pub dir: bool,
    pub mark: Option<char>,
}
pub struct Repo {
    pub root: PathBuf,
    pub branch: String,
    pub changes: Vec<Change>,
    pub history: Vec<String>,
    pub rows: Vec<ChangeRow>,
}
#[derive(Clone, Copy)]
pub enum ChangeRow {
    Header {
        staged: bool,
        count: usize,
    },
    File {
        staged: bool,
        index: usize,
        mark: char,
    },
}
#[derive(Clone, Debug)]
pub struct Change {
    pub path: PathBuf,
    old: Option<PathBuf>,
    pub staged: Option<char>,
    pub pending: Option<char>,
}
#[derive(Clone)]
pub enum Edit {
    Stage(Change),
    Unstage(Change),
    Commit(String),
}
fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.current_dir(dir)
        .arg("--literal-pathspecs")
        .env("GIT_TERMINAL_PROMPT", "0");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        cmd.env_remove(key);
    }
    cmd
}
fn run(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd.output().context("git")?;
    if !out.status.success() {
        let reason = if out.stderr.is_empty() {
            &out.stdout
        } else {
            &out.stderr
        };
        anyhow::bail!(
            "git ({}): {}",
            out.status,
            String::from_utf8_lossy(reason).trim()
        );
    }
    Ok(out.stdout)
}
pub fn edit(root: &Path, operation: &Edit) -> Result<()> {
    let mut cmd = git(root);
    match operation {
        Edit::Stage(c) => {
            cmd.args(["add", "--"]).arg(&c.path);
        }
        Edit::Unstage(c) => {
            cmd.args(["reset", "--"]).arg(&c.path);
            if let Some(old) = &c.old {
                cmd.arg(old);
            }
        }
        Edit::Commit(message) => {
            ensure!(!message.trim().is_empty(), "Empty commit message");
            cmd.args(["commit", "-m", message.trim()]);
        }
    }
    run(&mut cmd)?;
    Ok(())
}
fn path(bytes: &[u8]) -> Result<PathBuf> {
    #[cfg(unix)]
    {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        Ok(PathBuf::from(OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        Ok(PathBuf::from(std::str::from_utf8(bytes)?))
    }
}
fn changes(bytes: &[u8]) -> Result<Vec<Change>> {
    let mut records = bytes.split(|&b| b == 0).filter(|s| !s.is_empty());
    let mut result = Vec::new();
    while let Some(r) = records.next() {
        ensure!(r.len() > 3 && r[2] == b' ', "Invalid git status");
        let (x, y) = (r[0] as char, r[1] as char);
        let old = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            Some(path(records.next().context("Missing original path")?)?)
        } else {
            None
        };
        let conflict = matches!(
            &r[..2],
            b"DD" | b"AU" | b"UD" | b"UA" | b"DU" | b"AA" | b"UU"
        );
        result.push(Change {
            path: path(&r[3..])?,
            old: old.filter(|_| x == 'R'),
            staged: (!conflict && !matches!(x, ' ' | '?')).then_some(x),
            pending: if conflict {
                Some('U')
            } else {
                (y != ' ').then_some(y)
            },
        });
    }
    Ok(result)
}
#[derive(Debug)]
struct NoWorkTree;
impl std::fmt::Display for NoWorkTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("No Git repository detected")
    }
}
impl std::error::Error for NoWorkTree {}
fn repo(dir: &Path, history: bool) -> Result<Repo> {
    let probe = git(dir).args(["rev-parse", "--show-toplevel"]).output()?;
    ensure!(probe.status.success(), NoWorkTree);
    let mut raw = probe.stdout;
    if raw.last() == Some(&b'\n') {
        raw.pop();
    }
    let root = path(&raw)?;
    let status = run(git(&root).args([
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--branch",
        "--untracked-files=all",
    ]))?;
    let end = status
        .iter()
        .position(|&b| b == 0)
        .context("Missing branch")?;
    let branch = String::from_utf8_lossy(&status[..end])
        .trim_start_matches("## ")
        .to_owned();
    let changes = changes(&status[end + 1..])?;
    let mut rows = Vec::new();
    for staged in [true, false] {
        let start = rows.len();
        rows.push(ChangeRow::Header { staged, count: 0 });
        for (index, c) in changes.iter().enumerate() {
            if let Some(mark) = if staged { c.staged } else { c.pending } {
                rows.push(ChangeRow::File {
                    staged,
                    index,
                    mark,
                });
            }
        }
        let count = rows.len() - start - 1;
        if staged && count == 0 {
            rows.pop();
        } else {
            rows[start] = ChangeRow::Header { staged, count };
        }
    }
    let mut graph = Vec::new();
    if history {
        let log = run(git(&root).args([
            "log",
            "--graph",
            "--all",
            "--max-count=80",
            "--no-color",
            "--decorate=short",
            "--format=%h %s%d · %an",
        ]))?;
        graph.extend(String::from_utf8_lossy(&log).lines().map(str::to_owned));
    }
    Ok(Repo {
        root,
        branch,
        changes,
        history: graph,
        rows,
    })
}
impl Snapshot {
    pub fn read(root: &Path, open: &HashSet<PathBuf>, history: bool) -> Self {
        let mut data = Self::default();
        let mut marks = HashMap::new();
        match repo(root, history) {
            Ok(repo) => {
                if !history {
                    for c in &repo.changes {
                        let file = repo.root.join(&c.path);
                        for dir in file.ancestors().skip(1) {
                            marks.insert(dir.to_owned(), '•');
                        }
                        if let Some(m) = c.pending.or(c.staged) {
                            marks.insert(file, m);
                        }
                    }
                }
                data.repo = Some(repo);
            }
            Err(e) => {
                data.git_notice = Some(if e.is::<NoWorkTree>() {
                    "No Git repository detected"
                } else {
                    "Git status unavailable"
                });
            }
        }
        if !history {
            data.walk(root, 0, open, &marks);
        }
        data
    }
    fn walk(
        &mut self,
        dir: &Path,
        depth: usize,
        open: &HashSet<PathBuf>,
        marks: &HashMap<PathBuf, char>,
    ) {
        let entries = match dir.read_dir() {
            Ok(it) => it,
            Err(e) => {
                self.errors.push(format!("{}: {e}", dir.display()));
                return;
            }
        };
        let mut files = Vec::new();
        for entry in entries {
            match entry.and_then(|e| Ok((e.file_type()?.is_dir(), e.path()))) {
                Ok((dir, path)) => files.push(File {
                    dir,
                    depth,
                    mark: marks.get(&path).copied(),
                    path,
                }),
                Err(e) => self.errors.push(e.to_string()),
            }
        }
        files.sort_by_cached_key(|f| {
            (
                !f.dir,
                f.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
        });
        for file in files {
            let child = (file.dir && open.contains(&file.path)).then(|| file.path.clone());
            self.files.push(file);
            if let Some(path) = child {
                self.walk(&path, depth + 1, open, marks);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_partial_rename_conflict_and_untracked() {
        let c = changes(b"RM new\0old\0UU conflict\0?? a\nb\0MM both\0").unwrap();
        assert_eq!(c.len(), 4);
        assert_eq!(c[0].old.as_deref(), Some(Path::new("old")));
        assert_eq!(c[1].staged, None);
        assert_eq!(c[2].pending, Some('?'));
        assert_eq!((c[3].staged, c[3].pending), (Some('M'), Some('M')));
    }
    #[test]
    fn plain_folder_still_lists_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        std::fs::create_dir(root.join("z"))?;
        std::fs::write(root.join("a"), "plain file")?;
        let data = Snapshot::read(root, &HashSet::new(), false);
        assert!(data.files[0].dir);
        let git = Snapshot::read(root, &HashSet::new(), true);
        assert!(git.repo.is_none());
        assert_eq!(git.git_notice, Some("No Git repository detected"));
        assert!(data.files[1].path.ends_with("a"));
        Ok(())
    }
    #[test]
    fn local_workflow() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        run(git(root).args(["init", "-q"]))?;
        for (k, v) in [
            ("user.name", "Test"),
            ("user.email", "test@example.org"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", ".no-hooks"),
        ] {
            run(git(root).args(["config", k, v]))?;
        }
        let dir = root.join("src");
        std::fs::create_dir(&dir)?;
        for name in ["[ab]", "a"] {
            std::fs::write(dir.join(name), "test")?;
        }
        let snap = Snapshot::read(root, &HashSet::new(), false);
        assert!(!snap.files.iter().any(|f| f.depth > 0));
        let snap = Snapshot::read(root, &HashSet::from([dir.clone()]), false);
        assert_eq!(snap.files.iter().filter(|f| f.depth == 1).count(), 2);
        let c = repo(&dir, true)?
            .changes
            .into_iter()
            .find(|c| c.path.ends_with("[ab]"))
            .unwrap();
        edit(root, &Edit::Stage(c.clone()))?;
        assert_eq!(
            repo(root, false)?
                .changes
                .iter()
                .filter(|c| c.staged.is_some())
                .count(),
            1
        );
        edit(root, &Edit::Unstage(c.clone()))?;
        assert!(
            repo(root, false)?
                .changes
                .iter()
                .all(|c| c.staged.is_none())
        );
        edit(root, &Edit::Stage(c))?;
        edit(root, &Edit::Commit("initial".into()))?;
        let r = repo(root, true)?;
        assert_eq!(r.changes.len(), 1);
        assert!(r.history[0].contains("initial"));
        let file = dir.join("[ab]");
        std::fs::write(&file, "index")?;
        let modified = repo(root, false)?
            .changes
            .into_iter()
            .find(|c| c.pending == Some('M'))
            .unwrap();
        edit(root, &Edit::Stage(modified.clone()))?;
        std::fs::write(&file, "working tree")?;
        let partial = repo(root, false)?;
        assert_eq!(partial.changes.len(), 2);
        assert_eq!(partial.rows.len(), 5);
        edit(root, &Edit::Unstage(modified))?;
        assert_eq!(std::fs::read_to_string(&file)?, "working tree");
        std::fs::remove_file(&file)?;
        let deleted = repo(root, false)?
            .changes
            .into_iter()
            .find(|c| c.pending == Some('D'))
            .unwrap();
        edit(root, &Edit::Stage(deleted))?;
        assert!(
            repo(root, false)?
                .changes
                .iter()
                .any(|c| c.staged == Some('D'))
        );
        Ok(())
    }
}
