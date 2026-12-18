//! Target Host policy. Roots are operator-selected, trusted development trees,
//! not inferred from history or the preferred location. Never read file contents.
use crate::{Config, home};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

const DENIED: &str = "Expected an ordinary directory in an accessible project location";
const MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "CMakeLists.txt",
    "Gemfile",
    "composer.json",
];

fn ordinary(name: &str) -> bool {
    !name.starts_with('.')
        && !name.chars().any(|ch|ch.is_control()||matches!(ch,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}'))
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "node_modules"
                | "target"
                | "dist"
                | "build"
                | "vendor"
                | "venv"
                | "__pycache__"
                | "coverage"
                | "credentials"
                | "secrets"
                | "keychains"
                | "appdata"
                | "library"
                | "system volume information"
        )
}

fn parse(text: &str) -> Result<PathBuf> {
    ensure!(text.len() <= 4096 && !text.contains('\0'), DENIED);
    let path = Path::new(text);
    ensure!(path.is_absolute(), DENIED);
    for part in path.components() {
        match part {
            Component::Normal(s) => {
                let name = s.to_str().context(DENIED)?;
                ensure!(ordinary(name), DENIED);
                #[cfg(windows)]
                {
                    ensure!(
                        !name.contains([':', '~']) && !name.ends_with([' ', '.']),
                        DENIED
                    );
                    let base = name.split('.').next().unwrap().trim().to_ascii_lowercase();
                    ensure!(
                        !matches!(
                            base.as_str(),
                            "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
                        ) && !(base.len() == 4
                            && (base.starts_with("com") || base.starts_with("lpt"))),
                        DENIED
                    );
                }
            }
            Component::RootDir => (),
            #[cfg(windows)]
            Component::Prefix(p) if matches!(p.kind(), std::path::Prefix::Disk(_)) => (),
            _ => anyhow::bail!(DENIED),
        }
    }
    let normalized: PathBuf = path.components().collect();
    #[cfg(windows)]
    let normalized = {
        let mut s = normalized.to_str().context(DENIED)?.to_owned();
        s[..1].make_ascii_uppercase();
        PathBuf::from(s)
    };
    Ok(normalized)
}

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

fn canonical(path: &Path) -> Result<PathBuf> {
    let real = path.canonicalize()?;
    #[cfg(windows)]
    let real = PathBuf::from(
        real.to_str()
            .and_then(|s| s.strip_prefix(r"\\?\"))
            .context(DENIED)?,
    );
    Ok(real)
}

fn check(path: &Path) -> Result<()> {
    let mut prefix = PathBuf::new();
    for part in path.components() {
        prefix.push(part);
        if matches!(part, Component::Normal(_)) {
            let m = prefix.symlink_metadata()?;
            ensure!(plain(&m) && m.is_dir(), DENIED);
        }
    }
    ensure!(canonical(path)? == path, DENIED);
    Ok(())
}

// Pin the parent for mkdir, and reject nested bind mounts as well as links.
#[cfg(target_os = "linux")]
fn open(root: &Path, path: &Path) -> Result<fs::File> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::ffi::OsStrExt,
        },
    };
    fn open_at(base: libc::c_int, path: &Path, resolve: u64) -> Result<fs::File> {
        let name = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: open_how is a zero-initializable C structure of integer fields.
        let mut how: libc::open_how = unsafe { std::mem::zeroed() };
        how.flags = (libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_RDONLY) as u64;
        how.resolve = libc::RESOLVE_NO_SYMLINKS | resolve;
        // SAFETY: live directory descriptor or AT_FDCWD, terminated path and sized open_how.
        let fd = unsafe {
            libc::syscall(
                libc::SYS_openat2,
                base,
                name.as_ptr(),
                &how,
                std::mem::size_of_val(&how),
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: successful openat2 returned a fresh owned descriptor.
        Ok(unsafe { fs::File::from_raw_fd(fd as _) })
    }
    let base = open_at(libc::AT_FDCWD, root, 0)?;
    if path == root {
        return Ok(base);
    }
    open_at(
        base.as_raw_fd(),
        path.strip_prefix(root)?,
        libc::RESOLVE_BENEATH | libc::RESOLVE_NO_XDEV,
    )
}

fn validate(root: &Path, path: &Path) -> Result<()> {
    ensure!(path.starts_with(root), DENIED);
    #[cfg(target_os = "linux")]
    open(root, path)?;
    check(path)
}

fn safe_location(root: &Path) -> Result<()> {
    ensure!(root.parent().is_some(), DENIED);
    #[cfg(unix)]
    ensure!(root.parent().and_then(Path::parent).is_some(), DENIED);
    #[cfg(unix)]
    for system in [
        "/etc",
        "/proc",
        "/sys",
        "/dev",
        "/boot",
        "/root",
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/var",
        "/run",
        "/private",
        "/System",
        "/Library",
        "/Applications",
    ] {
        ensure!(!root.starts_with(system), DENIED);
    }
    #[cfg(windows)]
    for key in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ] {
        if let Some(p) = std::env::var_os(key) {
            ensure!(!root.starts_with(canonical(Path::new(&p))?), DENIED);
        }
    }
    #[cfg(windows)]
    if let Some(Component::Normal(top)) = root.components().nth(2) {
        ensure!(
            !matches!(
                top.to_string_lossy().to_ascii_lowercase().as_str(),
                "windows"
                    | "programdata"
                    | "program files"
                    | "program files (x86)"
                    | "$recycle.bin"
                    | "recovery"
                    | "boot"
            ),
            DENIED
        );
    }
    let user = canonical(&dirs::home_dir().context(DENIED)?)?;
    let profile = canonical(&home())?;
    ensure!(
        !user.starts_with(root) && !profile.starts_with(root) && !root.starts_with(profile),
        DENIED
    );
    Ok(())
}
fn trusted(root: &Path) -> Result<()> {
    safe_location(root)?;
    validate(root, root)
}

