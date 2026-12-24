//! Separate connection pumps keep an unreachable host from blocking other workspaces.
use async_channel::{Receiver, Sender};
use cosmos_agent::{
    transport::{Client, Rejected},
    *,
};
use std::{cell::Cell, sync::Arc, time::Duration};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::sleep;

pub enum Intent {
    Retry,
    Reconnect,
    Focus(String),
    Call(Request),
    Browse { path: String, generation: u64 },
}
pub enum Update {
    Remote(anyhow::Result<transport::RemoteStatus>),
    Metrics(Frame, String, Option<Box<metrics::Metrics>>),
    Stage(&'static str),
    Sync(Frame, Box<Snapshot>, super::updates::Runtime),
    Patch(Frame, Box<LivePatch>),
    Result(Box<Reply>, Receipt),
    Offline(String),
    Error(String, Receipt),
}
// Held until GPUI has consumed (or rejected) this frame. The pump can
// still service ordinary requests while there is no polling credit.
#[derive(Clone)]
pub struct Frame {
    pub generation: u64,
    _credit: Arc<OwnedSemaphorePermit>,
}
impl Frame {
    async fn next(credit: &Arc<Semaphore>, generation: u64, delay: u64) -> Self {
        if delay > 0 {
            sleep(Duration::from_millis(delay)).await;
        }
        let permit = credit
            .clone()
            .acquire_owned()
            .await
            .expect("private polling credit");
        Self {
            generation,
            _credit: Arc::new(permit),
        }
    }
}
// A large input stays charged while queued, in flight and awaiting UI
// consumption (including failed sends that restore the original draft).
type Bulk = Option<OwnedSemaphorePermit>;
type Inbox = Receiver<(Intent, Bulk)>;
type Selection = watch::Receiver<(u64, String)>;
pub struct Receipt {
    pub request: Request,
    pub browse: Option<u64>,
    _bulk: Bulk,
}
impl Receipt {
    fn new(request: Request, _bulk: Bulk, browse: Option<u64>) -> Self {
        Self {
            request,
            _bulk,
            browse,
        }
    }
}
fn heavy(req: &Request) -> bool {
    match req {
        Request::Attached { request, .. } => heavy(request),
        Request::Submit { text, images, .. } | Request::Start { text, images, .. } => {
            !images.is_empty() || text.len() >= 256 * 1024
        }
        _ => false,
    }
}
pub struct Link {
    commands: Sender<(Intent, Bulk)>,
    bulk: Arc<Semaphore>,
    focus: watch::Sender<(u64, String)>,
    pub overloaded: Cell<bool>,
}
impl Link {
    fn channel() -> (Self, Inbox, Selection) {
        let (commands, rx) = async_channel::bounded(16);
        let (focus, watch) = watch::channel((0, String::new()));
        (
            Self {
                commands,
                focus,
                bulk: Arc::new(Semaphore::new(2)),
                overloaded: Cell::new(false),
            },
            rx,
            watch,
        )
    }
    pub fn resync(&self) {
        self.focus.send_modify(|v| v.0 += 1);
    }
    pub fn generation(&self) -> u64 {
        self.focus.borrow().0
    }
    pub fn try_send(&self, intent: Intent) -> Result<(), Box<Intent>> {
        if let Intent::Focus(id) = intent {
            self.focus.send_modify(|v| *v = (v.0 + 1, id));
            return Ok(());
        }
        let bulk = if matches!(&intent,Intent::Call(req) if heavy(req)) {
            let Ok(p) = self.bulk.clone().try_acquire_owned() else {
                self.overloaded.set(true);
                return Err(Box::new(intent));
            };
            Some(p)
        } else {
            None
        };
        self.commands.try_send((intent, bulk)).map_err(|e| {
            self.overloaded.set(true);
            Box::new(e.into_inner().0)
        })
    }
}
pub struct Pool {
    pub(super) runtime: tokio::runtime::Runtime,
    updates: Sender<(usize, Update)>,
}
impl Pool {
    pub fn new() -> (Self, Receiver<(usize, Update)>) {
        let (updates, rx) = async_channel::bounded(32);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        (Self { runtime, updates }, rx)
    }
    pub fn manage(&self, n: usize, host: Host, policy: transport::UpdatePolicy, now: bool) {
        let out = self.updates.clone();
        self.runtime.spawn(async move {
            let result = transport::manage_remote(&host, policy, now).await;
            let _ = out.send((n, Update::Remote(result))).await;
        });
    }
    pub fn connect(&self, n: usize, host: Host) -> Link {
        let (link, rx, watch) = Link::channel();
        self.runtime
            .spawn(pump(n, host, rx, watch, self.updates.clone()));
        link
    }
}

type Out = Sender<(usize, Update)>;
// Catalog and installer I/O must not occupy the command connection. Bound
// spawned jobs too, including those blocked on a paused UI. Never queue keys.
async fn background(n: usize, host: &Host, req: Request, out: &Out, jobs: &Arc<Semaphore>) {
    let tag = match &req {
        Request::Provider { action, .. } => Request::Provider {
            action: action.clone(),
            value: String::new(),
        },
        _ => req.clone(),
    };
    let Ok(permit) = jobs.clone().try_acquire_owned() else {
        let _ = out
            .send((
                n,
                Update::Error(
                    "Too many operations · request not sent".into(),
                    Receipt::new(tag, None, None),
                ),
            ))
            .await;
        return;
    };
    let target = host.clone();
    let out = out.clone();
    tokio::spawn(async move {
        let _permit = permit;
        let result = async {
            let mut client = Client::connect(&target).await?;
            if matches!(req, Request::Agent { .. }) {
                client.agent_operation(req, !target.ssh.is_empty()).await?;
                Ok(None)
            } else {
                client.call(req).await.map(Some)
            }
        }
        .await;
        let update = match result {
            Ok(Some(reply)) if matches!(tag, Request::Provider { .. }) => {
                Update::Result(Box::new(reply), Receipt::new(tag, None, None))
            }
            Ok(_) => return,
            Err(e) => Update::Error(format!("{e:#}"), Receipt::new(tag, None, None)),
        };
        let _ = out.send((n, update)).await;
    });
}
async fn offline(n: usize, mut req: Request, bulk: Bulk, browse: Option<u64>, out: &Out) {
    if let Request::Provider { value, .. } = &mut req {
        *value = String::new();
    }
    let _ = out
        .send((
            n,
            Update::Error(
                "Offline · request not sent".into(),
                Receipt::new(req, bulk, browse),
            ),
        ))
        .await;
}
async fn pump(
    n: usize,
    host: Host,
    inbox: Inbox,
    mut selection: Selection,
    out: Sender<(usize, Update)>,
) {
    let credit = Arc::new(Semaphore::new(1));
    let jobs = Arc::new(Semaphore::new(4));
    let (mut generation, mut focus) = selection.borrow_and_update().clone();
    let mut backoff = 1;
    'connect: loop {
        if inbox.is_closed() {
            return;
        }
        // Deployment can take minutes. Never buffer actions (especially
        // credentials and mutations) to replay once the tunnel is ready.
        let connecting = Client::connect_with(&host, |stage| {
            let _ = out.try_send((n, Update::Stage(stage)));
        });
        tokio::pin!(connecting);
        let connected = loop {
            tokio::select! {
                biased;
                intent = inbox.recv() => match intent {
                    Err(_) => return,
                    Ok((Intent::Retry | Intent::Reconnect,_)) => (),
                    Ok((Intent::Focus(_),_)) => unreachable!(),
                    Ok((Intent::Call(req),bulk)) => offline(n, req, bulk, None, &out).await,
                    Ok((Intent::Browse { path, generation }, _)) => offline(n, Request::Browse { path }, None, Some(generation), &out).await,
                },
                result = &mut connecting => break result,
            }
        };
        let err = match connected {
            Err(e) => e,
            Ok(mut c) => {
                let mut last_tick = None;
                let mut immediate = false;
                let mut cursor = Some(Box::<StreamCursor>::default());
                let (mut revision, mut after, mut delay) = (0, 0, 0);
                loop {
                    let mut frame = None;
                    let (req, bulk, browse) = tokio::select! {
                        biased;
                        changed = selection.changed() => {
                            if changed.is_err() { return; }
                            (generation, focus) = selection.borrow_and_update().clone();
                            cursor = Some(Box::default());
                            (revision, after, delay) = (0, 0, 0);
                            continue;
                        }
                        event = inbox.recv() => match event {
                            Ok((Intent::Retry, _)) => continue,
                            Ok((Intent::Reconnect, _)) => continue 'connect,
                            Ok((Intent::Focus(_), _)) => unreachable!(),
                            Ok((Intent::Call(req @ (Request::Provider{..} | Request::Agent{..} | Request::Discover)), _)) => {
                                background(n, &host, req, &out, &jobs).await;
                                continue;
                            }
                            Ok((Intent::Call(req), bulk)) => (req, bulk, None),
                            Ok((Intent::Browse { path, generation }, _)) => (Request::Browse { path }, None, Some(generation)),
                            Err(_) => return,
                        },
                        next = Frame::next(&credit, generation, if immediate { 0 } else { delay }) => {
                            immediate = false;
                            frame = Some(next);
                            (Request::Sync {
                                stream: cursor.clone(), id: focus.clone(), after, revision,
                                contact: n == 0 && host.ssh.is_empty(),
                            }, None, None)
                        }
                    };
                    let sync = frame.is_some();
                    match c.call(req.clone()).await {
                        Ok(mut reply) => {
                            if !sync && (reply.snapshot.is_some() || reply.patch.is_some()) {
                                let _ = out
                                    .send((
                                        n,
                                        Update::Error(
                                            "Unexpected sync reply".into(),
                                            Receipt::new(req, bulk, browse),
                                        ),
                                    ))
                                    .await;
                                break anyhow::anyhow!("Unexpected sync reply");
                            }
                            if sync && (reply.snapshot.is_some() || reply.cursor.is_some()) {
                                cursor = reply.cursor.take();
                            }
                            backoff = 1;
                            // Use the Host's active second, not independent UI timers. This keeps
                            // all three clocks on one sample, even across a network stall.
                            let tick = reply
                                .metrics
                                .as_deref()
                                .map(|m| m.session.active_us / 1_000_000);
                            if sync
                                && !focus.is_empty()
                                && (reply.snapshot.is_some() || reply.metrics.is_some())
                                && (revision == 0
                                    || last_tick != tick
                                    || reply.snapshot.as_ref().is_some_and(|s| {
                                        s.sessions
                                            .iter()
                                            .any(|v| v.id == focus && v.state != "running")
                                    }))
                            {
                                last_tick = tick;
                                let _ = out
                                    .send((
                                        n,
                                        Update::Metrics(
                                            frame.as_ref().unwrap().clone(),
                                            focus.clone(),
                                            reply.metrics.take(),
                                        ),
                                    ))
                                    .await;
                            }
                            if let Some(patch) = reply.patch {
                                if patch.base != revision
                                    || patch.id != focus
                                    || cursor.as_ref().is_none_or(|c| c.revision != patch.revision)
                                {
                                    revision = 0;
                                    after = 0;
                                    delay = 0;
                                    cursor = Some(Box::default());
                                    continue;
                                }
                                revision = patch.revision;
                                if out
                                    .send((n, Update::Patch(frame.unwrap(), patch)))
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            } else if let Some(snapshot) = reply.snapshot {
                                delay = if snapshot.sessions.iter().any(|s| s.state == "running") {
                                    50
                                } else {
                                    1200
                                };
                                revision = snapshot.revision;

                                after = snapshot
                                    .sessions
                                    .iter()
                                    .find(|s| s.id == focus)
                                    .map_or(0, |s| s.last);
                                if out
                                    .send((
                                        n,
                                        Update::Sync(
                                            frame.unwrap(),
                                            Box::new(snapshot),
                                            super::updates::Runtime {
                                                version: reply.host_version,
                                                capabilities: reply.capabilities,
                                            },
                                        ),
                                    ))
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            } else if !sync {
                                if !matches!(
                                    req,
                                    Request::Register { .. }
                                        | Request::Extension { .. }
                                        | Request::Browse { .. }
                                        | Request::Search { .. }
                                        | Request::SubAgent { stop: false, .. }
                                        | Request::Preview { .. }
                                        | Request::Tree { .. }
                                ) {
                                    immediate = true;
                                    if cursor.is_none() {
                                        revision = 0;
                                    }
                                }
                                let mut reply = reply;
                                if !matches!(req, Request::Extension { .. }) {
                                    reply.id.clear();
                                }
                                if out
                                    .send((
                                        n,
                                        Update::Result(
                                            Box::new(reply),
                                            Receipt::new(req, bulk, browse),
                                        ),
                                    ))
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            }
                        }
                        Err(e) => {
                            if !sync {
                                let _ = out
                                    .send((
                                        n,
                                        Update::Error(
                                            format!("{e:#}"),
                                            Receipt::new(req, bulk, browse),
                                        ),
                                    ))
                                    .await;
                            }
                            if e.is::<Rejected>() && !sync {
                                continue;
                            }
                            if sync
                                && e.is::<Rejected>()
                                && e.to_string().contains("unknown session")
                            {
                                focus.clear();
                                delay = 0;
                                cursor = Some(Box::default());
                                after = 0;
                                revision = 0;
                                continue;
                            }
                            break e;
                        }
                    }
                }
            }
        };
        if out
            .send((n, Update::Offline(format!("{err:#}"))))
            .await
            .is_err()
        {
            break;
        }
        // Don't replay UI commands on a new transport after an outage. Only focus
        // is idempotent and needed to restore the transcript on reconnect.
        let retry = sleep(Duration::from_secs(backoff));
        tokio::pin!(retry);
        loop {
            tokio::select! {
                _=&mut retry=>break,
                intent=inbox.recv()=>{
                    match intent {
                        Err(_)=>return,
                        Ok((Intent::Retry | Intent::Reconnect,_))=>{backoff=1;break;},
                        Ok((Intent::Focus(_),_))=>unreachable!(),
                        Ok((Intent::Call(req),bulk))=>offline(n, req, bulk, None, &out).await,
                        Ok((Intent::Browse { path, generation }, _)) => offline(n, Request::Browse { path }, None, Some(generation), &out).await,
                    }
                }
            }
        }
        backoff = (backoff * 2).min(16);
    }
}

