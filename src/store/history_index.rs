//! Indexed reads of visible personal history. The journal is still the only
//! source of message bodies; these links are rebuilt on replay.
use super::*;
use serde::de::{IgnoredAny, SeqAccess, Visitor};

#[derive(Clone, Copy, Default)]
pub(super) struct HistoryIndex {
    /// Unlike the contact/model lookup link, this crosses privacy resets:
    /// only the local, user-facing history is allowed to read those messages.
    visible: i64,
    anchor: i64,
    seed: i64,
}

impl HistoryIndex {
    pub(super) fn append(nodes: &[Index], e: &Entry, chat: bool) -> Self {
        let mut h = if e.parent == 0 {
            Self::default()
        } else {
            nodes[e.parent as usize - 1].history
        };
        let assistant = e.kind == "assistant" && !e.text.trim().is_empty();
        if chat || e.kind == "user" || assistant {
            h.visible = e.id;
        }
        if crate::history::starts_span(e, h.seed == 0) {
            if !e.text.trim().is_empty()
                && (h.seed == 0 || !crate::history::continuation(nodes[h.seed as usize - 1].at, e))
            {
                h.anchor = e.id;
            }
            h.seed = e.id;
        }
        h
    }
}

pub(crate) struct HistoryPlan {
    path: PathBuf,
    // Only message owners, in ascending path order; never raw call nodes.
    rows: Vec<(i64, u64, bool)>,
}

impl Journal {
    fn history_plan(
        &self,
        before: i64,
        limit: usize,
        select: impl Fn(&Index) -> i64,
    ) -> HistoryPlan {
        let mut rows = vec![];
        let mut head = self.session.head;
        while head > 0 && rows.len() < limit {
            let id = select(self.node(head));
            if id == 0 {
                break;
            }
            let node = self.node(id);
            if before <= 0 || id < before {
                rows.push((id, node.offset, node.kind == "tool"));
            }
            head = node.parent;
        }
        rows.reverse();
        HistoryPlan {
            path: self.path.clone(),
            rows,
        }
    }
}

impl Store {
    /// For agent lookup, stop at the reset fence even when `before` asks for
    /// an older node. Inactive branches never participate in either read.
    pub(crate) fn personal_messages(&self, id: &str, before: i64) -> Result<HistoryPlan> {
        let l = self.log(id)?;
        ensure!(l.session.personal, "Personal conversation required");
        Ok(l.history_plan(before, usize::MAX, |n| n.message))
    }

    pub(crate) fn timeline(&self, id: &str, query: &str, before: i64) -> Result<HistoryPlan> {
        let l = self.log(id)?;
        ensure!(l.session.personal, "Personal conversation required");
        Ok(if query.trim().is_empty() {
            // One extra exact anchor answers `more` without reading any other
            // message, even when a topic contains thousands of followups.
            l.history_plan(before, crate::history::PAGE + 1, |n| n.history.anchor)
        } else {
            l.history_plan(before, usize::MAX, |n| n.history.visible)
        })
    }
}

impl HistoryPlan {
    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(crate) fn load(self) -> Result<Vec<Entry>> {
        if self.rows.is_empty() {
            return Ok(vec![]);
        }
        let mut reader = BufReader::new(File::open(self.path)?);
        self.rows
            .into_iter()
            .map(|(id, offset, chat)| {
                reader.seek(SeekFrom::Start(offset))?;
                let mut json = serde_json::Deserializer::from_reader(&mut reader);
                let row = if chat {
                    Projected::<Entry>::deserialize(&mut json)?.entry()
                } else {
                    Projected::<Text>::deserialize(&mut json)?.entry().into()
                };
                ensure!(row.id == id, "invalid history projection boundary");
                Ok(row)
            })
            .collect()
    }
}

#[derive(Deserialize)]
struct Projected<T> {
    event: Append<T>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Append<T> {
    Append { nodes: First<T> },
}
impl<T> Projected<T> {
    fn entry(self) -> T {
        let Append::Append {
            nodes: First(first),
        } = self.event;
        first
    }
}

// The first node owns the body; later nodes on the same record are calls. Skip
// their fields rather than decoding call arguments or embedding them as data.
struct First<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for First<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct FirstVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for FirstVisitor<T> {
            type Value = First<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a nonempty append")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let first = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(First(first))
            }
        }
        d.deserialize_seq(FirstVisitor(std::marker::PhantomData))
    }
}

// In a selected ordinary message our streaming projection skips reasoning,
// images and attachment data even when they share the same atomic record.
#[derive(Deserialize)]
struct Text {
    id: i64,
    at: i64,
    kind: String,
    text: String,
}
impl From<Text> for Entry {
    fn from(Text { id, at, kind, text }: Text) -> Self {
        Self {
            id,
            at,
            kind,
            text,
            ..Self::default()
        }
    }
}
