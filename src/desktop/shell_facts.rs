//! Conservative presentation hints, not a shell interpreter or an authority on success.
//! Input is a shell argument and its finished Cosmos tool result (not a progress tail).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Run,
    Test,
    Build,
    Search,
    Read,
    Git,
    List,
}
#[derive(Debug, Clone)]
pub struct Facts {
    pub exit: Option<i32>,
    pub passed: Option<usize>,
    pub search: Option<Search>,
    pub kind: Kind,
}
#[derive(Debug, Clone)]
pub struct Search {
    pub query: String,
    pub count: Option<usize>,
    pub hits: Vec<Hit>,
}
#[derive(Debug, Clone)]
pub struct Hit {
    pub path: String,
    pub line: Option<usize>,
    pub text: String,
}

// tools::shell keeps a 48 KB tail; the engine wraps errors but NOT successes.
fn envelope(s: &str) -> (Option<i32>, &str) {
    let (line, body) = s.split_once('\n').unwrap_or((s, ""));
    let line = line.trim_end_matches('\r');
    let n = line
        .strip_prefix("Error: exit status: ")
        .or_else(|| line.strip_prefix("Error: exit code: "));
    if let Some(code) = n.and_then(|n| n.parse::<i32>().ok()).filter(|c| *c != 0) {
        (Some(code), body)
    } else {
        (None, s)
    }
}

pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    while let Some(&p) = chars.peek() {
                        if !(' '..='~').contains(&p) {
                            break;
                        }
                        chars.next();
                        if p >= '@' {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^') => {
                    chars.next();
                    while let Some(&p) = chars.peek() {
                        if p == '\n' {
                            break;
                        }
                        chars.next();
                        if p == '\x07' || (p == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                Some(' '..='~') => {
                    chars.next();
                }
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n')
                }
            }
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}
/// Keep omission notices, timeouts and unfamiliar diagnostics visible.
pub fn clean(output: &str) -> String {
    plain(envelope(output).1)
}

// Tokenize only literal argv. Reject compound commands *before* interpreting their output:
// a pipe can change both the meaning of the exit status and the number of lines.
fn argv(s: &str) -> Option<Vec<String>> {
    if s.len() > 8192 {
        return None;
    }
    let mut args = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut started = false;
    let mut cs = s.trim_matches([' ', '\t', '\n', '\r']).chars();
    while let Some(c) = cs.next() {
        if matches!(c, '\n' | '\r' | '\0') {
            return None;
        }
        if Some(c) == quote {
            quote = None;
            continue;
        }
        if quote != Some('\'') && matches!(c, '$' | '`') {
            return None;
        }
        if c == '\\' && quote != Some('\'') {
            let next = cs.next()?;
            if quote == Some('"') && !matches!(next, '"' | '\\' | '$' | '`') {
                word.push('\\')
            }
            if next.is_control() {
                return None;
            }
            word.push(next);
            started = true;
            continue;
        }
        if quote.is_some() {
            word.push(c);
            continue;
        }
        if matches!(c, '\'' | '"') {
            quote = Some(c);
            started = true;
            continue;
        }
        if matches!(
            c,
            ';' | '|' | '&' | '<' | '>' | '(' | ')' | '#' | '{' | '}' | '*' | '?' | '[' | '~'
        ) {
            return None;
        }
        if matches!(c, ' ' | '\t') {
            if started {
                args.push(std::mem::take(&mut word));
                started = false
            }
        } else {
            started = true;
            word.push(c)
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        args.push(word)
    }
    Some(args)
}
fn kind(cmd: &str, args: &[String]) -> Kind {
    let first = args.first().map(String::as_str).unwrap_or("");
    let second = args.get(1).map(String::as_str).unwrap_or("");
    match cmd {
        "cargo" | "go" | "dotnet" if first == "test" => Kind::Test,
        "npm" | "pnpm" | "yarn" if first == "test" || (first == "run" && second == "test") => {
            Kind::Test
        }
        "python" | "python3" if first == "-m" && matches!(second, "pytest" | "unittest") => {
            Kind::Test
        }
        "pytest" | "jest" | "vitest" | "ctest" => Kind::Test,
        "cargo" | "go" | "dotnet" if matches!(first, "build" | "check" | "clippy") => Kind::Build,
        "npm" | "pnpm" | "yarn" if first == "build" || (first == "run" && second == "build") => {
            Kind::Build
        }
        "make" | "ninja" | "cmake" => Kind::Build,
        "rg" if first == "--files" => Kind::List,
        "rg" | "grep" => Kind::Search,
        "cat" | "head" | "tail" | "less" => Kind::Read,
        "git" => Kind::Git,
        "ls" | "tree" | "find" => Kind::List,
        _ => Kind::Run,
    }
}
fn num(s: &str) -> Option<usize> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}
fn rust_suite(s: &str) -> Option<usize> {
    let tail = s
        .strip_prefix("test result: ok. ")
        .or_else(|| s.strip_prefix("test result: FAILED. "))?;
    let (passed, tail) = tail.split_once(" passed; ")?;
    let (_, tail) = field(tail, " failed; ")?;
    let (_, tail) = field(tail, " ignored; ")?;
    let (_, tail) = field(tail, " measured; ")?;
    let (n, rest) = tail.split_once(" filtered out")?;
    num(n)?;
    if !rest.is_empty() && !rest.starts_with("; finished in ") {
        return None;
    }
    num(passed)
}
fn field<'a>(s: &'a str, sep: &str) -> Option<(usize, &'a str)> {
    let (n, tail) = s.split_once(sep)?;
    Some((num(n)?, tail))
}
fn grouped(s: &str, labels: &[&str], total: Option<usize>) -> Option<usize> {
    let mut sum = 0usize;
    let mut passed = None;
    for part in s.split(',') {
        let (n, label) = part.trim().split_once(' ')?;
        let n = num(n)?;
        sum = sum.checked_add(n)?;
        if !labels.contains(&label) {
            return None;
        }
        if label == "passed" && passed.replace(n).is_some() {
            return None;
        }
    }
    if total.is_some_and(|t| t != sum) {
        return None;
    }
    passed
}
fn passed(cmd: &str, args: &[String], body: &str) -> Option<usize> {
    if cmd == "cargo" {
        let mut total = None;
        for l in body.lines().filter(|l| l.starts_with("test result:")) {
            total = Some(usize::checked_add(total.unwrap_or(0), rust_suite(l)?)?)
        }
        return total;
    }
    let last = body.lines().rev().map(str::trim).find(|l| !l.is_empty())?;
    if cmd == "pytest"
        || (matches!(cmd, "python" | "python3") && args.get(1).is_some_and(|a| a == "pytest"))
    {
        let (summary, time) = last.trim_matches('=').trim().split_once(" in ")?;
        let seconds = time.strip_suffix('s')?.parse::<f64>().ok()?;
        if !seconds.is_finite() || seconds < 0. {
            return None;
        }
        return grouped(
            summary,
            &[
                "passed",
                "failed",
                "skipped",
                "deselected",
                "xfailed",
                "xpassed",
                "error",
                "errors",
                "warning",
                "warnings",
            ],
            None,
        );
    }
    if matches!(cmd, "python" | "python3")
        && args.get(1).is_some_and(|a| a == "unittest")
        && last == "OK"
    {
        let ran = body
            .lines()
            .rev()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .nth(1)?
            .strip_prefix("Ran ")?;
        let (n, tail) = ran.split_once(' ')?;
        if tail.starts_with("tests in ") || tail.starts_with("test in ") {
            return num(n);
        }
    }
    if matches!(cmd, "npm" | "pnpm" | "yarn" | "jest" | "vitest") {
        let mut found = None;
        for line in body.lines().map(str::trim) {
            let n = if let Some(s) = line.strip_prefix("Tests:") {
                let (fields, total) = s.trim().rsplit_once(", ")?;
                let total = num(total.strip_suffix(" total")?)?;
                grouped(
                    fields,
                    &["passed", "failed", "skipped", "todo"],
                    Some(total),
                )?
            } else if let Some(s) = line.strip_prefix("Tests ") {
                let (fields, total) = s.trim().rsplit_once(" (")?;
                let total = num(total.strip_suffix(')')?)?;
                grouped(
                    &fields.replace(" | ", ", "),
                    &["passed", "failed", "skipped", "todo"],
                    Some(total),
                )?
            } else {
                continue;
            };
            if found.replace(n).is_some() {
                return None;
            }
        }
        return found;
    }
    None
}

