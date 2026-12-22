//! Project editors are local, never inserted into a Host snapshot. A random
//! key doubles as the idempotency key when the first message is published.
use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Draft {
    host: String,
    pub session: Session,
    pub text: String,
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Attachment>,
    pub effort: Option<String>,
    pub fast: Option<bool>,
    // Survives loss of the acknowledgement, even across a Desktop restart.
    pub sent: Option<String>,
    #[serde(default)]
    renamed: bool,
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
            files: vec![],
            effort: None,
            fast: None,
            sent: None,
            renamed: false,
            sending: false,
        };
        if let Some(c) = data.route_defaults.as_ref().and_then(|m| m.get("cell")) {
            draft.session.model.clone_from(&c.model);
            draft.effort.clone_from(&c.effort);
        }
        draft.resolve(data);
        draft
    }
    fn inherit(&mut self, data: &Snapshot) {
        self.session.personal = true;
        self.session.follow_personal = data.route_defaults.is_some();
        self.session.model.clear();
        self.effort = None;
        self.fast = None;
        self.resolve(data);
    }
    fn resolve(&mut self, data: &Snapshot) {
        let s = &mut self.session;
        let inherited = data
            .route_defaults
            .as_ref()
            .filter(|_| s.personal && s.follow_personal)
            .and_then(|m| m.get("cosmos"));
        if let Some(d) = inherited {
            s.model.clone_from(&d.model);
        } else if s.model.is_empty() || (s.follow_personal && data.route_defaults.is_some()) {
            s.model = data.models.first().cloned().unwrap_or_default();
        }
        if let Some(c) = data.catalog.metadata.get(&s.model) {
            s.effort = c
                .level(
                    self.effort
                        .as_deref()
                        .or_else(|| inherited.and_then(|c| c.effort.as_deref()))
                        .unwrap_or_default(),
                )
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
        if !self.files.is_empty() {
            hash.update(&serde_json::to_vec(&self.files).expect("file metadata"));
        }
        format!("{:?}", hash.finish())
    }
    pub fn failed(&mut self, error: &str) {
        self.sending = false;
        // A transport error is not evidence that Start failed. Leave the
        // fingerprint intact until a snapshot can reconcile a lost reply.
        if error.contains("session id already used for a different first message") {
            self.sent = None;
        }
    }
    pub fn on(&self, host: &Host) -> bool {
        self.host == identity(host)
    }
    pub fn personal_on(&self, host: &Host) -> bool {
        self.session.personal && self.on(host)
    }
    fn version(&self) -> String {
        // Deliberately ignore model metadata resolved in response to Sync.
        format!(
            "{}:{:?}",
            self.fingerprint(),
            (
                &self.host,
                (!self.session.follow_personal).then_some(&self.session.model),
                &self.session.title,
                &self.effort,
                self.fast,
                &self.sent
            )
        )
    }
    fn matches(&self, host: &Host, path: &str) -> bool {
        !self.session.personal && self.session.path == path && self.host == identity(host)
    }
}

