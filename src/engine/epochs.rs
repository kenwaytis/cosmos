//! No model work and no lock across the potentially expensive projection read.
use super::*;
use continuity::{Boundary, Control, Profile};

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
        let manual = matches!(action, Control::Organize);
        let mut result = None;
        match action {
            Control::Inspect => {}
            Control::ReplaceMarkdown { .. } | Control::UndoMarkdown { .. } => {
                let mut st = self.lock();
                ensure!(continuity::main(&id), "Main conversation required");
                if let Ok(s) = st.store.get(&id) {
                    ensure!(
                        s.personal && s.queued == 0 && !st.runs.contains_key(&id),
                        "Wait for this turn to finish"
                    );
                }
                let text = match action {
                    Control::ReplaceMarkdown {
                        path,
                        fingerprint,
                        destination,
                        text,
                    } => personal_files::move_memory(&path, &fingerprint, &destination, &text)?,
                    Control::UndoMarkdown { key } => {
                        personal_files::undo_memory(&key)?;
                        String::new()
                    }
                    _ => unreachable!(),
                };
                st.rev += 1;
                return Ok(Reply {
                    text,
                    ..Default::default()
                });
            }
            Control::DeleteMarkdown { path, fingerprint } => {
                let mut st = self.lock();
                let s = st.store.get(&id).ok();
                ensure!(
                    s.as_ref().is_none_or(|s| s.personal && s.queued == 0)
                        && !st.runs.contains_key(&id)
                        && continuity::main(&id),
                    "Wait for this turn to finish"
                );
                let profile = Profile::load(&id)?;
                let original = personal_files::read_memory(&path)?;
                ensure!(original.fingerprint == fingerprint, "Memory changed");
                if s.is_some() {
                    metrics::clear_prefix(&id)?;
                }
                let key = personal_files::delete_memory(&path, &fingerprint)?;
                if let Some(s) = s {
                    let fresh = context::Initialization::primary(&s.path, &st.config.instructions);
                    let mut epoch = continuity::checkpoint(
                        &[],
                        fresh,
                        &[],
                        Boundary::Reset,
                        &profile.policy,
                        0,
                    )?;
                    epoch.data["floor"] = json!(s.head);
                    if let Err(err) = st.store.append(&id, epoch) {
                        personal_files::undo_memory(&key)?;
                        return Err(err);
                    }
                    st.rev += 1;
                    st.config_epoch += 1;
                }
                return Ok(Reply {
                    text: key,
                    ..Default::default()
                });
            }
            Control::Configure { settings, version } => {
                settings.validate()?;
                let mut st = self.lock();
                let mut profile = Profile::load(&id)?;
                ensure!(
                    continuity::main(&id) && profile.version == version,
                    "Settings changed; reload"
                );
                profile.policy = settings;
                profile.commit(&id)?;
                st.config_epoch += 1;
            }
            Control::Organize => result = self.rotate(&id, Boundary::Manual).await?,
            Control::Reset => {
                self.rotate(&id, Boundary::Reset).await?;
            }
        }
        let (mut payload, projection) = {
            let st = self.lock();
            let projection = if let Ok(s) = st.store.get(&id)
                && s.personal
                && let Some(m) = self.main_model(&st, &s)
            {
                Some((
                    m,
                    st.store.model_path(&id)?,
                    st.store.initialization(&id)?,
                    st.config.clone(),
                ))
            } else {
                None
            };
            let profile = Profile::load(&id)?;
            (
                json!({"memory_documents":true,"book":profile,"cell":projection.is_some(),"reports":metrics::recent_prefix(&id),"context":null}),
                projection,
            )
        };
        if let Some((m, plan, root, cfg)) = projection {
            payload["context"] = tokio::task::spawn_blocking(move || -> Result<Value> {
                let mut entries = plan.load(|_| {})?;
                let root = continuity::effective_root(&mut entries, root)?;
                continuity::excerpts(&mut entries);
                let usage = context::measure(&entries, &m, root.message.clone(), continuity::tools(&cfg,true,true), &id);
                Ok(json!({"at":now(), "used":usage.used, "window":usage.window, "estimated":usage.estimated,
                    "parts":continuity::parts(&entries,&root,usage), "last":continuity::last(&entries)}))
            }).await??;
        }
        if let Some((before, released)) = result {
            payload["before"] = json!(before);
            payload["released"] = json!(released);
        } else if manual {
            // No checkpoint published. A completed handoff with no net
            // reduction still has a measured/estimated before value.
            payload["released"] = json!(0);
        }
        Ok(Reply {
            text: payload.to_string(),
            ..Default::default()
        })
    }
    pub(super) fn launch_idle_context(&self) {
        let engine = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = engine.shutdown.cancelled() => break,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => {}
                }
                engine.idle_context().await;
            }
        });
    }
    pub(super) async fn idle_context(&self) {
        if let Some(id) = continuity::main_id()
            && let Ok(_guard) = self.admission.try_read()
        {
            let _ = self.rotate(&id, Boundary::Idle).await;
        }
    }
    async fn rotate(&self, id: &str, mode: Boundary) -> Result<Option<(u64, u64)>> {
        let (s, model, plan, root, tasks, cfg, revision, settings) = {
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
            let mut settings: continuity::Settings = continuity::read(&continuity::file(id))?;
            settings.migrate();
            if mode == Boundary::Idle && !settings.idle(&s, now()) {
                return Ok(None);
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
                settings,
            )
        };
        let expected = s.last;
        let (next, before, released) = tokio::task::spawn_blocking(move || -> Result<_> {
            let mut entries = plan.load(|_| {})?;
            if mode == Boundary::Idle && !continuity::new_dialogue(&entries) {
                return Ok((None, 0, 0));
            }
            let root = continuity::effective_root(&mut entries, root)?;
            continuity::excerpts(&mut entries);
            let defs = continuity::tools(&cfg, true, true);
            let usage = context::measure(&entries, &model, root.message, defs.clone(), &s.id);
            let limit = continuity::limit(&model);
            if (mode == Boundary::Idle && !settings.reached(usage))
                || entries.first().is_some_and(|e| {
                    e.data["epoch"] == 1
                        && entries.iter().all(|a| a.id <= e.id)
                        && (mode != Boundary::Reset || e.data["reason"] == "reset")
                })
            {
                return Ok((None, usage.used, 0));
            }
            let fresh = context::Initialization::primary(&s.path, &cfg.instructions);
            let mut epoch = continuity::checkpoint(
                &entries,
                fresh,
                &tasks,
                mode,
                &settings,
                limit.saturating_sub(usage.tools + usage.system),
            )?;
            let released =
                continuity::record_usage(&mut epoch, &entries, &model, defs, &s.id, usage.used);
            Ok((Some(epoch), usage.used, released))
        })
        .await??;
        if let Some(epoch) = next {
            let mut st = self.lock();
            let current = st.store.get(id)?;
            ensure!(
                current.last == expected
                    && current.queued == 0
                    && (mode != Boundary::Idle
                        || (current.state == "idle" && current.updated == s.updated))
                    && st.config_epoch == revision
                    && !st.runs.contains_key(id)
                    && continuity::main(id)
                    && !self.shutdown.is_cancelled(),
                "Conversation changed; try again"
            );
            st.store.append(id, epoch)?;
            metrics::checkpoint(id);
            st.projections.remove(id);
            st.rev += 1;
        } else {
            return Ok(None);
        }
        Ok(Some((before, released)))
    }
}