#[derive(Default)]
pub(crate) struct Scope {
    full: bool,
    roots: Vec<PathBuf>,
    default: Option<PathBuf>,
}
impl Scope {
    pub(crate) fn new(config: &Config) -> Self {
        let roots: Vec<_> = config
            .project_roots
            .iter()
            .filter_map(|s| parse(s).ok())
            .filter(|p| trusted(p).is_ok())
            .collect();
        let default = config
            .default_project_directory
            .as_deref()
            .and_then(|s| parse(s).ok())
            .filter(|p| {
                (config.full_project_access && trusted(p).is_ok())
                    || roots.iter().any(|r| validate(r, p).is_ok())
            });
        Self {
            full: config.full_project_access,
            roots,
            default,
        }
    }
    pub(crate) fn locations(&self) -> Value {
        json!({"full_project_access":self.full,"roots":self.roots,"default_project_directory":self.default})
    }
    pub(crate) fn probe(config: &Config, text: &str, create: bool) -> Result<Option<String>> {
        let path = parse(text)?;
        let base = if create {
            path.parent().context(DENIED)?
        } else {
            &path
        };
        if config.full_project_access
            || config
                .project_roots
                .iter()
                .filter_map(|r| parse(r).ok())
                .any(|r| base.starts_with(&r) && trusted(&r).is_ok())
        {
            return Ok(None);
        }
        // Do not test existence of an unapproved target.
        safe_location(base)?;
        Ok(Some(base.to_str().context(DENIED)?.to_owned()))
    }
    fn root<'a>(&'a self, path: &'a Path) -> Result<&'a Path> {
        if self.full {
            trusted(path)?;
            return Ok(path);
        }
        self.roots
            .iter()
            .filter(|r| path.starts_with(r))
            .max_by_key(|r| r.components().count())
            .map(PathBuf::as_path)
            .context(DENIED)
    }
    pub(crate) fn project(&self, text: &str, create: bool) -> Result<(String, bool)> {
        let path = parse(text)?;
        let root = self.root(if create {
            path.parent().context(DENIED)?
        } else {
            &path
        })?;
        let mut created = false;
        if create {
            let parent = path.parent().context(DENIED)?;
            validate(root, parent)?;
            #[cfg(target_os = "linux")]
            let result = {
                use std::{
                    ffi::CString,
                    os::{fd::AsRawFd, unix::ffi::OsStrExt},
                };
                let dir = open(root, parent)?;
                let leaf = CString::new(path.file_name().context(DENIED)?.as_bytes())?;
                // SAFETY: pinned parent and a single NUL-terminated normal component.
                if unsafe { libc::mkdirat(dir.as_raw_fd(), leaf.as_ptr(), 0o700) } == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            };
            #[cfg(not(target_os = "linux"))]
            let result = fs::create_dir(&path);
            match result {
                Ok(()) => created = true,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
        validate(root, &path)?;
        if create {
            ensure!(
                fs::read_dir(&path)?.next().is_none(),
                "Directory is not empty; do not initialize it as a new project"
            );
        }
        Ok((path.to_str().context(DENIED)?.into(), created))
    }

    pub(crate) fn list(&self, search: bool, args: Value, paths: Vec<String>) -> Result<Value> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Options {
            path: Option<String>,
            name: String,
            projects_only: bool,
            unregistered_only: bool,
            depth: Option<usize>,
            limit: Option<usize>,
        }
        let o: Options = serde_json::from_value(args)?;
        let Some(text) = o.path else {
            ensure!(!search, "Expected path");
            return Ok(self.locations());
        };
        let path = parse(&text)?;
        let root = self.root(&path)?;
        validate(root, &path)?;
        ensure!(o.name.len() <= 1024, "Name filter too long");
        let registered: HashSet<_> = paths.into_iter().map(PathBuf::from).collect();
        let depth = if search {
            o.depth.unwrap_or(3).clamp(1, 6)
        } else {
            1
        };
        let limit = o.limit.unwrap_or(40).clamp(1, 100);
        let needle = o.name.to_lowercase();
        let mut queue = VecDeque::from([(path.clone(), 1)]);
        let mut rows = vec![];
        let mut truncated = false;
        let mut scanned = 0;
        let deadline = Instant::now() + Duration::from_secs(2);
        'walk: while let Some((dir, level)) = queue.pop_front() {
            if Instant::now() >= deadline {
                truncated = true;
                break;
            }
            let entries = match validate(root, &dir).and_then(|_| Ok(fs::read_dir(&dir)?)) {
                Ok(e) => e,
                Err(e) if level == 1 => return Err(e),
                Err(_) => {
                    truncated = true;
                    continue;
                }
            };
            for entry in entries {
                scanned += 1;
                if scanned > 5000 || Instant::now() >= deadline {
                    truncated = true;
                    break 'walk;
                }
                let Ok(entry) = entry else {
                    truncated = true;
                    continue;
                };
                if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let child = entry.path();
                let Some(name) = child.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if child.to_str().and_then(|s| parse(s).ok()).is_none()
                    || validate(root, &child).is_err()
                {
                    continue;
                }
                if level < depth {
                    queue.push_back((child.clone(), level + 1));
                }
                let known = registered.contains(&child);
                if !name.to_lowercase().contains(&needle) || (known && o.unregistered_only) {
                    continue;
                }
                let markers: Vec<_> = MARKERS
                    .iter()
                    .copied()
                    .filter(|m| {
                        child.join(m).symlink_metadata().is_ok_and(|s| {
                            plain(&s) && (s.is_file() || (*m == ".git" && s.is_dir()))
                        })
                    })
                    .collect();
                if o.projects_only && markers.is_empty() {
                    continue;
                }
                if rows.len() == limit {
                    truncated = true;
                    break 'walk;
                }
                rows.push(json!({"path":child,"name":name,"registered":known,"git":markers.contains(&".git"),"markers":markers}));
            }
        }
        Ok(json!({
            "path":path,"registered":registered.contains(&path),
            "parent":path.parent().filter(|p|p.starts_with(root) || (self.full && trusted(p).is_ok())),
            "directories":rows,"depth":depth,"truncated":truncated
        }))
    }
}

