//! A cursor is a receipt for a particular projection, not an event subscription.
//! No per-client log or copy of the growing answer is retained by the Host.
use crate::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamCursor {
    pub(crate) instance: String,
    pub(crate) structure: u64,
    pub(crate) id: String,
    pub(crate) contact: bool,
    pub(crate) after: i64,
    pub revision: u64,
    pub(crate) lengths: Option<[usize; 2]>,
    pub(crate) tick: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LivePatch {
    pub id: String,
    pub base: u64,
    pub revision: u64,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub activities: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub child_activity: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) draft: Option<DraftTail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub tools: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DraftTail {
    from: [usize; 2],
    at: i64,
    text: String,
    data: Value,
}

fn thought(e: &Entry) -> &str {
    e.data["reasoning"].as_str().unwrap_or_default()
}
pub(crate) fn lengths(e: &Entry) -> [usize; 2] {
    [e.text.len(), thought(e).len()]
}

impl LivePatch {
    /// Blocks and call slots may be rewritten. Only text and reasoning have
    /// append semantics within a generation. Never clone the old prefix.
    pub fn append(&mut self, e: &Entry, from: [usize; 2]) -> Option<()> {
        let text = e.text.get(from[0]..)?.to_owned();
        let mut data = serde_json::Map::new();
        for (k, v) in e.data.as_object()? {
            data.insert(
                k.clone(),
                if k == "reasoning" {
                    Value::String(v.as_str()?.get(from[1]..)?.into())
                } else {
                    v.clone()
                },
            );
        }
        self.draft = Some(DraftTail {
            from,
            at: e.at,
            text,
            data: data.into(),
        });
        Some(())
    }
    pub(crate) fn large(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| {
            let calls = d.data["calls"].as_array().into_iter().flatten();
            let call_bytes = calls
                .flat_map(|c| ["id", "name", "arguments"].map(|key| c[key].as_str()))
                .flatten()
                .map(str::len)
                .sum::<usize>();
            d.text.len() + d.data["reasoning"].as_str().map_or(0, str::len) + call_bytes
                >= 256 * 1024
        })
    }
    pub fn changes_live(&self) -> bool {
        self.draft.is_some() || self.text.is_some() || !self.tools.is_empty()
    }
    /// False requires discarding this projection and requesting after=0.
    pub fn apply(self, s: &mut Snapshot) -> bool {
        if s.id != self.id || s.revision != self.base || self.revision <= self.base {
            return false;
        }
        if let Some(mut d) = self.draft {
            let Some(e) = s.live.draft.as_mut() else {
                return false;
            };
            if lengths(e) != d.from {
                return false;
            }
            if let Some(tail) = d.data.get_mut("reasoning") {
                let Some(Value::String(old)) = e.data.get_mut("reasoning") else {
                    return false;
                };
                let Some(extra) = tail.as_str() else {
                    return false;
                };
                old.push_str(extra);
                *tail = Value::String(std::mem::take(old));
            }
            e.text.push_str(&d.text);
            e.at = d.at;
            e.data = d.data;
        }
        for (id, activity) in self.child_activity {
            let Some(child) = s.subagents.iter_mut().find(|c| c.id == id) else {
                return false;
            };
            child.activity = activity;
        }
        for (id, label) in self.activities {
            if s.id == id {
                s.live.action.clone_from(&label);
            }
            if let Some(row) = s.sessions.iter_mut().find(|v| v.id == id) {
                row.activity = label;
            }
        }
        if let Some(text) = self.text {
            s.live.text = text;
        }
        s.live.tools.extend(self.tools);
        s.revision = self.revision;
        true
    }
}

#[test]
fn child_activity_requires_the_same_projection_and_does_not_replace_parent_draft() {
    let mut s = Snapshot {
        id: "parent".into(),
        revision: 5,
        subagents: vec![subagent::Summary {
            id: "job".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    s.live.text = "draft".into();
    let patch = LivePatch {
        id: "parent".into(),
        base: 5,
        revision: 6,
        child_activity: vec![("job".into(), "read".into())],
        ..Default::default()
    };
    assert!(!patch.changes_live());
    assert!(patch.clone().apply(&mut s));
    assert_eq!(s.subagents[0].activity, "read");
    assert_eq!(s.live.text, "draft");
    assert!(!patch.apply(&mut s));
}

#[test]
fn large_accounts_for_calls_even_without_draft_text() {
    use serde_json::json;
    let mut patch = LivePatch::default();
    let mut entry = Entry {
        data: json!({"calls":[{"arguments":"a".repeat(128 * 1024)}, {"arguments":"b".repeat(128 * 1024 - 1)}]}),
        ..Default::default()
    };
    patch.append(&entry, [0, 0]).unwrap();
    assert!(!patch.large());
    entry.data["calls"][0]["name"] = json!("write");
    patch.append(&entry, [0, 0]).unwrap();
    assert!(patch.large());
}
