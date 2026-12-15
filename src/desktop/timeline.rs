//! The journal stays append-only. Rows reference it by session-local ordinal,
//! not log cursor or provider ID (only unique per reply).
//! The draft occupies the next ordinal until its atomic journal hand-off.
use cosmos_agent::{Block, Entry, Snapshot};
use std::{collections::HashMap, ops::Range};

// Card text is single-line. Only the optional lines and card count affect
// measurement. Resolve content from the latest snapshot, not a journal copy.
#[derive(PartialEq)]
struct Card {
    index: usize,
    result: bool,
    delivery: bool,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Part {
    Body(Range<usize>),
    Thought(Range<usize>),
    Tool {
        slot: usize,
        result: Option<usize>,
        preview: String,
    },
    Pending,
}
#[derive(Debug, PartialEq, Clone)]
pub struct Row {
    pub source: usize,
    pub part: Part,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Active,
    Waiting,
    Asking,
    Done,
    Failed,
    Cancelled,
    Unknown,
}

pub struct Tool<'a> {
    pub name: &'a str,
    pub preview: &'a str,
    pub raw: Option<&'a str>,
    pub command: Option<&'a str>,
    pub output: Option<&'a str>,
    pub ms: Option<i64>,
    pub through: Option<i64>,
    pub call_node: Option<i64>,
    pub phase: Phase,
    pub preparing: bool,
}

fn settled(e: &Entry) -> Phase {
    if e.data["cancelled"] == true {
        Phase::Cancelled
    } else if e.data["failed"] == true || matches!(e.kind.as_str(), "error" | "partial") {
        Phase::Failed
    } else {
        Phase::Done
    }
}

impl Row {
    pub fn phase(&self, s: &Snapshot) -> Phase {
        s.entries.get(self.source).map_or(Phase::Active, settled)
    }
    pub fn entry<'a>(&self, s: &'a Snapshot) -> Option<&'a Entry> {
        s.entries.get(self.source).or(s.live.draft.as_ref())
    }
    pub fn matches(&self, s: &Snapshot, seq: i64) -> bool {
        self.entry(s).is_some_and(|e| e.id == seq)
            || matches!(self.part,
            Part::Tool { result:Some(n), .. } if s.entries[n].id == seq)
    }
}

