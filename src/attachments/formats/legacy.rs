//! Office 97–2003 binary formats. Never inspect arbitrary printable strings,
//! VBA, linked data or embedded OLE streams.
use super::*;
fn span(b: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    b.get(at..at.checked_add(len).context("Length overflow")?)
        .context("Invalid binary Office record bounds")
}
fn short(b: &[u8], i: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(span(b, i, 2)?.try_into()?))
}
fn long(b: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(span(b, i, 4)?.try_into()?))
}
fn wide(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len().is_multiple_of(2), "Odd Unicode length");
    Ok(String::from_utf16_lossy(
        &bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<_>>(),
    ))
}
type Storage = cfb::CompoundFile<Cursor<Vec<u8>>>;
fn stream(c: &mut Storage, name: &str) -> Result<Vec<u8>> {
    let r = c.open_stream(name)?;
    ensure!(r.len() <= PART as u64, "Excessive OLE stream");
    bounded(r, PART)
}
pub(super) fn read(f: &mut File, k: &str, o: &mut Out) -> Result<()> {
    let mut c = cfb::CompoundFile::open(Cursor::new(bounded(f, 16 * M)?))?;
    o.check()?;
    match k {
        "doc" => word(&mut c, o),
        "ppt" => {
            let data = stream(&mut c, "PowerPoint Document")?;
            if c.is_stream("Current User") {
                ppt_active(&data, &stream(&mut c, "Current User")?, o)
            } else {
                ppt(&data, false, o)
            }
        }
        _ => {
            let name = if c.is_stream("Workbook") {
                "Workbook"
            } else {
                "Book"
            };
            xls(&stream(&mut c, name)?, o)
        }
    }
}
fn word(c: &mut Storage, o: &mut Out) -> Result<()> {
    let doc = stream(c, "WordDocument")?;
    ensure!(
        short(&doc, 0)? == 0xa5ec && short(&doc, 2)? >= 0xc1,
        "Expected Word 97+ FIB"
    );
    let flags = short(&doc, 10)?;
    ensure!(flags & 0x8100 == 0, "Encrypted DOC unsupported");
    let table = stream(c, if flags & 512 != 0 { "1Table" } else { "0Table" })?;
    let count = long(&doc, 76)? as usize;
    let mut clx = span(&table, long(&doc, 418)? as usize, long(&doc, 422)? as usize)?;
    while clx.first() == Some(&1) {
        o.check()?;
        clx = clx
            .get(3 + short(clx, 1)? as usize..)
            .context("Invalid DOC property record")?
    }
    ensure!(clx.first() == Some(&2), "Missing DOC piece table");
    let len = long(clx, 1)? as usize;
    let data = span(clx, 5, len)?;
    ensure!(
        len % 12 == 4 && len / 12 <= 100000 && long(data, 0)? == 0 && count <= PART,
        "Invalid DOC piece map"
    );
    let pieces = len / 12;
    let mut text = String::new();
    let mut end = 0;
    for i in 0..pieces {
        if end == count {
            break;
        }
        o.check()?;
        let next = (long(data, 4 * i + 4)? as usize).min(count);
        let n = next.checked_sub(end).context("Unordered DOC pieces")?;
        let fc = long(data, (pieces + 1) * 4 + 8 * i + 2)?;
        let start = (fc & 0x3fff_ffff) as usize;
        if fc & 0x4000_0000 != 0 {
            text.push_str(
                &encoding_rs::WINDOWS_1252
                    .decode(span(&doc, start / 2, n)?)
                    .0,
            )
        } else {
            text.push_str(&wide(span(&doc, start, n * 2)?)?)
        }
        end = next;
        ensure!(text.len() <= PART, "Excessive DOC text")
    }
    ensure!(end == count, "Incomplete DOC piece map");
    for (i, p) in text.split_terminator(['\r', '\u{7}']).enumerate() {
        o.emit(
            json!({"paragraph":i+1}),
            &p.replace(['\u{b}', '\u{c}'], "\n"),
        )?
    }
    Ok(())
}
// Follow CurrentUserAtom -> UserEditAtom -> PersistDirectoryAtom, newest
// edit first. A raw scan of a fast-saved file could expose deleted slides.
fn ppt_record(data: &[u8], at: usize) -> Result<(u16, u16, &[u8])> {
    let h = span(data, at, 8)?;
    Ok((
        short(h, 0)?,
        short(h, 2)?,
        span(data, at + 8, long(h, 4)? as usize)?,
    ))
}
fn ppt_active(bytes: &[u8], current: &[u8], o: &mut Out) -> Result<()> {
    let (_, ty, user) = ppt_record(current, 0)?;
    ensure!(
        ty == 4086 && long(user, 4)? == 0xe391c05f,
        "Invalid Current User or encrypted PPT"
    );
    let mut pos = long(user, 8)? as usize;
    let mut index = std::collections::HashMap::new();
    let mut doc_id = None;
    for _ in 0..256 {
        o.check()?;
        let (_, ty, edit) = ppt_record(bytes, pos)?;
        ensure!(ty == 4085, "Missing PPT edit record");
        doc_id.get_or_insert(long(edit, 16)?);
        let (_, ty, mut dir) = ppt_record(bytes, long(edit, 12)? as usize)?;
        ensure!(matches!(ty, 6001 | 6002), "Invalid PPT persist directory");
        o.charge(dir.len())?;
        while !dir.is_empty() {
            o.check()?;
            let entry = long(dir, 0)?;
            dir = &dir[4..];
            let start = entry & 0xfffff;
            let count = entry >> 20;
            for i in 0..count {
                ensure!(index.len() < 100000, "Excessive PPT index");
                index.entry(start + i).or_insert(long(dir, 0)? as usize);
                dir = &dir[4..]
            }
        }
        let prev = long(edit, 8)? as usize;
        if prev == 0 {
            pos = 0;
            break;
        }
        ensure!(prev < pos, "Cyclic PPT edit list");
        pos = prev;
    }
    ensure!(pos == 0, "Excessive PPT edit history");
    let lookup =
        |id: &u32| -> Result<usize> { index.get(id).copied().context("Missing PPT object") };
    let (_, ty, mut doc) = ppt_record(bytes, lookup(&doc_id.context("Missing PPT document ID")?)?)?;
    ensure!(ty == 1000, "Missing PPT Document");
    let mut ordered = Vec::new();
    let mut slides = Vec::new();
    while !doc.is_empty() {
        o.check()?;
        let (flags, kind, data) = ppt_record(doc, 0)?;
        if kind == 4080 && flags >> 4 == 0 {
            ordered.extend_from_slice(&doc[..8 + data.len()]);
            let mut list = data;
            while !list.is_empty() {
                o.check()?;
                let (_, tag, atom) = ppt_record(list, 0)?;
                if tag == 1011 {
                    ensure!(slides.len() < COUNT, "Excessive PPT slides");
                    slides.push(long(atom, 0)?)
                }
                list = &list[8 + atom.len()..]
            }
        }
        doc = &doc[8 + data.len()..]
    }
    for id in slides {
        o.check()?;
        let start = lookup(&id)?;
        let (_, ty, slide) = ppt_record(bytes, start)?;
        ensure!(
            ty == 1006 && ordered.len() + 8 + slide.len() <= PART,
            "Invalid or excessive PPT slide data"
        );
        ordered.extend_from_slice(&bytes[start..start + 8 + slide.len()])
    }
    ppt(&ordered, true, o)
}

