//! Owns persistence metadata independently of the live editor. A write may
//! advance the disk baseline, but never replaces items in the editor.
use super::{Draft, HashMap, identity, tr};
use anyhow::{Result, ensure};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(super) struct Disk {
    pub items: Vec<Draft>,
    pub versions: HashMap<String, String>,
}
impl Disk {
    pub fn load(dir: &Path) -> Result<Self> {
        let items: Vec<Draft> = match std::fs::read(dir.join("drafts.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.into()),
        };
        let versions: HashMap<_, _> = items
            .iter()
            .map(|d| (d.session.id.clone(), d.version()))
            .collect();
        ensure!(items.len() == versions.len(), "duplicate draft ID");
        Ok(Self { items, versions })
    }
    pub fn write(&self, dir: &Path) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, &self.items)?;
        file.as_file().sync_all()?;
        file.persist(dir.join("drafts.json"))?;
        Ok(())
    }
    fn put(&mut self, draft: Draft) {
        if let Some(d) = self
            .items
            .iter_mut()
            .find(|d| d.session.id == draft.session.id)
        {
            *d = draft;
        } else {
            self.items.push(draft);
        }
    }
}

#[derive(Default)]
pub(super) struct Saver {
    // Only touched while holding the profile file lock, including reservation.
    baseline: Mutex<Baseline>,
    // Never held during IO, hashing or while acquiring the profile lock.
    queue: Mutex<Queue>,
}
#[derive(Default)]
struct Baseline {
    versions: HashMap<String, String>,
    recovery: HashMap<String, String>,
    reserved_after: HashMap<String, u64>,
}
#[derive(Default)]
struct Queue {
    running: bool,
    pending: Option<Job>,
}
struct Job {
    dir: PathBuf,
    generation: u64,
    items: Vec<Draft>,
    confirm: Option<String>,
    done: async_channel::Sender<Result<()>>,
}
pub(super) type Receipt = async_channel::Receiver<Result<()>>;

impl Saver {
    pub fn new(versions: HashMap<String, String>) -> Self {
        Self {
            baseline: Mutex::new(Baseline {
                versions,
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    // The caller already holds the same file lock as save(). Old snapshots
    // must not touch this ID, even if they run after the reservation commits.
    pub fn reserved_locked(&self, id: &str, version: String, generation: u64) {
        let mut base = self.baseline.lock().unwrap();
        base.versions.insert(id.to_owned(), version);
        base.reserved_after.insert(id.to_owned(), generation);
    }
    pub fn submit(
        self: &Arc<Self>,
        dir: &Path,
        generation: u64,
        items: Vec<Draft>,
        confirm: Option<String>,
        background: bool,
    ) -> Receipt {
        let (done, receipt) = async_channel::bounded(1);
        let leader = self.enqueue(Job {
            dir: dir.to_owned(),
            generation,
            items,
            confirm,
            done,
        });
        if leader && background {
            // An explicit flush can block the foreground until it is confirmed.
            // This worker must not depend on the GPUI event loop to make progress.
            let worker = self.clone();
            if let Err(e) = std::thread::Builder::new()
                .name("cosmos-draft-save".into())
                .spawn(move || worker.drain())
            {
                let mut queue = self.queue.lock().unwrap();
                let failed = queue.pending.take().unwrap();
                queue.running = false;
                drop(queue);
                let _ = failed.done.try_send(Err(e.into()));
            }
        } else if leader {
            self.drain();
        }
        receipt
    }
    fn enqueue(&self, job: Job) -> bool {
        let mut queue = self.queue.lock().unwrap();
        let replaced = queue.pending.replace(job);
        let leader = !queue.running;
        queue.running = true;
        drop(queue);
        // Closing a superseded receipt wakes its waiter without applying an
        // obsolete result. Drop large snapshots outside the queue mutex.
        drop(replaced);
        leader
    }
    fn next(&self) -> Option<Job> {
        let mut queue = self.queue.lock().unwrap();
        let job = queue.pending.take();
        if job.is_none() {
            queue.running = false;
        }
        job
    }
    fn drain(&self) {
        while let Some(job) = self.next() {
            self.run(job);
        }
    }
    fn run(&self, job: Job) {
        let result = self.save(&job.dir, job.generation, job.items, job.confirm);
        let _ = job.done.try_send(result);
    }
    fn save(
        &self,
        dir: &Path,
        generation: u64,
        items: Vec<Draft>,
        confirm: Option<String>,
    ) -> Result<()> {
        let _guard = identity::lock(dir)?;
        let mut disk = Disk::load(dir)?;
        let mut base = self.baseline.lock().unwrap();
        let protected = |id: &str| {
            base.reserved_after
                .get(id)
                .is_some_and(|&cutoff| generation <= cutoff)
        };
        let known: HashSet<_> = items.iter().map(|d| d.session.id.as_str()).collect();
        // Merge only local mutations. Preserve unknown drafts and drafts that
        // another window updated since this window last observed them.
        disk.items.retain(|d| {
            let id = &d.session.id;
            protected(id)
                || known.contains(id.as_str())
                || base.versions.get(id) != disk.versions.get(id)
        });
        let mut versions = base.versions.clone();
        versions.retain(|id, _| protected(id) || known.contains(id.as_str()));
        let mut recovery = base.recovery.clone();
        let mut conflict = false;
        let mut confirmed = confirm.is_none();
        for d in items {
            let id = &d.session.id;
            if protected(id) {
                continue;
            }
            let must_confirm = confirm.as_ref() == Some(id);
            let version = d.version();
            if !must_confirm && versions.get(id) == Some(&version) {
                continue;
            }
            let identical = disk.versions.get(id) == Some(&version);
            if !identical && disk.versions.get(id) != versions.get(id) {
                conflict = true;
                // A second window may already have published this ID. Keep
                // the other composition as an independent, never-sent draft.
                if d.session.personal
                    && (!d.text.is_empty() || !d.images.is_empty() || !d.files.is_empty())
                {
                    let mut copy = d;
                    copy.sent = None;
                    copy.sending = false;
                    copy.session.id = recovery
                        .entry(copy.session.id.clone())
                        .or_insert_with(|| uuid::Uuid::new_v4().simple().to_string())
                        .clone();
                    disk.put(copy);
                }
                continue;
            }
            confirmed |= must_confirm;
            versions.insert(id.clone(), version);
            if !identical {
                disk.put(d);
            }
        }
        disk.write(dir)?;
        base.versions = versions;
        base.recovery = recovery;
        base.reserved_after
            .retain(|_, cutoff| generation <= *cutoff);
        ensure!(
            !conflict && confirmed,
            "{}",
            tr("Draft changed in another window")
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
