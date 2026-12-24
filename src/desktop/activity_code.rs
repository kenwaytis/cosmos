use super::*;
use std::sync::LazyLock;

// Cosmos builds gpui-component without a parser backend. Use the editor's
// active syntax styles with a small line lexer, not a second color palette.
#[derive(Clone, Copy)]
enum Syntax {
    Plain,
    Slash,
    Hash,
    Json,
}
fn syntax(path: &str) -> Syntax {
    match path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some(
            "rs" | "go" | "js" | "jsx" | "ts" | "tsx" | "java" | "c" | "cpp" | "h" | "cs" | "kt"
            | "swift" | "jsonc",
        ) => Syntax::Slash,
        Some("py" | "rb" | "sh" | "bash" | "yaml" | "yml" | "toml") => Syntax::Hash,
        Some("json") => Syntax::Json,
        _ => Syntax::Plain,
    }
}
fn spans(text: &str, lang: Syntax) -> Vec<(std::ops::Range<usize>, &'static str)> {
    static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#""(?:\\.|[^"\\])*"?|'(?:\\.|[^'\\])*'?|//|#|\b(?:fn|pub|let|mut|use|impl|struct|enum|mod|match|type|trait|async|await|const|var|function|return|if|else|for|while|in|break|continue|class|def|import|from|export|new|package|func|interface|true|false|null|None|True|False)\b|\b[0-9]+(?:\.[0-9]+)?\b"#).unwrap()
    });
    let mut out = Vec::new();
    if matches!(lang, Syntax::Plain) {
        return out;
    }
    for m in TOKEN.find_iter(text) {
        let name = match m.as_str() {
            "//" if matches!(lang, Syntax::Slash) => "comment",
            "#" if matches!(lang, Syntax::Hash) => "comment",
            "//" | "#" => continue,
            s if s.starts_with(['"', '\'']) => "string",
            s if s.as_bytes()[0].is_ascii_digit() => "number",
            _ => "keyword",
        };
        if name == "comment" {
            out.push((m.start()..text.len(), name));
            break;
        }
        out.push((m.range(), name));
    }
    out
}
// Bound shaping per element without dropping the rest of a minified line.
// The inspector applies its byte/line budget before constructing these runs.
fn chunks(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let (head, rest) = text.split_at(text.floor_char_boundary(2048.min(text.len())));
        text = rest;
        Some(head)
    })
}
fn content(text: &str, lang: Syntax, cx: &App) -> Div {
    grow()
        .flex()
        .flex_col()
        .children(chunks(text).map(|part| styled(part, lang, cx)))
}
fn styled(text: &str, lang: Syntax, cx: &App) -> StyledText {
    let text = text.replace('\t', "    ");
    let theme = &Theme::global(cx).highlight_theme.style.syntax;
    let styles = spans(&text, lang).into_iter().filter_map(|(r, n)| {
        let mut style = theme.style(n)?;
        let fg = cx.ink().foreground;
        style.color = if n == "comment" {
            Some(fg.muted)
        } else {
            style.color.map(|c| fg.primary.blend(c.opacity(0.68)))
        };
        Some((r, style))
    });
    StyledText::new(text).with_highlights(styles)
}
fn base(cx: &App) -> Div {
    col()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .py_1()
        .bg(cx.ink().code.background)
        .text_color(cx.ink().foreground.primary)
        .font_family(mono())
        .text_size(px(12.))
        .line_height(px(20.))
}
fn line() -> Div {
    row()
        .w_full()
        .min_w_0()
        .min_h(px(20.))
        .items_start()
        .flex_shrink_0()
        .overflow_hidden()
        .px_2()
}
fn gutter(number: Option<usize>, width: f32, cx: &App) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .text_right()
        .pr_2()
        .text_color(cx.ink().foreground.muted)
        .when_some(number, |d, n| d.child(n.to_string()))
}
fn width(last: usize) -> f32 {
    9. + 8. * (last.max(1).ilog10() + 1).max(2) as f32
}
pub(super) fn code(path: &str, text: &str, first: usize, cx: &App) -> Div {
    let lang = syntax(path);
    let w = width(first.saturating_add(text.lines().count().saturating_sub(1)));
    base(cx).children(text.lines().enumerate().map(|(i, s)| {
        line()
            .child(gutter(Some(first.saturating_add(i)), w, cx))
            .child(content(s, lang, cx))
    }))
}

#[derive(Clone, Copy)]
struct Side {
    next: usize,
    left: usize,
}
impl Side {
    fn parse(s: &str) -> Option<Self> {
        let (start, len) = s.split_once(',').unwrap_or((s, "1"));
        let next = start.parse::<usize>().ok()?;
        let left = len.parse::<usize>().ok()?;
        next.checked_add(left)?;
        (left == 0 || next != 0).then_some(Self { next, left })
    }
    fn take(&mut self) -> Option<usize> {
        self.left = self.left.checked_sub(1)?;
        self.next += 1;
        Some(self.next - 1)
    }
}
struct Hunk {
    old: Side,
    new: Side,
}
impl Hunk {
    fn parse(s: &str) -> Option<Self> {
        let (old, new) = s
            .strip_prefix("@@ -")?
            .strip_suffix(" @@")?
            .split_once(" +")?;
        Some(Self {
            old: Side::parse(old)?,
            new: Side::parse(new)?,
        })
    }
    fn done(&self) -> bool {
        self.old.left == 0 && self.new.left == 0
    }
    fn numbers(&mut self, sign: u8) -> Option<(Option<usize>, Option<usize>)> {
        match sign {
            b'+' => Some((None, Some(self.new.take()?))),
            b'-' => Some((Some(self.old.take()?), None)),
            b' ' if self.old.left > 0 && self.new.left > 0 => {
                Some((Some(self.old.take()?), Some(self.new.take()?)))
            }
            _ => None,
        }
    }
}
const NO_NL: &str = "\\ No newline at end of file";