#[derive(Default)]
pub(super) struct Drafts {
    items: Vec<Draft>,
    pub read_only: bool,
    versions: HashMap<String, String>,
    recovery: HashMap<String, String>,
}
impl Drafts {
    pub fn unreadable() -> Self {
        Self {
            read_only: true,
            ..Default::default()
        }
    }
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let path = dir.join("drafts.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let items: Vec<Draft> = serde_json::from_slice(&std::fs::read(path)?)?;
        let versions: HashMap<_, _> = items
            .iter()
            .map(|d| (d.session.id.clone(), d.version()))
            .collect();
        anyhow::ensure!(items.len() == versions.len(), "duplicate draft ID");
        Ok(Self {
            items,
            versions,
            ..Default::default()
        })
    }
    pub fn personal(&self, host: &Host) -> impl Iterator<Item = &Draft> {
        let host = identity(host);
        self.items
            .iter()
            .filter(move |d| d.session.personal && d.host == host)
    }
    pub fn reserve_locked(
        &mut self,
        dir: &Path,
        host: &Host,
        data: &Snapshot,
        id: &str,
    ) -> anyhow::Result<()> {
        let mut disk = Self::load(dir)?;
        let d = if let Some(d) = disk.find(id) {
            anyhow::ensure!(d.personal_on(host), "draft identity mismatch");
            d.clone()
        } else {
            let mut d = Draft::new(host, data.personal_path.clone(), data);
            d.inherit(data);
            d.session.id = id.into();
            disk.items.push(d.clone());
            disk.write(dir)?;
            d
        };
        self.versions.insert(id.to_owned(), d.version());
        self.items.push(d);
        Ok(())
    }
    fn write(&self, dir: &Path) -> anyhow::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, &self.items)?;
        file.persist(dir.join("drafts.json"))?;
        Ok(())
    }
    fn save(&mut self, dir: &Path) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.read_only,
            "drafts.json could not be loaded; refusing to overwrite it"
        );
        let _guard = identity::lock(dir)?;
        let mut disk = Self::load(dir)?;
        // Merge only local mutations; a window opened before another one
        // reserved the main draft must not delete or overwrite that draft.
        disk.items.retain(|d| {
            let id = &d.session.id;
            self.find(id).is_some() || self.versions.get(id) != disk.versions.get(id)
        });
        let mut conflict = false;
        let mut versions = self.versions.clone();
        versions.retain(|id, _| self.find(id).is_some());
        for d in &self.items {
            let id = &d.session.id;
            let version = d.version();
            if versions.get(id) == Some(&version) {
                continue;
            }
            if disk.versions.get(id) != versions.get(id) && disk.versions.get(id) != Some(&version)
            {
                conflict = true;
                // A second window may already have published this ID. Keep
                // the other composition as an independent, never-sent draft.
                if d.session.personal
                    && (!d.text.is_empty() || !d.images.is_empty() || !d.files.is_empty())
                {
                    let mut copy = d.clone();
                    copy.sent = None;
                    copy.sending = false;
                    let recovery = self
                        .recovery
                        .entry(id.clone())
                        .or_insert_with(|| uuid::Uuid::new_v4().simple().to_string());
                    copy.session.id = recovery.clone();
                    if let Some(old) = disk.get_mut(recovery) {
                        *old = copy;
                    } else {
                        disk.items.push(copy);
                    }
                }
                continue;
            }
            versions.insert(id.clone(), version);
            if let Some(old) = disk.get_mut(id) {
                *old = d.clone()
            } else {
                disk.items.push(d.clone())
            }
        }
        disk.write(dir)?;
        self.versions = versions;
        anyhow::ensure!(!conflict, "{}", tr("Draft changed in another window"));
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
    pub fn new_personal(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let data = &self.machines[0].data;
        if !self.machines[0].online || data.personal_path.is_empty() {
            self.error = tr("Connection lost · reconnecting automatically").into();
            return;
        }
        if self.blanks.read_only {
            self.error = tr("Could not load drafts.json").into();
            return;
        }
        // Repeated startup or Ctrl+N must not create a trail of empty topics.
        // Never reuse the global reservation, a named draft, a customized route,
        // an in-flight publication or an attachment-only draft.
        let reusable = self
            .blanks
            .personal(&self.hosts[0])
            .find(|d| {
                d.session.id != self.identity.main_id
                    && d.text.is_empty()
                    && d.images.is_empty()
                    && d.files.is_empty()
                    && !d.sending
                    && d.sent.is_none()
                    && !d.renamed
                    && d.session.title == "New session"
                    && d.session.follow_personal == data.route_defaults.is_some()
                    && !data.sessions.iter().any(|s| s.id == d.session.id)
                    && (d.session.id != self.id || self.editor.read(cx).value().is_empty())
            })
            .map(|d| d.session.id.clone());
        if let Some(id) = reusable {
            self.act(Do::Select(0, id), win, cx);
            return;
        }
        let mut d = Draft::new(&self.hosts[0], data.personal_path.clone(), data);
        d.inherit(data);
        let id = d.session.id.clone();
        self.blanks.items.push(d);
        if !self.persist_blanks() {
            self.blanks.items.pop();
            return;
        }
        self.act(Do::Select(0, id), win, cx);
    }
    pub fn register_project(&mut self, n: usize, path: &str) {
        let m = &mut self.machines[n];
        if m.online
            && !path.is_empty()
            && path != m.data.personal_path
            && !m.registered.contains(path)
            && self.links[n]
                .try_send(Intent::Call(Request::Register {
                    path: path.to_owned(),
                }))
                .is_ok()
        {
            m.registered.insert(path.to_owned());
        }
    }
    pub fn blank(&self) -> Option<&Draft> {
        self.blanks.find(&self.id).filter(|d| {
            d.host == identity(&self.hosts[self.host]) && (!d.session.personal || self.host == 0)
        })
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
    // Draft IDs are not Host sessions yet. Never send a rename or deletion
    // for one, even if it races another window publishing the same ID.
    pub fn change_chat_draft(
        &mut self,
        id: &str,
        title: Option<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self
            .blanks
            .items
            .iter()
            .position(|d| d.session.id == id && d.personal_on(&self.hosts[0]))
        else {
            return false;
        };
        let deleting = title.is_none();
        let change = (|| -> anyhow::Result<()> {
            let dir = home();
            let _guard = identity::lock(&dir)?;
            let d = &self.blanks.items[index];
            anyhow::ensure!(
                !self.blanks.read_only
                    && !d.sending
                    && !self.machines[0].data.sessions.iter().any(|s| s.id == id),
                "{}",
                tr("Draft changed in another window")
            );
            let i = identity::Identity::load(&dir)?
                .ok_or_else(|| anyhow::anyhow!("missing identity"))?;
            anyhow::ensure!(
                i.main_id != id,
                "{}",
                tr("The global conversation is permanent")
            );
            let mut disk = Drafts::load(&dir)?;
            anyhow::ensure!(
                disk.versions.get(id) == self.blanks.versions.get(id),
                "{}",
                tr("Draft changed in another window")
            );
            if let Some(title) = title {
                let mut next = d.clone();
                next.session.title = title;
                next.renamed = true;
                *disk
                    .get_mut(id)
                    .ok_or_else(|| anyhow::anyhow!("missing draft"))? = next.clone();
                disk.write(&dir)?;
                self.blanks.versions.insert(id.to_owned(), next.version());
                self.blanks.items[index] = next;
            } else {
                disk.items.retain(|d| d.session.id != id);
                disk.write(&dir)?;
                self.blanks.versions.remove(id);
                self.blanks.items.remove(index);
            }
            Ok(())
        })();
        if let Err(e) = change {
            self.error = e.to_string();
        } else if deleting && self.host == 0 && self.id == id {
            self.act(Do::Select(0, self.identity.main_id.clone()), win, cx);
            self.drafts.remove(&(0, id.to_owned()));
            self.images.remove(&(0, id.to_owned()));
            self.attachments.forget(&(0, id.to_owned()));
        }
        self.act(Do::Open(Menu::Closed), win, cx);
        true
    }
    pub fn set_blank(&mut self, field: &str, value: String) {
        let d = self.blanks.get_mut(&self.id).unwrap();
        if d.sending {
            return;
        }
        let data = &self.machines[self.host].data;
        match field {
            "inherit_personal" if d.session.personal => d.inherit(data),
            "agent" => {
                let Some(c) = data.route_defaults.as_ref().and_then(|m| m.get(&value)) else {
                    return;
                };
                d.session.model.clone_from(&c.model);
                d.session.follow_personal = false;
                d.effort.clone_from(&c.effort);
                d.fast = None;
            }
            "model" if d.session.model != value || d.session.follow_personal => {
                d.session.follow_personal = false;
                d.session.model = value;
                d.effort = None;
                d.fast = None;
            }
            "fast" | "effort" => {
                d.session.follow_personal = false;
                if field == "fast" {
                    d.fast = value.parse().ok();
                } else {
                    d.effort = (!value.is_empty()).then_some(value);
                }
            }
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
        if self.personal()
            && (self.data().personal_path.is_empty()
                || self.data().sessions.iter().any(|s| s.id == self.id)
                || (self.identity.main_id == self.id && self.identity.needs_review()))
        {
            self.error = tr("Global conversation unavailable").into();
            return;
        }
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
            model: if d.session.follow_personal
                && self.machines[self.host].data.route_defaults.is_some()
            {
                String::new()
            } else {
                d.session.model.clone()
            },
            effort: d.effort.clone(),
            fast: d.fast,
            text,
            mode: mode.into(),
            images: d.images.clone(),
        }
        .with_attachments(d.files.clone());
        if !self.persist_blanks() {
            self.blanks.get_mut(&self.id).unwrap().sent = None;
            return;
        }
        if self.links[self.host].try_send(Intent::Call(req)).is_ok() {
            self.blanks.get_mut(&self.id).unwrap().sending = true;
        } else {
            self.blanks.get_mut(&self.id).unwrap().sent = None;
            self.error = tr("Offline · request not sent").into();
        }
    }
    // A snapshot is proof of publication even when Start's reply was lost.
    // Never steal focus on a late acknowledgement, or discard newer edits.
    pub fn reconcile(&mut self, n: usize, win: &mut Window, cx: &mut Context<Self>) {
        if n == 0 {
            self.sync_identity();
        }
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
            let Some(session) = data.sessions.iter().find(|s| s.id == *id) else {
                return true;
            };
            if (d.session.personal && n != 0) || session.personal != d.session.personal {
                return true;
            }
            if d.sent.as_ref() != Some(&d.fingerprint())
                && (!d.text.is_empty() || !d.images.is_empty() || !d.files.is_empty())
            {
                if d.session.personal
                    && let Err(e) = self.replies.keep(session, d)
                {
                    self.error = format!("{}: {e}", tr("Could not save preferences"));
                    return true;
                }
                self.drafts
                    .insert((n, id.clone()), std::mem::take(&mut d.text));
                self.attachments
                    .files
                    .insert((n, id.clone()), std::mem::take(&mut d.files));
                self.images
                    .insert((n, id.clone()), std::mem::take(&mut d.images));
            }
            if d.session.personal
                && d.sent.is_some()
                && d.renamed
                && !d.session.title.is_empty()
                && session.title != d.session.title
            {
                let _ = self.links[n].try_send(Intent::Call(Request::Change {
                    id: id.clone(),
                    field: "title".into(),
                    value: d.session.title.clone(),
                }));
            }
            dirty = true;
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
            ..Default::default()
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

    #[test]
    fn original_and_targets_participate_in_draft_reconciliation() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("sample.txt");
        std::fs::write(&path, b"not-the-draft")?;
        let mut draft = Draft::new(&Host::default(), "/example".into(), &Snapshot::default());
        let legacy = serde_json::to_string(&draft)?;
        assert!(!legacy.contains("\"files\""));
        let empty = draft.fingerprint();
        assert_eq!(serde_json::from_str::<Draft>(&legacy)?.fingerprint(), empty);
        draft.files.push(cosmos_agent::attachments::select(&path)?);
        let local = draft.fingerprint();
        assert_ne!(empty, local);
        draft.files[0].targets.push("local".into());
        assert_ne!(local, draft.fingerprint());
        let json = serde_json::to_string(&draft)?;
        assert!(!json.contains("not-the-draft"));
        assert_eq!(serde_json::from_str::<Draft>(&json)?.files, draft.files);
        Ok(())
    }

    #[test]
    fn losing_window_keeps_a_single_unsent_recovery_draft() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let host = Host::default();
        let mut main = Draft::new(&host, "/p".into(), &Snapshot::default());
        main.session.personal = true;
        let id = main.session.id.clone();
        let mut winner = Drafts {
            items: vec![main],
            ..Default::default()
        };
        winner.save(dir)?;
        let mut other = Drafts::load(dir)?;
        let d = winner.get_mut(&id).unwrap();
        d.text = "sent".into();
        d.sent = Some(d.fingerprint());
        d.failed("disconnected");
        assert!(d.sent.is_some());
        winner.save(dir)?;
        for text in ["another", "another message"] {
            let d = other.get_mut(&id).unwrap();
            d.text = text.into();
            d.sent = Some(d.fingerprint());
            assert!(other.save(dir).is_err());
        }
        let saved = Drafts::load(dir)?;
        assert_eq!(saved.personal(&host).count(), 2);
        assert_eq!(saved.find(&id).unwrap().text, "sent");
        let unsent = saved.personal(&host).find(|d| d.session.id != id).unwrap();
        assert_eq!(unsent.text, "another message");
        assert!(unsent.sent.is_none());
        winner.items.clear();
        winner.save(dir)?;
        assert_eq!(Drafts::load(dir)?.personal(&host).count(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod route_tests {
    use super::{Draft, Host, Snapshot};
    use cosmos_agent::{Capability, delegation::Choice};

    #[test]
    fn old_personal_drafts_stay_pinned_and_new_ones_follow_only_cosmos() {
        let mut data = Snapshot {
            models: vec!["old".into()],
            ..Default::default()
        };
        let mut old = Draft::new(&Host::default(), String::new(), &data);
        old.session.personal = true;
        old.text = "keep this".into();
        let mut old: Draft = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        let cap = |route: &str| Capability {
            id: "same".into(),
            route: route.into(),
            levels: vec!["low".into(), "high".into()],
            preferences: cosmos_agent::ModelPreferences {
                effort: Some("low".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let choice = |model: &str| Choice {
            model: model.into(),
            route: model.into(),
            agent: "cell".into(),
            effort: Some("high".into()),
        };
        data.catalog.metadata.insert("a".into(), cap("a"));
        data.catalog.metadata.insert("b".into(), cap("b"));
        data.route_defaults =
            Some([("cosmos".into(), choice("a")), ("cell".into(), choice("b"))].into());
        old.resolve(&data);
        assert_eq!(old.session.model, "old");
        let mut new = Draft::new(&Host::default(), String::new(), &data);
        assert_eq!(new.session.model, "b");
        new.inherit(&data);
        assert_eq!(new.session.model, "a");
        assert_eq!(new.session.effort, "high");
        let version = new.version();
        data.route_defaults.as_mut().unwrap().insert(
            "cosmos".into(),
            Choice {
                effort: None,
                ..choice("b")
            },
        );
        new.resolve(&data);
        assert_eq!(new.session.model, "b");
        assert_eq!(new.session.effort, "low");
        assert_eq!(version, new.version());
        assert_eq!(old.text, "keep this");
    }
}
