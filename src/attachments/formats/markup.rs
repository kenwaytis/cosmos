use super::*;
use html5ever::tokenizer::{
    BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer, states::RawKind,
};
use std::cell::{Cell, RefCell};
#[derive(Default)]
struct Visible {
    tags: Cell<bool>,
    hidden: Cell<bool>,
    text: RefCell<String>,
}
impl TokenSink for Visible {
    type Handle = ();
    fn process_token(&self, t: Token, _: u64) -> TokenSinkResult<()> {
        match t {
            Token::TagToken(tag) => {
                self.tags.set(true);
                let name: &str = tag.name.as_ref();
                match name {
                    "script" | "style" => {
                        self.hidden.set(tag.kind == StartTag);
                        if self.hidden.get() {
                            return TokenSinkResult::RawData(if name == "script" {
                                RawKind::ScriptData
                            } else {
                                RawKind::Rawtext
                            });
                        }
                    }
                    "p" | "br" | "div" | "li" | "tr" | "title" | "h1" | "h2" | "h3" | "h4"
                    | "h5" | "h6" | "section" => self.text.borrow_mut().push('\n'),
                    "td" | "th" => self.text.borrow_mut().push('\t'),
                    _ => {}
                }
            }
            Token::CharacterTokens(v) if !self.hidden.get() => self.text.borrow_mut().push_str(&v),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}
pub(super) fn html(text: &str, meta: Value, o: &mut Out) -> Result<()> {
    ensure!(
        text.len() <= 4 * M && !text.contains('\0'),
        "Invalid or excessive HTML"
    );
    // Attribute deduplication by the tokenizer is quadratic in a single
    // tag. Bound candidate tag spans before feeding malformed markup.
    for piece in text
        .split('>')
        .filter_map(|s| s.split_once('<').map(|(_, tag)| tag))
    {
        ensure!(
            piece.len() <= 65536 && piece.split_ascii_whitespace().take(513).count() <= 512,
            "Excessive HTML tag"
        );
    }
    let tokenizer = Tokenizer::new(Visible::default(), Default::default());
    let input = BufferQueue::default();
    let mut rest = text;
    while !rest.is_empty() {
        o.check()?;
        let n = rest.floor_char_boundary(rest.len().min(8192));
        input.push_back(rest[..n].into());
        let _ = tokenizer.feed(&input);
        rest = &rest[n..]
    }
    o.check()?;
    tokenizer.end();
    o.check()?;
    ensure!(tokenizer.sink.tags.get(), "Missing HTML markup");
    for (i, line) in tokenizer
        .sink
        .text
        .into_inner()
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        let mut m = meta.clone();
        m["line"] = json!(i + 1);
        o.emit(m, line)?
    }
    Ok(())
}
fn email(data: &[u8], o: &mut Out) -> Result<()> {
    use mailparse::{DispositionType, MailHeaderMap};
    ensure!(
        data.iter().filter(|&&c| c == b'\n').count() < 32768,
        "Excessive MIME line count"
    );
    o.check()?;
    let mail = mailparse::parse_mail(data)?;
    o.check()?;
    ensure!(
        [
            "From",
            "To",
            "Date",
            "Subject",
            "Message-ID",
            "MIME-Version",
            "Content-Type"
        ]
        .iter()
        .any(|h| mail.headers.get_first_value(h).is_some()),
        "Missing recognized mail headers"
    );
    for name in ["From", "To", "Cc", "Subject", "Date"] {
        if let Some(v) = mail.headers.get_first_value(name) {
            o.emit(json!({"header":name}), &v)?
        }
    }
    let mut parts = vec![&mail];
    let mut i = 0;
    while let Some(part) = parts.pop() {
        o.check()?;
        ensure!(i < 512, "Excessive MIME part count");
        i += 1;
        if part.get_content_disposition().disposition == DispositionType::Attachment {
            continue;
        }
        parts.extend(part.subparts.iter().rev());
        let meta = json!({"part_number":i});
        match part.ctype.mimetype.as_str() {
            "text/plain" => o.lines(meta, &part.get_body()?)?,
            "text/html" => html(&part.get_body()?, meta, o)?,
            _ => {}
        }
    }
    Ok(())
}
fn svg(data: &[u8], o: &mut Out) -> Result<()> {
    use office::Node::*;
    let mut capture = 0;
    let mut s = String::new();
    let mut hidden = 0;
    office::xml(data, &["svg"], o, |e, o| {
        match e {
            Open("script" | "style", _) => hidden += 1,
            Close("script" | "style") => hidden -= 1,
            _ if hidden > 0 => {}
            Open("text" | "title" | "desc", _) => capture += 1,
            Text(t) if capture > 0 => s.push_str(t),
            Close(n @ ("text" | "title" | "desc")) => {
                capture -= 1;
                if capture == 0 {
                    o.emit(json!({"element":n}), &s)?;
                    s.clear()
                }
            }
            _ => {}
        }
        Ok(())
    })
}
fn rtf(data: &[u8], o: &mut Out) -> Result<()> {
    ensure!(data.starts_with(b"{\\rtf1"), "Missing RTF signature");
    let mut stack = vec![];
    let (mut skip, mut uc, mut fallback) = (false, 1usize, 0usize);
    let mut units = Vec::<u16>::new();
    let mut raw = vec![];
    let mut encoding = encoding_rs::WINDOWS_1252;
    let flush = |raw: &mut Vec<u8>, units: &mut Vec<u16>, enc: &'static encoding_rs::Encoding| {
        if !raw.is_empty() {
            units.extend(enc.decode(raw).0.encode_utf16());
            raw.clear()
        }
    };
    let mut i = 0;
    let mut next_check = 0;
    while i < data.len() {
        if i >= next_check {
            next_check = i + 4096;
            o.check()?
        }
        let b = data[i];
        i += 1;
        match b {
            b'{' => {
                ensure!(stack.len() < 96, "Excessive RTF depth");
                stack.push((skip, uc, encoding))
            }
            b'}' => {
                flush(&mut raw, &mut units, encoding);
                (skip, uc, encoding) = stack.pop().context("Unexpected RTF closing brace")?;
                if stack.is_empty() {
                    ensure!(
                        data[i..].iter().all(u8::is_ascii_whitespace),
                        "Trailing RTF data"
                    );
                    break;
                }
            }
            b'\\' => {
                let c = *data.get(i).context("Truncated RTF escape")?;
                i += 1;
                if !c.is_ascii_alphabetic() {
                    let byte = match c {
                        b'*' => {
                            skip = true;
                            continue;
                        }
                        b'\'' => {
                            let hex = data.get(i..i + 2).context("Invalid RTF hex")?;
                            i += 2;
                            u8::from_str_radix(std::str::from_utf8(hex)?, 16)?
                        }
                        b'~' => b' ',
                        b'{' | b'}' | b'\\' => c,
                        _ => continue,
                    };
                    if fallback > 0 {
                        fallback -= 1
                    } else if !skip {
                        raw.push(byte)
                    }
                    continue;
                }
                let start = i - 1;
                while data.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    ensure!(i - start <= 64, "Excessive RTF control word");
                    i += 1
                }
                let word = &data[start..i];
                let arg = i;
                if data.get(i) == Some(&b'-') {
                    i += 1
                }
                while data.get(i).is_some_and(u8::is_ascii_digit) {
                    ensure!(i - arg <= 12, "Excessive RTF numeric argument");
                    i += 1
                }
                let n = if arg < i {
                    std::str::from_utf8(&data[arg..i])?.parse::<i32>()?
                } else {
                    0
                };
                if data.get(i) == Some(&b' ') {
                    i += 1
                }
                match word {
                    b"bin" => {
                        ensure!(
                            n >= 0 && n as usize <= data.len() - i,
                            "Invalid binary RTF block"
                        );
                        i += n as usize
                    }
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"object"
                    | b"fldinst" | b"datastore" | b"listtable" => skip = true,
                    _ if skip => {}
                    b"ansicpg" => {
                        encoding = match n {
                            936 => encoding_rs::GBK,
                            950 => encoding_rs::BIG5,
                            932 => encoding_rs::SHIFT_JIS,
                            65001 => encoding_rs::UTF_8,
                            _ => {
                                encoding_rs::Encoding::for_label(format!("windows-{n}").as_bytes())
                                    .context("Unsupported RTF codepage")?
                            }
                        }
                    }
                    b"uc" => {
                        ensure!((0..=16).contains(&n), "Invalid RTF Unicode fallback");
                        uc = n as usize
                    }
                    b"u" => {
                        flush(&mut raw, &mut units, encoding);
                        units.push(n as u16);
                        fallback = uc
                    }
                    b"par" | b"line" | b"row" => raw.push(b'\n'),
                    b"tab" | b"cell" => raw.push(b'\t'),
                    _ => {}
                }
            }
            b'\n' | b'\r' => {}
            _ if fallback > 0 => fallback -= 1,
            _ if !skip => raw.push(b),
            _ => {}
        }
    }
    ensure!(stack.is_empty(), "Unclosed RTF group");
    o.lines(json!({}), &String::from_utf16_lossy(&units))
}
pub(super) fn read(data: &[u8], k: &str, o: &mut Out) -> Result<()> {
    match k {
        "eml" => email(data, o),
        "svg" => svg(data, o),
        "rtf" => rtf(data, o),
        _ => html(std::str::from_utf8(data)?, json!({}), o),
    }
}