pub fn single_line(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.chars().take(1024) {
        if c.is_whitespace() || c.is_control() {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if out.len() >= 720 || text.len() > 1024 && text.chars().nth(1024).is_some() {
        out.truncate(out.floor_char_boundary(720.min(out.len())));
        out.push('…');
    }
    out
}

// Only inspect completed top-level JSON strings. A path/description usually
// precedes a much larger command or file; do not parse that payload on each tick.
fn preview(raw: &str) -> String {
    fn string(input: &mut &str) -> Option<String> {
        let mut parser = serde_json::Deserializer::from_str(input).into_iter::<String>();
        let value = parser.next()?.ok()?;
        *input = input[parser.byte_offset()..].trim_start();
        Some(value)
    }
    let Some(mut rest) = raw.trim_start().strip_prefix('{') else {
        return String::new();
    };
    let mut summary = String::new();
    while let Some(key) = string(&mut rest) {
        let Some(value) = rest.strip_prefix(':') else {
            break;
        };
        rest = value.trim_start();
        if matches!(
            key.as_str(),
            "description" | "path" | "query" | "url" | "command"
        ) {
            let Some(text) = string(&mut rest) else { break };
            let line = single_line(&text);
            if !line.is_empty() {
                if key != "command" {
                    return line;
                }
                summary = line;
            }
        } else {
            let mut parser =
                serde_json::Deserializer::from_str(rest).into_iter::<serde::de::IgnoredAny>();
            if !matches!(parser.next(), Some(Ok(_))) {
                break;
            }
            rest = rest[parser.byte_offset()..].trim_start();
        }
        let Some(next) = rest.strip_prefix(',') else {
            break;
        };
        rest = next;
    }
    summary
}

fn parts(e: &Entry) -> Vec<Block> {
    serde_json::from_value(e.data["blocks"].clone()).unwrap_or_default()
}

#[derive(Default)]
pub struct Timeline {
    pub rows: Vec<Row>,
    pub users: Vec<usize>,
    committed: usize,
    tail: Option<usize>,
    cards: HashMap<i64, Vec<Card>>,
}
impl Timeline {
    pub fn tasks<'a>(
        &'a self,
        s: &'a Snapshot,
        e: &Entry,
    ) -> impl Iterator<Item = &'a cosmos_agent::Task> {
        let node = e.id;
        let input = matches!(e.kind.as_str(), "user" | "peer" | "wake");
        self.cards
            .get(&node)
            .filter(move |_| input)
            .into_iter()
            .flatten()
            .filter_map(move |card| s.tasks.get(card.index))
            .filter(move |task| task.source == s.id && task.source_node == node)
    }

    fn update_cards(&mut self, s: &Snapshot, first: usize) -> usize {
        let mut cards = HashMap::<i64, Vec<Card>>::new();
        if !s.tasks.is_empty()
            && s.sessions
                .iter()
                .any(|session| session.id == s.id && session.personal)
        {
            for (index, task) in s.tasks.iter().enumerate() {
                if task.source == s.id && task.source_node > 0 {
                    cards.entry(task.source_node).or_default().push(Card {
                        index,
                        result: !task.result.is_empty(),
                        delivery: task.delivery.is_some(),
                    });
                }
            }
        }
        if cards == self.cards {
            return first;
        }
        let old = std::mem::replace(&mut self.cards, cards);
        self.rows[..first]
            .iter()
            .position(|row| {
                let node = s.entries[row.source].id;
                old.get(&node) != self.cards.get(&node)
            })
            .unwrap_or(first)
    }

    /// Revisit only the draft, or the last call group when results arrive.
    /// Returns the first row whose measured height may have changed.
    pub fn update(&mut self, s: &Snapshot) -> usize {
        let mut start = self.committed.min(s.entries.len());
        if start > 0 && s.entries[start - 1].kind == "command" {
            start -= 1;
        } else if s.entries.get(start).is_some_and(|e| e.kind == "tool") {
            while start > 0 && s.entries[start - 1].kind == "tool" {
                start -= 1;
            }
            start = start.saturating_sub(1);
        }
        // Native tools may span an intervening approval or other tool batch.
        // Revisit the corresponding call group by id rather than pairing the
        // result with a stale invocation on an earlier turn.
        for e in s.entries[self.committed.min(s.entries.len())..]
            .iter()
            .filter(|e| e.kind == "tool" && e.data["external"] == true)
        {
            if let Some(owner) = s.entries[..start].iter().rposition(|a| {
                a.data["calls"]
                    .as_array()
                    .is_some_and(|calls| calls.iter().any(|c| c["id"] == e.data["id"]))
            }) {
                start = start.min(owner);
            }
        }
        let first = self.rows.partition_point(|r| r.source < start);
        self.rows.truncate(first);
        self.users
            .truncate(self.users.partition_point(|&ix| ix < first));
        self.committed = s.entries.len();
        let mut pending = std::collections::HashMap::new();
        for (offset, e) in s.entries[start..]
            .iter()
            .chain(s.live.draft.iter())
            .enumerate()
        {
            let source = start + offset;
            if matches!(e.kind.as_str(), "output" | "partial" | "error")
                && source > 0
                && s.entries[source - 1].kind == "command"
                && let Some(Row {
                    part: Part::Tool { result, .. },
                    ..
                }) = self.rows.last_mut()
            {
                *result = Some(source);
                continue;
            }
            if e.kind == "tool" {
                if let Some(ix) = e.data["id"].as_str().and_then(|id| pending.remove(id))
                    && let Some(Row {
                        part: Part::Tool { result, .. },
                        ..
                    }) = self.rows.get_mut(ix)
                {
                    *result = Some(source);
                } else {
                    self.rows.push(Row {
                        source,
                        part: Part::Tool {
                            slot: 0,
                            result: Some(source),
                            preview: preview(e.data["args"].as_str().unwrap_or_default()),
                        },
                    });
                }
                continue;
            }
            if !e.data["executor"].as_str().is_some_and(|v| v != "cell") {
                pending.clear();
            }
            self.tail = Some(source);
            if e.kind == "command" {
                self.rows.push(Row {
                    source,
                    part: Part::Tool {
                        slot: 0,
                        result: None,
                        preview: single_line(&e.text),
                    },
                });
                continue;
            }
            let before = self.rows.len();
            if e.kind == "user" {
                self.users.push(before);
            }
            if matches!(e.kind.as_str(), "assistant" | "summary" | "partial") {
                for block in parts(e) {
                    let part = match block {
                        Block::Text(r) if e.text.get(r.clone()).is_some() => Part::Body(r),
                        Block::Thought(r)
                            if e.data["reasoning"]
                                .as_str()
                                .and_then(|t| t.get(r.clone()))
                                .is_some() =>
                        {
                            Part::Thought(r)
                        }
                        Block::Call(slot) if e.data["calls"][slot].is_object() => {
                            let call = &e.data["calls"][slot];
                            if let Some(id) = call["id"].as_str() {
                                pending.insert(id, self.rows.len());
                            }
                            Part::Tool {
                                slot,
                                result: None,
                                preview: if call["name"] == "ask_user" && source < self.committed {
                                    call["arguments"]
                                        .as_str()
                                        .and_then(|raw| {
                                            cosmos_agent::ask::Questions::parse(raw).ok()
                                        })
                                        .map(|input| single_line(&input.questions[0].question))
                                        .unwrap_or_default()
                                } else {
                                    preview(call["arguments"].as_str().unwrap_or_default())
                                },
                            }
                        }
                        _ => continue,
                    };
                    self.rows.push(Row { source, part });
                }
            }
            if self.rows.len() == before {
                let part = if source == self.committed && e.text.is_empty() {
                    Part::Pending
                } else {
                    Part::Body(0..e.text.len())
                };
                self.rows.push(Row { source, part });
            }
        }
        // Context extensions can report progress before streaming starts.
        if s.live.draft.is_none()
            && s.live.tools.is_empty()
            && !s.live.action.is_empty()
            && !s.entries.last().is_some_and(|e| e.kind == "command")
        {
            self.rows.push(Row {
                source: self.committed,
                part: Part::Pending,
            });
        }
        let first = self.update_cards(s, first);
        if !s.live.tools.is_empty()
            && let Some(tail) = self.tail
        {
            return first.min(self.rows.partition_point(|r| r.source < tail));
        }
        first
    }

    pub fn default_open(&self, i: usize, s: &Snapshot, expand_tools: bool) -> bool {
        let Some(row) = self.rows.get(i) else {
            return false;
        };
        let Part::Tool { slot, .. } = row.part else {
            return false;
        };
        if let Some(e) = row.entry(s)
            && e.data["calls"][slot]["name"] == "ask_user"
        {
            return s.live.question.is_some()
                && e.data["calls"][slot]["nodeId"].as_i64() == s.live.question;
        }
        expand_tools
    }

    pub fn question_row(&self, s: &Snapshot, node: i64) -> Option<usize> {
        self.rows.iter().rposition(|r| matches!(r.part, Part::Tool {slot,..} if r.entry(s).is_some_and(|e|e.data["calls"][slot]["nodeId"] == node)))
    }

    /// A provider may reuse the same ID in the next answer. Never let a
    /// later invocation light up an interrupted call in an earlier group.
    pub fn tool<'a>(&'a self, ix: usize, s: &'a Snapshot, running: bool) -> Tool<'a> {
        let row = &self.rows[ix];
        let Part::Tool {
            slot,
            result,
            preview,
        } = &row.part
        else {
            unreachable!()
        };
        let e = row.entry(s).unwrap();
        let call = if e.kind == "tool" {
            &e.data
        } else {
            &e.data["calls"][*slot]
        };
        let manual = e.kind == "command";
        let tail = self.tail == Some(row.source);
        let out = result.map(|n| &s.entries[n]);
        let active = if !tail || out.is_some() {
            None
        } else if manual && s.live.action == "Shell" {
            Some(s.live.text.as_str())
        } else {
            call["id"]
                .as_str()
                .and_then(|id| s.live.tools.get(id))
                .map(String::as_str)
        };
        let preparing = row.source == s.entries.len();
        let phase = if let Some(o) = out {
            settled(o)
        } else if preparing || e.kind == "partial" {
            row.phase(s)
        } else if s.live.question.is_some() && call["nodeId"].as_i64() == s.live.question {
            Phase::Asking
        } else if active.is_some() {
            Phase::Active
        } else if tail && running {
            Phase::Waiting
        } else {
            Phase::Unknown
        };
        Tool {
            name: if manual {
                "shell"
            } else {
                call["name"].as_str().unwrap_or_default()
            },
            preview,
            raw: call["arguments"].as_str().or(call["args"].as_str()),
            command: manual.then_some(e.text.as_str()),
            output: out.map(|o| o.text.as_str()).or(active),
            ms: out.and_then(|o| o.data["ms"].as_i64()),
            through: out.map(|o| o.id),
            call_node: call["nodeId"].as_i64(),
            phase,
            preparing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cards_follow_personal_inputs_and_invalidate_only_changed_layouts() {
        let mut timeline = Timeline::default();
        let mut s = Snapshot {
            id: "home".into(),
            sessions: vec![cosmos_agent::Session {
                id: "home".into(),
                personal: true,
                ..Default::default()
            }],
            entries: ["user", "peer", "wake", "assistant"]
                .into_iter()
                .enumerate()
                .map(|(i, kind)| Entry {
                    kind: kind.into(),
                    id: 10 + i as i64,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let task = |source: &str, source_node| cosmos_agent::Task {
            source: source.into(),
            source_node,
            state: "running".into(),
            ..Default::default()
        };
        timeline.update(&s);
        s.tasks = vec![
            task("other", 10),
            task("home", 11),
            task("home", 12),
            task("home", 13),
        ];
        assert_eq!(timeline.update(&s), 1);
        assert_eq!(timeline.users, [0]);
        assert_eq!(
            s.entries
                .iter()
                .map(|e| timeline.tasks(&s, e).count())
                .collect::<Vec<_>>(),
            [0, 1, 1, 0]
        );
        s.tasks[2].state = "waiting".into();
        assert_eq!(timeline.update(&s), 4);
        assert_eq!(
            timeline.tasks(&s, &s.entries[2]).next().unwrap().state,
            "waiting"
        );
        s.tasks[2].result = "done".into();
        assert_eq!(timeline.update(&s), 2);
        s.tasks[2].delivery = Some(Default::default());
        assert_eq!(timeline.update(&s), 2);
        s.tasks.extend([task("home", 10), task("home", 10)]);
        assert_eq!(timeline.update(&s), 0);
        assert_eq!(timeline.tasks(&s, &s.entries[0]).count(), 2);
        s.sessions[0].personal = false;
        assert_eq!(timeline.update(&s), 0);
        assert_eq!(timeline.tasks(&s, &s.entries[0]).count(), 0);
    }

    #[test]
    fn preview_handles_incomplete_and_nested_arguments_without_exposing_json() {
        assert_eq!(
            preview(r#"{"path":"目录\\a.rs","content":"not done"#),
            r"目录\a.rs"
        );
        assert_eq!(
            preview(r#"{"foo":{"command":"nested"}, "description":"检查\r\n\t状态", "command":""#),
            "检查 状态"
        );
        assert_eq!(preview(r#"{"description":"incomplete"#), "");
        assert_eq!(
            preview(r#"{"args":"private","command":"echo 你好\n\n exit 1"}"#),
            "echo 你好 exit 1"
        );
        assert_eq!(
            preview(r#"{"command":"echo hi","description":"test"}"#),
            "test"
        );
        assert_eq!(preview(r#"{"args":[{"path":"private"}]}"#), "");
        let summary = single_line(&"😃\t字\u{2028}\r\n".repeat(30000));
        assert!(summary.len() <= 723 && summary.ends_with('…'));
        assert!(!summary.chars().any(|c| c.is_whitespace() && c != ' '));
    }

    #[test]
    fn incremental_matches_replay_with_sparse_seq_and_reused_calls() {
        let mut t = Timeline::default();
        let mut s = Snapshot::default();
        let mut reply = Entry {
            kind: "assistant".into(),
            text: "先后".into(),
            data: json!({
                "reasoning":"想", "blocks":[Block::Text(0..3),Block::Call(0),Block::Thought(0..3),Block::Call(1),Block::Text(3..6)],
                "calls":[{"id":"a","name":"read","arguments":"{}"},{"id":"b","name":"shell","arguments":"{}"}]
            }),
            ..Default::default()
        };
        s.live.draft = Some(reply.clone());
        t.update(&s);
        let draft_rows = t.rows.clone();
        reply.id = 70;
        s.entries.push(reply.clone());
        s.live.draft = None;
        s.live.tools.insert("a".into(), "first".into());
        s.live.tools.insert("b".into(), "second".into());
        t.update(&s);
        assert_eq!(draft_rows, t.rows);
        assert_eq!(t.update(&s), 0);
        assert_eq!(t.tool(1, &s, true).output, Some("first"));
        assert_eq!(t.tool(3, &s, true).output, Some("second"));
        let result = |id: &str, seq| Entry {
            id: seq,
            kind: "tool".into(),
            data: json!({"id":id}),
            ..Default::default()
        };
        s.entries.push(result("b", 83));
        s.live.tools.remove("b");
        t.update(&s);
        assert_eq!(t.rows.len(), 5);
        assert!(t.rows[3].matches(&s, 83));
        assert_eq!(t.tool(1, &s, true).phase, Phase::Active);
        assert_eq!(t.tool(3, &s, true).phase, Phase::Done);
        assert!(matches!(t.rows[1].part, Part::Tool { result: None, .. }));
        s.entries.push(result("a", 95));
        s.live.tools.clear();
        t.update(&s);
        assert!(t.rows[1].matches(&s, 95));
        reply.id = 110;
        s.entries.push(reply);
        s.entries.push(result("a", 155));
        t.update(&s);
        assert_eq!(t.rows.len(), 10);
        assert!(t.rows[6].matches(&s, 155));
        assert_eq!(t.tool(8, &s, true).phase, Phase::Waiting);
        assert_eq!(t.tool(8, &s, false).phase, Phase::Unknown);
        assert!(!t.rows[1].matches(&s, 155));
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.rows, replay.rows);
    }

    #[test]
    fn rail_tracks_active_users_not_calls_answers_or_streaming_rows() {
        let mut s = Snapshot::default();
        let mut t = Timeline::default();
        for i in 0..1500 {
            let id = i * 7 + 1;
            s.entries.push(Entry {
                id,
                kind: "user".into(),
                data: json!({"context":["update"]}),
                ..Default::default()
            });
            s.entries.push(Entry { id:id+1,kind:"assistant".into(),data:json!({"blocks":[Block::Call(0)],"calls":[{"name":"ask_user","nodeId":id+2,"id":"reused"}]}),..Default::default() });
            s.live.question = Some(id + 2);
            t.update(&s);
            assert_eq!(t.tool(t.rows.len() - 1, &s, true).phase, Phase::Asking);
            assert!(t.default_open(t.rows.len() - 1, &s, false));
            s.live.question = None;
            assert!(!t.default_open(t.rows.len() - 1, &s, true));
            s.entries.push(Entry {
                id: id + 3,
                kind: "tool".into(),
                data: json!({"id":"reused"}),
                ..Default::default()
            });
            s.live.draft = Some(Entry::default());
            t.update(&s);
            s.live.draft = None;
        }
        assert_eq!(t.users, (0..3000).step_by(2).collect::<Vec<_>>());
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.users, replay.users);
        s.entries.truncate(3);
        let mut branch = Timeline::default();
        branch.update(&s);
        assert_eq!(branch.users, vec![0]);
    }

    #[test]
    fn draft_only_updates_skip_history_and_manual_command_settles_in_place() {
        let mut s = Snapshot::default();
        let mut t = Timeline::default();
        s.entries.resize(
            20_000,
            Entry {
                kind: "user".into(),
                ..Default::default()
            },
        );
        s.entries.push(Entry {
            kind: "command".into(),
            text: "echo hello\necho 世界".into(),
            ..Default::default()
        });
        s.live.action = "Shell".into();
        t.update(&s);
        assert_eq!(t.rows.len(), 20001);
        s.live.action.clear();
        s.entries.push(Entry {
            kind: "output".into(),
            id: 50001,
            ..Default::default()
        });
        assert_eq!(t.update(&s), 20000);
        assert_eq!(t.rows.len(), 20001);
        assert!(t.rows[20000].matches(&s, 50001));
        s.live.draft = Some(Entry {
            kind: "assistant".into(),
            text: "ok".into(),
            ..Default::default()
        });
        for _ in 0..10 {
            assert_eq!(t.update(&s), 20001);
        }
        assert_eq!(t.rows.len(), 20002);
    }
}