pub(crate) fn update(config: &mut Config, change: crate::DirectoryChange) -> Result<()> {
    use crate::DirectoryChange::*;
    use std::io::Write;
    use toml_edit::{DocumentMut, value};
    const STALE: &str = "Directory policy changed; reload Host";
    let path = home().join("config.toml");
    let _lock = Config::edit_lock(&path)?;
    let file = path.canonicalize()?;
    let original = fs::read_to_string(&file)?;
    let mut next = Config::parse(&original).map_err(|_| anyhow::anyhow!(STALE))?;
    ensure!(
        next.project_roots == config.project_roots
            && next.full_project_access == config.full_project_access
            && next.default_project_directory == config.default_project_directory,
        STALE
    );
    match change {
        Full(on) => next.full_project_access = on,
        Revoke(path) => {
            next.project_roots.retain(|p| p != &path);
        }
        Default(path) => {
            if let Some(p) = &path {
                ensure!(next.project_roots.contains(p), DENIED);
                trusted(&parse(p)?)?;
            }
            next.default_project_directory = path;
        }
        Grant { path, preferred } => {
            ensure!(
                !next.full_project_access
                    && Scope::probe(&next, &path, false)?.as_ref() == Some(&path),
                STALE
            );
            trusted(&parse(&path)?)?;
            if preferred {
                next.default_project_directory = Some(path.clone());
            }
            next.project_roots.push(path);
        }
    }
    let mut doc = original
        .parse::<DocumentMut>()
        .map_err(|_| anyhow::anyhow!(STALE))?;
    if next.full_project_access != config.full_project_access {
        doc["full_project_access"] = value(next.full_project_access);
    }
    if next.project_roots != config.project_roots {
        doc["project_roots"] = value(
            next.project_roots
                .iter()
                .map(String::as_str)
                .collect::<toml_edit::Array>(),
        );
    }
    if next.default_project_directory != config.default_project_directory {
        if let Some(path) = &next.default_project_directory {
            doc["default_project_directory"] = value(path.as_str());
        } else {
            doc.remove("default_project_directory");
        }
    }
    let mut text = doc.to_string();
    if original.contains("\r\n") {
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    Config::parse(&text).map_err(|_| anyhow::anyhow!(STALE))?;
    let mut temp = tempfile::NamedTempFile::new_in(file.parent().context(STALE)?)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    ensure!(fs::read_to_string(&file)? == original, STALE);
    temp.persist(file)?;
    config.full_project_access = next.full_project_access;
    config.project_roots = next.project_roots;
    config.default_project_directory = next.default_project_directory;
    Ok(())
}
