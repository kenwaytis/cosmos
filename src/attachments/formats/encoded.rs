//! UTF-8 without a BOM stays on the core's existing fast path. Never infer GB
//! from a failed UTF-8 decode: valid byte sequences can mean different text.
use super::*;
use encoding_rs::{DecoderResult, Encoding, GB18030, GBK, UTF_8, UTF_16BE, UTF_16LE};
use std::io::SeekFrom;
const WINDOW: usize = 512 * 1024;
// Even UTF-16 ASCII fits a complete 4096-byte UTF-8 fragment plus a
// 512-byte search term. GB18030 can consume four input bytes per scalar.
const CAP: usize = WINDOW + 4 * (4096 + 512) + 4;

// Re-encoding is NOT a reliable mapping (GB has non-canonical encodings).
// The strict decoder has already validated each sequence; walk its framing.
fn consumed(enc: &'static Encoding, raw: &[u8], text: &str) -> Result<usize> {
    if enc == UTF_8 {
        return Ok(text.len());
    }
    if enc == UTF_16LE || enc == UTF_16BE {
        return Ok(text.encode_utf16().count() * 2);
    }
    let mut pos = 0;
    for _ in text.chars() {
        let first = *raw.get(pos).context("GB cursor out of bounds")?;
        pos += if first <= 0x80 {
            1
        } else if raw.get(pos + 1).is_some_and(u8::is_ascii_digit) {
            ensure!(enc != GBK, "Four-byte sequence in GBK; use unit=gb18030");
            4
        } else {
            2
        };
    }
    ensure!(pos <= raw.len(), "Invalid GB text boundary");
    Ok(pos)
}

pub(super) fn encoded_text(file: &mut File, a: &Attachment, q: &Query) -> Result<Option<Value>> {
    checkpoint()?;
    let label = q.unit.as_deref().unwrap_or("line");
    let explicit = match label.to_ascii_lowercase().as_str() {
        "gbk" => Some(GBK),
        "gb18030" => Some(GB18030),
        "line" => None,
        _ => return Ok(None),
    };
    let mut head = [0; 4];
    file.rewind()?;
    file.read_exact(&mut head[..a.size.min(4) as usize])?;
    file.rewind()?;
    checkpoint()?;
    ensure!(
        !matches!(head, [0xff, 0xfe, 0, 0] | [0, 0, 0xfe, 0xff]),
        "UTF-32 text is unsupported"
    );
    let (enc, bom) = match Encoding::for_bom(&head) {
        Some(info) => {
            ensure!(
                explicit.is_none(),
                "Requested encoding conflicts with Unicode BOM"
            );
            info
        }
        None => match explicit {
            Some(enc) => (enc, 0),
            None => return Ok(None),
        },
    };
    ensure!(
        q.page.is_none() && q.slide.is_none() && q.sheet.is_none() && q.member.is_none(),
        "Expected plain text selectors"
    );
    let start = if q.offset == 0 { bom as u64 } else { q.offset };
    ensure!(
        start >= bom as u64 && start <= a.size,
        "Cursor outside text payload"
    );
    if enc == UTF_16LE || enc == UTF_16BE {
        ensure!(start.is_multiple_of(2), "Unaligned UTF-16 byte cursor")
    }
    let len = (a.size - start).min(CAP as u64) as usize;
    let mut raw = vec![0; len];
    file.seek(SeekFrom::Start(start))?;
    let mut decoder = enc.new_decoder_without_bom_handling();
    let mut text = String::with_capacity(
        decoder
            .max_utf8_buffer_length_without_replacement(len)
            .context("Text window overflow")?,
    );
    let mut read = 0;
    for chunk in raw.chunks_mut(32768) {
        checkpoint()?;
        file.read_exact(chunk)?;
        checkpoint()?;
        let last = start + (read + chunk.len()) as u64 == a.size;
        let (state, n) = decoder.decode_to_string_without_replacement(chunk, &mut text, last);
        ensure!(
            state == DecoderResult::InputEmpty && n == chunk.len(),
            "Malformed {} text or invalid byte cursor; resume using next",
            enc.name()
        );
        read += n;
    }
    ensure!(
        !text.contains('\0'),
        "Binary data or unsupported text encoding"
    );
    let mut items = vec![];
    let mut budget = 46000usize;
    let mut pos = 0;
    let mut byte = 0;
    while byte < WINDOW && pos < text.len() && items.len() < q.limit {
        checkpoint()?;
        let mut end = text.floor_char_boundary((pos + 4096).min(text.len()));
        if let Some(i) = text[pos..end].find('\n') {
            end = pos + i + 1
        }
        let fragment = &text[pos..end];
        let width = consumed(enc, &raw[byte..], fragment)?;
        let hit = if let Some(term) = &q.query {
            let probe = text.ceil_char_boundary((end + term.len()).min(text.len()));
            text[pos..probe]
                .find(term)
                .filter(|&i| i < fragment.len())
                .map(|i| &text[pos..end.max(pos + i + term.len())])
        } else {
            Some(fragment)
        };
        if let Some(snippet) = hit {
            let item = json!({"offset":start+byte as u64,"text":snippet});
            let cost = serde_json::to_vec(&item)?.len() + 1;
            if cost > budget {
                break;
            }
            budget -= cost;
            items.push(item);
        }
        pos = end;
        byte += width;
    }
    checkpoint()?;
    let cursor = start + byte as u64;
    ensure!(
        cursor == a.size || byte > 0,
        "Encoded text cursor did not advance"
    );
    Ok(Some(
        json!({"items":items,"next":(cursor<a.size).then_some(cursor),"encoding":enc.name()}),
    ))
}
