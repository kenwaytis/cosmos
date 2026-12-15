//! Project editors are local, never inserted into a Host snapshot. A random
//! key doubles as the idempotency key when the first message is published.
use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
pub(super) struct Draft {
    host: String,
    pub session: Session,
    pub text: String,
    pub images: Vec<String>,
    pub effort: Option<String>,
    pub fast: Option<bool>,
    // Survives loss of the acknowledgement, even across a Desktop restart.
    sent: Option<String>,
    #[serde(skip)]
    pub sending: bool,
}
fn identity(h: &Host) -> String {
    serde_json::to_string(h).expect("host identity")
}
impl Draft {
    fn new(host: &Host, path: String, data: &Snapshot) -> Self {
        let mut draft = Self {
            host: identity(host),
            session: Session {
                id: uuid::Uuid::new_v4().simple().to_string(),
                path,
                title: "New session".into(),
                state: "idle".into(),
                ..Default::default()
            },
            text: String::new(),
            images: vec![],
            effort: None,
            fast: None,
            sent: None,
            sending: false,
        };
        draft.resolve(data);
        draft
    }
    fn resolve(&mut self, data: &Snapshot) {
        let s = &mut self.session;
        if s.model.is_empty() {
            s.model = data.models.first().cloned().unwrap_or_default();
        }
        if let Some(c) = data.catalog.metadata.get(&s.model) {
            s.effort = c
                .level(self.effort.as_deref().unwrap_or_default())
                .to_owned();
            s.fast = c.priority && self.fast.unwrap_or(c.preferences.fast);
        }
        s.custom_parameters = self.effort.is_some() || self.fast.is_some();
    }
    fn fingerprint(&self) -> String {
        use ring::digest::{Context, SHA256};
        let mut hash = Context::new(&SHA256);
        for part in std::iter::once(&self.text).chain(&self.images) {
            hash.update(&part.len().to_le_bytes());
            hash.update(part.as_bytes());
        }
        format!("{:?}", hash.finish())
    }
    fn matches(&self, host: &Host, path: &str) -> bool {
        !self.session.personal && self.session.path == path && self.host == identity(host)
    }
}