fn short(s: &str, cap: usize) -> String {
    if s.len() <= cap {
        s.into()
    } else {
        format!("{}…", &s[..s.floor_char_boundary(cap)])
    }
}
struct Pattern<'a> {
    query: &'a str,
    file: Option<&'a str>,
    numbered: bool,
    named: bool,
    counted: bool,
}
// Only switches whose argument arity and output layout we understand.
fn pattern<'a>(cmd: &str, args: &'a [String]) -> Option<Pattern<'a>> {
    let mut p = Pattern {
        query: "",
        file: None,
        numbered: false,
        named: false,
        counted: false,
    };
    let mut query = None;
    let mut opts = true;
    let mut paths = 0;
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        if opts && a == "--" {
            opts = false;
            continue;
        }
        if opts && a.starts_with('-') {
            match a {
                "-e" | "--regexp" => {
                    if query.replace(it.next()?).is_some() {
                        return None;
                    }
                }
                "-g" | "--glob" | "-t" | "--type" | "--include" | "--exclude" => {
                    it.next()?;
                }
                "--line-number" => p.numbered = true,
                "--with-filename" => p.named = true,
                "--count" => p.counted = true,
                "--hidden" | "--no-heading" | "--fixed-strings" | "--ignore-case"
                | "--smart-case" | "--color=never" => {}
                _ => {
                    let flags = a.strip_prefix('-')?;
                    if flags.is_empty() {
                        return None;
                    }
                    for f in flags.chars() {
                        match f {
                            'n' => p.numbered = true,
                            'H' => p.named = true,
                            'c' => p.counted = true,
                            'r' | 'R' | 'E' if cmd == "grep" => {}
                            'S' if cmd == "rg" => {}
                            'i' | 'F' | 'w' | 'x' => {}
                            _ => return None,
                        }
                    }
                }
            }
        } else if query.is_none() {
            query = Some(a)
        } else {
            paths += 1;
            p.file = Some(a)
        }
    }
    p.query = query?;
    if paths != 1 {
        p.file = None
    }
    if paths > 1
        || (cmd == "rg" && paths == 0)
        || p.file.is_some_and(|f| f == "." || f.ends_with('/'))
    {
        p.named = true
    }
    Some(p)
}
fn row<'a>(p: &Pattern<'a>, s: &'a str) -> Option<(&'a str, Option<usize>, &'a str)> {
    if p.numbered {
        if !p.named
            && let Some((n, text)) = s.split_once(':')
            && let Some(line) = num(n)
        {
            return (line != 0).then_some((p.file?, Some(line), text));
        }
        // Ignore a Windows drive colon. Paths containing other colons are ambiguous.
        let skip = usize::from(
            s.as_bytes().get(1) == Some(&b':') && matches!(s.as_bytes().get(2), Some(b'\\' | b'/')),
        ) * 2;
        let (path_end, tail) = s.get(skip..)?.split_once(':')?;
        let (line, text) = tail.split_once(':')?;
        let line = num(line)?;
        return (line != 0).then_some((&s[..skip + path_end.len()], Some(line), text));
    }
    if p.named {
        let skip = usize::from(
            s.as_bytes().get(1) == Some(&b':') && matches!(s.as_bytes().get(2), Some(b'\\' | b'/')),
        ) * 2;
        let (path, text) = s.get(skip..)?.split_once(':')?;
        Some((&s[..skip + path.len()], None, text))
    } else {
        None
    }
}
fn search(p: Pattern<'_>, body: &str, exit: Option<i32>, complete: bool) -> Search {
    let mut result = Search {
        query: short(p.query, 512),
        count: None,
        hits: Vec::new(),
    };
    if exit == Some(1) && body.trim().is_empty() && complete {
        result.count = Some(0);
        return result;
    }
    let mut exact = complete && exit.is_none();
    let mut count = 0usize;
    let mut seen = false;
    for s in body.lines() {
        if s.starts_with("Binary file ")
            || s.starts_with("binary file matches ")
            || s.contains(": binary file matches ")
        {
            exact = false;
            continue;
        }
        if p.counted {
            let n = if !p.named { num(s) } else { None }.or_else(|| {
                s.rsplit_once(':')
                    .and_then(|(path, n)| (!path.is_empty()).then(|| num(n)).flatten())
            });
            if let Some(new) = n.and_then(|n| count.checked_add(n)) {
                count = new;
                seen = true
            } else {
                exact = false
            }
            continue;
        }
        if let Some((path, line, text)) = row(&p, s).filter(|(path, _, _)| {
            !path.is_empty() && !matches!(*path, "rg" | "grep" | "Binary file" | "binary file")
        }) {
            count += 1;
            seen = true;
            if result.hits.len() < 12 {
                result.hits.push(Hit {
                    path: short(path, 512),
                    line,
                    text: short(text, 320),
                })
            }
        } else {
            exact = false
        }
    }
    if exact && seen {
        result.count = Some(count)
    }
    result
}

