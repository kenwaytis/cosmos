//! Home points to the last personal conversation the user visited, not the
//! most recently updated session. Only the local Host owns this namespace.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Startup {
    Resume,
    #[default]
    Home,
    New,
    Overview,
}
impl Startup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Last page",
            Self::Home => "Cosmos",
            Self::New => "Main conversation",
            Self::Overview => "Overview",
        }
    }
}
impl Prefs {
    // Before the two destinations had separate bookmarks, host/session belonged
    // to whichever page was last visible. Never reinterpret a chat as a project.
    pub fn remember_legacy_page(&mut self) {
        if self.engineering_page.is_none() && !self.showing_cosmos && !self.host.is_empty() {
            self.engineering_page = Some((self.host.clone(), self.session.clone()));
        }
    }
    pub fn launch(&self) -> Startup {
        if self.start_overview {
            Startup::Overview
        } else {
            self.startup
        }
    }
    pub fn initial_host(&self, hosts: &[Host]) -> usize {
        if self.launch() == Startup::Resume {
            hosts.iter().position(|h| h.name == self.host).unwrap_or(0)
        } else {
            0
        }
    }
}

// Live sessions do not belong in drafts.json: those entries can be published
// with Start. Keep unsent local replies and reading positions separate.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Replies {
    items: HashMap<String, Reply>,
    #[serde(skip)]
    read_only: bool,
    #[serde(skip)]
    branches: HashMap<String, i64>,
    #[serde(skip)]
    project: HashMap<(usize, String, i64), Reply>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Reply {
    text: String,
    images: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<Attachment>,
    offset: Option<(usize, f32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    node: Option<(i64, usize)>,
}
fn key(id: &str, branch: i64) -> String {
    format!("{id}:{branch}")
}
impl Reply {
    fn capture(&mut self, pos: Option<ListOffset>, data: &Snapshot, timeline: &timeline::Timeline) {
        self.offset = pos.map(|pos| (pos.item_ix, pos.offset_in_item.into()));
        self.node = self.offset.and_then(|(ix, _)| {
            let row = timeline.rows.get(ix)?;
            if let timeline::Part::Chat {
                result, ordinal, ..
            } = row.part
            {
                return Some((data.entries.get(result)?.id, ordinal));
            }
            let id = data.entries.get(row.source)?.id;
            let ordinal = timeline.rows[..ix]
                .iter()
                .rev()
                .take_while(|r| r.source == row.source)
                .count();
            Some((id, ordinal))
        });
    }
    fn anchor(&self, data: &Snapshot, timeline: &timeline::Timeline) -> Option<ListOffset> {
        let (index, y) = self.offset?;
        let rows = &timeline.rows;
        let Some((id, ordinal)) = self.node else {
            return (index < rows.len()).then_some(ListOffset {
                item_ix: index,
                offset_in_item: px(y),
            });
        };
        // Messages sharing one receipt can be interleaved with other calls
        // in declaration order. Their result IDs need not be monotonic.
        if let Some(item_ix)=rows.iter().position(|r| matches!(r.part,timeline::Part::Chat{result,ordinal:n,..} if n==ordinal && data.entries.get(result).is_some_and(|e| e.id==id))){
            return Some(ListOffset{item_ix,offset_in_item:px(y)});
        }
        // Row numbers shift as projections evolve. IDs on the selected path
        // are monotonic; fall back to the nearest surviving ancestor.
        let mut best = None;
        let mut seen = 0;
        for (ix, row) in rows.iter().enumerate() {
            let Some(e) = data.entries.get(row.source) else {
                continue;
            };
            if e.id > id {
                break;
            }
            best = Some(ListOffset {
                item_ix: ix,
                offset_in_item: px(0.),
            });
            if e.id == id {
                if ordinal == seen {
                    return Some(ListOffset {
                        item_ix: ix,
                        offset_in_item: px(y),
                    });
                }
                seen += 1;
            }
        }
        best
    }
}
impl Replies {
    pub fn load() -> Self {
        match std::fs::read(home().join("personal-replies.json")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            result => result
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_else(|| Self {
                    read_only: true,
                    ..Default::default()
                }),
        }
    }
    // Merge only the edited branch under the same short lock as drafts.
    fn save(&self, id: &str, branch: Option<i64>) -> anyhow::Result<()> {
        let dir = home();
        let _guard = identity::lock(&dir)?;
        let mut disk = Self::load();
        anyhow::ensure!(
            !self.read_only && !disk.read_only,
            "{}",
            tr("Could not load personal-replies.json")
        );
        disk.items.remove(id);
        if let Some(branch) = branch {
            let k = key(id, branch);
            if let Some(r) = self.items.get(&k) {
                disk.items.insert(k, r.clone());
            } else {
                disk.items.remove(&k);
            }
        } else {
            let prefix = format!("{id}:");
            disk.items.retain(|k, _| !k.starts_with(&prefix));
        }
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut file, &disk)?;
        file.persist(dir.join("personal-replies.json"))?;
        Ok(())
    }
    pub fn keep(&mut self, s: &Session, d: &drafts::Draft) -> anyhow::Result<()> {
        // Publication can be acknowledged while another page is in focus.
        // Persist any newer edit before dropping its Start-capable record.
        let r = self.items.entry(key(&s.id, s.branch)).or_default();
        r.text.clone_from(&d.text);
        r.images.clone_from(&d.images);
        r.files.clone_from(&d.files);
        self.branches.insert(s.id.clone(), s.branch);
        self.save(&s.id, Some(s.branch))
    }
    pub fn anchor(
        &self,
        n: usize,
        data: &Snapshot,
        timeline: &timeline::Timeline,
    ) -> Option<ListOffset> {
        let s = data.sessions.iter().find(|s| s.id == data.id)?;
        let reply = if n == 0 && s.personal {
            self.items
                .get(&key(&s.id, s.branch))
                .or_else(|| self.items.get(&s.id))?
        } else {
            self.project.get(&(n, s.id.clone(), s.branch))?
        };
        reply.anchor(data, timeline)
    }
}
impl Desk {
    pub fn engineering_page(&self) -> (usize, String) {
        let Some((host, id)) = &self.prefs.engineering_page else {
            return (0, String::new());
        };
        let Some(n) = self.hosts.iter().position(|h| h.name == *host) else {
            return (0, String::new());
        };
        // Missing, removed or not-yet-synced targets open the normal overview.
        // Never create a draft, start a session or pick an unrelated project.
        let session = self.machines[n]
            .data
            .sessions
            .iter()
            .chain(self.blank_projects(n))
            .find(|s| !s.personal && s.id == *id);
        (n, session.map_or_else(String::new, |s| s.id.clone()))
    }
    pub fn personal(&self) -> bool {
        self.host == 0 && self.current().is_some_and(|s| s.personal)
    }
    pub fn placeholder(&self) -> String {
        if self.personal() {
            tr("Message {name}…").replace("{name}", &self.identity.name)
        } else {
            tr("Ask for a change, or type ! to run a command…").into()
        }
    }
    pub fn awaiting_home(&self) -> bool {
        self.resume
            && self.host == 0
            && (matches!(self.prefs.launch(), Startup::Home | Startup::New)
                || (!self.prefs.session.is_empty()
                    && self.prefs.session == self.prefs.personal_session))
    }
    pub fn restore_page(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        // First sync can arrive while Settings or the workbench is open.
        if self.menu != Menu::Closed {
            return;
        }
        self.resume = false;
        if self.current().is_some() {
            return;
        }
        let action = match self.prefs.launch() {
            Startup::Resume if self.hosts[self.host].name == self.prefs.host => {
                if self.prefs.session.is_empty() {
                    return;
                } // explicitly visited Overview
                if self.resume_blank(self.host)
                    || self
                        .data()
                        .sessions
                        .iter()
                        .any(|s| s.id == self.prefs.session)
                {
                    Do::Select(self.host, self.prefs.session.clone())
                } else {
                    Do::Home
                }
            }
            Startup::Overview => return,
            Startup::New => return self.open_main(win, cx),
            _ => Do::Home,
        };
        self.act(action, win, cx);
    }
    fn open_main(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let id = &self.identity.main_id;
        if id.is_empty() || self.machines[0].data.personal_path.is_empty() {
            if self.error.is_empty() {
                self.error = tr("Connection lost · reconnecting automatically").into();
            }
        } else if self.identity.needs_review() {
            // The inspector is only available in a chat. Let the user enter
            // it to repair the binding, without silently choosing a new main.
            let other = self.machines[0]
                .data
                .sessions
                .iter()
                .filter(|s| s.personal)
                .chain(self.personal_drafts())
                .find(|s| s.id != *id)
                .map(|s| s.id.clone());
            let message = tr("Main conversation unavailable · choose another conversation");
            if let Some(other) = other {
                self.act(Do::Select(0, other), win, cx);
                self.act(Do::PersonalChats, win, cx);
                self.error = message.into();
            } else {
                let prompt = win.prompt(
                    PromptLevel::Warning,
                    message,
                    None,
                    &[
                        PromptButton::Cancel(tr("Cancel").into()),
                        PromptButton::Other(tr("New chat").into()),
                    ],
                    cx,
                );
                cx.spawn_in(win, async move |this, cx| {
                    if prompt.await == Ok(1) {
                        let _ = cx.update(|win, cx| {
                            this.update(cx, |d, cx| {
                                if d.identity.needs_review() && d.machines[0].online {
                                    d.open_personal(win, cx);
                                    if d.personal() {
                                        d.act(Do::PersonalChats, win, cx);
                                    }
                                }
                            })
                        });
                    }
                })
                .detach();
            }
        } else {
            self.act(Do::Select(0, id.clone()), win, cx);
        }
    }
    pub fn open_home(&mut self, fresh: bool, win: &mut Window, cx: &mut Context<Self>) {
        let data = &self.machines[0].data;
        let last = &self.prefs.personal_session;
        if !fresh && self.personal() {
            self.act(Do::Open(Menu::Closed), win, cx);
        } else if fresh && !data.personal_path.is_empty() && !self.blanks.read_only {
            self.open_personal(win, cx);
        } else if !fresh
            && (data.sessions.iter().any(|s| s.personal && s.id == *last)
                || self.personal_drafts().any(|s| s.id == *last))
        {
            self.act(Do::Select(0, last.clone()), win, cx);
        } else {
            self.open_main(win, cx);
        }
    }
    pub fn source_chat(&self) -> Option<String> {
        task_source(
            &self.machines[0].data,
            &self.hosts[self.host].name,
            &self.id,
            &self.prefs.personal_session,
        )
    }
    pub fn capture_reply(&mut self, cx: &App) {
        if self.blank().is_some() {
            return;
        }
        let Some(s) = self.current() else { return };
        let branch = s.branch;
        let ready = self.data().id == self.id && self.list.item_count() != 0;
        let pos = if ready
            && !self.list.is_following_tail()
            && self.list.is_scrolled_to_end() != Some(true)
        {
            Some(self.list.logical_scroll_top())
        } else {
            None
        };
        if !self.personal() {
            if ready {
                let r = self
                    .replies
                    .project
                    .entry((self.host, self.id.clone(), branch))
                    .or_default();
                r.capture(pos, &self.machines[self.host].data, &self.timeline);
            }
            return;
        }
        let images = self.attached().to_vec();
        let files = self.files().to_vec();
        let branch = *self
            .replies
            .branches
            .entry(self.id.clone())
            .or_insert(branch);
        let k = key(&self.id, branch);
        let r = self.replies.items.entry(k.clone()).or_default();
        r.text = self.editor.read(cx).value().to_string();
        r.images = images;
        r.files = files;
        if ready {
            r.capture(pos, &self.machines[0].data, &self.timeline);
        }
        if r.text.is_empty() && r.images.is_empty() && r.files.is_empty() && r.offset.is_none() {
            self.replies.items.remove(&k);
        }
        self.save_replies(&self.id.clone(), Some(branch));
    }
    pub fn forget_reply(&mut self, id: &str) {
        let prefix = format!("{id}:");
        self.replies
            .items
            .retain(|k, _| k != id && !k.starts_with(&prefix));
        self.replies.branches.remove(id);
        self.save_replies(id, None);
    }
    fn save_replies(&mut self, id: &str, branch: Option<i64>) {
        if let Err(e) = self.replies.save(id, branch) {
            self.error = format!("{}: {e}", tr("Could not save preferences"));
        }
    }
    pub fn restore_reply(&mut self) {
        if !self.personal() || self.blank().is_some() {
            return;
        }
        let branch = self.current().unwrap().branch;
        let editor = (0, self.id.clone());
        if self
            .replies
            .branches
            .insert(self.id.clone(), branch)
            .is_some_and(|old| old != branch)
        {
            self.drafts.remove(&editor);
            self.images.remove(&editor);
            self.attachments.forget(&editor);
        }
        let k = key(&self.id, branch);
        // 0.8.1 stored by session ID. Claim the legacy reply exactly once.
        if let Some(r) = self.replies.items.remove(&self.id) {
            self.replies.items.entry(k.clone()).or_insert(r);
        }
        if let Some(r) = self.replies.items.get(&k) {
            self.drafts
                .entry(editor.clone())
                .or_insert_with(|| r.text.clone());
            self.attachments
                .files
                .entry(editor.clone())
                .or_insert_with(|| r.files.clone());
            self.images
                .entry(editor)
                .or_insert_with(|| r.images.clone());
        }
    }
    pub fn sync_branch(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.personal() || self.blank().is_some() {
            return;
        }
        let branch = self.current().unwrap().branch;
        let Some(&old) = self.replies.branches.get(&self.id) else {
            self.replies.branches.insert(self.id.clone(), branch);
            return;
        };
        if old == branch {
            return;
        }
        let images = self.attached().to_vec();
        let files = self.files().to_vec();
        let r = self.replies.items.entry(key(&self.id, old)).or_default();
        r.text = self.editor.read(cx).value().to_string();
        r.images = images;
        r.files = files;
        if !r.text.is_empty() || !r.images.is_empty() || !r.files.is_empty() {
            self.error = tr("Draft saved on another branch").into();
        }
        self.save_replies(&self.id.clone(), Some(old));
        self.restore_reply();
        self.attachments.revision += 1;
        let text = self
            .drafts
            .remove(&(0, self.id.clone()))
            .unwrap_or_default();
        self.editor
            .update(cx, |editor, cx| editor.set_value(text, win, cx));
    }
}

