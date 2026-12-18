//! A profile-local reference, never a new session kind or a Host preference.
use super::*;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fs::File, path::Path};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Reserved,
    Published,
    NeedsReview,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    schema: u32,
    pub main_id: String,
    phase: Phase,
    greeting_version: u32,
    #[serde(rename = "display_name")]
    pub name: String,
    #[serde(rename = "avatar_seed")]
    pub seed: String,
    #[serde(rename = "avatar_generation")]
    pub generation: u64,
    pub preset: usize,
    pub motion: bool,
    // Kept for Host-side SOUL migration. Never write a synthetic legacy style.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    style: String,
}
impl Default for Identity {
    fn default() -> Self {
        Self {
            schema: 1,
            main_id: String::new(),
            phase: Phase::Reserved,
            greeting_version: 0,
            name: "Cosmos".into(),
            seed: "csm-0219".into(),
            generation: 0,
            preset: 0,
            motion: true,
            style: String::new(),
        }
    }
}

// Lock a stable inode, not a JSON file replaced by rename. Never hold the lock
// across UI callbacks, Host IO, or an await.
pub(super) fn lock(dir: &Path) -> Result<File> {
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("personal-identity.lock"))?;
    lock.lock()?;
    Ok(lock)
}
const FILE: &str = "personal-identity.json";
const BACKUP: &str = "desktop-backup-0.10";

// Run before any window, draft reconciliation or preference write. Publish all
// four originals as one snapshot, so a crash cannot mark a partial copy done.
pub(super) fn desktop_prefs(dir: &Path) -> Result<Prefs> {
    let _guard = lock(dir)?;
    let backup = dir.join(BACKUP);
    if !backup.try_exists()? {
        let staging = tempfile::tempdir_in(dir)?;
        for name in ["desktop.json", FILE, "drafts.json", "personal-replies.json"] {
            let path = dir.join(name);
            if path.try_exists()? {
                ensure!(path.symlink_metadata()?.is_file(), "invalid {name}");
                let mut out = File::create(staging.path().join(name))?;
                std::io::copy(&mut File::open(path)?, &mut out)?;
                out.sync_all()?;
            }
        }
        std::fs::rename(staging.path(), &backup)?;
    }
    ensure!(backup.symlink_metadata()?.is_dir(), "invalid {BACKUP}");
    let path = dir.join("desktop.json");
    if !path.try_exists()? {
        return Ok(Prefs {
            right_open: true,
            auto_expand_work: true,
            work_expansion_migrated: true,
            personal_tab: super::activity_tab(),
            ..Default::default()
        });
    }
    let mut json: serde_json::Value = serde_json::from_reader(File::open(path)?)?;
    if json.get("showing_cosmos").is_some() || json.get("other_layout").is_some() {
        // Old inspector indices describe a different set of pages. Retain the
        // current window's measurements, including a legacy alternate width.
        json.as_object_mut().unwrap().remove("personal_tab");
        if json["left_width"].is_null() {
            json["left_width"] = json["other_layout"]["left_width"].clone();
        }
    }
    let mut prefs: Prefs = serde_json::from_value(json)?;
    // 0.10.3 opts existing profiles in once; subsequent choices survive restarts.
    if !prefs.work_expansion_migrated {
        prefs.auto_expand_work = true;
        prefs.work_expansion_migrated = true;
    }
    Ok(prefs)
}

