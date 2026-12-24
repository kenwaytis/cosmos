use super::*;

/// Only these writes may bypass a structural sync. All existing rev bumps
/// (including journal commits and draft replacements) invalidate the fast path.
#[derive(Default)]
pub(super) struct Changes {
    pub draft: u64,
    pub action: u64,
    pub children: HashMap<String, u64>,
    pub text: u64,
    pub tools: HashMap<String, u64>,
}

impl State {
    pub(super) fn streamed(&mut self) {
        self.rev += 1;
        self.streams += 1;
    }
    fn structure(&self) -> u64 {
        self.rev - self.streams
    }
    pub(super) fn accepts(
        &self,
        c: &StreamCursor,
        id: &str,
        contact: bool,
        after: i64,
        revision: u64,
    ) -> bool {
        c.instance == self.instance
            && c.id == id
            && c.contact == contact
            && c.after == after
            && c.revision == revision
            && revision <= self.rev
    }
    pub(super) fn cursor(
        &self,
        id: &str,
        contact: bool,
        after: i64,
        r: &Reply,
    ) -> Box<StreamCursor> {
        Box::new(StreamCursor {
            instance: self.instance.clone(),
            structure: self.structure(),
            id: id.into(),
            contact,
            after,
            revision: self.rev,
            lengths: self
                .runs
                .get(id)
                .and_then(|v| v.live.draft.as_ref())
                .map(live_sync::lengths),
            tick: r.metrics.as_ref().map(|m| m.session.active_us / 1_000_000),
        })
    }
    /// A structural write invalidates every fast path. In particular, a
    /// commit and removal of its draft must be observed in the same reply.
    pub(super) fn incremental(&self, c: &StreamCursor) -> Option<Reply> {
        if c.structure != self.structure() {
            return None;
        }
        let mut reply = Reply::default();
        // The full projection determines whether the selected route has a meter.
        // Stream-only writes cannot switch routes, stop runs or change context.
        if let Some(tick) = c.tick
            && let Some(run) = self.runs.get(&c.id)
        {
            let session = run.meter.snapshot();
            if session.active_us / 1_000_000 != tick {
                reply.metrics = Some(Box::new(metrics::Metrics::new(
                    session,
                    self.projections.get(&c.id).and_then(|(_, v)| *v),
                )));
            }
        }
        if c.revision != self.rev {
            let patch = self.patch(c)?;
            if patch.changes_live()
                || !patch.activities.is_empty()
                || !patch.child_activity.is_empty()
            {
                reply.patch = Some(Box::new(patch));
            }
        }
        if reply.patch.is_some() || reply.metrics.is_some() {
            let mut next = self.cursor(&c.id, c.contact, c.after, &reply);
            next.tick = next.tick.or(c.tick);
            // An invisible background change needs no new projection base.
            if reply.patch.is_none() {
                next.revision = c.revision;
            }
            reply.cursor = Some(next);
        }
        Some(reply)
    }
    fn patch(&self, c: &StreamCursor) -> Option<LivePatch> {
        let mut p = LivePatch {
            id: c.id.clone(),
            base: c.revision,
            revision: self.rev,
            ..Default::default()
        };
        for (id, run) in &self.runs {
            run.changes.project(&mut p, c, id, &run.live)?;
            if id == &c.id {
                for (key, rev) in &run.changes.children {
                    if *rev > c.revision {
                        p.child_activity
                            .push((key.clone(), run.children.activity(key)?.to_owned()));
                    }
                }
            }
        }
        Some(p)
    }
}

impl Changes {
    fn project(&self, p: &mut LivePatch, c: &StreamCursor, id: &str, live: &Live) -> Option<()> {
        if self.action > c.revision {
            p.activities.push((id.to_owned(), live.action.clone()));
        }
        if id != c.id {
            return Some(());
        }
        if self.draft > c.revision {
            p.append(live.draft.as_ref()?, c.lengths?)?;
        }
        if self.text > c.revision {
            p.text = Some(live.text.clone());
        }
        for (key, value) in &live.tools {
            if self.tools.get(key).is_some_and(|v| *v > c.revision) {
                p.tools.insert(key.clone(), value.clone());
            }
        }

        Some(())
    }
}

#[test]
fn concurrent_tools_replace_only_changed_windows_and_hide_background_payloads() {
    let mut s = Snapshot {
        id: "a".into(),
        revision: 41,
        ..Default::default()
    };
    s.live.tools.insert("first".into(), "x".repeat(4000));
    s.live.tools.insert("second".into(), "previous".into());
    let mut live = s.live.clone();
    live.tools.insert("second".into(), "rotated".into());
    live.action = "Shell".into();
    let changes = Changes {
        action: 42,
        tools: HashMap::from([("first".into(), 41), ("second".into(), 43)]),
        ..Default::default()
    };
    let c = StreamCursor {
        id: s.id.clone(),
        revision: s.revision,
        ..Default::default()
    };
    let mut patch = LivePatch {
        id: s.id.clone(),
        base: 41,
        revision: 43,
        ..Default::default()
    };
    changes.project(&mut patch, &c, "b", &live).unwrap();
    assert!(!patch.changes_live());
    assert_eq!(patch.activities, [("b".into(), "Shell".into())]);
    changes.project(&mut patch, &c, "a", &live).unwrap();
    assert_eq!(patch.tools.len(), 1);
    assert!(!patch.tools.contains_key("first"));
    assert!(patch.apply(&mut s));
    assert_eq!(json!(s.live), json!(live));
}
