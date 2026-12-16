//! Source subscriptions and destination receipts are projections of the two
//! existing journals. A destination receipt freezes at the *first* idle edge,
//! even when nobody is connected to observe it.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Tracking {
    outgoing: BTreeMap<String, Task>,
    incoming: BTreeMap<String, Task>,
    active: Vec<String>,
}

impl Tracking {
    fn finish(&mut self, state: &str, git: Option<&GitVersion>) {
        for key in self.active.drain(..) {
            let task = self.incoming.get_mut(&key).unwrap();
            task.state = state.into();
            task.delivery = git.cloned();
        }
    }
    pub(super) fn apply(
        &mut self,
        event: &Event,
        s: &Session,
        queue: &[(Pending, Vec<String>)],
    ) -> Result<()> {
        match event {
            Event::Task(t) => {
                ensure!(s.personal && t.source == s.id, "invalid task owner");
                self.outgoing.insert(t.id.clone(), t.as_ref().clone());
            }
            Event::Observe(t) => {
                if !t.finished() {
                    self.active.push(t.id.clone());
                }
                self.incoming.insert(t.id.clone(), t.as_ref().clone());
            }
            Event::Enqueue { item, .. } if item.peer() => {
                let v: Value = serde_json::from_str(&item.text)?;
                if v["personal"] == true {
                    let id = v["message_id"].as_str().context("missing id")?.to_owned();
                    self.incoming.insert(
                        id.clone(),
                        Task {
                            id,
                            state: "queued".into(),
                            base: serde_json::from_value(v["base"].clone())?,
                            ..Task::default()
                        },
                    );
                }
            }
            Event::Enqueue { item, .. } if item.mode == "wake" => {
                // Mark all members notified in the same durable record that
                // publishes the wake input. Recovery never enqueues it twice.
                let v: Value = serde_json::from_str(&item.text)?;
                for id in v["tasks"].as_array().context("missing task ids")? {
                    if let Some(t) = self
                        .outgoing
                        .get_mut(id.as_str().context("missing task id")?)
                    {
                        t.notified = true;
                    }
                }
            }
            Event::Drop(key) => {
                if let Some((p, _)) = queue.iter().find(|(p, _)| p.id == *key && p.peer()) {
                    let v: Value = serde_json::from_str(&p.text)?;
                    if let Some(t) = self
                        .incoming
                        .get_mut(v["message_id"].as_str().unwrap_or_default())
                    {
                        t.state = "cancelled".into();
                    }
                }
            }
            Event::Append {
                nodes, interrupted, ..
            } => {
                for e in nodes {
                    if e.kind == "peer" && e.data["source"]["personal"] == true {
                        let id = e.data["source"]["message_id"]
                            .as_str()
                            .context("missing task id")?;
                        if let Some(t) = self.incoming.get_mut(id) {
                            t.state = "running".into();
                            self.active.push(id.into());
                        }
                    }
                    for key in &self.active {
                        let t = self.incoming.get_mut(key).unwrap();
                        if matches!(e.kind.as_str(), "user" | "peer") {
                            t.actual_model.clear();
                            t.effort = e.data["effort"].as_str().unwrap_or_default().into();
                            t.agent = e.data["executor"].as_str().unwrap_or_default().into();
                            t.model = e.data["model"].as_str().unwrap_or_default().into();
                        }
                        if e.kind == "assistant"
                            && let Some(model) = e.data["actual_model"]
                                .as_str()
                                .or_else(|| e.data["reported_model"].as_str())
                        {
                            t.actual_model = clip(model, 256);
                        }
                        if matches!(e.kind.as_str(), "assistant" | "error" | "output")
                            && !e.text.is_empty()
                        {
                            t.node = e.id;
                            t.result = clip(&e.text, 1600);
                        }
                    }
                }
                if *interrupted {
                    self.finish("interrupted", None);
                }
            }
            Event::State(state) if state != "running" => self.finish(state, None),
            Event::Delivery { state, git } => self.finish(state, Some(git)),
            _ => {}
        }
        Ok(())
    }
}
impl Store {
    pub(crate) fn activity(&self, window: Option<(i64, i64)>) -> HashMap<String, i64> {
        let Some((start, end)) = window else {
            return HashMap::new();
        };
        self.logs
            .iter()
            .filter_map(|(id, l)| {
                if l.session.personal {
                    return None;
                }
                let at = l
                    .nodes
                    .iter()
                    .rev()
                    .find(|e| {
                        (start..end).contains(&e.at)
                            && matches!(
                                e.kind.as_str(),
                                "user" | "assistant" | "peer" | "output" | "error"
                            )
                    })?
                    .at;
                Some((id.clone(), at))
            })
            .collect()
    }
    pub(crate) fn public_page(
        &self,
        id: &str,
        after: i64,
        limit: usize,
        tail: bool,
        window: Option<(i64, i64)>,
    ) -> Result<ReadPlan> {
        let l = self.log(id)?;
        let path = l.path_to(l.session.head, 0);
        let mut owners: Vec<_> = path
            .iter()
            .enumerate()
            .filter_map(|(i, &id)| {
                let n = l.node(id);
                (id > after
                    && window.is_none_or(|(start, end)| (start..end).contains(&n.at))
                    && matches!(
                        n.kind.as_str(),
                        "user"
                            | "peer"
                            | "assistant"
                            | "summary"
                            | "output"
                            | "tool"
                            | "error"
                            | "wake"
                    ))
                .then_some(i)
            })
            .collect();
        if tail {
            owners.drain(..owners.len().saturating_sub(limit));
        } else {
            owners.truncate(limit);
        }
        // Include only call blocks that are actually on the selected path.
        let mut nodes = Vec::new();
        for index in owners {
            nodes.push(path[index]);
            nodes.extend(
                path[index + 1..]
                    .iter()
                    .take_while(|&&n| l.node(n).kind == "call")
                    .copied(),
            );
        }
        Ok(l.plan(nodes))
    }
    pub(crate) fn save_task(&mut self, mut t: Task) -> Result<()> {
        let l = self.writer(&t.source)?;
        ensure!(l.session.personal, "not a personal session");
        let previous = l.tracking.outgoing.get(&t.id);
        // Stamp on commit, never on replay, reconfiguration or wake delivery.
        if t.finished() {
            t.ended_at = previous
                .filter(|old| old.finished())
                .map_or_else(now, |old| old.ended_at);
        }
        if previous != Some(&t) {
            l.commit(Event::Task(Box::new(t)))?;
        }
        Ok(())
    }
    pub(crate) fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.logs
            .values()
            .flat_map(|l| l.tracking.outgoing.values())
    }
    pub(crate) fn task(&self, source: &str, id: &str) -> Option<&Task> {
        self.logs.get(source)?.tracking.outgoing.get(id)
    }
    pub(crate) fn receipt(&self, id: &str, key: &str) -> Option<Task> {
        self.logs.get(id)?.tracking.incoming.get(key).cloned()
    }
    pub(crate) fn observe(&mut self, id: &str, key: &str, base: Option<GitVersion>) -> Result<()> {
        let l = self.writer(id)?;
        if l.tracking.incoming.contains_key(key) {
            return Ok(());
        }
        let mut t = Task {
            id: key.into(),
            state: l.session.state.clone(),
            base,
            ..Task::default()
        };
        if t.finished() {
            t.delivery = t.base.clone();
        }
        if let Some(node) = l.path_to(l.session.head, 0).into_iter().rev().find(|&n| {
            matches!(l.node(n).kind.as_str(), "assistant" | "error" | "output")
                && l.node(n).text_bytes > 0
        }) {
            t.node = node;
            t.result = clip(&l.preview(node)?.text, 1600);
        }
        l.commit(Event::Observe(Box::new(t)))
    }
    pub(crate) fn tracking(&self, id: &str) -> bool {
        self.logs
            .get(id)
            .is_some_and(|l| !l.tracking.active.is_empty())
    }
    pub(crate) fn finish(&mut self, id: &str, state: &str, git: Option<GitVersion>) -> Result<()> {
        if let Some(git) = git
            && self.tracking(id)
        {
            self.writer(id)?.commit(Event::Delivery {
                state: state.into(),
                git,
            })
        } else {
            self.state(id, state)
        }
    }
}
