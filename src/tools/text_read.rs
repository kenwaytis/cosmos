use super::CAP;
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
};

fn parse_cursor(cursor: &str) -> Option<(u64, u64)> {
    let (line, byte) = cursor.split_once(':')?;
    let (line, byte) = (line.parse().ok()?, byte.parse().ok()?);
    (line > 0 && line <= byte).then_some((line, byte))
}

fn notice(output: &mut String, line: u64, byte: Option<u64>) {
    use std::fmt::Write;
    if let Some(byte) = byte {
        let _ = write!(output, "\n[continue with cursor {line}:{byte}]");
    } else {
        let _ = write!(output, "\n[continue at line {line}]");
    }
}

pub(super) fn page(
    file: File,
    mut line: u64,
    mut limit: u64,
    cursor: Option<&str>,
) -> Result<String> {
    let mut reader = BufReader::new(file);
    let mut byte = 0;
    if let Some(cursor) = cursor {
        // The cursor encodes the current line and the absolute byte position, so
        // resuming doesn't repeatedly scan the preceding part of a huge line.
        (line, byte) = parse_cursor(cursor).context("Invalid text continuation cursor")?;
        reader.seek(SeekFrom::Start(byte))?;
        ensure!(
            !reader.fill_buf()?.is_empty(),
            "Text continuation cursor is at or past end of file"
        );
    } else {
        for _ in 1..line {
            // Unlike lines().skip(), this scans without allocating skipped lines.
            let n = reader.skip_until(b'\n')?;
            if n == 0 {
                return Ok(String::new());
            }
            byte += n as u64;
        }
    }

    let mut output = String::new();
    let mut bytes = Vec::new();
    let mut mid_line = cursor.is_some();
    while !reader.fill_buf()?.is_empty() {
        let room = CAP - output.len();
        if limit == 0 || room == 0 {
            notice(&mut output, line, mid_line.then_some(byte));
            break;
        }

        // A fixed amount of lookahead is sufficient for CRLF and UTF-8 at the
        // cutoff. Never ask read_until to collect an entire arbitrary line.
        let window = room + 4;
        bytes.clear();
        (&mut reader)
            .take(window as u64)
            .read_until(b'\n', &mut bytes)?;
        let complete =
            bytes.ends_with(b"\n") || bytes.len() < window || reader.fill_buf()?.is_empty();
        let text = bytes
            .strip_suffix(b"\n")
            .map_or(bytes.as_slice(), |s| s.strip_suffix(b"\r").unwrap_or(s));
        let text = match std::str::from_utf8(text) {
            Ok(text) => text,
            // A bounded window, unlike EOF, may end inside a scalar value.
            Err(err) if !complete && err.error_len().is_none() => {
                std::str::from_utf8(&text[..err.valid_up_to()]).unwrap()
            }
            Err(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "stream did not contain valid UTF-8",
                )
                .into());
            }
        };

        if complete && text.len() < room {
            output.push_str(text);
            output.push('\n');
            byte += bytes.len() as u64;
            line += 1;
            limit -= 1;
            mid_line = false;
        } else {
            // Prefer whole lines when there is already text on the page. If a
            // line won't fit on an empty page, use a UTF-8 boundary and leave at
            // least one content byte for the next page (not just a newline).
            if output.is_empty() {
                let end = text.floor_char_boundary(room - 1);
                output.push_str(&text[..end]);
                byte += end as u64;
                mid_line = true;
            }
            notice(&mut output, line, mid_line.then_some(byte));
            break;
        }
    }
    Ok(output)
}
