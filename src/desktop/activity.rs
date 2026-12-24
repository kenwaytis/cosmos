//! A small, language-independent projection of receipts. Never inspect the current
//! filesystem (it may be newer, on another host, or outside this session).
use super::*;
use crate::shell_facts::{self, Kind};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
pub(crate) struct Cache(RefCell<HashMap<usize, Rc<Fact>>>);

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(super) enum Category {
    Read,
    Browse,
    Modify,
    Search,
    WebSearch,
    Page,
    Command,
    #[default]
    Other,
}

#[derive(Default)]
pub(in crate::view) struct Fact {
    pub(super) category: Category,
    pub subject: String,
    pub description: String,
    pub resource: String,
    pub lines: Option<(usize, usize)>,
    pub changes: Option<(usize, usize)>,
    pub matches: Option<usize>,
    pub results: Option<usize>,
    pub passed: Option<usize>,
    pub command: Option<Kind>,
    pub domain: String,
    pub done: bool,
    pub image: bool,
    pub created: bool,
    pub unchanged: bool,
    pub search_empty: bool,
    pub targets: Vec<String>,
}

pub(super) fn count(n: usize, one: &'static str, many: &'static str) -> String {
    tr(if n == 1 { one } else { many }).replace("{n}", &n.to_string())
}

pub(super) fn elapsed(ms: u64, running: bool) -> String {
    let s = ms / 1000;
    if s == 0 && !running {
        return tr("<1s").into();
    }
    let fmt = match s {
        0..60 => "{s}s",
        60..3600 => "{m}m {s}s",
        _ => "{h}h {m}m {s}s",
    };
    tr(fmt)
        .replace("{h}", &(s / 3600).to_string())
        .replace("{m}", &(s / 60 % 60).to_string())
        .replace("{s}", &(s % 60).to_string())
}

