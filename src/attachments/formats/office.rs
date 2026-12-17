use super::*;
use archive::Package;
use std::collections::HashMap;

pub(super) enum Node<'a> {
    Open(&'a str, Attrs),
    Close(&'a str),
    Text(&'a str),
}
use Node::*;
pub(super) struct Attrs(Vec<(String, String)>);
impl Attrs {
    fn get(&self, key: &str) -> &str {
        self.0.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v)
    }
}
pub(super) fn xml(
    data: &[u8],
    roots: &[&str],
    o: &mut Out,
    mut visit: impl FnMut(Node, &mut Out) -> Result<()>,
) -> Result<()> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_reader(data);
    r.config_mut().expand_empty_elements = true;
    let (mut depth, mut root) = (0usize, false);
    for step in 0..=1_000_000 {
        if step % 256 == 0 {
            o.check()?
        }
        match r.read_event()? {
            Event::Start(e) => {
                let tag = e.local_name();
                let name = std::str::from_utf8(tag.as_ref())?;
                if depth == 0 {
                    ensure!(
                        !root && roots.contains(&name),
                        "Unexpected XML document element"
                    );
                    root = true
                }
                depth += 1;
                ensure!(
                    depth <= 96 && name.len() <= 256 && e.len() <= 65536,
                    "Excessive XML nesting or tag length"
                );
                let mut attrs = vec![];
                for a in e.attributes() {
                    let a = a?;
                    ensure!(attrs.len() < 128, "Too many XML attributes");
                    attrs.push((
                        std::str::from_utf8(a.key.local_name().as_ref())?.to_owned(),
                        quick_xml::escape::unescape(std::str::from_utf8(&a.value)?)?.into_owned(),
                    ))
                }
                visit(Open(name, Attrs(attrs)), o)?
            }
            Event::End(e) => {
                depth = depth.checked_sub(1).context("Unexpected XML end tag")?;
                visit(Close(std::str::from_utf8(e.local_name().as_ref())?), o)?
            }
            Event::Text(t) => {
                let s = t.decode()?;
                ensure!(depth > 0 || s.trim().is_empty(), "Text outside XML root");
                visit(Text(&s), o)?
            }
            Event::CData(t) => visit(Text(&t.decode()?), o)?,
            Event::GeneralRef(t) => {
                let s = quick_xml::escape::unescape(&format!("&{};", t.decode()?))?.into_owned();
                visit(Text(&s), o)?
            }
            Event::DocType(_) => bail!("XML DTDs and external entities forbidden"),
            Event::Eof => {
                ensure!(root && depth == 0, "Missing or truncated XML root");
                return Ok(());
            }
            _ => {}
        }
    }
    bail!("Excessive XML event count")
}
fn coord(s: &str) -> Result<(u32, u32)> {
    let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    ensure!((1..=3).contains(&n), "Expected A1 cell or A1:C20 range");
    let col = s[..n]
        .bytes()
        .fold(0u32, |v, c| v * 26 + (c.to_ascii_uppercase() - 64) as u32);
    let row = s[n..].parse()?;
    ensure!(
        (1..=1048576).contains(&row) && col <= 16384,
        "Invalid cell address"
    );
    Ok((row, col))
}
pub(super) struct Grid {
    first: (u32, u32),
    last: (u32, u32),
}
impl Grid {
    pub(super) fn new(q: &Query) -> Result<Self> {
        let u = q.unit.as_deref().unwrap_or("");
        if matches!(u, "" | "cell" | "sheet" | "sheets" | "row") {
            return Ok(Self {
                first: (1, 1),
                last: (1048576, 16384),
            });
        }
        let (a, b) = u.split_once(':').unwrap_or((u, u));
        let (first, last) = (coord(a)?, coord(b)?);
        ensure!(
            first.0 <= last.0 && first.1 <= last.1,
            "Inverted cell range"
        );
        Ok(Self { first, last })
    }
    pub(super) fn cell(
        &self,
        o: &mut Out,
        sheet: &str,
        row: u32,
        col: u32,
        text: &str,
    ) -> Result<()> {
        ensure!(
            sheet.len() <= 512 && row > 0 && col > 0,
            "Invalid worksheet or coordinate"
        );
        if row < self.first.0
            || row > self.last.0
            || col < self.first.1
            || col > self.last.1
            || o.q.sheet.as_deref().is_some_and(|s| s != sheet)
        {
            return Ok(());
        }
        let mut addr = row.to_string();
        let mut c = col;
        while c > 0 {
            c -= 1;
            addr.insert(0, (65 + c % 26) as u8 as char);
            c /= 26
        }
        o.emit(
            json!({"sheet":sheet,"cell":addr,"row":row,"column":col}),
            text,
        )
    }
}
fn relations(
    p: &mut Package,
    dir: &str,
    base: &str,
    o: &mut Out,
) -> Result<HashMap<String, String>> {
    let mut map = HashMap::new();
    let path = format!("{dir}/_rels/{base}.xml.rels");
    if p.has(&path) {
        xml(&p.get(&path)?, &["Relationships"], o, |e, _| {
            if let Open("Relationship", a) = e
                && a.get("TargetMode") != "External"
            {
                ensure!(map.len() < COUNT, "Excessive relationships");
                let t = a.get("Target");
                let path = if let Some(stripped) = t.strip_prefix('/') {
                    stripped.to_string()
                } else {
                    format!("{dir}/{t}")
                };
                ensure!(
                    path.len() <= 1024 && map.insert(a.get("Id").into(), path).is_none(),
                    "Invalid relationship"
                )
            };
            Ok(())
        })?
    }
    Ok(map)
}
fn workbook(p: &mut Package, o: &mut Out) -> Result<()> {
    let grid = Grid::new(o.q)?;
    let map = relations(p, "xl", "workbook", o)?;
    let mut sheets = vec![];
    xml(&p.get("xl/workbook.xml")?, &["workbook"], o, |e, _| {
        if let Open("sheet", a) = e {
            let name = a.get("name");
            ensure!(
                !name.is_empty() && name.len() <= 512 && sheets.len() < COUNT,
                "Invalid worksheet list"
            );
            let target = map
                .get(a.get("id"))
                .cloned()
                .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", sheets.len() + 1));
            sheets.push((name.to_owned(), target))
        }
        Ok(())
    })?;
    if o.q.unit.as_deref() == Some("sheets") {
        for (name, _) in sheets {
            o.check()?;
            if o.q.sheet.as_deref().is_none_or(|s| s == name) {
                o.emit(json!({"sheet":name}), &name)?
            }
        }
        ensure!(o.pos > 0, "Worksheet not found");
        return Ok(());
    }
    let mut strings = vec![];
    if p.has("xl/sharedStrings.xml") {
        let mut s = String::new();
        let mut t = false;
        xml(&p.get("xl/sharedStrings.xml")?, &["sst"], o, |e, _| {
            match e {
                Open("t", _) => t = true,
                Close("t") => t = false,
                Text(v) if t => s.push_str(v),
                Close("si") => {
                    ensure!(strings.len() < 250000, "Excessive shared strings");
                    strings.push(std::mem::take(&mut s))
                }
                _ => {}
            }
            Ok(())
        })?
    }
    let mut found = false;
    for (sheet, path) in sheets {
        o.check()?;
        if o.q.sheet.as_ref().is_some_and(|s| s != &sheet) {
            continue;
        }
        found = true;
        let (mut row, mut col) = (0u32, 0u32);
        let mut value = String::new();
        let mut kind = String::new();
        let mut formula = String::new();
        let mut in_formula = false;
        let mut capture = false;
        xml(&p.get(&path)?, &["worksheet"], o, |e, o| {
            match e {
                Open("row", a) => {
                    col = 0;
                    row = if a.get("r").is_empty() {
                        row.checked_add(1).context("Row overflow")?
                    } else {
                        a.get("r").parse()?
                    }
                }
                Open("c", a) => {
                    kind = a.get("t").to_owned();
                    value.clear();
                    formula.clear();
                    if a.get("r").is_empty() {
                        col += 1
                    } else {
                        (row, col) = coord(a.get("r"))?
                    }
                }
                Open("f", _) => in_formula = true,
                Close("f") => in_formula = false,
                Text(v) if in_formula => formula.push_str(v),
                Close("c") if value.is_empty() && !formula.is_empty() => {
                    grid.cell(o, &sheet, row, col, &format!("={formula}"))?
                }
                Open("v" | "t", _) => capture = true,
                Close("v" | "t") => capture = false,
                Text(v) if capture => value.push_str(v),
                Close("c") if !value.is_empty() => {
                    let s = if kind == "s" {
                        strings
                            .get(value.trim().parse::<usize>()?)
                            .context("Invalid shared string index")?
                    } else {
                        &value
                    };
                    grid.cell(o, &sheet, row, col, s)?
                }
                _ => {}
            }
            Ok(())
        })?
    }
    ensure!(found, "Worksheet not found");
    Ok(())
}
fn document(data: &[u8], o: &mut Out) -> Result<()> {
    let (mut paragraph, mut table, mut row, mut column) = (0, 0, 0, 0);
    let (mut in_table, mut in_text) = (false, false);
    let mut s = String::new();
    xml(data, &["document"], o, |e, o| {
        match e {
            Open("tbl", _) => {
                in_table = true;
                table += 1;
                row = 0
            }
            Close("tbl") => in_table = false,
            Open("tr", _) => {
                row += 1;
                column = 0
            }
            Open("tc", _) => column += 1,
            Open("p", _) => {
                paragraph += 1;
                s.clear()
            }
            Open("t", _) => in_text = true,
            Close("t") => in_text = false,
            Text(t) if in_text => s.push_str(t),
            Open("tab", _) => s.push('\t'),
            Open("br" | "cr", _) => s.push('\n'),
            Close("p") => {
                let mut meta = json!({"paragraph":paragraph});
                if in_table {
                    meta = json!({"paragraph":paragraph,"table":table,"row":row,"column":column})
                }
                o.emit(meta, &s)?
            }
            _ => {}
        }
        Ok(())
    })
}
fn presentation(p: &mut Package, o: &mut Out) -> Result<()> {
    let mut slides = Vec::new();
    if p.has("ppt/presentation.xml") {
        let map = relations(p, "ppt", "presentation", o)?;
        xml(
            &p.get("ppt/presentation.xml")?,
            &["presentation"],
            o,
            |e, _| {
                if let Open("sldId", a) = e {
                    ensure!(slides.len() < COUNT, "Excessive slides");
                    if let Some(target) =
                        a.0.iter()
                            .rev()
                            .filter(|(k, _)| k == "id")
                            .find_map(|(_, id)| map.get(id))
                    {
                        slides.push(target.clone())
                    } else {
                        ensure!(map.is_empty(), "Unresolved slide reference")
                    }
                }
                Ok(())
            },
        )?
    }
    if slides.is_empty() {
        let mut paths: Vec<_> = p
            .names
            .iter()
            .filter_map(|n| {
                Some((
                    n.strip_prefix("ppt/slides/slide")?
                        .strip_suffix(".xml")?
                        .parse::<u32>()
                        .ok()?,
                    n.clone(),
                ))
            })
            .collect();
        paths.sort();
        slides = paths.into_iter().map(|(_, s)| s).collect()
    }
    for (i, path) in slides.iter().enumerate() {
        o.check()?;
        let number = i as u32 + 1;
        if o.q.slide.is_some_and(|s| s != number) {
            continue;
        }
        let mut t = false;
        let mut s = String::new();
        xml(&p.get(path)?, &["sld"], o, |e, _| {
            match e {
                Open("t", _) => t = true,
                Close("t") => t = false,
                Text(v) if t => s.push_str(v),
                Close("p" | "br") => s.push('\n'),
                _ => {}
            }
            Ok(())
        })?;
        o.emit(json!({"slide":number}), s.trim())?
    }
    ensure!(o.pos > 0, "Slide not found");
    Ok(())
}
fn repeat(a: &Attrs, attr: &str) -> Result<u32> {
    let n = match a.get(attr) {
        "" => 1,
        s => s.parse()?,
    };
    ensure!((1..=1048576).contains(&n), "Invalid repetition");
    Ok(n)
}
fn odf(data: &[u8], k: &str, o: &mut Out) -> Result<()> {
    let mut body = false;
    let mut found = false;
    let mut sheet = String::new();
    let grid = if k == "ods" {
        Some(Grid::new(o.q)?)
    } else {
        None
    };
    let (mut para, mut slide, mut row, mut col, mut rows, mut cols) = (0, 0, 0u32, 0u32, 1, 1);
    let mut s = String::new();
    let mut val = String::new();
    let mut inside = false;
    let mut steps = 0usize;
    xml(data, &["document-content", "document"], o, |e, o| {
        match e {
            Open("text", _) if k == "odt" => body = true,
            Open("presentation", _) if k == "odp" => body = true,
            Open("spreadsheet", _) if k == "ods" => body = true,
            _ if !body => {}
            Open("page", _) if k == "odp" => {
                o.check()?;
                slide += 1;
                s.clear()
            }
            Close("page") if k == "odp" && o.q.slide.is_none_or(|v| v == slide) => {
                found = true;
                o.emit(json!({"slide":slide}), s.trim())?
            }
            Open("table", a) if k == "ods" => {
                o.check()?;
                row = 1;
                sheet = a.get("name").to_owned();
                ensure!(sheet.len() <= 512, "Invalid sheet name");
                if o.q.sheet.as_deref().is_none_or(|v| v == sheet) {
                    found = true;
                    if o.q.unit.as_deref() == Some("sheets") {
                        o.emit(json!({"sheet":sheet}), &sheet)?
                    }
                }
            }
            _ if k == "ods" && o.q.unit.as_deref() == Some("sheets") => {}
            Open("table-row", a) => {
                col = 1;
                rows = repeat(&a, "number-rows-repeated")?
            }
            Close("table-row") => row = row.checked_add(rows).context("Row overflow")?,
            Open("table-cell" | "covered-table-cell", a) => {
                cols = repeat(&a, "number-columns-repeated")?;
                if k == "ods" {
                    s.clear();
                    val = a.get("value").into()
                }
            }
            Close("table-cell" | "covered-table-cell") if k == "ods" => {
                let end = col.checked_add(cols).context("Column overflow")?;
                let text = if s.is_empty() {
                    val.as_str()
                } else {
                    s.trim_end()
                };
                if !text.is_empty()
                    && let Some(g) = &grid
                    && o.q.sheet.as_deref().is_none_or(|v| v == sheet)
                {
                    let y1 = row.max(g.first.0);
                    let y2 = row
                        .checked_add(rows)
                        .context("Row overflow")?
                        .min(g.last.0 + 1);
                    let x1 = col.max(g.first.1);
                    let x2 = end.min(g.last.1 + 1);
                    if x1 < x2 {
                        for y in y1..y2 {
                            for x in x1..x2 {
                                steps += 1;
                                ensure!(steps <= 500000, "Excessive repeated cells");
                                g.cell(o, &sheet, y, x, text)?
                            }
                        }
                    }
                }
                col = end
            }
            Open("p" | "h", _) => {
                inside = true;
                if k == "odt" {
                    s.clear()
                }
            }
            Text(t) if inside => s.push_str(t),
            Open("tab", _) => s.push('\t'),
            Open("line-break", _) => s.push('\n'),
            Open("s", a) => {
                let n = repeat(&a, "c")? as usize;
                o.charge(n)?;
                s.extend(std::iter::repeat_n(' ', n))
            }
            Close("p" | "h") => {
                inside = false;
                if k == "odt" {
                    para += 1;
                    o.emit(json!({"paragraph":para}), &s)?
                } else {
                    s.push('\n')
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    ensure!(
        body && (found || k == "odt"),
        "ODF content, sheet or slide not found"
    );
    Ok(())
}
fn epub(p: &mut Package, o: &mut Out) -> Result<()> {
    let mut book = String::new();
    xml(
        &p.get("META-INF/container.xml")?,
        &["container"],
        o,
        |e, _| {
            if let Open("rootfile", a) = e
                && book.is_empty()
            {
                book = a.get("full-path").into()
            }
            Ok(())
        },
    )?;
    let prefix = book
        .rsplit_once('/')
        .map_or(String::new(), |(dir, _)| format!("{dir}/"));
    let mut items = HashMap::new();
    let mut spine = vec![];
    xml(&p.get(&book)?, &["package"], o, |e, _| {
        ensure!(items.len() + spine.len() < COUNT, "Excessive EPUB manifest");
        match e {
            Open("item", a) => {
                items.insert(a.get("id").to_owned(), format!("{prefix}{}", a.get("href")))
            }
            Open("itemref", a) => {
                spine.push(a.get("idref").to_owned());
                None
            }
            _ => None,
        };
        Ok(())
    })?;
    ensure!(!spine.is_empty(), "Missing EPUB reading order");
    for (i, id) in spine.iter().enumerate() {
        o.check()?;
        let path = items.get(id).context("Missing EPUB chapter")?;
        let bytes = p.get(path)?;
        markup::html(
            std::str::from_utf8(&bytes)?,
            json!({"chapter":i+1,"member":path}),
            o,
        )?
    }
    Ok(())
}
pub(super) fn read(p: &mut Package, k: &str, o: &mut Out) -> Result<()> {
    match k {
        "docx" => document(&p.get("word/document.xml")?, o),
        "xlsx" => workbook(p, o),
        "pptx" => presentation(p, o),
        "epub" => epub(p, o),
        _ => odf(&p.get("content.xml")?, k, o),
    }
}
