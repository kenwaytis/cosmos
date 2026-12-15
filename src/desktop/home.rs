//! Home points to the last personal conversation the user visited, not the
//! most recently updated session. Only the local Host owns this namespace.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Startup {
    #[default]
    Resume,
    Home,
    New,
    Overview,
}
impl Startup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Last page",
            Self::Home => "Home",
            Self::New => "New personal chat",
            Self::Overview => "Overview",
        }
    }
}
impl Prefs {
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
}
#[derive(Default, Serialize, Deserialize)]
struct Reply {
    text: String,
    images: Vec<String>,
    offset: Option<(usize, f32)>,
}
impl Replies {
    pub fn load() -> Self {
        let path = home().join("personal-replies.json");
        if !path.exists() {
            return Self::default();
        }
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| Self {
                read_only: true,
                ..Default::default()
            })
    }
    fn save(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.read_only, "Could not load personal-replies.json");
        let mut file = tempfile::NamedTempFile::new_in(home())?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(home().join("personal-replies.json"))?;
        Ok(())
    }
    pub fn offset(&self, id: &str, count: usize) -> Option<ListOffset> {
        let (item_ix, y) = self.items.get(id)?.offset?;
        (item_ix < count).then_some(ListOffset {
            item_ix,
            offset_in_item: px(y),
        })
    }
}
impl Desk {
    pub fn personal(&self) -> bool {
        self.host == 0 && self.current().is_some_and(|s| s.personal)
    }
    pub fn placeholder(&self) -> &'static str {
        tr(if self.personal() {
            "Ask anything or plan a task…"
        } else {
            "Ask for a change, or type ! to run a command…"
        })
    }
    pub fn restore_page(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.resume = false;
        if self.menu != Menu::Closed || self.current().is_some() {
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
            Startup::New => Do::NewPersonal,
            _ => Do::Home,
        };
        self.act(action, win, cx);
    }
    pub fn open_home(&mut self, fresh: bool, win: &mut Window, cx: &mut Context<Self>) {
        if !fresh && self.personal() {
            self.act(Do::Open(Menu::Closed), win, cx);
            return;
        }
        let data = &self.machines[0].data;
        let last = &self.prefs.personal_session;
        if !fresh
            && (data.sessions.iter().any(|s| s.personal && s.id == *last)
                || self.personal_drafts().any(|s| s.id == *last))
        {
            self.act(Do::Select(0, last.clone()), win, cx);
        } else if data.personal_path.is_empty() {
            self.error = tr("Connection lost · reconnecting automatically").into();
        } else {
            self.open_personal(win, cx);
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
        if !self.personal() || self.blank().is_some() {
            return;
        }
        let images = self.attached().to_vec();
        let r = self.replies.items.entry(self.id.clone()).or_default();
        r.text = self.editor.read(cx).value().to_string();
        r.images = images;
        if self.list.item_count() != 0 {
            r.offset =
                if self.list.is_following_tail() || self.list.is_scrolled_to_end() == Some(true) {
                    None
                } else {
                    let pos = self.list.logical_scroll_top();
                    Some((pos.item_ix, pos.offset_in_item.into()))
                };
        }
        if r.text.is_empty() && r.images.is_empty() && r.offset.is_none() {
            self.replies.items.remove(&self.id);
        }
        self.save_replies();
    }
    pub fn forget_reply(&mut self, id: &str) {
        if self.replies.items.remove(id).is_some() {
            self.save_replies();
        }
    }
    fn save_replies(&mut self) {
        if let Err(e) = self.replies.save() {
            self.error = format!("{}: {e}", tr("Could not save preferences"));
        }
    }
    pub fn restore_reply(&mut self) {
        if !self.personal() {
            return;
        }
        let Some(r) = self.replies.items.get(&self.id) else {
            return;
        };
        let key = (0, self.id.clone());
        self.drafts
            .entry(key.clone())
            .or_insert_with(|| r.text.clone());
        self.images.entry(key).or_insert_with(|| r.images.clone());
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
        assert!(restored.offset("b", 6).is_none());
        assert!(restored.offset("a", 4).is_none());
        assert_eq!(restored.offset("a", 6).unwrap().offset_in_item, px(7.));
    }
}