pub(super) fn field<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}
pub(super) fn args(t: Tool<'_>) -> Value {
    t.raw
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default()
}
pub(super) fn path(v: &Value) -> &str {
    field(v, &["path", "file_path", "filePath"])
}
pub(super) fn host(url: &str) -> String {
    match targets::parse(url) {
        Some(targets::Target::Web(u)) => u.host_str().unwrap_or_default().to_string(),
        _ => String::new(),
    }
}
pub(super) fn page(text: &str) -> (&str, Option<&str>) {
    if let Some((body, tail)) = text.rsplit_once('\n')
        && tail.ends_with(']')
        && (tail.starts_with("[continue at line ") || tail.starts_with("[continue with cursor "))
    {
        (body, Some(tail))
    } else {
        (text, None)
    }
}
pub(super) fn first_line(a: &Value) -> usize {
    a["offset"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .or_else(|| a["cursor"].as_str()?.split_once(':')?.0.parse().ok())
        .unwrap_or(1)
        .max(1)
}
fn base(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

impl Cache {
    pub(in crate::view) fn get(&self, row: &timeline::Row, t: Tool<'_>) -> Rc<Fact> {
        // Only result ordinals are immutable. Draft previews use Timeline's
        // bounded string extraction; never decode a growing write on every tick.
        let Part::Tool {
            result: Some(n), ..
        } = row.part
        else {
            return Rc::new(Fact::from_tool(t));
        };
        self.0
            .borrow_mut()
            .entry(n)
            .or_insert_with(|| Rc::new(Fact::from_tool(t)))
            .clone()
    }
}

// A successful command is raw stdout/stderr, even if it looks like an
// engine error. Only a failed local shell can carry the exit envelope.
pub(super) fn command_facts(t: Tool<'_>, command: &str) -> shell_facts::Facts {
    let output = t.output.filter(|_| t.through.is_some()).unwrap_or_default();
    let wrapped = !t.external && t.name == "shell" && t.phase == Phase::Failed;
    shell_facts::analyze(
        command,
        if !wrapped && output.starts_with("Error:") {
            ""
        } else {
            output
        },
    )
}

impl Fact {
    fn from_tool(t: Tool<'_>) -> Self {
        use Category::*;
        let done = t.phase == Phase::Done;
        let mut f = Self {
            done,
            ..Default::default()
        };
        if t.preparing {
            f.subject = single_line(t.preview);
            return f;
        }
        let a = args(t);
        // Keep the original subject for search highlighting and other details.
        f.description = single_line(field(&a, &["description"]))
            .chars()
            .take(cosmos_agent::ACTIVITY_LABEL_LIMIT)
            .collect();
        let output = t.output.unwrap_or_default();
        let kind = t.receipt.and_then(|v| v["file_kind"].as_str());
        f.image = t.image || kind == Some("image");
        f.created = kind == Some("created");
        f.unchanged = kind == Some("unchanged");
        let path = path(&a);
        let query = field(&a, &["query", "pattern"]);
        let json = || serde_json::from_str::<Value>(output).unwrap_or_default();
        let subject = match t.name {
            "read" if !query.is_empty() => {
                f.category = Search;
                f.results = text_hits(t).map(|v| v.len());
                query
            }
            "read" | "Read" | "edit" | "Edit" | "write" | "Write" => {
                if matches!(t.name, "read" | "Read") {
                    let (body, notice) = page(output);
                    // Legacy text_read::page always terminates lines or emits a cursor;
                    // directory listings use join("\n"). Do not guess for external readers.
                    let directory = kind == Some("directory")
                        || kind.is_none()
                            && done
                            && !t.external
                            && t.name == "read"
                            && !f.image
                            && notice.is_none()
                            && !body.ends_with('\n')
                            && (!body.is_empty() || path == ".");
                    if directory {
                        f.category = Browse;
                        if !body.ends_with('…') {
                            f.results = Some(body.lines().count())
                        }
                    } else {
                        f.category = Read;
                        if done && !f.image && !body.is_empty() && !t.external {
                            let first = first_line(&a);
                            f.lines = Some((
                                first,
                                first.saturating_add(body.lines().count().saturating_sub(1)),
                            ));
                        }
                    }
                } else {
                    f.category = Modify;
                    if done {
                        f.changes = activity_code::stats(output)
                    }
                }
                // Older successful writes may be no-ops or lack a patch. A path
                // argument alone does not prove a file actually changed.
                let confirmed = match f.category {
                    Modify => {
                        matches!(kind, Some("created" | "modified"))
                            || (kind.is_none() && f.changes.is_some())
                    }
                    Read => !output.is_empty() || kind == Some("text") || f.image,
                    _ => false,
                };
                if confirmed && path.len() <= 4096 {
                    f.resource = path.to_owned()
                }
                base(path)
            }
            "fileChange" => {
                f.category = Modify;
                let changes = json();
                if done && let Some(changes) = changes.as_array() {
                    f.targets = changes
                        .iter()
                        .filter_map(|v| v["path"].as_str())
                        .filter(|s| !s.is_empty() && s.len() <= 4096)
                        .map(str::to_owned)
                        .collect();
                }
                if let Some(first) = f.targets.first() {
                    f.subject = single_line(base(first));
                    if f.targets.len() > 1 {
                        f.subject.push_str(&format!(" +{}", f.targets.len() - 1))
                    }
                }
                ""
            }
            "shell" | "Shell" | "bash" | "Bash" | "commandExecution" => {
                let command = t.command.unwrap_or_else(|| field(&a, &["command", "cmd"]));
                let facts = command_facts(t, command);
                f.command = Some(facts.kind);
                if done {
                    f.passed = facts.passed.filter(|&n| n > 0)
                }
                if let Some(search) = facts.search {
                    f.category = Search;
                    // rg/grep deliberately use exit 1 for a complete, empty search.
                    f.search_empty =
                        t.phase == Phase::Failed && search.count == Some(0) && !t.external;
                    if done || f.search_empty {
                        f.matches = search.count
                    }
                    f.subject = single_line(&search.query);
                } else {
                    f.category = Command
                }
                command
            }
            "search"
            | "grep"
            | "Grep"
            | "Glob"
            | "search_personal_history"
            | "search_attachment"
            | "search_directories" => {
                f.category = Search;
                if done {
                    let v = json();
                    f.results = [
                        "items",
                        "matches",
                        "untrusted_personal_history",
                        "results",
                        "directories",
                    ]
                    .iter()
                    .find_map(|k| v[*k].as_array().map(Vec::len))
                    .or_else(|| text_hits(t).map(|v| v.len()))
                }
                field(&a, &["query", "pattern", "name", "path"])
            }
            "web_search" | "WebSearch" | "webSearch" => {
                f.category = WebSearch;
                if done {
                    f.results = json()["results"].as_array().map(Vec::len)
                }
                query
            }
            "web_fetch" | "WebFetch" => {
                let url = field(&a, &["url"]);
                f.category = Page;
                f.domain = host(url);
                if !f.domain.is_empty() && url.len() <= 4096 {
                    f.resource = url.into()
                }
                if done && output.lines().nth(1) == Some(url) {
                    f.subject = single_line(output.lines().next().unwrap_or_default())
                }
                if f.subject.is_empty() {
                    f.subject = f.domain.clone()
                }
                url
            }
            "read_evidence" => {
                if let Some(n) = a["node"].as_i64() {
                    f.subject = format!("#{n}")
                }
                ""
            }
            "mcpToolCall" | "dynamicToolCall" => {
                f.domain = single_line(field(&a, &["server"]));
                field(&a, &["tool", "description"])
            }
            name if name.starts_with("mcp__") => {
                if let Some((server, method)) = name[5..].split_once("__") {
                    f.domain = single_line(server);
                    f.subject = single_line(&method.replace('_', " "))
                }
                &name[5..]
            }
            "read_attachment" => field(&a, &["member", "sheet", "id"]),
            "browse_directories" | "add_workspace" => path,
            "spawn_agent" | "start_session" | "send_message" | "send_agent_message"
            | "wait_agent" | "close_agent" | "subagent" | "Agent" | "Task" => {
                field(&a, &["description", "title", "role", "agent"])
            }
            _ => field(
                &a,
                &[
                    "description",
                    "tool",
                    "title",
                    "name",
                    "query",
                    "path",
                    "workspace",
                ],
            ),
        };
        if f.subject.is_empty() {
            f.subject = single_line(if subject.is_empty() {
                t.preview
            } else {
                subject
            })
        }
        f
    }
    pub(super) fn label(&self) -> &str {
        if self.description.is_empty() {
            &self.subject
        } else {
            &self.description
        }
    }
    pub(super) fn action<'a>(&self, name: &'a str) -> (I, &'a str) {
        if self.created {
            return (I::FilePen, tr("Create"));
        }
        if name.starts_with("mcp__") {
            return (I::Boxes, "MCP");
        }
        match self.category {
            Category::Browse => (I::Folder, tr("Browse")),
            Category::Search if self.command.is_some() || name == "read" => {
                (I::Search, tr("Search"))
            }
            Category::Command => (
                I::Terminal,
                tr(match self.command {
                    Some(Kind::Build) => "Build",
                    Some(Kind::Test) => "Test",
                    Some(Kind::List) => "List",
                    Some(Kind::Read) => "Read",
                    Some(Kind::Search) => "Search",
                    _ => "Action",
                }),
            ),
            Category::Page => (I::Globe, tr("Read page")),
            _ => tool_name(name),
        }
    }
    pub(super) fn meta(&self) -> String {
        if self.unchanged {
            return tr("No changes").into();
        }
        if self.image {
            return tr("Image").into();
        }
        if let Some((a, b)) = self.lines {
            return tr(if a == b {
                "Line {a}"
            } else {
                "Lines {a}–{b}"
            })
            .replace("{a}", &a.to_string())
            .replace("{b}", &b.to_string());
        }
        if let Some(n) = self.passed {
            return count(n, "1 test passed", "{n} tests passed");
        }
        if let Some(n) = self.matches {
            return count(n, "1 match", "{n} matches");
        }
        if let Some(n) = self.results {
            return count(n, "1 result", "{n} results");
        }
        if self.subject != self.domain {
            return self.domain.clone();
        }
        String::new()
    }
}

// Group only settled, homogeneous runs. A pending or unsuccessful invocation
// stays visible and cannot silently move inside an earlier disclosure.
pub(super) fn run_len(facts: &[Option<Rc<Fact>>]) -> usize {
    let Some(first) = facts.first().and_then(Option::as_deref) else {
        return 1;
    };
    if !matches!(
        first.category,
        Category::Read | Category::Page | Category::Search | Category::WebSearch | Category::Browse
    ) {
        return 1;
    }
    let n = facts
        .iter()
        .take_while(|f| {
            f.as_ref()
                .is_some_and(|f| f.category == first.category && f.done)
        })
        .count();
    if n >= 4 { n } else { 1 }
}
pub(super) fn summary<'a>(facts: impl Iterator<Item = &'a Fact>) -> String {
    use Category::*;
    let (mut files, mut changed, mut pages) = (HashSet::new(), HashSet::new(), HashSet::new());
    let (mut searches, mut commands, mut tests, mut dirs) = (0, 0, None, 0);
    for f in facts {
        if f.command == Some(Kind::Test) {
            tests = f.passed
        }
        if !f.done && !f.search_empty {
            continue;
        }
        changed.extend(f.targets.iter().map(String::as_str));
        let key = f.resource.as_str();
        match f.category {
            Read if !key.is_empty() => {
                files.insert(key);
            }
            Modify if !key.is_empty() => {
                changed.insert(key);
            }
            Page if !key.is_empty() => {
                pages.insert(key);
            }
            Search | WebSearch => searches += 1,
            Browse => dirs += 1,
            Command => {
                commands += 1;
            }
            _ => (),
        }
    }
    // Prefer outcomes over exploration; never sum re-runs of the same suite.
    let candidates = [
        (changed.len(), "Changed 1 file", "Changed {n} files"),
        (
            tests.unwrap_or_default(),
            "1 test passed",
            "{n} tests passed",
        ),
        (files.len(), "Read 1 file", "Read {n} files"),
        (searches, "1 search", "{n} searches"),
        (pages.len(), "Read 1 page", "Read {n} pages"),
        (dirs, "1 directory listing", "{n} directory listings"),
        (
            if tests.is_none() { commands } else { 0 },
            "Ran 1 command",
            "Ran {n} commands",
        ),
    ];
    candidates
        .into_iter()
        .filter(|(n, ..)| *n > 0)
        .take(2)
        .map(|(n, one, many)| count(n, one, many))
        .collect::<Vec<_>>()
        .join(" · ")
}