pub fn analyze(command: &str, output: &str) -> Facts {
    let (exit, raw) = envelope(output);
    let mut f = Facts {
        exit,
        kind: Kind::Run,
        passed: None,
        search: None,
    };
    let Some(args) = argv(command) else { return f };
    let Some((cmd, args)) = args.split_first() else {
        return f;
    };
    let cmd = cmd.rsplit('/').next().unwrap_or(cmd);
    f.kind = kind(cmd, args);
    if !matches!(f.kind, Kind::Test | Kind::Search) || raw.len() > 64 * 1024 {
        return f;
    }
    let body = plain(raw);
    let first = body.lines().next().unwrap_or("");
    let omitted = first
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(" bytes omitted]"))
        .and_then(num)
        .is_some();
    if body.starts_with("Error:") {
        return f;
    }
    let complete = !omitted && !body.trim_end().ends_with('…');
    if f.kind == Kind::Test && complete {
        f.passed = passed(cmd, args, &body)
    }
    if f.kind == Kind::Search
        && let Some(p) = pattern(cmd, args)
    {
        let mut lines = body.splitn(3, '\n');
        let rows = if omitted {
            lines.next();
            lines.next();
            lines.next().unwrap_or("")
        } else {
            &body
        };
        f.search = Some(search(p, rows, exit, complete))
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_shell_envelope() {
        assert_eq!(
            clean("Error: exit status: 17\n\x1b[31mbad\x1b[0m\r\n"),
            "bad\n"
        );
        assert_eq!(analyze("false", "Error: exit status: 17\n").exit, Some(17));
        assert_eq!(analyze("true", "").exit, None);
        for s in [
            "Error: timed out: tail",
            "Error: stopped: tail",
            "[2003 bytes omitted]\nend",
            "command exited with code 1",
            "log\nError: exit status: 42",
            "Error: exit status: 1!",
        ] {
            assert_eq!(clean(s), s);
            assert_eq!(analyze("false", s).exit, None)
        }
        assert_eq!(
            clean("\x1b]8;;https://example.com\x1b\\click\x1b]8;;\x07"),
            "click"
        );
    }
    const SUITE: &str = "test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s";
    #[test]
    fn rust_suites_only_when_complete() {
        assert_eq!(
            analyze("cargo test", &format!("{SUITE}\n{SUITE}")).passed,
            Some(8)
        );
        for cmd in [
            "cargo test | tail -1",
            "echo 'cargo test'",
            "cat log",
            "cargo test; echo done",
            "echo $(cargo test)",
        ] {
            assert_eq!(analyze(cmd, SUITE).passed, None)
        }
        for out in [
            format!("[10 bytes omitted]\n{SUITE}"),
            format!("{SUITE}\ntest result: ok. many passed"),
            format!("Error: timed out: {SUITE}"),
        ] {
            assert_eq!(analyze("cargo test", &out).passed, None)
        }
    }
    #[test]
    fn other_reporters() {
        for (cmd, out, n) in [
            (
                "python -m pytest -q",
                "===== 2 failed, 13 passed, 1 warning in 0.31s =====",
                13,
            ),
            (
                "npm test",
                "Tests:       2 skipped, 7 passed, 9 total\nTime: 1.0s",
                7,
            ),
            ("vitest run", " Tests  1 failed | 4 passed (5)", 4),
            ("python3 -m unittest", "Ran 3 tests in 0.13s\n\nOK", 3),
        ] {
            assert_eq!(analyze(cmd, out).passed, Some(n))
        }
        for s in [
            "1 passed",
            "package: 99 passed in 1.0s",
            "1 passed in nonsense",
        ][..]
            .iter()
        {
            assert_eq!(analyze("pytest", s).passed, None)
        }
        assert_eq!(
            analyze("python -m unittest", "Ran 3 tests in 0.1s\nOK (skipped=2)").passed,
            None
        );
    }
    #[test]
    fn searches_preserve_query_and_evidence() {
        let out = "src/a.rs:4:a:b\nC:\\src\\b.rs:9: a";
        let s = analyze("rg -ni -g '*.rs' 'a|b' src", out).search.unwrap();
        assert_eq!(s.query, "a|b");
        assert_eq!(s.count, Some(2));
        assert_eq!(s.hits[0].text, "a:b");
        assert_eq!(s.hits[1].path, "C:\\src\\b.rs");
        assert_eq!(s.hits[1].line, Some(9));
        let s = analyze("grep -n -- 'a b' file", "12:a b").search.unwrap();
        assert_eq!(s.hits[0].path, "file");
        assert_eq!(
            analyze("rg -c expr", "a:10\nb:5").search.unwrap().count,
            Some(15)
        );
        assert_eq!(
            analyze("rg unknown", "Error: exit status: 1\n")
                .search
                .unwrap()
                .count,
            Some(0)
        );
        assert_eq!(analyze("rg unknown", "").search.unwrap().count, None);
    }
    #[test]
    fn reject_ambiguous_search_counts() {
        for cmd in [
            "rg -n 'x' | head -5",
            "rg -C 2 x",
            "rg -f patterns",
            "rg x && grep y file",
            "rg $PATTERN",
            "rg -e foo -e bar",
            "rg -r replace search",
        ] {
            assert!(analyze(cmd, "src/f:1:x").search.is_none())
        }
        for out in [
            "Error: exit status: 2\na:1:x",
            "a:1:x\nother",
            "[99 bytes omitted]\nc:1:partial\na:2:x",
            "a:1:x…",
        ] {
            assert_eq!(analyze("rg -n x", out).search.unwrap().count, None)
        }
        assert_eq!(
            analyze("grep x file", "key:value").search.unwrap().count,
            None
        );
        assert_eq!(analyze("rg --files", "").kind, Kind::List);
    }
    #[test]
    fn limit_allocated_previews() {
        let s = analyze(
            "rg -n hit",
            &format!("a:1:{}\n", "猫".repeat(200)).repeat(42),
        )
        .search
        .unwrap();
        assert_eq!(s.count, Some(42));
        assert_eq!(s.hits.len(), 12);
        assert!(s.hits[0].text.ends_with('…'));
        assert!(analyze("rg hit", &"x".repeat(100_000)).search.is_none());
    }
}
