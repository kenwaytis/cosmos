use super::*;
use crate::recollection::{Batch, Book, resolve};

impl Engine {
    pub(super) fn memory_models(&self, st: &State) -> Vec<Model> {
        let (catalog, mut models) = self.providers.available(&st.config);
        models.retain(|m| !catalog.routing_blocked.contains(&m.name));
        models
    }
    pub(super) fn upgrade_memory(&self) -> Result<()> {
        let Some(id) = continuity::main_id().filter(|id| continuity::file(id).exists()) else {
            return Ok(());
        };
        let mut st = self.lock();
        let mut book = Book::state(&id)?;
        if !book.curated {
            let session = st.store.get(&id)?;
            book.discard_obsolete()?;
            book.advance(&session);
            book.attempted = 0;
            book.commit(&id)?;
            st.rev += 1;
        }
        Ok(())
    }
    pub(super) fn launch_memory(&self) {
        let engine = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = engine.shutdown.cancelled() => break,
                    _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => {}
                }
                engine.idle_context().await;
                let _ = engine.extract().await;
            }
        });
    }
    pub(super) async fn extract(&self) -> Result<()> {
        let Some(id) = continuity::main_id() else {
            return Ok(());
        };
        let (mut book, session, m, plan) = {
            let mut st = self.lock();
            let mut book = Book::state(&id)?;
            if st.runs.contains_key(&id) {
                return Ok(());
            }
            let session = st.store.get(&id)?;
            if !book.curated && continuity::file(&id).exists() {
                drop(st);
                return self.upgrade_memory();
            }
            if !book.policy.enabled {
                return Ok(());
            }
            ensure!(
                session.personal
                    && session.branch == book.branch
                    && session.state == "idle"
                    && session.queued == 0
                    && self.main_model(&st, &session).is_some(),
                "Not eligible"
            );
            if book.status == "pending" {
                // A persisted reservation survives a shutdown. Never replay an
                // uncertain paid request just because the Host restarted.
                if now().saturating_sub(book.attempted) >= 60_000 {
                    book.fail("Memory request failed");
                    book.commit(&id)?;
                    st.rev += 1;
                }
                return Ok(());
            }
            if book.review(now(), |path| personal_files::read_memory(path).ok()) {
                book.commit(&id)?;
                st.rev += 1;
            }
            if !book.due(now(), session.head) {
                return Ok(());
            }
            let plan = st.store.memory_plan(&id, book.cursor)?;
            if plan.is_empty() {
                return Ok(());
            }
            let Ok(m) = resolve(self.memory_models(&st), &book.policy) else {
                book.reserve(now(), session.head);
                book.fail("Memory model unavailable");
                book.commit(&id)?;
                st.rev += 1;
                return Ok(());
            };
            (book, session, m, plan)
        };
        let budget = Batch::budget(&m);
        let loaded = tokio::task::spawn_blocking(move || {
            plan.load(Batch::project)
                .map(|rows| Batch::new(rows, budget, book.cursor, book.continuation))
        })
        .await?;
        let _guard = self.admission.try_read().context("Host switching")?;
        let batch = {
            let mut st = self.lock();
            ensure!(
                continuity::main(&id)
                    && st.store.get(&id)?.last == session.last
                    && !st.runs.contains_key(&id)
                    && Book::state(&id)?.version == book.version,
                "Stale batch"
            );
            let current = resolve(self.memory_models(&st), &book.policy)?;
            ensure!(Batch::budget(&current) == budget, "Capacity changed");
            let Ok(mut batch) = loaded else {
                book.reserve(now(), session.head);
                book.fail("Cannot read conversation");
                book.commit(&id)?;
                st.rev += 1;
                return Ok(());
            };
            if batch.sources.is_empty() {
                book.cursor = batch.through;
                book.continuation = None;
                if batch.oversized {
                    book.reserve(now(), batch.through);
                    book.fail("Memory conversation too long");
                    st.rev += 1;
                }
                return book.commit(&id);
            }
            // Only local Host-owned session metadata, never peer/model labels. The
            // personal workspace itself is not a project. No history is opened.
            let host = crate::recollection::host_identity();
            let remote = batch.remote_scopes(
                &st.config.hosts,
                st.store.tasks().filter(|t| t.source == id),
            );
            let paths = if host.is_some()
                && batch
                    .sources
                    .iter()
                    .any(|(_, user, s)| *user && s.contains("`local:"))
            {
                st.workspaces.paths(&st.store.all()?)
            } else {
                Vec::new()
            };
            batch.prepare(
                &book,
                host.as_deref().unwrap_or_default(),
                paths.into_iter().filter(|p| p != &session.path),
                remote,
                Batch::reference_budget(&m),
                personal_files::read_memory,
            );
            book.reserve(now(), session.head);
            book.commit(&id)?;
            st.rev += 1;
            batch
        };
        let mut answer = model::Answer::default();
        let meter = metrics::Meter::default();
        let result = tokio::select! {
            _=self.shutdown.cancelled()=>return Ok(()),
            result=tokio::time::timeout(std::time::Duration::from_secs(40),model::complete(&self.providers,&m,batch.request(&m),&mut answer,&meter,|_|{},model::Origin::Memory))=>result,
        };
        let mut proposals = batch.proposals(&answer);
        if matches!(result, Ok(Ok(()))) && proposals.as_ref().is_ok_and(|c| !c.is_empty()) {
            {
                let st = self.lock();
                let current = Book::state(&id)?;
                ensure!(
                    continuity::main(&id)
                        && st.store.get(&id)?.head == session.head
                        && current.version == book.version
                        && batch.scope_current(batch.remote_scopes(
                            &st.config.hosts,
                            st.store.tasks().filter(|t| t.source == id)
                        ))
                        && current.policy.enabled
                        && resolve(self.memory_models(&st), &current.policy).is_ok(),
                    "Review revoked"
                );
            }
            let changes = proposals?;
            proposals = async {
                let request=batch.audit(&m,&changes)?;
                let mut audit=model::Answer::default();
                let audit_meter=metrics::Meter::default();
                tokio::select! {
                    _=self.shutdown.cancelled()=>anyhow::bail!("Host stopping"),
                    r=tokio::time::timeout(std::time::Duration::from_secs(40),model::complete(&self.providers,&m,request,&mut audit,&audit_meter,|_|{},model::Origin::Memory))=>r??,
                }
                for key in ["input","output"] {
                    let sum=answer.usage[key].as_u64().zip(audit.usage[key].as_u64()).map(|(a,b)|a.saturating_add(b));
                    answer.usage[key]=json!(sum);
                }
                Batch::approved(changes,&audit)
            }.await;
        }
        // A personal turn may have started during the request. Retry only lock
        // contention before the first write, never the paid request. Release the
        // Host lock between attempts and recheck consent on every wakeup.
        let reservation = book.attempted;
        let finish = |retry: bool| -> Result<bool> {
            let mut st = self.lock();
            // A context-only preference change may have advanced the sidecar
            // version. Preserve it, but require the original active reservation.
            let mut book = Book::state(&id)?;
            ensure!(
                continuity::main(&id)
                    && st.store.get(&id)?.branch == session.branch
                    && st.store.get(&id)?.head == session.head
                    && book.policy.enabled
                    && book.status == "pending"
                    && book.attempted == reservation,
                "Batch revoked"
            );
            book.input = answer.usage["input"].as_u64();
            book.output = answer.usage["output"].as_u64();
            if resolve(self.memory_models(&st), &book.policy).is_err() {
                book.fail("Memory model unavailable");
            } else if !batch.scope_current(batch.remote_scopes(
                &st.config.hosts,
                st.store.tasks().filter(|t| t.source == id),
            )) || !matches!(result, Ok(Ok(())))
            {
                book.fail("Memory request failed");
            } else if let Ok(changes) = &proposals {
                if let Err(error) = book.apply(&batch, changes) {
                    if matches!(
                        error.downcast_ref::<std::fs::TryLockError>(),
                        Some(std::fs::TryLockError::WouldBlock)
                    ) {
                        if retry && book.changes.is_empty() {
                            return Ok(false);
                        }
                        book.fail("Personal memory is busy; retry after the current turn");
                    } else {
                        book.fail("Cannot save memory");
                    }
                }
            } else {
                book.fail("Invalid memory response");
            }
            book.commit(&id)?;
            st.rev += 1;
            Ok(true)
        };
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while !finish(tokio::time::Instant::now() < deadline)? {
            tokio::select! {
                _ = self.shutdown.cancelled() => return Ok(()),
                _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {}
            }
        }
        Ok(())
    }
}
