//! Link recognition is confined to prose and standalone inline code, never fences,
//! existing links, or their destinations. Keep the original journal text intact.
use super::*;
use markdown::mdast::Node;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, PartialEq)]
pub enum Target {
    Web(reqwest::Url),
    Path(String),
}

pub fn parse(raw: &str) -> Option<Target> {
    static LOCATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r":\d+(?::\d+|-\d+)?$").unwrap());
    if raw.trim() != raw || raw.chars().any(char::is_control) {
        return None;
    }
    if let Ok(url) = reqwest::Url::parse(raw) {
        if matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
        {
            return Some(Target::Web(url));
        }
        if url.scheme() == "file" && !url.has_host() {
            let path = url.to_file_path().ok()?.to_str()?.to_owned();
            if path.chars().any(char::is_control)
                || path.starts_with("//")
                || path.starts_with("\\\\")
            {
                return None;
            }
            return Some(Target::Path(path));
        }
        if !(url.scheme().len() == 1 && raw[2..].starts_with(['/', '\\']))
            && !LOCATION.is_match(raw)
        {
            return None;
        }
    }
    let path = raw.split('#').next()?;
    let path = LOCATION.replace(path, "");
    let tail = if path.as_bytes().get(1) == Some(&b':') && path.get(2..)?.starts_with(['/', '\\']) {
        &path[2..]
    } else {
        &path
    };
    if tail.contains(':') || path.contains('?') {
        return None;
    }
    let path = percent_encoding::percent_decode_str(&path)
        .decode_utf8()
        .ok()?;
    if path.is_empty()
        || path.starts_with("//")
        || path.starts_with("\\\\")
        || path.chars().any(char::is_control)
    {
        return None;
    }
    Some(Target::Path(path.into_owned()))
}

fn standalone(s: &str, code: bool) -> bool {
    if s.contains(char::is_whitespace) || s.is_empty() {
        return false;
    }
    if s.starts_with(['/', '\\'])
        || s.starts_with("./")
        || s.starts_with("../")
        || s.starts_with("~/")
        || s.contains(":\\")
        || s.contains(":/")
    {
        return s.len() > 1 && parse(s).is_some();
    }
    let dotted = s
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .split_once('.')
        .is_some_and(|(name, ext)| !name.is_empty() && ext.starts_with(char::is_alphabetic));
    let dirs = s.contains(['/', '\\']);
    (dirs && (code || dotted || s.ends_with('/') || s.matches('/').count() > 1)
        || code && (dotted || matches!(s, "Dockerfile" | "Makefile" | "LICENSE" | ".gitignore")))
        && parse(s).is_some()
}

fn visit(
    node: &Node,
    source: &str,
    edits: &mut Vec<(std::ops::Range<usize>, String)>,
    images: &mut Vec<String>,
) {
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"[^\s`<>\[\](){}\"'，。；：！？、（）]+"#).unwrap());
    let Some(pos) = node.position() else { return };
    let range = pos.start.offset..pos.end.offset;
    let raw = &source[range.clone()];
    let mut link = |range: std::ops::Range<usize>, label: &str, dest: &str| {
        let dest = dest
            .replace('\\', "%5C")
            .replace('<', "%3C")
            .replace('>', "%3E");
        edits.push((range, format!("[{label}](<{dest}>)")));
    };
    match node {
        // GFM includes adjacent CJK punctuation in literal URLs. Only adjust
        // bare autolinks, never an explicit destination or its label.
        Node::Link(l) if raw == l.url && raw.starts_with("http") => {
            if let Some(end) = raw.find(['。', '，', '；', '！', '？', '、', '）', '】']) {
                let url = &raw[..end];
                link(range.start..range.start + end, url, url);
            }
        }
        Node::Link(_) | Node::LinkReference(_) | Node::Code(_) | Node::Html(_) => (),
        Node::Image(i) => {
            edits.push((range, format!("[{raw}](cosmos-zoom:{})", images.len())));
            images.push(i.url.clone());
        }
        Node::InlineCode(c) if standalone(&c.value, true) => link(range, raw, &c.value),
        Node::Text(_) => {
            for word in WORD.find_iter(raw) {
                let s = word.as_str().trim_end_matches(['.', ',', ';', ':', '!']);
                if standalone(s, false) {
                    let start = range.start + word.start();
                    link(start..start + s.len(), s, s);
                }
            }
        }
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    visit(child, source, edits, images)
                }
            }
        }
    }
}

