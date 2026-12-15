//! Discover instructions without adding another language-model tool or executing project code.
use crate::*;
use std::{collections::BTreeMap, path::Path};

fn description(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}');
    if text.starts_with("---") {
        for line in text.lines().skip(1).take_while(|line| line.trim() != "---") {
            if let Some(value) = line.strip_prefix("description:") {
                let value = value.trim().trim_matches(['\'', '"']);
                if !value.is_empty() && !matches!(value, "|" | ">") {
                    return clip(value, 320);
                }
            }
        }
    }
    clip(
        text.lines()
            .find(|s| !s.trim().is_empty() && !s.starts_with("---"))
            .unwrap_or_default()
            .trim_start_matches('#')
            .trim(),
        320,
    )
}
fn discover(
    roots: impl IntoIterator<Item = PathBuf>,
    personal: Option<&Path>,
) -> BTreeMap<String, (PathBuf, String)> {
    let mut index = BTreeMap::new();
    for root in roots {
        if let Some(base) = personal
            && let Ok(rel) = root.strip_prefix(base)
            && !personal_files::unlinked(base, rel)
        {
            continue;
        }
        let Ok(children) = fs::read_dir(root) else {
            continue;
        };
        for child in children.flatten() {
            let file = child.path().join("SKILL.md");
            if let Some(base) = personal
                && let Ok(rel) = file.strip_prefix(base)
                && !personal_files::unlinked(base, rel)
            {
                continue;
            }
            if !file.is_file() {
                continue;
            }
            let name = child.file_name().to_string_lossy().to_string();
            if let Ok(text) = fs::read_to_string(&file) {
                index.insert(name, (file, description(&text)));
            }
        }
    }
    index
}
pub fn catalog(project: &Path, input: &str, personal: bool) -> (String, Option<(String, String)>) {
    let skills = discover(
        [
            home().join("skills"),
            project.join(".agents/skills"),
            project.join(".cosmos/skills"),
        ],
        personal.then_some(project),
    );
    if skills.is_empty() {
        return (String::new(), None);
    }
    let explicit = input
        .split_whitespace()
        .next()
        .and_then(|s| s.strip_prefix('/'));
    let mut selected = None;
    let mut prompt="\nAvailable skills. Read the relevant SKILL.md with read when useful. Resolve relative resources against that file's directory.\n".to_owned();
    for (name, (file, desc)) in skills {
        prompt.push_str(&format!("- /{name} ({}): {desc}\n", file.display()));
        if explicit == Some(&name)
            && let Ok(text) = fs::read_to_string(&file)
        {
            selected = Some((
                format!("Skill /{name}"),
                format!("{}:\n{text}", file.display()),
            ));
        }
    }
    (prompt, selected)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_skills_override_global_descriptions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for root in ["a", "b"] {
            let p = dir.path().join(root).join("review");
            fs::create_dir_all(&p)?;
            fs::write(
                p.join("SKILL.md"),
                format!("---\ndescription: '{root}'\n---\nbody"),
            )?;
        }
        let index = discover([dir.path().join("a"), dir.path().join("b")], None);
        assert_eq!(index["review"].1, "b");
        Ok(())
    }
}