impl Identity {
    pub fn needs_review(&self) -> bool {
        self.phase == Phase::NeedsReview
    }
    pub(super) fn load(dir: &Path) -> Result<Option<Self>> {
        let path = dir.join(FILE);
        if !path.try_exists()? {
            return Ok(None);
        }
        let i: Self = serde_json::from_reader(File::open(path)?)?;
        i.validate()?;
        Ok(Some(i))
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == 1
                && !self.main_id.is_empty()
                && self.greeting_version <= 1
                && self.preset < 6
                && !self.name.trim().is_empty()
                && !self.seed.is_empty(),
            "invalid personal identity"
        );
        if self.phase == Phase::Reserved {
            ensure!(valid_key(&self.main_id), "invalid reservation")
        }
        Ok(())
    }
    fn save(&self, dir: &Path) -> Result<()> {
        self.validate()?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, self)?;
        file.as_file().sync_all()?;
        file.persist(dir.join(FILE))?;
        Ok(())
    }
    fn choose(data: &Snapshot, drafts: &drafts::Drafts, host: &Host, last: &str) -> Self {
        // Session has no creation time. Updated, pin and snapshot order are
        // deliberately irrelevant. A sent draft is never auto-resubmitted.
        let mut i = Self::default();
        if let Some(s) = data
            .sessions
            .iter()
            .filter(|s| s.personal && !s.id.is_empty())
            .min_by_key(|s| (s.id != last, &s.id))
        {
            i.main_id = s.id.clone();
            i.phase = Phase::Published;
        } else if let Some(d) = drafts
            .personal(host)
            .filter(|d| {
                valid_key(&d.session.id) && !data.sessions.iter().any(|s| s.id == d.session.id)
            })
            .min_by_key(|d| (d.session.id != last, d.sent.is_some(), &d.session.id))
        {
            i.main_id = d.session.id.clone();
        } else {
            i.main_id = uuid::Uuid::new_v4().simple().to_string();
            i.greeting_version = u32::from(data.sessions.is_empty());
        }
        i
    }
    fn observe(&mut self, data: &Snapshot) {
        let role = data
            .sessions
            .iter()
            .find(|s| s.id == self.main_id)
            .map(|s| s.personal);
        self.phase = match (self.phase, role) {
            (_, Some(true)) => Phase::Published,
            (Phase::Reserved, None) => Phase::Reserved,
            _ => Phase::NeedsReview,
        };
    }
    fn reconcile(
        dir: &Path,
        data: &Snapshot,
        drafts: &mut drafts::Drafts,
        host: &Host,
        last: &str,
    ) -> Result<Self> {
        ensure!(
            !data.personal_path.is_empty() && host.ssh.is_empty() && !drafts.read_only,
            "local personal sessions unavailable"
        );
        let _guard = lock(dir)?;
        let old = Self::load(dir)?;
        let mut i = match old.as_ref() {
            Some(i) => i.clone(),
            None => Self::choose(data, &drafts::Drafts::load(dir)?, host, last),
        };
        i.observe(data);
        if i.phase == Phase::Reserved
            && drafts
                .find(&i.main_id)
                .is_some_and(|d| !d.personal_on(host))
        {
            i.phase = Phase::NeedsReview;
        }
        // The reference is durable first: a crash here repairs the SAME draft.
        if old.as_ref() != Some(&i) {
            i.save(dir)?;
        }
        if i.phase == Phase::Reserved && drafts.find(&i.main_id).is_none() {
            drafts.reserve_locked(dir, host, data, &i.main_id)?;
        }
        Ok(i)
    }
}
fn valid_key(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Desk {
    pub fn sync_identity(&mut self) {
        let data = &self.machines[0].data;
        if data.personal_path.is_empty() || !self.machines[0].online {
            return;
        }
        // Do no filesystem work on streaming deltas.
        if !self.identity.main_id.is_empty() {
            let mut next = self.identity.clone();
            next.observe(data);
            if next.phase == self.identity.phase {
                return;
            }
        }
        match Identity::reconcile(
            &home(),
            data,
            &mut self.blanks,
            &self.hosts[0],
            &self.prefs.personal_session,
        ) {
            Ok(i) => {
                if i.needs_review() {
                    self.error = tr("Global conversation unavailable").into();
                }
                self.identity = i;
            }
            Err(e) => self.error = format!("{}: {e}", tr("Could not load personal-identity.json")),
        }
    }
    pub fn edit_identity(&mut self, edit: impl FnOnce(&mut Identity)) -> bool {
        let result = (|| -> Result<Identity> {
            let dir = home();
            let _guard = lock(&dir)?;
            let mut i = Identity::load(&dir)?.ok_or_else(|| anyhow::anyhow!("missing identity"))?;
            let binding = i.main_id.clone();
            edit(&mut i);
            ensure!(binding == i.main_id, "The global conversation is permanent");
            i.save(&dir)?;
            Ok(i)
        })();
        match result {
            Ok(i) => {
                self.identity = i;
                true
            }
            Err(e) => {
                self.error = format!("{}: {e}", tr("Could not save preferences"));
                false
            }
        }
    }
    pub fn allow_delete(&mut self, id: &str) -> bool {
        if !self.machines[0]
            .data
            .sessions
            .iter()
            .any(|s| s.personal && s.id == id)
        {
            return true;
        }
        match Identity::load(&home()) {
            Ok(Some(i)) if i.main_id != id => true,
            _ => {
                self.error = tr("The global conversation is permanent").into();
                false
            }
        }
    }
    pub fn main_chat(&self) -> bool {
        self.personal() && self.identity.main_id == self.id
    }
    pub fn dismiss_guide(&mut self) {
        if self.welcome() {
            let id = self.id.clone();
            self.edit_identity(|i| {
                if i.main_id == id {
                    i.greeting_version = 0;
                }
            });
        }
        self.guide_open = false;
    }
    pub fn welcome(&self) -> bool {
        self.main_chat()
            && self.identity.phase == Phase::Reserved
            && self.identity.greeting_version == 1
            && self.blank().is_some_and(|d| d.sent.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::{FILE, Host, Identity, Path, Phase, Result, Session, Snapshot, drafts, valid_key};
    use drafts::Drafts;
    #[test]
    fn first_launch_starts_in_the_unified_view_with_activity() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = super::desktop_prefs(tmp.path())?;
        assert!(p.right_open && !p.hide_sidebar && !p.personal_pinned);
        assert!(p.auto_expand_work);
        assert_eq!(p.personal_tab, super::activity_tab());
        assert_eq!(p.startup, super::Startup::Resume);
        Ok(())
    }
    #[test]
    fn upgrade_expands_work_once_then_respects_opt_out() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("desktop.json");
        for previous in ["{}", r#"{"auto_expand_work":false}"#] {
            std::fs::write(&path, previous)?;
            let mut prefs = super::desktop_prefs(tmp.path())?;
            assert!(prefs.auto_expand_work);
            prefs.auto_expand_work = false;
            std::fs::write(&path, serde_json::to_vec(&prefs)?)?;
            assert!(!super::desktop_prefs(tmp.path())?.auto_expand_work);
        }
        Ok(())
    }
    #[test]
    fn upgrade_preserves_binding_style_and_original_desktop_on_retry() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut i = sync(dir, &["a", "b"], "b")?;
        i.style = "brief".into();
        i.save(dir)?;
        let old = br#"{"showing_cosmos":true,"startup":"new","language":"ja","other_layout":{"left_width":260},"personal_tab":0}"#;
        std::fs::write(dir.join("desktop.json"), old)?;
        let mut p = super::desktop_prefs(dir)?;
        assert_eq!(p.startup, super::Startup::Global);
        assert_eq!(p.personal_tab, super::activity_tab());
        assert_eq!(p.left_width, Some(260.));
        assert_eq!(p.language, "ja");
        p.personal_tab = 2;
        std::fs::write(dir.join("desktop.json"), serde_json::to_vec(&p)?)?;
        assert_eq!(super::desktop_prefs(dir)?.personal_tab, 2);
        assert_eq!(
            std::fs::read(dir.join(super::BACKUP).join("desktop.json"))?,
            old
        );
        let saved = sync(dir, &["a", "b"], "a")?;
        assert_eq!(saved.main_id, "b");
        assert_eq!(saved.style, "brief");
        Ok(())
    }
    fn snapshot(ids: &[&str]) -> Snapshot {
        Snapshot {
            personal_path: "/personal".into(),
            sessions: ids
                .iter()
                .enumerate()
                .map(|(ix, id)| Session {
                    id: (*id).into(),
                    personal: true,
                    updated: ix as i64,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
    fn sync(dir: &Path, ids: &[&str], last: &str) -> Result<Identity> {
        Identity::reconcile(
            dir,
            &snapshot(ids),
            &mut Drafts::load(dir)?,
            &Host::default(),
            last,
        )
    }
    #[test]
    fn guide_skip_is_durable_and_does_not_create_another_draft() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut i = sync(dir, &[], "")?;
        assert_eq!(i.greeting_version, 1);
        let before = std::fs::read(dir.join("drafts.json"))?;
        i.greeting_version = 0;
        i.save(dir)?;
        let reloaded = sync(dir, &[], "")?;
        assert_eq!(reloaded.greeting_version, 0);
        assert_eq!(reloaded.main_id, i.main_id);
        assert_eq!(before, std::fs::read(dir.join("drafts.json"))?);
        let mut old = snapshot(&["old-project"]);
        old.sessions[0].personal = false;
        let chosen = Identity::choose(&old, &Drafts::default(), &Host::default(), "");
        assert_eq!(chosen.greeting_version, 0);
        Ok(())
    }
    #[test]
    fn legacy_binding_does_not_track_activity_or_touch_history() -> Result<()> {
        for (last, want) in [("b", "b"), ("project", "a"), ("", "a")] {
            let tmp = tempfile::tempdir()?;
            let dir = tmp.path();
            let file = dir.join("history.jsonl");
            std::fs::write(&file, b"unchanged")?;
            let mut data = snapshot(&["project", "b", "a", "c"]);
            data.sessions[0].personal = false;
            let i =
                Identity::reconcile(dir, &data, &mut Drafts::default(), &Host::default(), last)?;
            assert_eq!(i.main_id, want);
            assert_eq!(i.greeting_version, 0);
            assert_eq!(i.phase, Phase::Published);
            assert_eq!(sync(dir, &["a", "b", "c"], "c")?.main_id, want);
            assert!(sync(dir, &["c"], "c")?.needs_review());
            assert!(!dir.join("drafts.json").exists());
            assert_eq!(std::fs::read(file)?, b"unchanged");
        }
        Ok(())
    }
    #[test]
    fn racing_windows_crash_repair_lost_ack_and_role_mismatch() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let ids = std::thread::scope(|s| {
            let handles: Vec<_> = (0..5)
                .map(|_| s.spawn(|| sync(dir, &[], "").unwrap().main_id))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        let id = &ids[0];
        assert!(valid_key(id));
        assert!(ids.iter().all(|other| other == id));
        assert_eq!(Drafts::load(dir)?.personal(&Host::default()).count(), 1);
        std::fs::remove_file(dir.join("drafts.json"))?;
        let mut i = sync(dir, &[], "")?;
        assert_eq!(&i.main_id, id);
        assert_eq!(i.greeting_version, 1);
        assert!(Drafts::load(dir)?.find(id).is_some());
        i.name = "Test".into();
        i.motion = false;
        i.save(dir)?;
        let i = sync(dir, &[id], "")?;
        assert_eq!(i.phase, Phase::Published);
        assert!(!i.motion);
        assert_eq!(i.name, "Test");
        let mut invalid = snapshot(&[id]);
        invalid.sessions[0].personal = false;
        assert!(
            Identity::reconcile(dir, &invalid, &mut Drafts::load(dir)?, &Host::default(), "")?
                .needs_review()
        );
        assert!(sync(dir, &[], "")?.needs_review());
        Ok(())
    }
    #[test]
    fn offline_unknown_schema_or_broken_drafts_cannot_reserve() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        assert!(
            Identity::reconcile(
                dir,
                &Snapshot::default(),
                &mut Drafts::default(),
                &Host::default(),
                ""
            )
            .is_err()
        );
        assert!(
            Identity::reconcile(
                dir,
                &snapshot(&[]),
                &mut Drafts::unreadable(),
                &Host::default(),
                ""
            )
            .is_err()
        );
        assert!(!dir.join(FILE).exists());
        for bytes in ["{", r#"{"schema":99}"#] {
            std::fs::write(dir.join(FILE), bytes)?;
            assert!(sync(dir, &[], "").is_err());
            assert_eq!(std::fs::read_to_string(dir.join(FILE))?, bytes);
            assert!(!dir.join("drafts.json").exists());
        }
        Ok(())
    }

    #[test]
    fn legacy_drafts_are_preserved_without_greetings_or_resubmission() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let host = Host::default();
        let ids = ["1".repeat(32), "2".repeat(32), "3".repeat(32)];
        let mut drafts = Drafts::default();
        for id in &ids {
            drafts.reserve_locked(dir, &host, &snapshot(&[]), id)?;
        }
        let file = dir.join("drafts.json");
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&file)?)?;
        json[0]["sent"] = "uncertain".into();
        json[1]["text"] = "prior composition".into();
        let bytes = serde_json::to_vec(&json)?;
        std::fs::write(&file, &bytes)?;
        let drafts = Drafts::load(dir)?;
        let first = Identity::choose(&snapshot(&[]), &drafts, &host, "");
        assert_eq!(first.main_id, ids[1]);
        let selected = sync(dir, &[], &ids[2])?;
        assert_eq!(selected.main_id, ids[2]);
        assert_eq!(selected.phase, Phase::Reserved);
        assert_eq!(selected.greeting_version, 0);
        assert_eq!(std::fs::read(file)?, bytes);
        Ok(())
    }
}
