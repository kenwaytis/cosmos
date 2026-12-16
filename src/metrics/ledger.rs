//! One host-wide row per provider attempt. Neither journal replay nor a UI
//! refresh appends anything. No session identifiers, endpoints or raw usage.
use super::*;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    path::Path,
};

const DAY: i64 = 86_400_000;
const DIRECTORY: &str = "usage-v1";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageRow {
    pub at: i64,
    pub source: String,
    pub model: String,
    pub provider: String,
    pub config: String,
    pub kind: String,
    pub stable_percent: Option<f64>,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached: Option<u64>,
    pub written: Option<u64>,
    pub uncached: Option<u64>,
}

impl UsageRow {
    pub(crate) fn model(m: &crate::Model, id: Option<&str>, source: &str, kind: &str) -> Self {
        Self {
            source: source.into(),
            model: id.unwrap_or(&m.id).into(),
            provider: m.capabilities.provider.clone(),
            config: if m.capabilities.display.is_empty() {
                m.name.clone()
            } else {
                m.capabilities.display.clone()
            },
            kind: kind.into(),
            ..Default::default()
        }
    }
    pub(crate) fn record(mut self) {
        if self.at == 0 {
            self.at = crate::now();
        }
        // Disk errors must never cause paid retries or abort an external turn.
        let _ = self.append(&crate::home().join(DIRECTORY));
    }
    fn append(mut self, dir: &Path) -> io::Result<()> {
        self.cached = self.cached.filter(|&n| self.input.is_none_or(|i| n <= i));
        self.uncached = self.input.zip(self.cached).map(|(i, c)| i - c);
        self.written = self
            .written
            .filter(|&n| self.uncached.or(self.input).is_none_or(|i| n <= i));
        for label in [&mut self.model, &mut self.provider, &mut self.config] {
            label.truncate(label.floor_char_boundary(512));
        }
        let mut bytes = serde_json::to_vec(&self)?;
        bytes.push(b'\n');
        let day = self.at.div_euclid(DAY);
        let file = dir.join(format!("{day}.jsonl"));
        fs::create_dir_all(dir)?;
        check_directory(dir)?;
        let fresh = match file.symlink_metadata() {
            Ok(m) if m.is_file() => false,
            Ok(_) => return Err(io::Error::other("Not a usage log")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => true,
            Err(e) => return Err(e),
        };
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        options.open(file)?.write_all(&bytes)?;
        // Keep an extra UTC day for local time zones and DST transitions.
        if fresh {
            for entry in fs::read_dir(dir)?.flatten() {
                if log_day(&entry).is_some_and(|old| old < day - 30) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
    }
}

fn check_directory(dir: &Path) -> io::Result<()> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("Not a usage directory"));
    }
    Ok(())
}
fn log_day(entry: &fs::DirEntry) -> Option<i64> {
    if !entry.file_type().ok()?.is_file() {
        return None;
    }
    entry
        .file_name()
        .to_str()?
        .strip_suffix(".jsonl")?
        .parse()
        .ok()
}

/// Read a local-time range by passing the inclusive start as Unix milliseconds.
/// This is blocking file I/O; run off the UI thread. Newest first.
pub fn usage_since(since_ms: i64) -> io::Result<Vec<UsageRow>> {
    read(&crate::home().join(DIRECTORY), since_ms)
}
fn read(dir: &Path, since: i64) -> io::Result<Vec<UsageRow>> {
    if let Err(e) = check_directory(dir) {
        return if e.kind() == io::ErrorKind::NotFound {
            Ok(vec![])
        } else {
            Err(e)
        };
    }
    let mut rows = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if log_day(&entry).is_none_or(|day| day < since.div_euclid(DAY)) {
            continue;
        }
        let file = fs::File::open(entry.path())?;
        for line in BufReader::new(file).split(b'\n') {
            // Skip a torn append, not the rest of the day.
            if let Ok(row) = serde_json::from_slice::<UsageRow>(&line?)
                && row.at >= since
            {
                rows.push(row);
            }
        }
    }
    rows.reverse();
    rows.sort_by_key(|r| std::cmp::Reverse(r.at));
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_durable_and_bounded() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join(DIRECTORY);
        assert!(read(&dir, 0)?.is_empty());
        let mut m = crate::Config::parse(crate::TEMPLATE)
            .unwrap()
            .models
            .remove(0);
        m.url = "https://private.local".into();
        m.account = "private-account".into();
        m.channel_key = Some("private-key".into());
        m.name = "profile:private-uuid".into();
        m.capabilities.display = "Background".into();
        UsageRow::default().append(&dir)?;
        UsageRow {
            at: DAY * 31,
            input: Some(9),
            cached: Some(10),
            ..Default::default()
        }
        .append(&dir)?;
        assert!(!dir.join("0.jsonl").exists());
        assert_eq!(read(&dir, 0)?[0].cached, None);
        let mut row = UsageRow::model(&m, Some("model"), "memory", "memory");
        row.at = DAY * 31 + 1;
        row.input = Some(12);
        row.cached = Some(0);
        row.written = Some(4);
        row.append(&dir)?;
        let rows = read(&dir, DAY * 31 + 1)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].uncached, Some(12));
        assert_eq!(rows[0].written, Some(4));
        assert_eq!(rows[0].output, None);
        assert_eq!(rows[0].config, "Background");
        assert!(!fs::read_to_string(dir.join("31.jsonl"))?.contains("private"));
        Ok(())
    }

    #[test]
    fn concurrent_attempts_are_distinct_and_sorted() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        fs::write(dir.join("0.jsonl"), b"{invalid\n")?;
        std::thread::scope(|scope| {
            for i in 0..4 {
                scope.spawn(move || {
                    for at in 0..16 {
                        UsageRow {
                            at: i * 16 + at,
                            input: Some(8),
                            ..Default::default()
                        }
                        .append(dir)
                        .unwrap();
                    }
                });
            }
        });
        let rows = read(dir, 0)?;
        assert_eq!(rows.len(), 64);
        for (at, row) in rows.iter().rev().enumerate() {
            assert_eq!(row.at, at as i64);
            assert_eq!(row.uncached, None);
        }
        Ok(())
    }
}