#[derive(Default, Clone)]
pub struct Document {
    pub text: String,
    pub images: Vec<String>,
}
impl Document {
    pub fn new(source: &str) -> Self {
        let mut doc = Self::default();
        let mut edits = vec![];
        if source.contains(['/', '\\', '`', '!'])
            && let Ok(root) = markdown::to_mdast(source, &markdown::ParseOptions::gfm())
        {
            visit(&root, source, &mut edits, &mut doc.images);
        }
        let mut cursor = 0;
        for (range, value) in edits {
            doc.text.push_str(&source[cursor..range.start]);
            doc.text.push_str(&value);
            cursor = range.end;
        }
        doc.text.push_str(&source[cursor..]);
        doc
    }
}

impl Desk {
    pub fn open_target(&mut self, raw: &str, cx: &mut Context<Self>) {
        match parse(raw) {
            Some(Target::Web(url)) => cx.open_url(url.as_str()),
            Some(Target::Path(path)) if !self.hosts[self.host].ssh.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(path));
                self.copied = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let _ = this.update(cx, |d, cx| {
                        d.copied = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            }
            Some(Target::Path(path)) => {
                let Some(session) = self.current() else {
                    return;
                };
                let file = if let Some(rel) = path.strip_prefix("~/") {
                    let Some(home) = dirs::home_dir() else { return };
                    home.join(rel)
                } else {
                    cosmos_agent::file_path(session, &path)
                };
                if let Some(file) = safe_file(&file) {
                    #[cfg(windows)]
                    cx.open_with_system(shell_path(&file));
                    #[cfg(not(windows))]
                    cx.open_with_system(&file);
                } else {
                    self.error = format!("{}: {}", tr("Cannot open path"), file.display());
                    cx.notify();
                }
            }
            None => (),
        }
    }
}
// Shell associations often expect ordinary drive paths. Only drop the
// verbatim prefix when Win32 resolves the shorter spelling to the same file.
#[cfg(windows)]
fn shell_path(path: &std::path::Path) -> &std::path::Path {
    use std::path::{Component, Path, Prefix};
    if matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)))
        && let Some(short) = path
            .to_str()
            .and_then(|s| s.strip_prefix(r"\\?\"))
            .map(Path::new)
        && short.canonicalize().is_ok_and(|p| p == path)
    {
        return short;
    }
    path
}
// A system open must not turn a link in model output into a program launch.
pub(super) fn safe_file(path: &std::path::Path) -> Option<std::path::PathBuf> {
    let path = path.canonicalize().ok()?;
    let meta = path.metadata().ok()?;
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "exe"
            | "bat"
            | "cmd"
            | "com"
            | "msi"
            | "ps1"
            | "vbs"
            | "hta"
            | "scr"
            | "lnk"
            | "url"
            | "desktop"
            | "app"
            | "command"
    ) {
        return None;
    }
    #[cfg(windows)]
    if matches!(
        ext.as_str(),
        "js" | "jse"
            | "vbe"
            | "wsf"
            | "wsh"
            | "pif"
            | "cpl"
            | "msc"
            | "reg"
            | "scf"
            | "application"
    ) {
        return None;
    }
    if meta.is_dir() {
        return Some(path);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return None;
        }
    }
    meta.is_file().then_some(path)
}