fn ppt(bytes: &[u8], active: bool, o: &mut Out) -> Result<()> {
    // SlideListWithText (instance 0) contains outline text; records nested
    // directly in Slide containers hold additional text boxes.
    let mut pages = vec![];
    let mut outline = vec![];
    let mut stack = vec![(bytes, None::<usize>, false)];
    let mut records = 0;
    while let Some((mut rest, mut slide, list)) = stack.pop() {
        while !rest.is_empty() {
            records += 1;
            ensure!(
                records <= 200000 && stack.len() < 64,
                "Excessive PPT records or nesting"
            );
            if records % 256 == 0 {
                o.check()?
            }
            let flags = short(rest, 0)?;
            let ty = short(rest, 2)?;
            let size = long(rest, 4)? as usize;
            let data = span(rest, 8, size)?;
            rest = &rest[8 + size..];
            if flags & 15 == 15 {
                stack.push((rest, slide, list));
                let mut next = slide;
                if ty == 1006 {
                    ensure!(pages.len() < COUNT, "Too many PPT slides");
                    next = Some(pages.len());
                    pages.push(String::new())
                }
                let next_list = ty == 4080 && flags >> 4 == 0;
                stack.push((data, next, next_list));
                break;
            }
            if list && ty == 1011 {
                ensure!(outline.len() < COUNT, "Too many PPT outlines");
                slide = Some(outline.len());
                outline.push(String::new())
            }
            if matches!(ty, 4000 | 4008)
                && let Some(index) = slide
            {
                let s = if list {
                    &mut outline[index]
                } else {
                    &mut pages[index]
                };
                if ty == 4000 {
                    s.push_str(&wide(data)?)
                } else {
                    s.extend(data.iter().copied().map(char::from))
                }
                s.push('\n')
            }
        }
    }
    let n = pages.len().max(outline.len());
    ensure!(n > 0, "No supported PPT slides");
    pages.resize(n, String::new());
    outline.resize(n, String::new());
    for (i, (a, b)) in outline.into_iter().zip(pages).enumerate() {
        let slide = i as u32 + 1;
        if o.q.slide.is_none_or(|s| s == slide) {
            o.emit(
                json!({"slide":slide,"order":if active{"presentation"}else{"record"}}),
                format!("{a}{b}").trim(),
            )?
        }
    }
    ensure!(o.pos > 0, "Slide not found");
    Ok(())
}
// BIFF8 SST continuation records carry an extra encoding byte only when
// splitting a character run, not when splitting rich-text metadata.
struct Pieces<'a> {
    rest: &'a [u8],
    more: std::vec::IntoIter<&'a [u8]>,
}
impl Pieces<'_> {
    fn advance(&mut self) -> Result<()> {
        while self.rest.is_empty() {
            self.rest = self.more.next().context("Truncated XLS string")?
        }
        Ok(())
    }
    fn byte(&mut self) -> Result<u8> {
        self.advance()?;
        let x = self.rest[0];
        self.rest = &self.rest[1..];
        Ok(x)
    }
    fn word(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }
    fn string(&mut self, short_len: bool) -> Result<String> {
        let n = if short_len {
            self.byte()? as usize
        } else {
            self.word()? as usize
        };
        let flags = self.byte()?;
        let mut unicode = flags & 1 != 0;
        let runs = if flags & 8 != 0 {
            4 * self.word()? as usize
        } else {
            0
        };
        let ext = if flags & 4 != 0 {
            self.word()? as usize + 65536 * self.word()? as usize
        } else {
            0
        };
        ensure!(ext <= PART, "Excessive XLS string extensions");
        let mut units = Vec::new();
        for _ in 0..n {
            if self.rest.is_empty() {
                unicode = self.byte()? & 1 != 0
            }
            units.push(if unicode {
                self.word()?
            } else {
                self.byte()? as u16
            })
        }
        for i in 0..runs + ext {
            if i % 4096 == 0 {
                checkpoint()?;
            }
            self.byte()?;
        }
        Ok(String::from_utf16_lossy(&units))
    }
}
fn rk(v: u32) -> f64 {
    let n = if v & 2 != 0 {
        ((v as i32) >> 2) as f64
    } else {
        f64::from_bits(((v & !3) as u64) << 32)
    };
    if v & 1 != 0 { n / 100. } else { n }
}
fn xls(b: &[u8], o: &mut Out) -> Result<()> {
    let grid = office::Grid::new(o.q)?;
    ensure!(
        short(b, 0)? == 0x0809 && short(b, 4)? == 0x0600,
        "Expected BIFF8 workbook"
    );
    let mut records = Vec::new();
    let mut i = 0;
    while i + 4 <= b.len() {
        o.check()?;
        let ty = short(b, i)?;
        let len = short(b, i + 2)? as usize;
        if ty == 0 && len == 0 {
            break;
        }
        ensure!(records.len() < 300000, "Too many BIFF records");
        records.push((i, ty, span(b, i + 4, len)?));
        i += 4 + len
    }
    let mut sheets = std::collections::HashMap::new();
    let mut strings = vec![];
    let mut active = None;
    let mut found = false;
    for (idx, &(offset, ty, d)) in records.iter().enumerate() {
        if idx % 256 == 0 {
            o.check()?
        }
        let read_string = |start: usize| -> Result<Pieces<'_>> {
            let more = records[idx + 1..]
                .iter()
                .take_while(|(_, t, _)| *t == 0x003c)
                .map(|r| r.2)
                .collect::<Vec<_>>()
                .into_iter();
            Ok(Pieces {
                rest: d.get(start..).context("Truncated BIFF data")?,
                more,
            })
        };
        match ty {
            0x002f => bail!("Encrypted XLS unsupported"),
            0x0085 => {
                if *d.get(5).context("Invalid BoundSheet")? == 0 {
                    let name = read_string(6)?.string(true)?;
                    ensure!(
                        sheets.len() < COUNT && sheets.insert(long(d, 0)? as usize, name).is_none(),
                        "Invalid worksheet table"
                    )
                }
            }
            0x00fc => {
                let count = long(d, 4)?;
                ensure!(count <= 250000, "Excessive XLS shared strings");
                let mut p = read_string(8)?;
                for j in 0..count {
                    if j % 256 == 0 {
                        o.check()?;
                    }
                    strings.push(p.string(false)?)
                }
            }
            0x0809 => {
                active = sheets
                    .get(&offset)
                    .cloned()
                    .filter(|s| o.q.sheet.as_ref().is_none_or(|q| s == q));
                found |= active.is_some();
                if o.q.unit.as_deref() == Some("sheets")
                    && let Some(name) = active.take()
                {
                    o.emit(json!({"sheet":name}), &name)?
                }
            }
            0x000a => active = None,
            0x00fd | 0x0204 | 0x0203 | 0x027e | 0x00bd | 0x0205 | 0x0006 if active.is_some() => {
                let sheet = active.as_deref().context("Missing sheet")?;
                let row = short(d, 0)? as u32 + 1;
                let col = short(d, 2)? as u32 + 1;
                if ty == 0x00bd {
                    ensure!(
                        d.len() >= 12 && (d.len() - 6).is_multiple_of(6),
                        "Invalid XLS multiple RK"
                    );
                    for j in 0..(d.len() - 6) / 6 {
                        grid.cell(
                            o,
                            sheet,
                            row,
                            col + j as u32,
                            &rk(long(d, 6 + j * 6)?).to_string(),
                        )?
                    }
                    continue;
                }
                let value = match ty {
                    0x00fd => {
                        grid.cell(
                            o,
                            sheet,
                            row,
                            col,
                            strings
                                .get(long(d, 6)? as usize)
                                .context("Invalid XLS string index")?,
                        )?;
                        continue;
                    }
                    0x0204 => read_string(6)?.string(false)?,
                    0x027e => rk(long(d, 6)?).to_string(),
                    0x0205 => {
                        let v = span(d, 6, 2)?;
                        if v[1] == 0 {
                            (v[0] != 0).to_string()
                        } else {
                            format!("#ERROR({})", v[0])
                        }
                    }
                    0x0006 if short(d, 12)? == 0xffff => continue,
                    _ => f64::from_le_bytes(span(d, 6, 8)?.try_into()?).to_string(),
                };
                grid.cell(o, sheet, row, col, &value)?
            }
            _ => {}
        }
    }
    ensure!(found, "BIFF worksheet not found");
    Ok(())
}