// One development session can serve more than one personal chat. Prefer
// the chat that opened the task card, then the latest surviving delegation.
fn task_source(data: &Snapshot, host: &str, id: &str, visited: &str) -> Option<String> {
    data.tasks
        .iter()
        .filter(|t| t.host == host && t.session == id && !id.is_empty())
        .filter(|t| data.sessions.iter().any(|s| s.personal && s.id == t.source))
        .max_by_key(|t| (t.source == visited, t.started, &t.id))
        .map(|t| t.source.clone())
}

#[cfg(test)]
mod tests {
    use super::{Host, Prefs, Replies, Reply, Session, Snapshot, Startup, px, task_source};
    #[test]
    fn delegated_work_returns_to_the_visited_origin_not_a_background_update() {
        let mut data = Snapshot::default();
        for (host, source, started) in [("remote", "a", 1), ("remote", "b", 2), ("local", "c", 3)] {
            data.sessions.push(Session {
                id: source.into(),
                personal: true,
                ..Default::default()
            });
            data.tasks.push(cosmos_agent::Task {
                host: host.into(),
                session: "work".into(),
                source: source.into(),
                started,
                ..Default::default()
            });
        }
        assert_eq!(
            task_source(&data, "remote", "work", "a").as_deref(),
            Some("a")
        );
        assert_eq!(
            task_source(&data, "remote", "work", "c").as_deref(),
            Some("b")
        );
        assert!(task_source(&data, "local", "unknown", "a").is_none());
    }
    #[test]
    fn legacy_launch_and_local_override() {
        let mut p: Prefs =
            serde_json::from_str(r#"{"start_overview":true,"host":"remote","session":"work"}"#)
                .unwrap();
        let hosts = [
            Host {
                name: "local".into(),
                ..Default::default()
            },
            Host {
                name: "remote".into(),
                ..Default::default()
            },
        ];
        assert_eq!(p.launch(), Startup::Overview);
        p.start_overview = false;
        assert_eq!(p.launch(), Startup::Home);
        p.remember_legacy_page();
        assert_eq!(p.engineering_page, Some(("remote".into(), "work".into())));
        p.startup = Startup::Resume;
        assert_eq!(p.initial_host(&hosts), 1);
        for mode in [Startup::Home, Startup::New] {
            p.startup = mode;
            assert_eq!(p.initial_host(&hosts), 0);
        }
    }
    #[test]
    fn anchors_stay_scoped_and_ignore_truncated_history() {
        let mut replies = Replies::default();
        replies.items.insert(
            "a".into(),
            Reply {
                offset: Some((4, 7.)),
                ..Default::default()
            },
        );
        let restored: Replies =
            serde_json::from_slice(&serde_json::to_vec(&replies).unwrap()).unwrap();
        let mut data = Snapshot {
            id: "a".into(),
            sessions: vec![Session {
                id: "a".into(),
                personal: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut timeline = super::timeline::Timeline::default();
        assert!(restored.anchor(0, &data, &timeline).is_none());
        data.entries = (1..=6)
            .map(|id| super::Entry {
                id,
                kind: "user".into(),
                text: "message".into(),
                ..Default::default()
            })
            .collect();
        timeline.update(&data);
        assert!(restored.anchor(1, &data, &timeline).is_none());
        assert_eq!(
            restored.anchor(0, &data, &timeline).unwrap().offset_in_item,
            px(7.)
        );
    }

    #[test]
    fn emitted_anchor_tracks_receipt_and_ordinal_across_changed_call_order() {
        use super::timeline::{Part, Row, Timeline};
        let data = Snapshot {
            entries: (1..=3)
                .map(|id| super::Entry {
                    id,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut timeline = Timeline::default();
        let message = |result, ordinal| Row {
            source: 0,
            part: Part::Chat {
                result,
                ordinal,
                text: "msg".into(),
            },
        };
        timeline.rows = vec![message(2, 0), message(1, 0), message(1, 1)];
        let mut reply = Reply::default();
        reply.capture(
            Some(super::ListOffset {
                item_ix: 2,
                offset_in_item: px(7.),
            }),
            &data,
            &timeline,
        );
        assert_eq!(reply.node, Some((2, 1)));
        timeline.rows.remove(0);
        let offset = reply.anchor(&data, &timeline).unwrap();
        assert_eq!(offset.item_ix, 1);
        assert_eq!(offset.offset_in_item, px(7.));
    }

    #[test]
    fn node_anchor_survives_reprojection_and_stays_on_its_branch() {
        let mut data = Snapshot {
            id: "s".into(),
            sessions: vec![Session {
                id: "s".into(),
                personal: true,
                branch: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        data.entries = (1..=4)
            .map(|id| super::Entry {
                id,
                kind: "user".into(),
                text: "message".into(),
                ..Default::default()
            })
            .collect();
        let mut timeline = super::timeline::Timeline::default();
        timeline.update(&data);
        let mut reply = Reply::default();
        reply.capture(
            Some(super::ListOffset {
                item_ix: 2,
                offset_in_item: px(9.),
            }),
            &data,
            &timeline,
        );
        timeline.rows.remove(0);
        let mut replies = Replies::default();
        replies.items.insert(super::key("s", 1), reply);
        let anchor = replies.anchor(0, &data, &timeline).unwrap();
        assert_eq!(anchor.item_ix, 1);
        assert_eq!(anchor.offset_in_item, px(9.));
        timeline.rows.remove(1);
        assert_eq!(replies.anchor(0, &data, &timeline).unwrap().item_ix, 0);
        data.sessions[0].branch = 2;
        assert!(replies.anchor(0, &data, &timeline).is_none());
    }
}
