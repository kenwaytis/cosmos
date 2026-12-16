//! No model work and no lock across the potentially expensive projection read.
use super::*;
use continuity::{Boundary, Control};
use recollection::Book;

impl Engine {
    pub(super) fn main_model(&self, st: &State, s: &Session) -> Option<Model> {
        self.providers
            .available(&st.config)
            .1
            .into_iter()
            .find(|m| m.name == s.model && !m.capabilities.preferences.disabled)
            .map(|mut m| {
                m.effort.clone_from(&s.effort);
                m.fast = s.fast;
                m
            })
    }
    pub(super) async fn control(&self, id: String, action: Control) -> Result<Reply> {
        ensure!(continuity::main(&id), "Main conversation required");
        match action {
            Control::Inspect => {}
            Control::DeleteMarkdown { path, fingerprint } => {
                let mut st = self.lock();
                let s = st.store.get(&id).ok();
                ensure!(
                    s.as_ref().is_none_or(|s| s.personal && s.queued == 0)
                        && !st.runs.contains_key(&id)
                        && continuity::main(&id),
                    "Wait for this turn to finish"
                );
                let mut book = Book::load(&id)?;
                let original = personal_files::read_memory(&path)?;
                ensure!(original.fingerprint == fingerprint, "Memory changed");
                if let Some(s) = s {
                    let fresh = context::Initialization::primary(&s.path, &st.config.instructions);
                    let mut epoch =
                        continuity::checkpoint(&[], fresh, &[], Boundary::Reset, &book.policy, 0)?;
                    epoch.data["floor"] = json!(s.head);
                    metrics::clear_prefix(&id)?;
                    st.store.append(&id, epoch)?;
                    st.rev += 1;
                    st.config_epoch += 1;
                    book.advance(&s);
                    book.notes.retain(|n| !original.text.contains(&n.text));
                    book.commit(&id)?;
                }
                let key = personal_files::delete_memory(&path, &fingerprint)?;
                return Ok(Reply {
                    text: key,
                    ..Default::default()
                });
            }
            Control::Configure {
                settings,
                version,
                consent,
            } => {
                settings.validate()?;
                let mut st = self.lock();
                let mut book = Book::load(&id)?;
                ensure!(
                    continuity::main(&id) && book.version == version,
                    "Settings changed; reload"
                );
                let changed = settings.enabled != book.policy.enabled
                    || settings.route != book.policy.route
                    || settings.effort != book.policy.effort;
                if settings.enabled {
                    ensure!(
                        consent || settings == book.policy,
                        "Explicit consent required"
                    );
                    recollection::resolve(self.providers.available(&st.config).1, &settings)?;
                }
                ensure!(
                    !settings.recall || book.policy.recall || consent,
                    "Consent to recall required"
                );
                if changed && let Ok(session) = st.store.get(&id) {
                    ensure!(
                        session.personal
                            && (!settings.enabled
                                || (!st.runs.contains_key(&id) && session.queued == 0)),
                        "Wait for this turn to finish"
                    );
                    book.advance(&session);
                }
                book.policy = settings;
                book.commit(&id)?;
                st.config_epoch += 1;
            }
            Control::Edit { .. } | Control::Forget { .. } => {
                let mut st = self.lock();
                let session = st.store.get(&id)?;
                ensure!(
                    session.personal
                        && continuity::main(&id)
                        && !st.runs.contains_key(&id)
                        && session.queued == 0,
                    "Wait for this turn to finish"
                );
                let mut book = Book::load(&id)?;
                match action {
                    Control::Edit { key, text, version } => {
                        ensure!(book.version == version, "Reload first");
                        book.edit(&key, text)?;
                    }
                    Control::Forget { version } => {
                        ensure!(book.version == version, "Reload first");
                        book.notes.clear();
                        book.policy.enabled = false;
                        book.policy.recall = false;
                    }
                    _ => unreachable!(),
                }
                let fresh =
                    context::Initialization::primary(&session.path, &st.config.instructions);
                let epoch =
                    continuity::checkpoint(&[], fresh, &[], Boundary::Reset, &book.policy, 0)?;
                let mut epoch = epoch;
                epoch.data["floor"] = json!(session.head);
                metrics::clear_prefix(&id)?;
                st.store.append(&id, epoch)?;
                st.config_epoch += 1;
                st.rev += 1;
                book.advance(&session);
                book.commit(&id)?;
            }
            Control::Organize => self.rotate(&id, Boundary::Manual).await?,
            Control::Reset => self.rotate(&id, Boundary::Reset).await?,
        }
        let st = self.lock();
        let session = st.store.get(&id).ok().filter(|s| s.personal);
        let cell = session
            .as_ref()
            .is_some_and(|s| self.main_model(&st, s).is_some());
        let book = Book::load(&id)?;
        let routes = self
            .providers
            .available(&st.config)
            .1
            .iter()
            .filter_map(recollection::compatible)
            .collect::<Vec<_>>();
        Ok(Reply {
            text: json!({"book":book,"routes":routes,"cell":cell,"reports":metrics::recent_prefix(&id)})
                .to_string(),
            ..Default::default()
        })
    }
    pub(super) async fn rotate(&self, id: &str, mode: Boundary) -> Result<()> {
        let (s, model, plan, root, tasks, cfg, revision) = {
            let st = self.lock();
            let s = st.store.get(id)?;
            ensure!(
                s.personal && continuity::main(id),
                "Main conversation required"
            );
            ensure!(
                !st.runs.contains_key(id) && s.queued == 0,
                "Wait for this turn to finish"
            );
            if mode == Boundary::Idle && !continuity::settings(id).auto {
                return Ok(());
            }
            let model = self.main_model(&st, &s).context("Cell only")?;
            (
                s.clone(),
                model,
                st.store.model_path(id)?,
                st.store.initialization(id)?,
                st.store
                    .tasks()
                    .filter(|t| t.source == id && t.branch == s.branch)
                    .cloned()
                    .collect::<Vec<_>>(),
                st.config.clone(),
                st.config_epoch,
            )
        };
        let expected = s.last;
        let next = tokio::task::spawn_blocking(move || -> Result<Option<Entry>> {
            let settings = continuity::settings(&s.id);
            if mode == Boundary::Idle && !settings.auto {
                return Ok(None);
            }
            let mut entries = plan.load(|_| {})?;
            if entries.first().is_some_and(|e| {
                e.data["epoch"] == 1
                    && entries.iter().all(|a| a.id <= e.id)
                    && (mode != Boundary::Reset || e.data["reason"] == "reset")
            }) {
                return Ok(None);
            }
            let root = continuity::effective_root(&mut entries, root)?;
            continuity::excerpts(&mut entries);
            let defs = continuity::tools(&cfg, true, true);
            let usage = context::measure(&entries, &model, root.message, defs, &s.id);
            let limit = continuity::limit(&model);
            if mode == Boundary::Idle && usage.used < limit * settings.soft_percent as u64 / 100 {
                return Ok(None);
            }
            let fresh = context::Initialization::primary(&s.path, &cfg.instructions);
            let epoch = continuity::checkpoint(
                &entries,
                fresh,
                &tasks,
                mode,
                &settings,
                limit.saturating_sub(usage.tools + usage.system),
            )?;
            Ok(Some(epoch))
        })
        .await??;
        if let Some(epoch) = next {
            let mut st = self.lock();
            ensure!(
                st.store.get(id)?.last == expected
                    && st.config_epoch == revision
                    && !st.runs.contains_key(id)
                    && continuity::main(id)
                    && !self.shutdown.is_cancelled(),
                "Conversation changed; try again"
            );
            if mode == Boundary::Reset {
                let mut book = Book::load(id)?;
                book.advance(&st.store.get(id)?);
                book.commit(id)?;
            }
            st.store.append(id, epoch)?;
            metrics::checkpoint(id);
            st.projections.remove(id);
            st.rev += 1;
        }
        Ok(())
    }
}
