//! One local file per theme. Directory order never decides an ID conflict.
use super::{Appearance, Ink, colors};
use anyhow::{Context, Result, ensure};
use gpui::Hsla;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const LIMIT: u64 = 256 * 1024;
macro_rules! bundled {
    ($($id:literal),+) => { &[$(include_str!(concat!("../../../assets/themes/",$id,".json"))),+] };
}
const BUILTINS: &[&str] = bundled!(
    "cosmos-light",
    "cosmos-dark",
    "midnight",
    "frost",
    "parchment",
    "cove",
    "dawn",
    "plum",
    "kiln",
    "tidal",
    "graphite",
    "contrast"
);

#[derive(Debug, Deserialize)]
struct File {
    schema_version: u32,
    id: String,
    name: String,
    appearance: Appearance,
    #[serde(default)]
    colors: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    data: Data,
}
#[derive(Debug, Default, Deserialize)]
struct Data {
    palette: Option<[String; 4]>,
}

#[derive(Debug, PartialEq)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    pub colors: BTreeMap<String, Hsla>,
    pub palette: Option<[Hsla; 4]>,
}
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub spec: Spec,
    pub original: Ink,
    pub path: Option<PathBuf>,
    pub warnings: Vec<String>,
    source: String,
}
fn color(s: &str, key: &str, alpha: bool) -> Result<Hsla> {
    let c = colors::hex(s).with_context(|| format!("{key}: expected #RRGGBB or #RRGGBBAA"))?;
    ensure!(alpha || c.a == 1., "{key}: must be opaque");
    Ok(c)
}
impl Entry {
    pub fn parse(source: String, path: Option<PathBuf>) -> Result<Self> {
        let file: File = serde_json::from_str(source.trim_start_matches('\u{feff}'))?;
        ensure!(
            file.schema_version == 1,
            "unsupported schema_version {}",
            file.schema_version
        );
        ensure!(
            (1..=80).contains(&file.id.len())
                && file.id.as_bytes()[0].is_ascii_lowercase()
                && file
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b)),
            "invalid id"
        );
        ensure!(
            !file.name.trim().is_empty()
                && file.name.chars().count() <= 80
                && !file.name.chars().any(char::is_control),
            "invalid name"
        );
        let mut warnings = vec![];
        let mut colors = BTreeMap::new();
        for (key, v) in file.colors {
            if !colors::TOKENS.contains(&key.as_str()) {
                warnings.push(format!("unknown token: {key}"));
                continue;
            }
            let c = color(
                v.as_str().unwrap_or_default(),
                &key,
                colors::TRANSLUCENT.contains(&key.as_str()),
            )?;
            colors.insert(key, c);
        }
        let palette = if let Some(values) = file.data.palette {
            let [a, b, c, d] = values.map(|v| color(&v, "data.palette", false));
            Some([a?, b?, c?, d?])
        } else {
            None
        };
        let spec = Spec {
            id: file.id,
            name: file.name,
            appearance: file.appearance,
            colors,
            palette,
        };
        let original = colors::resolve(&spec, None);
        Ok(Self {
            spec,
            original,
            path,
            warnings,
            source,
        })
    }
    fn read(path: &Path) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json")),
            "expected .json"
        );
        ensure!(fs::symlink_metadata(path)?.is_file(), "not a regular file");
        let mut source = String::new();
        fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_string(&mut source)?;
        ensure!(source.len() as u64 <= LIMIT, "theme exceeds 256 KiB");
        Self::parse(source, Some(path.into()))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registry {
    pub entries: Vec<Arc<Entry>>,
    pub errors: Vec<String>,
}
impl gpui::Global for Registry {}
impl Registry {
    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.spec.id == id)
            .map(AsRef::as_ref)
    }
    pub fn bundled() -> Self {
        let mut reg = Self::default();
        for json in BUILTINS {
            let entry = Entry::parse((*json).into(), None).expect("invalid bundled theme");
            assert!(reg.find(&entry.spec.id).is_none());
            reg.entries.push(Arc::new(entry));
        }
        reg
    }
    pub fn reload(&self, dir: &Path) -> Self {
        match self.scan(dir) {
            Ok(next) => next,
            Err(e) => Self {
                entries: self.entries.clone(),
                errors: vec![format!("{}: {e}", dir.display())],
            },
        }
    }
    fn scan(&self, dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let mut next = Self {
            entries: self
                .entries
                .iter()
                .filter(|v| v.path.is_none())
                .cloned()
                .collect(),
            errors: vec![],
        };
        let mut candidates = BTreeMap::new();
        let mut counts = BTreeMap::new();
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            if !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let result = Entry::read(&path);
            if let Ok(e) = &result {
                *counts.entry(e.spec.id.clone()).or_insert(0) += 1;
            }
            candidates.insert(path, result);
        }
        // Reserve previous IDs for invalid files before accepting new entries.
        let mut valid = vec![];
        for (path, result) in candidates {
            let result = result.and_then(|e| {
                ensure!(
                    counts[&e.spec.id] == 1 && next.find(&e.spec.id).is_none(),
                    "duplicate id: {}",
                    e.spec.id
                );
                Ok(e)
            });
            match result {
                Ok(e) => valid.push(e),
                Err(e) => {
                    next.errors.push(format!(
                        "{}: {e}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    if let Some(old) = self.entries.iter().find(|e| e.path.as_ref() == Some(&path))
                    {
                        next.entries.push(old.clone());
                    }
                }
            }
        }
        for e in valid {
            if next.find(&e.spec.id).is_some() {
                next.errors.push(format!("duplicate id: {}", e.spec.id));
            } else {
                next.entries.push(Arc::new(e));
            }
        }
        Ok(next)
    }
    // Imported and copied themes are never written over an existing path. Keep
    // unknown metadata and the author's sparse overrides, not personal accents.
    pub fn install(&self, dir: &Path, source: Source) -> Result<String> {
        let text = match source {
            Source::Import(path) => Entry::read(&path)?.source,
            Source::Copy(id) => {
                let entry = self.find(&id).context("theme unavailable")?;
                let mut json: serde_json::Value =
                    serde_json::from_str(entry.source.trim_start_matches('\u{feff}'))?;
                json["id"] = format!("local-{}", uuid::Uuid::new_v4().simple()).into();
                json["name"] = format!(
                    "{} (copy)",
                    entry.spec.name.chars().take(73).collect::<String>()
                )
                .into();
                serde_json::to_string_pretty(&json)?
            }
        };
        let e = Entry::parse(text, None)?;
        ensure!(
            self.find(&e.spec.id).is_none(),
            "duplicate id: {}",
            e.spec.id
        );
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(e.source.as_bytes())?;
        file.persist_noclobber(dir.join(format!("{}.json", e.spec.id)))?;
        Ok(e.spec.name)
    }
}
pub enum Source {
    Import(PathBuf),
    Copy(String),
}