#[derive(Default)]
pub(super) struct Drafts {
    items: Vec<Draft>,
    read_only: bool,
}
impl Drafts {
    pub fn unreadable() -> Self {
        Self {
            items: vec![],
            read_only: true,
        }
    }
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let path = dir.join("drafts.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        Ok(Self {
            items: serde_json::from_slice(&std::fs::read(path)?)?,
            read_only: false,
        })
    }
    fn save(&self, dir: &Path) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.read_only,
            "drafts.json could not be loaded; refusing to overwrite it"
        );
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, &self.items)?;
        file.persist(dir.join("drafts.json"))?;
        Ok(())
    }
    pub fn find(&self, id: &str) -> Option<&Draft> {
        self.items.iter().find(|d| d.session.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Draft> {
        self.items.iter_mut().find(|d| d.session.id == id)
    }
}
impl Desk {
    pub fn blank_projects(&self, n: usize) -> impl Iterator<Item = &Session> {
        let host = identity(&self.hosts[n]);
        self.blanks
            .items
            .iter()
            .filter(move |d| !d.session.personal && d.host == host)
            .map(|d| &d.session)
    }
    pub fn personal_drafts(&self) -> impl Iterator<Item = &Session> {
        let host = identity(&self.hosts[0]);
        self.blanks
            .items
            .iter()
            .rev()
            .filter(move |d| d.session.personal && d.host == host)
            .map(|d| &d.session)
    }
    pub fn open_personal(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        // A new chat never overwrites a partially composed or in-flight chat.
        let host = identity(&self.hosts[0]);
        let id = self
            .blanks
            .items
            .iter()
            .find(|d| {
                d.session.personal
                    && d.host == host
                    && d.sent.is_none()
                    && d.text.is_empty()
                    && d.images.is_empty()
            })
            .map(|d| d.session.id.clone());
        let id = id.unwrap_or_else(|| {
            let data = &self.machines[0].data;
            let mut d = Draft::new(&self.hosts[0], data.personal_path.clone(), data);
            d.session.personal = true;
            let id = d.session.id.clone();
            self.blanks.items.push(d);
            self.persist_blanks();
            id
        });
        self.act(Do::Select(0, id), win, cx);
    }
    pub fn register_project(&mut self, n: usize, path: &str) {
        let m = &mut self.machines[n];
        if m.online
            && !path.is_empty()
            && path != m.data.personal_path
            && m.registered.insert(path.to_owned())
        {
            let _ = self.links[n].try_send(Intent::Call(Request::Register {
                path: path.to_owned(),
            }));
        }
    }
    pub fn blank(&self) -> Option<&Draft> {
        self.blanks.find(&self.id)
    }
    pub fn sending(&self) -> bool {
        self.blank().is_some_and(|d| d.sending)
    }
    pub fn persist_blanks(&mut self) -> bool {
        self.save_draft = None;
        if let Err(e) = self.blanks.save(&home()) {
            self.error = format!("{}: {e}", tr("Could not save preferences"));
            return false;
        }
        true
    }
    pub fn open_blank(&mut self, n: usize, path: String, win: &mut Window, cx: &mut Context<Self>) {
        self.register_project(n, &path);
        self.collapsed.remove(&(n, path.clone()));
        let id = if let Some(d) = self
            .blanks
            .items
            .iter()
            .find(|d| d.matches(&self.hosts[n], &path))
        {
            d.session.id.clone()
        } else {
            let d = Draft::new(&self.hosts[n], path, &self.machines[n].data);
            let id = d.session.id.clone();
            self.blanks.items.push(d);
            self.persist_blanks();
            id
        };
        if self.id == id {
            self.act(Do::Open(Menu::Closed), win, cx)
        } else {
            self.act(Do::Select(n, id), win, cx)
        }
    }
    pub fn set_blank(&mut self, field: &str, value: String) {
        let d = self.blanks.get_mut(&self.id).unwrap();
        if d.sending {
            return;
        }
        match field {
            "model" if d.session.model != value => {
                d.session.model = value;
                d.effort = None;
                d.fast = None;
            }
            "fast" => d.fast = value.parse().ok(),
            "effort" => d.effort = Some(value),
            "parameters" => {
                d.effort = None;
                d.fast = None;
            }
            _ => return,
        }
        d.resolve(&self.machines[self.host].data);
        self.persist_blanks();
    }
    pub fn start_blank(&mut self, mode: &str, text: String, cx: &mut Context<Self>) {
        let d = self.blanks.get_mut(&self.id).unwrap();
        if d.sending {
            return;
        }
        if mode == "shell" && !d.images.is_empty() {
            self.error = tr("Invalid or oversized image").into();
            return;
        }
        d.text = self.editor.read(cx).value().to_string();
        d.sent = Some(d.fingerprint());
        let req = Request::Start {
            personal: d.session.personal,
            id: self.id.clone(),
            path: d.session.path.clone(),
            model: d.session.model.clone(),
            effort: d.effort.clone(),
            fast: d.fast,
            text,
            mode: mode.into(),
            images: d.images.clone(),
        };
        if !self.persist_blanks() {
            return;
        }
        if self.links[self.host].try_send(Intent::Call(req)).is_ok() {
            self.blanks.get_mut(&self.id).unwrap().sending = true;
        } else {
            self.error = tr("Offline · request not sent").into();
        }
    }
    // A snapshot is proof of publication even when Start's reply was lost.
    // Never steal focus on a late acknowledgement, or discard newer edits.
    pub fn reconcile(&mut self, n: usize, win: &mut Window, cx: &mut Context<Self>) {
        let data = &self.machines[n].data;
        let host = identity(&self.hosts[n]);
        let mut promote = None;
        let mut dirty = false;
        self.blanks.items.retain_mut(|d| {
            if d.host != host {
                return true;
            }
            if d.session.personal && n == 0 && !data.personal_path.is_empty() {
                d.session.path.clone_from(&data.personal_path);
            }
            d.resolve(data);
            let id = &d.session.id;
            if !data.sessions.iter().any(|s| s.id == *id) {
                return true;
            }
            dirty = true;
            if d.sent.as_ref() != Some(&d.fingerprint()) {
                self.drafts
                    .insert((n, id.clone()), std::mem::take(&mut d.text));
                self.images
                    .insert((n, id.clone()), std::mem::take(&mut d.images));
            }
            if self.host == n && self.id == *id {
                promote = Some((id.clone(), d.sending));
            }
            false
        });
        if dirty {
            self.persist_blanks();
        }
        if let Some((id, sending)) = promote {
            // The editor already owns this ID. Publication is not navigation:
            // do not close an open picker or steal focus from a settings field.
            let text = self.drafts.remove(&(n, id.clone())).unwrap_or_default();
            self.editor
                .update(cx, |editor, cx| editor.set_value(text, win, cx));
            let _ = self.links[n].try_send(Intent::Focus(id));
            if sending {
                self.promoted = Some(std::time::Instant::now());
            }
        }
    }
    pub fn resume_blank(&self, n: usize) -> bool {
        self.blanks
            .find(&self.prefs.session)
            .is_some_and(|d| d.host == identity(&self.hosts[n]))
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, Drafts, Host, Snapshot};
    #[test]
    fn personal_draft_is_not_a_project_even_at_the_same_path() {
        let host = Host::default();
        let mut d = Draft::new(&host, "/personal".into(), &Snapshot::default());
        d.session.personal = true;
        assert!(!d.matches(&host, "/personal"));
        assert!(
            serde_json::from_slice::<Draft>(&serde_json::to_vec(&d).unwrap())
                .unwrap()
                .session
                .personal
        );
    }
    #[test]
    fn drafts_survive_restart_and_are_scoped_to_endpoint_and_path() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let host = Host {
            name: "box".into(),
            ssh: "one".into(),
            ..Default::default()
        };
        let mut d = Draft::new(&host, "/work".into(), &Snapshot::default());
        d.text = "hello 世界".into();
        d.images.push("data:image/png;base64,AA==".into());
        d.sending = true;
        d.sent = Some(d.fingerprint());
        let id = d.session.id.clone();
        Drafts {
            items: vec![d],
            read_only: false,
        }
        .save(tmp.path())?;
        let mut loaded = Drafts::load(tmp.path())?;
        let d = loaded.get_mut(&id).unwrap();
        assert!(!d.sending && d.matches(&host, "/work") && !d.matches(&host, "/other"));
        assert!(!d.matches(
            &Host {
                ssh: "two".into(),
                ..host
            },
            "/work"
        ));
        assert_eq!(d.sent, Some(d.fingerprint()));
        d.text.push('!');
        assert_ne!(d.sent, Some(d.fingerprint()));
        assert_eq!(d.images.len(), 1);
        assert!(!tmp.path().join("sessions").exists());
        Ok(())
    }
}
