//! Handle-only, read-only decoders. Offsets count chunks in the selected scope
//! before literal filtering. No decoder receives the source path.
use super::{Attachment, Query, checkpoint};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Read, Seek},
    time::Instant,
};
mod archive;
mod encoded;
pub(super) fn encoded_text(file: &mut File, a: &Attachment, q: &Query) -> Result<Option<Value>> {
    encoded::encoded_text(file, a, q)
}
mod legacy;
mod markup;
mod office;
#[cfg(test)]
mod tests;
const M: usize = 1024 * 1024;
const PART: usize = 12 * M;
const TOTAL: usize = 32 * M;
const COUNT: usize = 8192;

// A seek is not a refund. Limit decoder reads even on sparse files and
// archives whose indexes repeatedly point at the same compressed stream.
struct Source<'a> {
    file: &'a mut File,
    start: Instant,
    remaining: usize,
    operations: usize,
}
impl<'a> Source<'a> {
    fn new(file: &'a mut File, start: Instant) -> Self {
        Self {
            file,
            start,
            remaining: TOTAL + 8 * M,
            operations: 250_000,
        }
    }
    fn check(&mut self) -> std::io::Result<()> {
        checkpoint()?;
        if self.start.elapsed().as_secs() >= 10 || self.operations == 0 || self.remaining == 0 {
            return Err(std::io::Error::other("Attachment I/O budget exceeded"));
        }
        self.operations -= 1;
        Ok(())
    }
}
impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.check()?;
        let n = self.remaining.min(buf.len());
        let used = self.file.read(&mut buf[..n])?;
        checkpoint()?;
        self.remaining -= used;
        Ok(used)
    }
}
impl Seek for Source<'_> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.check()?;
        let n = self.file.seek(pos)?;
        checkpoint()?;
        Ok(n)
    }
}
fn bounded(r: impl Read, cap: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut r = r.take(cap as u64 + 1);
    let mut chunk = vec![0; 32768];
    loop {
        checkpoint()?;
        let n = r.read(&mut chunk)?;
        checkpoint()?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    ensure!(
        bytes.len() <= cap,
        "Attachment decoding byte budget exceeded ({cap})"
    );
    Ok(bytes)
}
fn expanded(size: u64) -> usize {
    size.saturating_mul(200)
        .saturating_add(65536)
        .min(TOTAL as u64) as usize
}
#[derive(Debug)]
struct Full;
impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("response full")
    }
}
impl std::error::Error for Full {}
struct Out<'a> {
    q: &'a Query,
    start: Instant,
    pos: u64,
    work: usize,
    bytes: usize,
    items: Vec<Value>,
}
impl Out<'_> {
    fn check(&self) -> Result<()> {
        checkpoint()?;
        ensure!(
            self.start.elapsed().as_secs() < 10,
            "Attachment decoding time budget exceeded"
        );
        Ok(())
    }
    fn charge(&mut self, n: usize) -> Result<()> {
        self.check()?;
        self.work += n;
        ensure!(self.work <= TOTAL, "Extracted text budget exceeded");
        Ok(())
    }
    fn emit(&mut self, meta: Value, mut text: &str) -> Result<()> {
        self.charge(text.len() + 32)?;
        let mut part = 0;
        loop {
            self.check()?;
            let n = text.floor_char_boundary(text.len().min(4096));
            if self.pos >= self.q.offset {
                if self.items.len() >= self.q.limit || self.pos - self.q.offset >= 50000 {
                    return Err(Full.into());
                }
                // Include the tail of a literal that starts just before the split.
                let mut end = n;
                let hit = if let Some(term) = &self.q.query {
                    let probe = text.floor_char_boundary((n + term.len()).min(text.len()));
                    text[..probe].find(term).is_some_and(|i| {
                        end = end.max(i + term.len());
                        i < n
                    })
                } else {
                    true
                };
                if hit {
                    let mut item = meta.clone();
                    item["text"] = json!(&text[..end]);
                    item["offset"] = json!(self.pos);
                    if part > 0 {
                        item["part"] = json!(part)
                    }
                    let len = serde_json::to_vec(&item)?.len() + 1;
                    ensure!(len < 47000, "Attachment entry metadata too large");
                    if self.bytes + len > 47000 {
                        return Err(Full.into());
                    }
                    self.bytes += len;
                    self.items.push(item);
                }
            }
            self.pos += 1;
            part += 1;
            text = &text[n..];
            if text.is_empty() {
                return Ok(());
            }
        }
    }
    fn lines(&mut self, meta: Value, text: &str) -> Result<()> {
        for (i, line) in text.lines().enumerate() {
            let mut info = meta.clone();
            info["line"] = json!(i + 1);
            self.emit(info, line)?
        }
        Ok(())
    }
}
pub(super) fn read(file: &mut File, a: &Attachment, q: &Query) -> Result<Value> {
    run(file, &a.kind, q)
}
fn run(file: &mut File, kind: &str, q: &Query) -> Result<Value> {
    checkpoint()?;
    file.rewind()?;
    let mut out = Out {
        q,
        start: Instant::now(),
        pos: 0,
        work: 0,
        bytes: 0,
        items: vec![],
    };
    // Opaque library calls cannot be preempted. Recheck even on a library
    // error so a cancellation wrapped by a decoder retains its I/O kind.
    let decoded = decode(file, kind, &mut out);
    checkpoint()?;
    let next = match decoded {
        Ok(()) => None,
        Err(e) if e.is::<Full>() => Some(out.pos),
        Err(e) => {
            let reason = format!("{e:#}");
            bail!(
                "{kind} read failed: {}",
                &reason[..reason.floor_char_boundary(reason.len().min(512))]
            )
        }
    };
    out.check()?;
    let mut result = json!({"items":out.items,"next":next});
    match kind {
        "xlsx" | "xls" | "ods" => {
            result["hint"] = json!(
                "unit=sheets lists sheets; sheet selects a name and unit=A1:C20 selects cells"
            )
        }
        "tar" | "zip" | "7z" | "gz" | "tgz" if q.member.is_none() => {
            result["hint"] = json!("Set member to the exact name of a UTF-8 text file")
        }
        _ => {}
    }
    Ok(result)
}
fn decode(f: &mut File, k: &str, o: &mut Out) -> Result<()> {
    let q = o.q;
    let unit = q.unit.as_deref().unwrap_or("");
    let grid = matches!(k, "xlsx" | "xls" | "ods");
    ensure!(
        (q.page.is_none() || k == "pdf")
            && (q.slide.is_none() || matches!(k, "ppt" | "pptx" | "odp"))
            && (q.sheet.is_none() || grid)
            && (q.member.is_none() || matches!(k, "zip" | "tar" | "tgz" | "gz" | "7z")),
        "Selector incompatible with {k}"
    );
    let units: &[&str] = match k {
        "pdf" => &["page"],
        "ppt" | "pptx" | "odp" => &["slide"],
        "docx" | "doc" | "odt" => &["paragraph", "line"],
        "zip" | "tar" | "tgz" | "gz" | "7z" => &["member", "line"],
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" => &["image", "pixels"],
        _ => &["line"],
    };
    ensure!(
        grid || unit.is_empty() || units.contains(&unit),
        "Invalid {k} unit; expected {units:?}"
    );
    match k {
        "pdf" => pdf(f, o),
        "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" | "zip" => archive::zip(f, k, o),
        "7z" => archive::seven(f, o),
        "tar" | "tgz" | "gz" => archive::tar(f, k, o),
        "doc" | "xls" | "ppt" => legacy::read(f, k, o),
        "rtf" | "html" | "htm" | "svg" | "eml" => {
            markup::read(&bounded(f, if k == "eml" { M } else { 4 * M })?, k, o)
        }
        _ => picture(f, k, o),
    }
}
fn pdf(f: &mut File, o: &mut Out) -> Result<()> {
    let data = bounded(f, 16 * M)?;
    ensure!(data.starts_with(b"%PDF-"), "Invalid PDF signature");
    let limit = expanded(data.len() as u64).min(4 * M);
    o.check()?;
    let doc = lopdf::Document::load_mem_with_options(
        &data,
        lopdf::LoadOptions::with_max_decompressed_size(limit),
    )?;
    o.check()?;
    ensure!(!doc.is_encrypted(), "Encrypted PDF unsupported");
    let count = doc.page_iter().take(COUNT + 1).count();
    ensure!(
        (1..=COUNT).contains(&count),
        "Missing or excessive PDF pages"
    );
    let mut budget = TOTAL;
    for page in 1..=count as u32 {
        if o.q.page.is_some_and(|p| p != page) {
            continue;
        }
        o.check()?;
        let text = doc
            .extract_text_with_limit(&[page], limit.min(budget))
            .context("Cannot decode PDF page text")?;
        o.check()?;
        budget = budget
            .checked_sub(text.len())
            .context("PDF text budget exceeded")?;
        let text = text.trim();
        o.emit(json!({"page":page,"has_text":!text.is_empty()}), text)?;
    }
    ensure!(o.pos > 0, "PDF page not found");
    Ok(())
}
fn picture(f: &mut File, k: &str, o: &mut Out) -> Result<()> {
    use image::{GenericImageView, ImageFormat, ImageReader, Limits};
    let mut reader =
        ImageReader::new(std::io::BufReader::new(Source::new(f, o.start))).with_guessed_format()?;
    ensure!(
        reader.format().is_some() && reader.format() == ImageFormat::from_extension(k),
        "Invalid image signature"
    );
    let mut limits = Limits::default();
    limits.max_alloc = Some(64 * M as u64);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    o.check()?;
    let decoder = reader.into_decoder()?;
    o.check()?;
    use image::ImageDecoder;
    let (w, h) = decoder.dimensions();
    ensure!(w > 0 && h > 0, "Empty image");
    let pixels = o.q.unit.as_deref() == Some("pixels");
    if !pixels {
        return o.emit(
            json!({"width":w,"height":h,"unit_hint":"pixels returns sampled RGB rows; no OCR"}),
            &format!("{k} {w}x{h}"),
        );
    }
    ensure!(
        decoder.total_bytes() <= 64 * M as u64,
        "Image pixel budget exceeded"
    );
    o.check()?;
    let img = image::DynamicImage::from_decoder(decoder)?;
    o.check()?;
    for row in 0..h.min(48) {
        let y = row * h / h.min(48);
        let mut s = String::new();
        for col in 0..w.min(48) {
            use std::fmt::Write;
            let [r, g, b, _] = img.get_pixel(col * w / w.min(48), y).0;
            write!(s, "#{r:02x}{g:02x}{b:02x} ")?
        }
        o.emit(json!({"width":w,"height":h,"y":y}), s.trim())?
    }
    Ok(())
}
