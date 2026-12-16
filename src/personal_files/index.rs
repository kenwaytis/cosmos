//! MEMORY.md is an ordinary document with a derived Markdown appendix.
//! Never include that appendix in edit conflicts, undo records or diffs.
use super::*;
use crate::context::fingerprint;
use std::fmt::Write as _;

pub(super) const NAME: &str = "MEMORY.md";
const BEGIN: &str = "\n\n<!-- cosmos:documents ";
const END: &str = "<!-- /cosmos:documents -->\n";

// A marker alone is not sufficient: a user may have added text inside a
// generated section. In that case keep the whole section as handwritten.
pub(super) fn handwritten(mut text: String) -> String {
    if let Some(start) = text.rfind(BEGIN)
        && let Some((hash, rest)) = text[start + BEGIN.len()..].split_once(" -->\n")
        && let Some((links, tail)) = rest.split_once(END)
        && fingerprint(links) == hash
    {
        let end = text.len() - tail.len();
        text.replace_range(start..end, "");
    }
    text
}

fn render(mut core: String, snapshot: &Snapshot) -> String {
    let mut links = String::new();
    for file in snapshot.files.keys().filter(|p| *p != Path::new(NAME)) {
        let start = links.len();
        links.push_str("- [");
        for c in file.file_stem().unwrap().to_string_lossy().chars() {
            if c.is_ascii_punctuation() {
                links.push('\\');
            }
            links.push(c);
        }
        links.push_str("](");
        for c in file.to_string_lossy().replace('\\', "/").chars() {
            if !c.is_ascii() || c.is_ascii_alphanumeric() || "/-._~".contains(c) {
                links.push(c);
            } else {
                let _ = write!(links, "%{:02X}", c as u8);
            }
        }
        links.push_str(")\n");
        // The editable text always wins the space budget. Do not leave a
        // partial Markdown line or make an old, large index uneditable.
        if core.len() + BEGIN.len() + 44 + " -->\n".len() + links.len() + END.len() > MAX_FILE {
            links.truncate(start);
            break;
        }
    }
    if !links.is_empty() {
        let _ = write!(core, "{BEGIN}{} -->\n{links}{END}", fingerprint(&links));
    }
    core
}

fn raw(root: &Path) -> Result<String> {
    memory::check(root, Path::new(NAME))?;
    read(&root.join(NAME), MAX_FILE)
}

pub(super) fn edit(root: &Path, expected: Option<&str>, text: &str) -> Result<()> {
    let actual = if let Some(hash) = expected {
        let current = raw(root)?;
        let actual = fingerprint(&current);
        ensure!(
            fingerprint(&handwritten(current)) == hash,
            "file changed; reload before editing"
        );
        Some(actual)
    } else {
        None // undo an external deletion, never clobber a replacement
    };
    let next = render(text.to_owned(), &scan(root, Scan::Links));
    apply(root, Path::new(NAME), actual.as_deref(), Some(&next), true)
}

pub(super) fn refresh(root: &Path) {
    if let Ok(_lock) = memory::lock(root, true) {
        let _ = sync(root);
    }
}

/// A repairable cache, not the source of truth. Hold the exclusive workspace
/// lock and compare the *entire* original again before replacing it.
pub(super) fn sync(root: &Path) -> Result<()> {
    let current = raw(root)?;
    let snapshot = scan(root, Scan::Links);
    let next = render(handwritten(current.clone()), &snapshot);
    if current != next {
        apply(
            root,
            Path::new(NAME),
            Some(&fingerprint(&current)),
            Some(&next),
            true,
        )?;
    }
    Ok(())
}