/// A reconnect sends a complete path. Keep anchors only for an unchanged
/// prefix on the same branch. Cutting inside a tool batch can change projected
/// calls without changing the assistant's ID or even the transcript length.
pub fn merge(prev: &mut Snapshot, next: &mut Snapshot) -> bool {
    if prev.id != next.id {
        return true;
    }
    if next.reset {
        let branch = |s: &Snapshot| s.sessions.iter().find(|x| x.id == s.id).map(|x| x.branch);
        return branch(prev) != branch(next)
            || prev.entries.len() > next.entries.len()
            || prev
                .entries
                .iter()
                .zip(&next.entries)
                .any(|(a, b)| a.id != b.id);
    }
    if let Some(last) = prev.entries.last() {
        next.entries.retain(|e| e.id > last.id);
    }
    prev.entries.append(&mut next.entries);
    next.entries = std::mem::take(&mut prev.entries);
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn one_outstanding_frame_does_not_gate_stop_or_other_hosts() {
        let credit = Arc::new(Semaphore::new(1));
        let first = Frame::next(&credit, 0, 0).await;
        let metrics = first.clone();
        let (link, rx, _) = Link::channel();
        assert!(
            link.try_send(Intent::Call(Request::Stop { id: "a".into() }))
                .is_ok()
        );
        let next = Frame::next(&credit, 1, 0);
        tokio::pin!(next);
        tokio::select! {biased;
            _=&mut next=>panic!("second frame while paused"),
            item=rx.recv()=>assert!(matches!(item,Ok((Intent::Call(Request::Stop{..}),_)))),
        }
        let other = Arc::new(Semaphore::new(1));
        let _independent = Frame::next(&other, 0, 0).await;
        drop(first);
        assert_eq!(credit.available_permits(), 0);
        drop(metrics);
        assert_eq!(next.await.generation, 1);
        assert!(rx.is_empty());
    }
    #[test]
    fn focus_is_latest_only_even_when_commands_are_full() {
        let (link, rx, watch) = Link::channel();
        for i in 0..16 {
            assert!(
                link.try_send(Intent::Call(Request::Stop { id: i.to_string() }))
                    .is_ok()
            );
        }
        assert!(link.try_send(Intent::Retry).is_err());
        assert!(link.overloaded.get());
        for i in 0..1000 {
            assert!(link.try_send(Intent::Focus(i.to_string())).is_ok());
        }
        assert_eq!(*watch.borrow(), (1000, "999".into()));
        link.resync();
        assert_eq!(link.generation(), 1001);
        for i in 0..16 {
            assert!(
                matches!(rx.try_recv(),Ok((Intent::Call(Request::Stop{id}),_)) if id==i.to_string())
            );
        }
        assert!(rx.is_empty());
    }
    #[tokio::test]
    async fn paused_ui_keeps_large_inputs_charged_until_error_delivery() {
        let (link, rx, _) = Link::channel();
        let (out, ui) = async_channel::bounded(2);
        let send = || {
            link.try_send(Intent::Call(Request::Submit {
                id: "s".into(),
                branch: None,
                text: "x".repeat(256 * 1024),
                mode: "follow".into(),
                images: vec![],
            }))
        };
        for _ in 0..2 {
            assert!(send().is_ok());
            let (Intent::Call(req), bulk) = rx.recv().await.unwrap() else {
                panic!()
            };
            offline(0, req, bulk, None, &out).await;
        }
        assert!(send().is_err());
        assert!(
            link.try_send(Intent::Call(Request::Stop { id: "s".into() }))
                .is_ok()
        );
        assert!(matches!(ui.recv().await, Ok((0, Update::Error(_, _)))));
        assert!(send().is_ok());
    }
    #[test]
    fn reconnect_append_and_remote_tool_cut() {
        let snap = |branch, reset, ids: &[i64]| Snapshot {
            id: "s".into(),
            reset,
            sessions: vec![Session {
                id: "s".into(),
                branch,
                ..Default::default()
            }],
            entries: ids
                .iter()
                .map(|&id| Entry {
                    id,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut first = snap(0, true, &[1]);
        let mut delta = snap(0, false, &[2]);
        assert!(!merge(&mut first, &mut delta));
        assert_eq!(delta.entries.len(), 2);
        let mut reconnect = snap(0, true, &[1, 2]);
        assert!(!merge(&mut delta, &mut reconnect));
        let mut cut = snap(6, true, &[1, 2]);
        assert!(merge(&mut reconnect, &mut cut));
        let mut other = snap(8, true, &[1, 9]);
        assert!(merge(&mut cut, &mut other));
        assert_eq!(other.entries[1].id, 9);
        let mut root = snap(9, true, &[]);
        assert!(merge(&mut other, &mut root));
        assert!(root.entries.is_empty());
    }
}
