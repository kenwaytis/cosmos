use super::*;
use crate::recollection::{Batch, Book, resolve};

impl Engine {
    pub(super) fn launch_memory(&self) {
        let engine = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {_=engine.shutdown.cancelled()=>break,_=tokio::time::sleep(std::time::Duration::from_secs(45))=>{}}
                let _ = engine.extract().await;
            }
        });
    }
    pub(super) async fn extract(&self) -> Result<()> {
        let Some(id) = continuity::main_id() else {
            return Ok(());
        };
        let (mut book, session, m, plan) = {
            let st = self.lock();
            let book = Book::load(&id)?;
            if !book.due(now()) || st.runs.contains_key(&id) {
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
            let m = resolve(self.providers.available(&st.config).1, &book.policy)?;
            let plan = st.store.memory_plan(&id, book.cursor)?;
            (book, session, m, plan)
        };
        if plan.is_empty() {
            return Ok(());
        }
        let budget = book
            .policy
            .batch_tokens
            .min(continuity::limit(&m).saturating_sub(1200).min(8192) as u32);
        ensure!(budget >= 256, "Model window too small");
        let batch = tokio::task::spawn_blocking(move || {
            plan.load(|_| {}).map(|rows| Batch::new(rows, budget))
        })
        .await??;
        let _guard = self.admission.try_read().context("Host switching")?;
        {
            let st = self.lock();
            ensure!(
                continuity::main(&id)
                    && st.store.get(&id)?.last == session.last
                    && !st.runs.contains_key(&id)
                    && Book::load(&id)?.version == book.version,
                "Stale batch"
            );
            resolve(self.providers.available(&st.config).1, &book.policy)?;
            if batch.sources.is_empty() {
                book.cursor = batch.through;
                return book.commit(&id);
            }
            book.reserve(now());
            book.commit(&id)?;
        }
        let mut answer = model::Answer::default();
        let meter = metrics::Meter::default();
        let result = tokio::select! {
            _=self.shutdown.cancelled()=>return Ok(()),
            result=tokio::time::timeout(std::time::Duration::from_secs(40),model::complete(&self.providers,&m,batch.request(&m),&mut answer,&meter,|_|{},None))=>result,
        };
        let st = self.lock();
        ensure!(
            continuity::main(&id)
                && st.store.get(&id)?.branch == session.branch
                && Book::load(&id)?.version == book.version,
            "Batch revoked"
        );
        resolve(self.providers.available(&st.config).1, &book.policy)?;
        book.input = answer.usage["input"].as_u64();
        book.output = answer.usage["output"].as_u64();
        book.status = if matches!(result, Ok(Ok(()))) && book.accept(&batch, &answer).is_ok() {
            "ok"
        } else {
            "failed"
        }
        .into();
        book.commit(&id)
    }
}
