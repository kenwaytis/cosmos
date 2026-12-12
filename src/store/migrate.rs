use super::*;
use std::process::{Command, Stdio};
#[derive(Deserialize)]
enum Legacy {
    Session(Box<Session>, Parameters),
    Entry(Entry),
    Queued(Pending, Vec<String>),
    End(i64, u64, Value),
    Counts([usize; 4]),
}

pub(super) fn import(source: &Path, dir: &Path) -> Result<()> {
    let staging = tempfile::tempdir_in(dir.parent().context("no home")?)?;
    let choices = if cfg!(windows) {
        ["python", "python3"]
    } else {
        ["python3", "python"]
    };
    let mut diagnostic = tempfile::tempfile()?;
    let mut child = choices
        .into_iter()
        .find_map(|exe| {
            Command::new(exe)
                .args(["-I", "-c", include_str!("export.py")])
                .arg(source)
                .stdout(Stdio::piped())
                .stdin(Stdio::null())
                .stderr(diagnostic.try_clone().ok()?)
                .spawn()
                .ok()
        })
        .context("Install Python 3 with sqlite3 for the one-time history import")?;
    let result = convert(staging.path(), BufReader::new(child.stdout.take().unwrap()));
    let status = child.wait()?;
    if !status.success() {
        use std::io::Read;
        diagnostic.rewind()?;
        let mut detail = vec![];
        diagnostic.take(4096).read_to_end(&mut detail)?;
        anyhow::bail!(
            "Legacy export failed; check Python 3 sqlite3 and daemon.log. Original kept. {}",
            String::from_utf8_lossy(&detail)
        );
    }
    result.context("Legacy history import failed; original kept")?;
    fs::rename(staging.path(), dir)?;
    Ok(())
}
fn convert(dir: &Path, stream: impl BufRead) -> Result<()> {
    let mut active = None;
    let mut counts = [0; 4];
    let mut done = false;
    for line in stream.lines() {
        ensure!(!done, "unexpected data after export");
        match serde_json::from_str(&line?)? {
            Legacy::Session(s, params) => {
                ensure!(active.is_none(), "incomplete export");
                counts[0] += 1;
                counts[3] += params.len();
                active = Some(Journal::create(dir, *s, params)?);
            }
            Legacy::Entry(e) => {
                counts[1] += 1;
                active
                    .as_mut()
                    .context("missing session")?
                    .append(e, None, false)?;
            }
            Legacy::Counts(totals) => {
                ensure!(totals == counts, "legacy row counts do not match");
                done = true;
            }
            Legacy::Queued(item, images) => {
                counts[2] += 1;
                active
                    .as_mut()
                    .context("missing session")?
                    .commit(Event::Enqueue {
                        item,
                        images,
                        edit_parent: None,
                        start: false,
                    })?
            }
            Legacy::End(updated, tokens, usage) => {
                let mut log = active.take().context("missing session")?;
                log.commit(Event::Imported {
                    updated,
                    tokens,
                    usage,
                })?;
                let check = Journal::load(log.path)?;
                ensure!(
                    check.nodes.len() == log.nodes.len() && check.queue.len() == log.queue.len(),
                    "incomplete import"
                );
            }
        }
    }
    ensure!(done && active.is_none(), "truncated export");
    Ok(())
}
