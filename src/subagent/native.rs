//! Read-only projection of structured runtime observations on a single branch.
//! No provider session ID is a Cosmos session ID or a control capability.
use super::{Detail, Summary};
use crate::Entry;
use std::collections::BTreeMap;

pub const KIND: &str = "native_agent";

pub fn project(entries: &[Entry]) -> Vec<Summary> {
    let mut latest = BTreeMap::new();
    for e in entries.iter().filter(|e| e.kind == KIND) {
        let s = &e.data["summary"];
        if let Some(id) = s["id"].as_str().filter(|id| id.starts_with("native:")) {
            latest.insert(id, s);
        }
    }
    let mut result: Vec<Summary> = latest
        .values()
        .filter_map(|s| serde_json::from_value((*s).clone()).ok())
        .collect();
    result.sort_by_key(|s| s.node);
    result
}

pub fn detail(entries: &[Entry], agent: &str) -> Option<Detail> {
    if !agent.starts_with("native:") {
        return None;
    }
    let mut d = Detail::default();
    let mut last = None;
    for e in entries
        .iter()
        .filter(|e| e.kind == KIND && e.data["summary"]["id"] == agent)
    {
        last = Some(&e.data["summary"]);
        if let Some(task) = e.data["task"].as_str() {
            d.task = task.into();
        }
        for row in e.data["entries"].as_array().into_iter().flatten() {
            let mut entry: Entry = serde_json::from_value(row.clone()).ok()?;
            entry.parent = d.entries.len() as i64;
            entry.id = entry.parent + 1;
            d.entries.push(entry);
        }
    }
    let s = last?;
    if s["state"] == "running" {
        d.live.action = s["activity"].as_str().unwrap_or_default().into();
    }
    d.cursor = d.entries.len() as u64;
    Some(d)
}
