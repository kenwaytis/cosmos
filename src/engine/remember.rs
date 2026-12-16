use super::*;
use crate::recollection::{Batch, Book, resolve};

impl Engine {
    pub(super) fn memory_models(&self, st: &State) -> Vec<Model> {
        let (catalog, mut models) = self.providers.available(&st.config);
        models.retain(|m| !catalog.routing_blocked.contains(&m.name));
        models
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
            if !book.policy.enabled || st.runs.contains_key(&id) {
                return Ok(());
            }
            let session = st.store.get(&id)?;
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
            let Ok(batch) = loaded else {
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
        let proposals = batch.proposals(&answer);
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
                    && book.policy.enabled
                    && book.status == "pending"
                    && book.attempted == reservation,
                "Batch revoked"
            );
            book.input = answer.usage["input"].as_u64();
            book.output = answer.usage["output"].as_u64();
            if resolve(self.memory_models(&st), &book.policy).is_err() {
                book.fail("Memory model unavailable");
            } else if !matches!(result, Ok(Ok(()))) {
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