// Only call on the original result, never on a UI line prefix: a prefix
// ending exactly between hunks is indistinguishable from a shorter patch.
pub(super) fn stats(output: &str) -> Option<(usize, usize)> {
    if !output.ends_with('\n') {
        return None;
    } // includes Cosmos clip's trailing ellipsis
    let mut lines = output.lines();
    let (bytes, path) = lines.next()?.split_once(" bytes written to ")?;
    bytes.parse::<usize>().ok()?;
    if lines.next()?.strip_prefix("--- ")? != path || lines.next()?.strip_prefix("+++ ")? != path {
        return None;
    }
    let mut hunk: Option<Hunk> = None;
    let (mut added, mut removed) = (0, 0);
    let mut after_body = false;
    for s in lines {
        if let Some(next) = Hunk::parse(s) {
            if hunk.as_ref().is_some_and(|h| !h.done()) {
                return None;
            }
            hunk = Some(next);
            after_body = false;
        } else if s == NO_NL && after_body {
            after_body = false;
        } else {
            let sign = *s.as_bytes().first()?;
            hunk.as_mut()?.numbers(sign)?;
            added += usize::from(sign == b'+');
            removed += usize::from(sign == b'-');
            after_body = true;
        }
    }
    (hunk?.done() && (added != 0 || removed != 0)).then_some((added, removed))
}

pub(super) fn diff(path: &str, text: &str, cx: &App) -> Div {
    let p = cx.ink();
    let lang = syntax(path);
    let w = width(
        text.lines()
            .filter_map(Hunk::parse)
            .map(|h| (h.old.next + h.old.left).max(h.new.next + h.new.left))
            .max()
            .unwrap_or(1),
    );
    let mut hunk: Option<Hunk> = None;
    base(cx).children(text.lines().map(|s| {
        if let Some(next) = Hunk::parse(s) {
            hunk = Some(next);
            return line().text_color(p.foreground.muted).child(clip(s, 2048));
        }
        let sign = s.as_bytes().first().copied().unwrap_or(0);
        if let Some((old, new)) = hunk.as_mut().and_then(|h| h.numbers(sign)) {
            let (marker, tint) = match sign {
                b'+' => ("+", Some(p.diff.added)),
                b'-' => ("−", Some(p.diff.removed)),
                _ => ("", None),
            };
            line()
                .when_some(tint, |d, c| d.bg(c.opacity(0.10)))
                .child(gutter(old, w, cx))
                .child(gutter(new, w, cx))
                .child(
                    div()
                        .w(px(15.))
                        .flex_shrink_0()
                        .text_color(tint.unwrap_or(p.foreground.muted))
                        .child(marker),
                )
                .child(content(&s[1..], lang, cx))
        } else {
            if s != NO_NL {
                hunk = None;
            }
            line().text_color(p.foreground.muted).child(clip(s, 2048))
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::{Hunk, chunks, spans, stats, syntax};
    const HEADER: &str = "42 bytes written to 文.rs\n--- 文.rs\n+++ 文.rs\n";
    #[test]
    fn counts_body_not_file_headers() {
        let body = "@@ -3,2 +3,2 @@\n 保留\n--- removed\n+++ added\n@@ -10,0 +11 @@\n+末尾\n\\ No newline at end of file\n";
        assert_eq!(stats(&format!("{HEADER}{body}")), Some((2, 1)));
    }
    #[test]
    fn incomplete_or_unavailable_is_not_zero() {
        for body in [
            "",
            "@@ -1 +1 @@\n-before\n",
            "@@ -1 +1 @@\n-before\n+af…",
            "@@ -1 +1 @@\n-before\n+after\n…",
            "@@ -1 +1 @@\n-before\n+after\n+extra\n",
        ] {
            assert_eq!(stats(&format!("{HEADER}{body}")), None);
        }
        assert_eq!(stats("500000 bytes written to 文.rs\n"), None);
    }
    #[test]
    fn old_and_new_positions_advance_independently() {
        let mut h = Hunk::parse("@@ -80,2 +90,3 @@").unwrap();
        for (s, n) in [
            (b'-', (Some(80), None)),
            (b'+', (None, Some(90))),
            (b'+', (None, Some(91))),
            (b' ', (Some(81), Some(92))),
        ] {
            assert_eq!(h.numbers(s), Some(n));
        }
        assert!(h.done());
        assert!(Hunk::parse("@@ -18446744073709551615,2 +1 @@").is_none());
    }
    #[test]
    fn unicode_ranges_and_long_lines() {
        let s = "let 中文 = \"//中文\"; // 注释";
        assert_eq!(
            spans(s, syntax("目录/a.rs"))
                .into_iter()
                .map(|(r, n)| (&s[r], n))
                .collect::<Vec<_>>(),
            [
                ("let", "keyword"),
                ("\"//中文\"", "string"),
                ("// 注释", "comment")
            ]
        );
        let long = "字".repeat(4000);
        assert!(chunks(&long).all(|part| part.len() <= 2048));
        assert_eq!(chunks(&long).collect::<String>(), long);
    }
}