// Both the local memory index and Cell explorer return path:line: excerpt
// plus standalone path matches. Preserve path-only hits; never count notices.
pub(super) fn text_hits(t: Tool<'_>) -> Option<Vec<shell_facts::Hit>> {
    let out = t.output?;
    let text = match t.name {
        "read" => out.strip_prefix("Memory matches (data only):\n")?,
        "search" if out == "No matches in searched files." => return Some(vec![]),
        "search" if !out.trim_start().starts_with(['{', '[']) => out,
        _ => return None,
    };
    let mut hits = vec![];
    for line in text.lines().take(4096) {
        if line.starts_with("[continue at offset ")
            || line == "[some files skipped]"
            || line.starts_with("[Search truncated;")
        {
            continue;
        }
        let parts = line.split_once(": ").and_then(|(k, s)| {
            let (path, n) = k.rsplit_once(':')?;
            Some((path, Some(n.parse().ok()?), s))
        });
        if parts.is_none() && !text.ends_with('\n') && !text.ends_with(']') {
            return None;
        }
        let (path, line, text) = parts.unwrap_or((line, None, ""));
        hits.push(shell_facts::Hit {
            path: path.to_owned(),
            line,
            text: text.to_owned(),
        });
    }
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::{Category, Fact, Phase, Tool, count, run_len, summary, tr};
    use serde_json::json;
    use std::rc::Rc;

    fn tool<'a>(name: &'a str, raw: &'a str, output: &'a str) -> Tool<'a> {
        Tool {
            name,
            raw: Some(raw),
            preview: "",
            output: Some(output),
            phase: Phase::Done,
            command: None,
            ms: None,
            through: Some(5),
            call_node: None,
            preparing: false,
            image: false,
            external: false,
            receipt: None,
        }
    }

    #[test]
    fn descriptions_override_short_commands_and_search_queries_only_in_labels() {
        let cmd = Fact::from_tool(tool(
            "shell",
            r#"{"command":"pwd","description":"查看目录"}"#,
            "",
        ));
        assert_eq!(cmd.label(), "查看目录");
        assert_eq!(cmd.action("shell").1, tr("Action"));
        assert_eq!(cmd.subject, "pwd");
        let search = Fact::from_tool(tool(
            "shell",
            r#"{"command":"rg -n absent","description":"查找引用"}"#,
            "",
        ));
        assert_eq!(search.label(), "查找引用");
        assert_eq!(search.action("shell").1, tr("Search"));
        assert_eq!(search.subject, "absent");
        let fallback =
            Fact::from_tool(tool("shell", r#"{"command":"pwd","description":"  "}"#, ""));
        assert_eq!(fallback.label(), "pwd");
    }

    #[test]
    fn empty_receipts_are_not_interchangeable() {
        let read = tool("read", r#"{"path":"a"}"#, "");
        let dir = Fact::from_tool(Tool {
            receipt: Some(&json!({"file_kind":"directory"})),
            ..read
        });
        let text = Fact::from_tool(Tool {
            receipt: Some(&json!({"file_kind":"text"})),
            ..read
        });
        let legacy = Fact::from_tool(read);
        assert_eq!(dir.category, Category::Browse);
        assert_eq!(dir.results, Some(0));
        assert_eq!(text.lines, None);
        assert!(summary([&legacy].into_iter()).is_empty());
        assert_eq!(
            summary([&text, &text, &dir].into_iter()),
            format!("{} · {}", tr("Read 1 file"), tr("1 directory listing"))
        );
    }

    #[test]
    fn cursor_ranges_ignore_continuation_markers() {
        let f = Fact::from_tool(tool(
            "read",
            r#"{"path":"src/文.rs","cursor":"117:90000"}"#,
            "中文\n\nnext\n\n[continue at line 120]",
        ));
        assert_eq!(f.subject, "文.rs");
        assert_eq!(f.lines, Some((117, 119)));
        let f = Fact::from_tool(tool(
            "read",
            r#"{"offset":4}"#,
            "part\n[continue with cursor 4:9999]",
        ));
        assert_eq!(f.lines, Some((4, 4)));
    }

    #[test]
    fn only_confirmed_changes_and_latest_test_run_are_summarized() {
        let write = tool("write", r#"{"path":"a"}"#, "2 bytes written to a\n");
        let unknown = Fact::from_tool(write);
        let noop = Fact::from_tool(Tool {
            receipt: Some(&json!({"file_kind":"unchanged"})),
            ..write
        });
        let created = Fact::from_tool(Tool {
            receipt: Some(&json!({"file_kind":"created"})),
            ..write
        });
        let edit = Fact::from_tool(Tool {
            name: "edit",
            output: Some("2 bytes written to a\n--- a\n+++ a\n@@ -1 +1 @@\n-b\n+a\n"),
            ..write
        });
        assert!(summary([&unknown, &noop].into_iter()).is_empty());
        assert!(created.created && noop.unchanged);
        assert_eq!(edit.changes, Some((1, 1)));
        let read = Fact::from_tool(tool("read", r#"{"path":"b"}"#, "line\n"));
        let test = tool(
            "shell",
            r#"{"command":"cargo test"}"#,
            "test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
        );
        let passed = Fact::from_tool(test);
        assert_eq!(
            summary([&read, &edit, &created, &passed, &passed].into_iter()),
            format!(
                "{} · {}",
                tr("Changed 1 file"),
                count(5, "1 test passed", "{n} tests passed")
            )
        );
        let failed = Fact::from_tool(Tool {
            phase: Phase::Failed,
            ..test
        });
        assert_eq!(summary([&passed, &failed].into_iter()), tr("Ran 1 command"));
    }

    #[test]
    fn search_exit_one_requires_a_failed_local_receipt() {
        let rg = tool(
            "shell",
            r#"{"command":"rg -n absent"}"#,
            "Error: exit status: 1\n",
        );
        let empty = Fact::from_tool(Tool {
            phase: Phase::Failed,
            ..rg
        });
        assert_eq!(empty.matches, Some(0));
        assert_eq!(summary([&empty].into_iter()), tr("1 search"));
        for t in [
            rg,
            Tool {
                through: None,
                phase: Phase::Active,
                ..rg
            },
            Tool {
                external: true,
                phase: Phase::Failed,
                ..rg
            },
            Tool {
                phase: Phase::Failed,
                output: Some("Error: exit status: 2\n"),
                ..rg
            },
        ] {
            let f = Fact::from_tool(t);
            assert!(!f.search_empty && f.matches.is_none());
        }
    }

    #[test]
    fn batches_stop_at_non_tools_pending_calls_errors_and_edits() {
        let read = Some(Rc::new(Fact {
            category: Category::Read,
            done: true,
            ..Default::default()
        }));
        let mut facts = vec![read.clone(); 8];
        assert_eq!(run_len(&facts), 8);
        assert_eq!(run_len(&facts[..3]), 1);
        for boundary in [
            None,
            Some(Rc::new(Fact {
                category: Category::Read,
                ..Default::default()
            })),
            Some(Rc::new(Fact {
                category: Category::Modify,
                done: true,
                ..Default::default()
            })),
        ] {
            facts[4] = boundary;
            assert_eq!(run_len(&facts), 4);
            assert_eq!(run_len(&facts[4..]), 1);
        }
    }
}
