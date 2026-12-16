//! No model work and no lock across the potentially expensive projection read.
use super::*;
use continuity::{Boundary, Control};

impl Engine {
    fn main_model(&self, st: &State, s: &Session) -> Option<Model> {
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
            Control::Configure(settings) => {
                settings.validate()?;
                let mut st = self.lock();
                ensure!(continuity::main(&id), "Conversation changed");
                continuity::save(&continuity::file(&id), &settings)?;
                st.config_epoch += 1;
            }
            Control::Organize => self.rotate(&id, Boundary::Manual).await?,
            Control::Reset => self.rotate(&id, Boundary::Reset).await?,
        }
        let st = self.lock();
        let session = st.store.get(&id).ok().filter(|s| s.personal);
        let cell = session
            .as_ref()
            .is_some_and(|s| self.main_model(&st, s).is_some());
        let settings = continuity::settings(&id);
        Ok(Reply {
            text: json!({"settings":settings,"cell":cell,"reports":metrics::recent_prefix(&id)})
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
            let model = self.main_model(&st, &s).context("Cell only")?;
            (
                s,
                model,
                st.store.model_path(id)?,
                st.store.initialization(id)?,
                st.store
                    .tasks()
                    .filter(|t| t.source == id)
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
            let fresh = context::Initialization::personal(&s.path, &cfg.instructions);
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
            st.store.append(id, epoch)?;
            st.projections.remove(id);
            st.rev += 1;
        }
        Ok(())
    }
}