// The virtual list rebuilds visible rows on every repaint. Avoid parsing the
// same prose again for image completion, hover, selection and window resizes.
#[derive(Default)]
pub struct Documents(std::cell::RefCell<std::collections::VecDeque<(String, Document)>>);
impl Documents {
    pub fn get(&self, text: &str) -> Document {
        let mut docs = self.0.borrow_mut();
        if let Some((_, doc)) = docs.iter().find(|(s, _)| s == text) {
            return doc.clone();
        }
        let doc = Document::new(text);
        if text.len() <= 128 * 1024 {
            docs.truncate(63);
            docs.push_front((text.to_owned(), doc.clone()));
        }
        doc
    }
}
#[cfg(test)]
mod tests {
    use super::{Document, Target, parse};
    #[test]
    fn custom_output_links_use_the_task_workspace() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let mut session = cosmos_agent::Session {
            personal: true,
            path: root.to_str().unwrap().into(),
            ..Default::default()
        };
        let rel = "cosmos-icon-studio/nova-orbits/Cosmos-Stellar/Cosmos-Black.png";
        let png = root.join("workspace").join(rel);
        std::fs::create_dir_all(png.parent().unwrap())?;
        std::fs::write(&png, b"test")?;
        let resolve = |s: &cosmos_agent::Session, raw: &str| {
            let Target::Path(path) = parse(raw)? else {
                return None;
            };
            super::safe_file(&cosmos_agent::file_path(s, &path))
        };
        let real = png.canonicalize()?;
        assert_eq!(resolve(&session, rel).as_ref(), Some(&real));
        assert_eq!(
            resolve(&session, &format!("workspace/{rel}")).as_ref(),
            Some(&real)
        );
        #[cfg(windows)]
        assert!(
            !super::shell_path(&real)
                .to_string_lossy()
                .starts_with(r"\\?\")
                && super::shell_path(&real).canonicalize()? == real
        );
        std::fs::write(png.with_extension("cmd"), b"")?;
        assert!(resolve(&session, &rel.replace(".png", ".cmd")).is_none());
        let legacy = root.join("legacy.zip");
        std::fs::write(&legacy, b"")?;
        assert_eq!(
            resolve(&session, "legacy.zip"),
            Some(legacy.canonicalize()?)
        );
        session.personal = false;
        assert!(resolve(&session, rel).is_none());
        Ok(())
    }
    #[test]
    fn file_destinations_and_protocols() {
        for (url, want) in [
            ("src/main.rs:42:9", "src/main.rs"),
            ("README.md:7-9", "README.md"),
            ("../a%20b#L2-L3", "../a b"),
            ("./a%23b%3A9", "./a#b:9"),
            (r"C:\work\lib.rs:12", r"C:\work\lib.rs"),
        ] {
            assert_eq!(parse(url), Some(Target::Path(want.into())), "{url}");
        }
        for bad in [
            "javascript:foo",
            "mailto:x@y.org",
            "//server/share",
            "https://user:pw@host",
            "file://server/x",
            "#L9",
            "%00bad",
            "data:image/png;base64,a",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert!(matches!(
            parse("https://example.org/a?b=c#L4"),
            Some(Target::Web(_))
        ));
    }
    #[test]
    fn recognizes_only_prose_and_whole_code_references() {
        let input = "链接：src/main.rs:42，./docs/ `README.md` https://example.org。\n\n[existing](src/lib.rs) ![pic](photo.png)\n\n`cat src/lib.rs` README.md\n\n```sh\ncat ./src/main.rs\n```";
        let doc = Document::new(input);
        assert_eq!(doc.images, ["photo.png"]);
        assert_eq!(
            doc.text,
            "链接：[src/main.rs:42](<src/main.rs:42>)，[./docs/](<./docs/>) [`README.md`](<README.md>) [https://example.org](<https://example.org>)。\n\n[existing](src/lib.rs) [![pic](photo.png)](cosmos-zoom:0)\n\n`cat src/lib.rs` README.md\n\n```sh\ncat ./src/main.rs\n```"
        );
        let linked = "[![preview](a.png)](https://example.com)";
        assert_eq!(Document::new(linked).text, linked);
    }
}
