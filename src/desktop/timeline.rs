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
    notified: bool,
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
    // One disclosure per run of non-interactive work within a reply.
    Work(Vec<Row>),
    Chat {
        result: usize,
        ordinal: usize,
        text: String,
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

#[derive(Clone, Copy)]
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
    pub image: bool,
    pub external: bool,
    pub receipt: Option<&'a serde_json::Value>,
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
        match self.part {
            Part::Chat { result, .. } => s.entries.get(result),
            _ => s.entries.get(self.source).or(s.live.draft.as_ref()),
        }
    }
    pub fn matches(&self, s: &Snapshot, seq: i64) -> bool {
        self.entry(s).is_some_and(|e| e.id == seq)
            || matches!(self.part, Part::Chat { .. } if s.entries[self.source].id == seq)
            || matches!(&self.part, Part::Work(rows) if rows.iter().any(|row| row.matches(s, seq)
                || matches!(row.part, Part::Tool {slot,..} if row.entry(s).is_some_and(|e|e.data["calls"][slot]["nodeId"] == seq))))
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
    extract(raw, false)
}

// Never fall back to a path, command, prompt, or URL in a personal pill.
fn purpose(raw: &str) -> String {
    extract(raw, true)
}

fn extract(raw: &str, purpose_only: bool) -> String {
    fn string(input: &mut &str) -> Option<String> {
        let mut parser = serde_json::Deserializer::from_str(input).into_iter::<String>();
        let value = parser.next()?.ok()?;
        *input = input[parser.byte_offset()..].trim_start();
        Some(value)
    }
    let Some(mut rest) = raw.trim_start().strip_prefix('{').map(str::trim_start) else {
        return String::new();
    };
    let mut summary = String::new();
    while let Some(key) = string(&mut rest) {
        let Some(value) = rest.strip_prefix(':') else {
            break;
        };
        rest = value.trim_start();
        if key == "description"
            || (!purpose_only && matches!(key.as_str(), "path" | "query" | "url" | "command"))
        {
            let Some(text) = string(&mut rest) else { break };
            let line = single_line(&text);
            if !line.is_empty() {
                if key == "description" {
                    return line
                        .chars()
                        .take(cosmos_agent::ACTIVITY_LABEL_LIMIT)
                        .collect();
                }
                if summary.is_empty() {
                    summary = line;
                }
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

#[derive(PartialEq)]
enum UpdateKind {
    Structure,
    Stream,
    Detail,
}

#[derive(Default)]
pub struct Timeline {
    pub rows: Vec<Row>,
    pub users: Vec<usize>,
    pub read_head: Option<i64>,
    pub unread: Option<usize>,
    // Ordered by projected row, not by timestamp or tool invocation ID.
    messages: Vec<(usize, i64)>,
    // Unlike timestamp separators, counts include live text and undated bubbles.
    message_rows: Vec<usize>,
    personal: bool,
    committed: usize,
    tail: Option<usize>,
    cards: HashMap<i64, Vec<Card>>,
    // One inline disclosure per parent run, independent of task completion order.
    pub child_runs: HashMap<usize, Vec<i64>>,
    child_nodes: Vec<(i64, i64, bool)>,
    // The journal ordinal and slot survive draft hand-off and reused call IDs.
    // Thought ranges grow at the end while streaming. Their start is stable,
    // and in a separate namespace from tool slots in the same response.
    pub thought_choices: HashMap<(usize, usize), bool>,
    pub tool_choices: HashMap<(usize, usize), bool>,
    pub activities: crate::view::ActivityCache,
    pub groups: HashMap<(usize, usize), bool>,
    pub pages: HashMap<(usize, usize, &'static str), usize>,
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
        if self.personal && !s.tasks.is_empty() {
            for (index, task) in s.tasks.iter().enumerate() {
                if task.source == s.id && task.source_node > 0 {
                    cards.entry(task.source_node).or_default().push(Card {
                        index,
                        result: task.finished() && !task.follow_up_blocked,
                        notified: task.notified,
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
                let changed = |member: &Row| {
                    let node = s.entries[member.source].id;
                    old.get(&node) != self.cards.get(&node)
                };
                match &row.part {
                    Part::Work(group) => group.iter().any(changed),
                    _ => changed(row),
                }
            })
            .unwrap_or(first)
    }

    fn index_children(&mut self, s: &Snapshot, first: usize) -> usize {
        if self.child_nodes.iter().copied().eq(s
            .subagents
            .iter()
            .map(|c| (c.parent_run, c.node, c.state == "running")))
        {
            return first;
        }
        self.child_nodes = s
            .subagents
            .iter()
            .map(|c| (c.parent_run, c.node, c.state == "running"))
            .collect();
        let old = std::mem::take(&mut self.child_runs);
        let mut anchors = HashMap::new();
        for &(run, node, _) in &self.child_nodes {
            // The Host folds call nodes into assistant entries. Find the source
            // by ordered node id, then resolve the precise work group by slot.
            let Some(source) = s.entries.partition_point(|e| e.id <= node).checked_sub(1) else {
                continue;
            };
            let end = self.rows.partition_point(|row| row.source <= source);
            let start = self.rows[..end]
                .partition_point(|row| row.source < source)
                .saturating_sub(1);
            let owner = self.rows[start..end]
                .iter()
                .rposition(|row| row.matches(s, node))
                .map(|ix| start + ix)
                // Native observations need not include a parent tool call.
                .or_else(|| self.rows[..end].iter().rposition(|row| row.matches(s, run)));
            if let Some(ix) = owner {
                anchors
                    .entry(run)
                    .and_modify(|i: &mut usize| *i = (*i).min(ix))
                    .or_insert(ix);
            }
        }
        for (run, ix) in anchors {
            self.child_runs.entry(ix).or_default().push(run);
        }
        for runs in self.child_runs.values_mut() {
            runs.sort_unstable();
        }
        old.keys()
            .chain(self.child_runs.keys())
            .copied()
            .min()
            .unwrap_or(first)
            .min(first)
    }

    /// Return the previous real message time and this message's own time.
    /// Offscreen rows and internal activity must not change the boundary.
    pub fn message_times(&self, ix: usize) -> Option<(Option<i64>, i64)> {
        let pos = self
            .messages
            .binary_search_by_key(&ix, |&(row, _)| row)
            .ok()?;
        Some((
            pos.checked_sub(1).map(|p| self.messages[p].1),
            self.messages[pos].1,
        ))
    }

    pub fn messages_from(&self, first: usize) -> usize {
        self.message_rows.len() - self.message_rows.partition_point(|&row| row < first)
    }

    fn index_messages(&mut self, s: &Snapshot, first: usize) {
        self.message_rows
            .truncate(self.message_rows.partition_point(|&row| row < first));
        self.messages
            .truncate(self.messages.partition_point(|&(row, _)| row < first));
        // Reprojection starts at a source boundary (or its preceding work group).
        let mut last_body = None;
        for (ix, row) in self.rows.iter().enumerate().skip(first) {
            let Some(e) = row.entry(s) else { continue };
            match &row.part {
                Part::Chat { .. } => self.message_rows.push(ix),
                Part::Body(range)
                    if e.kind == "user" || (e.kind == "assistant" && !range.is_empty()) =>
                {
                    // One reply may have several text blocks around tool calls.
                    if last_body != Some(row.source) {
                        last_body = Some(row.source);
                        self.message_rows.push(ix);
                    }
                }
                _ => continue,
            }
            if row.source < self.committed
                && e.at > 0
                && chrono::DateTime::from_timestamp_millis(e.at).is_some()
            {
                self.messages.push((ix, e.at));
            }
        }
    }

    // Pair calls before folding. Keep the first source as the disclosure's
    // anchor and each member's source for result lookup and tail retraction.
    fn project_chat(&mut self, s: &Snapshot, first: usize) -> usize {
        let mut dirty = first;
        let tail = self.rows.split_off(first);
        for row in tail {
            let source = row.source;
            if self.personal
                && let Part::Tool {
                    result: Some(result),
                    ..
                } = row.part
                && let Some(messages) = cosmos_agent::chat_messages(&s.entries[result])
            {
                self.rows
                    .extend(messages.into_iter().enumerate().map(|(ordinal, text)| Row {
                        source,
                        part: Part::Chat {
                            result,
                            ordinal,
                            text,
                        },
                    }));
                continue;
            }
            let entry = row.entry(s);
            let wake = entry.is_some_and(|e| e.kind == "wake");
            let work = match row.part {
                Part::Thought(_) => true,
                Part::Body(_) => wake || entry.is_some_and(|e| e.kind == "summary"),
                Part::Tool { slot, .. } => {
                    entry.is_some_and(|e| e.data["calls"][slot]["name"] != "ask_user")
                }
                _ => false,
            };
            let index = self.rows.len();
            // A wait is part of the replaceable draft suffix, never a receipt.
            // Keep standalone Host progress outside work (it may have details).
            let wait = matches!(row.part, Part::Pending)
                && (s.live.text.is_empty() || s.live.draft.is_some());
            // Each manually submitted command is a separate run. A pause between
            // submissions isn't agent time, nor should the next submission reopen it.
            if (work || wait)
                && !entry.is_some_and(|e| e.kind == "command")
                && let Some(Row {
                    part: Part::Work(group),
                    ..
                }) = self.rows.last_mut()
                && !group[0].entry(s).is_some_and(|e| e.kind == "command")
                && (if wake {
                    group[0].entry(s).is_some_and(|e| e.kind == "wake")
                } else {
                    !matches!(row.part, Part::Body(_)) && !matches!(group[0].part, Part::Body(_))
                })
            {
                group.push(row);
                dirty = dirty.min(index - 1);
            } else if work {
                self.rows.push(Row {
                    source,
                    part: Part::Work(vec![row]),
                });
            } else {
                if entry.is_some_and(|e| e.kind == "user") {
                    self.users.push(self.rows.len());
                }
                self.rows.push(row);
            }
        }
        // Session.last is a log cursor, not an entry ID. Only mark a boundary
        // on the path that was actually read, never on an unrelated branch.
        if let Some(head) = self.read_head.take()
            && head > 0
            && let Some(pos) = s.entries.partition_point(|e| e.id <= head).checked_sub(1)
        {
            // Running sessions can have a call node as Head. It is folded
            // into its assistant entry by the Host, not a separate entry.
            let read = &s.entries[pos];
            if read.id == head
                || read.data["calls"].as_array().is_some_and(|calls| {
                    calls
                        .iter()
                        .any(|call| call["nodeId"].as_i64() == Some(head))
                })
            {
                self.unread = self.rows.iter().position(|r| match r.part {
                    Part::Chat { result, .. } => result > pos,
                    Part::Work(ref group) => group
                        .iter()
                        .any(|item| item.source > pos && item.source < s.entries.len()),
                    _ => r.source > pos && r.source < s.entries.len(),
                });
            }
        }
        dirty
    }

    #[cfg(test)]
    pub fn update(&mut self, s: &Snapshot) -> usize {
        self.update_for_host(s, true)
    }

    /// Revisit only the draft, or the last call group when results arrive.
    /// Returns the first row whose measured height may have changed.
    pub fn update_for_host(&mut self, s: &Snapshot, local: bool) -> usize {
        let chat = local && s.sessions.iter().any(|v| v.id == s.id && v.personal);
        self.update_tail(s, chat, UpdateKind::Structure)
    }
    // Stream patches cannot change session identity or personal routing.
    pub fn update_live(&mut self, s: &Snapshot) -> usize {
        self.update_tail(s, self.personal, UpdateKind::Stream)
    }
    /// Read-only child transcript: keep each step independently virtualized,
    /// while sharing the exact same block validation and call/result pairing.
    pub fn update_detail(&mut self, s: &Snapshot) -> usize {
        self.update_tail(s, false, UpdateKind::Detail)
    }
    fn update_tail(&mut self, s: &Snapshot, chat: bool, update: UpdateKind) -> usize {
        if self.personal != chat {
            self.personal = chat;
            self.messages.clear();
            self.message_rows.clear();
            self.committed = 0;
            self.tail = None;
            self.unread = None;
        }
        let old_len = self.rows.len();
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
        let mut dirty = first;
        // The retained prefix may end halfway through a multi-response
        // group. Remove only the mutable suffix, including the old draft.
        if let Some(Row {
            part: Part::Work(group),
            ..
        }) = self.rows.last_mut()
        {
            let keep = group.partition_point(|r| r.source < start);
            if keep != group.len() {
                group.truncate(keep);
                dirty -= 1;
            }
        }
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
            if matches!(
                e.kind.as_str(),
                "subagent" | cosmos_agent::subagent::native::KIND
            ) {
                continue;
            }
            if chat
                && e.kind == "summary"
                && e.data["epoch"] == 1
                && matches!(e.data["reason"].as_str(), Some("idle" | "window"))
            {
                continue;
            }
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
                            preview: if chat {
                                purpose(e.data["args"].as_str().unwrap_or_default())
                            } else {
                                preview(e.data["args"].as_str().unwrap_or_default())
                            },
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
                        preview: if chat {
                            String::new()
                        } else {
                            single_line(&e.text)
                        },
                    },
                });
                continue;
            }
            let before = self.rows.len();
            let mut empty_thought = false;
            if matches!(e.kind.as_str(), "assistant" | "summary" | "partial") {
                let mut blocks = parts(e);
                // Public traces can omit block metadata together with private
                // reasoning. Pair portable calls before their results arrive.
                if update == UpdateKind::Detail
                    && blocks.is_empty()
                    && let Some(calls) = e.data["calls"].as_array()
                {
                    if !e.text.is_empty() {
                        blocks.push(Block::Text(0..e.text.len()));
                    }
                    blocks.extend((0..calls.len()).map(Block::Call));
                }
                for block in blocks {
                    let part = match block {
                        Block::Text(r) if e.text.get(r.clone()).is_some() => Part::Body(r),
                        Block::Thought(r)
                            if e.data["reasoning"]
                                .as_str()
                                .and_then(|t| t.get(r.clone()))
                                .is_some_and(|text| !text.trim().is_empty()) =>
                        {
                            Part::Thought(r)
                        }
                        Block::Thought(_) => {
                            empty_thought = true;
                            continue;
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
                                } else if chat {
                                    purpose(call["arguments"].as_str().unwrap_or_default())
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
                if source < self.committed
                    && e.kind == "assistant"
                    && e.text.is_empty()
                    && empty_thought
                {
                    continue;
                }
                let part = if source == self.committed && e.text.is_empty() {
                    Part::Pending
                } else {
                    Part::Body(0..e.text.len())
                };
                self.rows.push(Row { source, part });
            }
        }
        // Context extensions can report progress before streaming starts.
        if update != UpdateKind::Detail
            && s.live.draft.is_none()
            && s.live.tools.is_empty()
            && !s.live.action.is_empty()
            && !s.entries.last().is_some_and(|e| e.kind == "command")
        {
            self.rows.push(Row {
                source: self.committed,
                part: Part::Pending,
            });
        }
        let mut first = if update == UpdateKind::Detail {
            dirty
        } else {
            dirty.min(self.project_chat(s, first))
        };
        // The Host clears live tools before publishing the next draft. Bridge
        // that frame so auto-open work doesn't fold and immediately reopen.
        if s.live.draft.is_none()
            && s.live.question.is_none()
            && s.live.tools.is_empty()
            && s.live.action.is_empty()
            && let Some(Row {
                part: Part::Work(group),
                ..
            }) = self.rows.last_mut()
            && let Some(last) = group.last()
            && matches!(
                last.part,
                Part::Tool {
                    result: Some(_),
                    ..
                }
            )
            && last.entry(s).is_some_and(|e| e.kind == "assistant")
            && s.sessions
                .iter()
                .any(|v| v.id == s.id && v.state == "running")
        {
            group.push(Row {
                source: self.committed,
                part: Part::Pending,
            });
            first = first.min(self.rows.len() - 1);
        }
        self.index_messages(s, first);
        // The old tail loses its bottom inset on append.
        if self.rows.len() != old_len {
            first = first.min(dirty.saturating_sub(1));
        }
        let first = if update == UpdateKind::Structure {
            let first = self.index_children(s, first);
            self.update_cards(s, first)
        } else {
            first
        };
        if !s.live.tools.is_empty()
            && let Some(tail) = self.tail
        {
            return first.min(self.rows.partition_point(|r| match &r.part {
                Part::Work(group) => group.last().is_some_and(|m| m.source < tail),
                _ => r.source < tail,
            }));
        }
        first
    }

    /// A stage message stays at its own list index, even when collapsed. Never
    /// hide the final answer or fold a question into the preceding work.
    pub fn intermediate(&self, i: usize, s: &Snapshot) -> bool {
        let reply = |r: &Row| {
            matches!(r.part, Part::Chat { .. })
                || matches!(r.part, Part::Body(_))
                    && r.entry(s).is_some_and(|e| e.kind == "assistant")
        };
        self.rows.get(i).is_some_and(reply) && self.rows.get(i + 1).is_some_and(|next| {
            reply(next) || matches!(next.part, Part::Tool { .. }) ||
            matches!(&next.part, Part::Work(group) if !matches!(group[0].part, Part::Body(_)))
        })
    }

    pub fn step_phase(&self, row: &Row, s: &Snapshot, running: bool) -> Phase {
        match row.part {
            Part::Tool { .. } => self.row_tool(row, s, running).phase,
            // A thought finishes as soon as another block arrives, even if
            // the response hasn't been committed yet.
            Part::Thought(_)
                if row.source == s.entries.len()
                    && !matches!(self.rows.last(),
                Some(Row {part: Part::Work(group), ..}) if group.last() == Some(row)) =>
            {
                Phase::Done
            }
            _ => row.phase(s),
        }
    }

    pub fn work_active(&self, i: usize, s: &Snapshot, running: bool) -> bool {
        let Some(Row {
            part: Part::Work(group),
            ..
        }) = self.rows.get(i)
        else {
            return false;
        };
        running
            && s.live.question.is_none()
            && group.iter().rev().any(|r| {
                !matches!(r.part, Part::Body(_))
                    && matches!(self.step_phase(r, s, true), Phase::Active | Phase::Waiting)
            })
    }

    pub fn default_open(&self, i: usize, s: &Snapshot, auto_expand: bool) -> bool {
        let Some(row) = self.rows.get(i) else {
            return false;
        };
        if matches!(row.part, Part::Work(_)) {
            return !self.child_runs.contains_key(&i)
                && auto_expand
                && self.work_active(
                    i,
                    s,
                    s.sessions
                        .iter()
                        .any(|v| v.id == s.id && v.state == "running"),
                );
        }
        let Part::Tool { slot, .. } = row.part else {
            return false;
        };
        if let Some(e) = row.entry(s)
            && e.data["calls"][slot]["name"] == "ask_user"
        {
            return s.live.question.is_some()
                && e.data["calls"][slot]["nodeId"].as_i64() == s.live.question;
        }
        false
    }

    pub fn question_row(&self, s: &Snapshot, node: i64) -> Option<usize> {
        self.rows.iter().rposition(|r| matches!(r.part, Part::Tool {slot,..} if r.entry(s).is_some_and(|e|e.data["calls"][slot]["nodeId"] == node)))
    }

    /// A provider may reuse the same ID in the next answer. Never let a
    /// later invocation light up an interrupted call in an earlier group.
    pub fn tool<'a>(&'a self, ix: usize, s: &'a Snapshot, running: bool) -> Tool<'a> {
        self.row_tool(&self.rows[ix], s, running)
    }

    pub fn row_tool<'a>(&'a self, row: &'a Row, s: &'a Snapshot, running: bool) -> Tool<'a> {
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
            image: out.is_some_and(|o| o.data["images"].as_array().is_some_and(|a| !a.is_empty())),
            receipt: out.map(|o| &o.data),
            external: out.is_some_and(|o| o.data["external"] == true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn consecutive_wakes_have_their_own_disclosure() {
        let mut t = Timeline::default();
        let mut s = Snapshot {
            id: "pa".into(),
            sessions: vec![cosmos_agent::Session {
                id: "pa".into(),
                personal: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        for (i, kind) in ["wake", "wake", "summary", "wake", "user", "wake"]
            .into_iter()
            .enumerate()
        {
            s.entries.push(Entry {
                id: i as i64 + 1,
                kind: kind.into(),
                text: "notice".into(),
                ..Default::default()
            });
            t.update(&s);
        }
        assert_eq!(t.rows.len(), 5);
        assert!(matches!(&t.rows[0].part,Part::Work(g) if g.len()==2));
        assert_eq!(t.users, [3]);
    }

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
        s.tasks[2].state = "idle".into();
        s.tasks[2].result = "done".into();
        assert_eq!(timeline.update(&s), 2);
        s.tasks[2].notified = true;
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
        assert_eq!(
            preview(r#"{"path":"src/main.rs","description":"读取入口"}"#),
            "读取入口"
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
        fn call<'a>(
            t: &'a Timeline,
            s: &'a Snapshot,
            ix: usize,
            slot: usize,
            running: bool,
        ) -> Tool<'a> {
            let Part::Work(group) = &t.rows[ix].part else {
                panic!()
            };
            t.row_tool(
                group
                    .iter()
                    .find(|r| matches!(r.part, Part::Tool { slot: j, .. } if j == slot))
                    .unwrap(),
                s,
                running,
            )
        }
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
        assert_eq!(call(&t, &s, 1, 0, true).output, Some("first"));
        assert_eq!(call(&t, &s, 1, 1, true).output, Some("second"));
        let result = |id: &str, seq| Entry {
            id: seq,
            kind: "tool".into(),
            data: json!({"id":id}),
            ..Default::default()
        };
        s.entries.push(result("b", 83));
        s.live.tools.remove("b");
        t.update(&s);
        assert_eq!(t.rows.len(), 3);
        assert!(t.rows[1].matches(&s, 83));
        assert_eq!(call(&t, &s, 1, 0, true).phase, Phase::Active);
        assert_eq!(call(&t, &s, 1, 1, true).phase, Phase::Done);
        assert!(t.intermediate(0, &s));
        assert!(!t.intermediate(2, &s));
        s.entries.push(result("a", 95));
        s.live.tools.clear();
        t.update(&s);
        assert!(t.rows[1].matches(&s, 95));
        reply.id = 110;
        s.entries.push(reply);
        s.entries.push(result("a", 155));
        t.update(&s);
        assert_eq!(t.rows.len(), 6);
        assert!(t.rows[4].matches(&s, 155));
        assert_eq!(call(&t, &s, 4, 1, true).phase, Phase::Waiting);
        assert_eq!(call(&t, &s, 4, 1, false).phase, Phase::Unknown);
        assert!(!t.rows[1].matches(&s, 155));
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.rows, replay.rows);
    }

    #[test]
    fn thought_keeps_its_row_between_tool_result_and_next_call() {
        let mut s = personal();
        let mut t = Timeline::default();
        s.entries.extend([
            Entry {
                id: 2,
                kind: "assistant".into(),
                data: json!({"blocks":[Block::Call(0)],"calls":[{"id":"a","name":"read"}]}),
                ..Default::default()
            },
            Entry {
                id: 3,
                kind: "tool".into(),
                data: json!({"id":"a"}),
                ..Default::default()
            },
        ]);
        t.update(&s);
        let steps = |t: &Timeline| {
            assert_eq!(t.rows.len(), 2);
            let Part::Work(g) = &t.rows[1].part else {
                panic!()
            };
            g.clone()
        };
        let tool = steps(&t).remove(0);
        for _ in 0..3 {
            s.live.draft = Some(Entry {
                kind: "assistant".into(),
                data: json!({"reasoning":"  ", "blocks":[Block::Thought(0..2)]}),
                ..Default::default()
            });
            assert_eq!(t.update(&s), 1);
            assert_eq!(
                steps(&t),
                [
                    tool.clone(),
                    Row {
                        source: 3,
                        part: Part::Pending
                    }
                ]
            );
            assert!(t.work_active(1, &s, true));
        }
        let draft = s.live.draft.as_mut().unwrap();
        draft.data = json!({"reasoning":"x", "blocks":[Block::Thought(0..1)]});
        t.update(&s);
        let thought = steps(&t).remove(1);
        assert_eq!(t.step_phase(&thought, &s, true), Phase::Active);
        t.thought_choices.insert((3, 0), true);
        let draft = s.live.draft.as_mut().unwrap();
        draft.data["blocks"] = json!([Block::Thought(0..1), Block::Call(0)]);
        draft.data["calls"] = json!([{"id":"b","name":"edit"}]);
        t.update(&s);
        let g = steps(&t);
        assert_eq!(g.len(), 3);
        assert_eq!(g[..2], [tool, thought]);
        assert_eq!(t.step_phase(&g[1], &s, true), Phase::Done);
        assert_eq!(t.step_phase(&g[2], &s, true), Phase::Active);
        s.entries.push(s.live.draft.take().unwrap());
        t.update(&s);
        assert_eq!(steps(&t), g);
        assert_eq!(t.thought_choices.get(&(3, 0)), Some(&true));
        assert!(t.tool_choices.is_empty());
    }

    #[test]
    fn timeline_wait_bridges_result_before_draft_and_never_enters_history() {
        let mut s = personal();
        s.sessions[0].state = "running".into();
        let mut t = Timeline::default();
        s.entries.push(Entry {
            kind: "assistant".into(),
            data: json!({"blocks":[Block::Call(0)],"calls":[{"name":"read","id":"a"}]}),
            ..Default::default()
        });
        t.update(&s);
        assert!(t.default_open(1, &s, true));
        s.entries.push(Entry {
            kind: "tool".into(),
            data: json!({"id":"a"}),
            ..Default::default()
        });
        for _ in 0..2 {
            assert_eq!(t.update(&s), 1);
            assert!(t.default_open(1, &s, true));
            assert!(
                matches!(&t.rows[1].part, Part::Work(g) if g.len()==2 && g[1].part==Part::Pending)
            );
            s.live.draft = Some(Entry::default());
        }
        s.live.draft = None;
        s.sessions[0].state = "idle".into();
        s.entries.push(Entry {
            kind: "assistant".into(),
            data: json!({"reasoning":"  ","blocks":[Block::Thought(0..2)]}),
            ..Default::default()
        });
        t.update(&s);
        assert_eq!(t.rows.len(), 2);
        assert!(matches!(&t.rows[1].part, Part::Work(g) if g.len()==1));
        assert!(!t.default_open(1, &s, true));
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.rows, replay.rows);
    }

    #[test]
    fn remote_work_tracks_stream_and_settles_without_hiding_the_answer() {
        let mut s = personal();
        s.sessions[0].state = "running".into();
        let mut t = Timeline::default();
        s.live.draft = Some(Entry {
            kind: "assistant".into(),
            text: "stage".into(),
            data: json!({"reasoning":"x", "blocks":[Block::Text(0..5),Block::Thought(0..1)]}),
            ..Default::default()
        });
        t.update_for_host(&s, false);
        assert!(t.intermediate(1, &s));
        assert!(t.default_open(2, &s, true));
        assert!(!t.default_open(2, &s, false));
        s.entries.push(s.live.draft.take().unwrap());
        s.entries.push(Entry {
            kind: "assistant".into(),
            text: "answer".into(),
            ..Default::default()
        });
        t.update_for_host(&s, false);
        assert!(!t.default_open(2, &s, true));
        assert!(!t.intermediate(3, &s));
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
        assert_eq!(t.update(&s), 20000); // old tail loses its bottom inset
        for _ in 0..10 {
            assert_eq!(t.update(&s), 20001);
        }
        assert_eq!(t.rows.len(), 20002);
    }

    #[test]
    fn consecutive_manual_commands_keep_distinct_clocks_and_disclosures() {
        let mut s = Snapshot::default();
        let mut t = Timeline::default();
        for i in 0..2 {
            s.entries.push(Entry {
                kind: "command".into(),
                at: 1000 + i * 90_000,
                ..Default::default()
            });
            t.update(&s);
            s.entries.push(Entry {
                kind: "output".into(),
                at: 1400 + i * 90_000,
                ..Default::default()
            });
            t.update(&s);
        }
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.rows, replay.rows);
        assert_eq!(t.rows.len(), 2);
        for (i, r) in t.rows.iter().enumerate() {
            assert!(matches!(&r.part, Part::Work(g) if g.len()==1 && g[0].source==2*i));
        }
    }

    fn personal() -> Snapshot {
        Snapshot {
            id: "home".into(),
            sessions: vec![cosmos_agent::Session {
                id: "home".into(),
                personal: true,
                ..Default::default()
            }],
            entries: vec![Entry {
                id: 1,
                kind: "user".into(),
                text: "hi".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn long_chat_pages_keep_the_preceding_offscreen_message() {
        let mut s = personal();
        s.entries[0].at = 1_000;
        let mut t = Timeline::default();
        for page in 0..20 {
            let start = s.entries.len();
            for id in 0..500 {
                let n = (start + id) as i64;
                s.entries.push(Entry {
                    id: n + 1,
                    kind: "assistant".into(),
                    text: "ok".into(),
                    at: 1_000 + n * 600_000,
                    ..Default::default()
                });
            }
            t.update(&s);
            let at = 1_000 + (page * 500 + 1) * 600_000;
            assert_eq!(t.messages_from(start), 500);
            assert_eq!(t.messages_from(1), s.entries.len() - 1);
            assert_eq!(t.message_times(start), Some((Some(at - 600_000), at)));
        }
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.messages, replay.messages);
    }

    #[test]
    fn count_one_reply_across_text_blocks_work_and_commit() {
        let mut s = personal();
        let mut t = Timeline::default();
        s.live.draft = Some(Entry {
            kind: "assistant".into(),
            text: "ab".into(),
            data: json!({"reasoning":"x", "blocks":[Block::Text(0..1), Block::Thought(0..1), Block::Text(1..2)]}),
            ..Default::default()
        });
        t.update(&s);
        assert_eq!(t.messages_from(1), 1);
        assert_eq!(t.messages_from(2), 0);
        s.entries.push(s.live.draft.take().unwrap());
        t.update(&s);
        assert_eq!(t.message_rows, [0, 1]);
    }

    #[test]
    fn message_times_survive_incremental_folding_and_ignore_internal_and_live_rows() {
        let mut s = personal();
        s.entries[0].at = 1_000;
        let mut t = Timeline::default();
        t.update(&s);
        assert_eq!(t.message_times(0), Some((None, 1_000)));
        for id in 2..10_002 {
            s.entries.push(Entry {
                id,
                kind: "wake".into(),
                at: 590_000,
                text: "internal".into(),
                ..Default::default()
            });
        }
        t.update(&s);
        assert_eq!(t.message_times(1), None);
        s.live.draft = Some(Entry {
            id: 10_002,
            kind: "assistant".into(),
            text: "reply".into(),
            at: 601_000,
            ..Default::default()
        });
        t.update(&s);
        assert_eq!(t.message_times(2), None);
        assert_eq!(t.messages_from(0), 2);
        for _ in 0..5 {
            s.live.draft.as_mut().unwrap().text.push('!');
            t.update(&s);
            assert_eq!(t.messages_from(1), 1);
            assert_eq!(t.messages_from(3), 0);
        }
        s.entries.push(s.live.draft.take().unwrap());
        t.update(&s);
        assert_eq!(t.messages_from(1), 1);
        assert_eq!(t.message_times(2), Some((Some(1_000), 601_000)));
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(replay.messages, t.messages);
        t.update_for_host(&s, false);
        assert_eq!(t.messages, replay.messages);
        assert_eq!(t.message_rows, replay.message_rows);
    }

    #[test]
    fn emitted_messages_require_a_local_committed_receipt_and_replay_in_order() {
        let mut s = personal();
        let mut t = Timeline::default();
        let args = json!({"key":"k","messages":[{"text":"one"},{"text":"two"}]}).to_string();
        let call = Entry {
            id: 2,
            kind: "assistant".into(),
            data: json!({
                "blocks":[Block::Call(0)],"calls":[{"id":"a","name":"emit_chat","nodeId":3,"arguments":args}]
            }),
            ..Default::default()
        };
        s.live.draft = Some(call);
        t.update(&s);
        assert!(matches!(t.rows[1].part, Part::Work(_)));
        s.entries.push(s.live.draft.take().unwrap());
        t.update(&s);
        assert!(matches!(t.rows[1].part, Part::Work(_)));
        let result = Entry {
            id: 4,
            at: 42_000,
            parent: 3,
            kind: "tool".into(),
            data: json!({
                "id":"a", "name":"emit_chat", "chat_call":3,
                "args":args, "failed":false, "cancelled":false
            }),
            text: json!({
                "version":1, "branch":0, "owner":1, "call":3, "key":"k",
                "digest":"M2iK9KyMcxapBWBCKpLVzWb/8N5wH1apYuYbEHNO15w=", "result":4
            })
            .to_string(),
        };
        assert!(cosmos_agent::chat_messages(&result).is_some());
        s.entries.push(result.clone());
        t.update(&s);
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.messages_from(0), 3);
        assert_eq!(t.messages_from(1), 2);
        assert_eq!(t.messages_from(2), 1);
        assert_eq!(t.message_times(1), Some((None, 42_000)));
        assert_eq!(t.message_times(2), Some((Some(42_000), 42_000)));
        for (ordinal, expected) in ["one", "two"].into_iter().enumerate() {
            let row = &t.rows[1 + ordinal];
            assert_eq!(
                row.part,
                Part::Chat {
                    result: 2,
                    ordinal,
                    text: expected.into()
                }
            );
            assert_eq!(row.entry(&s).unwrap().id, 4);
            assert!(row.matches(&s, 4) && row.matches(&s, 2));
        }
        // A later retry reuses the original receipt, not a fresh message id.
        s.entries.push(Entry {
            id: 5,
            parent: 4,
            ..result
        });
        t.update(&s);
        assert_eq!(
            t.rows
                .iter()
                .filter(|r| matches!(r.part, Part::Chat { .. }))
                .count(),
            2
        );
        let mut replay = Timeline {
            read_head: Some(3),
            ..Default::default()
        };
        replay.update(&s);
        assert_eq!(replay.rows, t.rows);
        assert_eq!(replay.unread, Some(1));
        let mut ssh = Timeline::default();
        ssh.update_for_host(&s, false);
        assert!(matches!(ssh.rows[1].part, Part::Work(_)));
        assert!(
            ssh.rows
                .iter()
                .all(|r| !matches!(r.part, Part::Chat { .. }))
        );
    }

    #[test]
    fn work_spans_responses_without_duplicating_the_replaced_tail() {
        let mut s = personal();
        let call = |id, name: &str| Entry {
            id,
            kind: "assistant".into(),
            data: json!({"blocks":[Block::Call(0)],"calls":[{"name":name,"nodeId":id+1,"id":"again","arguments":json!({"description":format!("action {id}")}).to_string()}]}),
            ..Default::default()
        };
        let result = |id| Entry {
            id,
            kind: "tool".into(),
            data: json!({"id":"again","failed":id==7}),
            ..Default::default()
        };
        let mut t = Timeline::default();
        s.entries.extend([call(2, "read"), result(4)]);
        t.update(&s);
        s.live.action = "Thinking".into();
        assert_eq!(t.update(&s), 1);
        assert!(
            matches!(&t.rows[1].part, Part::Work(g) if g.len()==2 && g[1].part == Part::Pending)
        );
        s.live.action.clear();
        for _ in 0..3 {
            s.live.draft = Some(call(5, "discover"));
            assert_eq!(t.update(&s), 1);
            assert!(
                matches!(&t.rows[1].part,Part::Work(g) if g.len()==2 && t.row_tool(&g[1],&s,true).preview=="action 5")
            );
        }
        s.entries.push(s.live.draft.take().unwrap());
        t.update(&s);
        s.entries.push(result(7));
        t.update(&s);
        let Part::Work(group) = &t.rows[1].part else {
            panic!()
        };
        assert_eq!(group.len(), 2);
        assert_eq!(t.row_tool(&group[1], &s, false).phase, Phase::Failed);
        assert!(t.rows[1].matches(&s, 7));
        assert!(t.rows[1].matches(&s, 6));
        s.entries.extend([
            call(8, "ask_user"),
            result(10),
            call(11, "read"),
            result(13),
            Entry {
                id: 14,
                kind: "assistant".into(),
                text: "message".into(),
                ..Default::default()
            },
            call(15, "read"),
            result(17),
        ]);
        t.update(&s);
        assert_eq!(t.messages_from(0), 2);
        assert_eq!(t.messages_from(5), 0);
        assert_eq!(t.question_row(&s, 9), Some(2));
        assert!(matches!(&t.rows[3].part,Part::Work(g) if g.len()==1));
        assert!(matches!(t.rows[4].part, Part::Body(_)));
        assert!(matches!(&t.rows[5].part,Part::Work(g) if g.len()==1));
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.rows, replay.rows);
    }

    #[test]
    fn purpose_is_short_top_level_and_never_uses_command_text() {
        assert_eq!(
            purpose(r#"{ "path":"p", "description":"检查\n范围", "content":""#),
            "检查 范围"
        );
        assert_eq!(
            purpose(r#"{"command":"sensitive","nested":{"description":"wrong"}}"#),
            ""
        );
        assert_eq!(
            purpose(&json!({"description":"界".repeat(128)}).to_string())
                .chars()
                .count(),
            cosmos_agent::ACTIVITY_LABEL_LIMIT
        );
    }

    #[test]
    fn work_keeps_tool_results_and_does_not_swallow_the_question_or_text() {
        let mut s = personal();
        s.entries.push(Entry {
            id: 40,
            kind: "assistant".into(),
            text: "ok".into(),
            data: json!({
                "reasoning":"想",
                "blocks":[Block::Thought(0..3), Block::Call(0), Block::Call(1), Block::Text(0..2)],
                "calls":[{"name":"read","id":"r"},{"name":"ask_user","id":"q","nodeId":42}]
            }),
            ..Default::default()
        });
        let mut t = Timeline {
            read_head: Some(1),
            ..Default::default()
        };
        t.update(&s);
        s.live.question = Some(42);
        s.entries.push(Entry {
            id: 55,
            kind: "tool".into(),
            text: "output".into(),
            data: json!({"id":"r"}),
            ..Default::default()
        });
        t.update(&s);
        assert!(matches!(&t.rows[1].part,Part::Work(g) if matches!(g[0].part,Part::Thought(_))));
        let Part::Work(group) = &t.rows[1].part else {
            panic!()
        };
        assert_eq!(group.len(), 2);
        assert!(t.rows[1].matches(&s, 55));
        assert_eq!(t.row_tool(&group[1], &s, true).output, Some("output"));
        assert!(!t.default_open(1, &s, true));
        assert_eq!(t.question_row(&s, 42), Some(2));
        assert!(t.default_open(2, &s, false));
        assert_eq!(t.rows[3].part, Part::Body(0..2));
        assert_eq!(t.unread, Some(1));
        s.entries.push(Entry {
            id: 80,
            kind: "user".into(),
            ..Default::default()
        });
        assert_eq!(t.update(&s), 3); // remove previous bottom padding
        assert_eq!(t.users, [0, 4]);
        let mut replay = Timeline {
            read_head: Some(999),
            ..Default::default()
        };
        replay.update(&s);
        assert_eq!(replay.rows, t.rows);
        assert!(replay.unread.is_none());
    }

    #[test]
    fn personal_stream_only_invalidates_the_tail_and_keeps_summary_details() {
        let mut s = personal();
        s.entries.extend((2..=3000).map(|id| Entry {
            id,
            kind: "assistant".into(),
            text: "history".into(),
            ..Default::default()
        }));
        s.entries.push(Entry {
            id: 3001,
            kind: "summary".into(),
            text: "summary".into(),
            ..Default::default()
        });
        let mut t = Timeline::default();
        t.update(&s);
        assert!(
            matches!(&t.rows[3000].part, Part::Work(group) if group[0].part == Part::Body(0..7))
        );
        s.live.action = "Thinking".into();
        assert_eq!(t.update(&s), 3000);
        assert!(matches!(t.rows[3001].part, Part::Pending));
        for text in ["一", "一二", "一二三"] {
            s.live.draft = Some(Entry {
                kind: "assistant".into(),
                text: text.into(),
                ..Default::default()
            });
            assert_eq!(t.update(&s), 3001);
            assert_eq!(t.rows[3001].part, Part::Body(0..text.len()));
        }
        s.live.action.clear();
        s.entries.push(Entry {
            id: 3002,
            ..s.live.draft.take().unwrap()
        });
        assert_eq!(t.update(&s), 3001);
        let mut replay = Timeline::default();
        replay.update(&s);
        assert_eq!(t.rows, replay.rows);
    }
}
