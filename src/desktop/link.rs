//! Separate connection pumps keep an unreachable host from blocking other workspaces.
use async_channel::{Receiver, Sender};
use cosmos_agent::{
    transport::{Client, Rejected},
    *,
};
use std::time::Duration;
use tokio::time::sleep;

pub enum Intent {
    Retry,
    Reconnect,
    Focus(String),
    Call(Request),
}
pub enum Update {
    Remote(anyhow::Result<transport::RemoteStatus>),
    Metrics(String, Option<Box<metrics::Metrics>>),
    Stage(&'static str),
    Sync(Box<Snapshot>, super::updates::Runtime),
    Result(Box<Reply>, Request),
    Offline(String),
    Error(String, Option<Request>),
}
pub struct Pool {
    pub(super) runtime: tokio::runtime::Runtime,
    updates: Sender<(usize, Update)>,
}
impl Pool {
    pub fn new() -> (Self, Receiver<(usize, Update)>) {
        let (updates, rx) = async_channel::unbounded();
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
    pub fn connect(&self, n: usize, host: Host) -> Sender<Intent> {
        let (tx, rx) = async_channel::unbounded();
        self.runtime.spawn(pump(n, host, rx, self.updates.clone()));
        tx
    }
}
fn offline(n: usize, mut req: Request, out: &Sender<(usize, Update)>) {
    if let Request::Provider { value, .. } = &mut req {
        *value = String::new();
    }
    let _ = out.try_send((
        n,
        Update::Error("Offline · request not sent".into(), Some(req)),
    ));
}
async fn pump(n: usize, host: Host, inbox: Receiver<Intent>, out: Sender<(usize, Update)>) {
    let mut focus = String::new();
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
                    Ok(Intent::Retry | Intent::Reconnect) => (),
                    Ok(Intent::Focus(id)) => focus = id,
                    Ok(Intent::Call(req)) => offline(n, req, &out),
                },
                result = &mut connecting => break result,
            }
        };
        let err = match connected {
            Err(e) => e,
            Ok(mut c) => {
                let mut last_tick = None;
                let (mut revision, mut after, mut delay) = (0, 0, 0);
                loop {
                    let req = tokio::select! {
                        biased;
                        event=inbox.recv()=>match event {
                            Ok(Intent::Retry)=>continue,
                            Ok(Intent::Reconnect)=>continue 'connect,
                            Ok(Intent::Focus(id))=>{focus=id;revision=0;after=0;delay=0;continue;}
                            // Catalog I/O must not block Stop or live updates. Never
                            // retain a submitted credential in the UI reply queue.
                            Ok(Intent::Call(Request::Provider{action,value}))=>{
                                let target=host.clone();let out=out.clone();
                                tokio::spawn(async move {
                                    let tag=Request::Provider{action:action.clone(),value:String::new()};
                                    let result=async{Client::connect(&target).await?.call(Request::Provider{action,value}).await}.await;
                                    let update=match result{Ok(r)=>Update::Result(Box::new(r),tag),Err(e)=>Update::Error(format!("{e:#}"),Some(tag))};
                                    let _=out.send((n,update)).await;
                                });
                                continue;
                            }
                            Ok(Intent::Call(req @ Request::Agent{..}))=>{
                                let target=host.clone();let out=out.clone();tokio::spawn(async move{
                                    let result=async{Client::connect(&target).await?.agent_operation(req.clone(),!target.ssh.is_empty()).await}.await;
                                    if let Err(e)=result{let _=out.send((n,Update::Error(format!("{e:#}"),Some(req)))).await;}
                                });continue;
                            }
                            Ok(Intent::Call(Request::Discover))=>{
                                let target=host.clone();let out=out.clone();tokio::spawn(async move{
                                    let result=async{Client::connect(&target).await?.call(Request::Discover).await}.await;
                                    if let Err(e)=result{let _=out.send((n,Update::Error(format!("{e:#}"),Some(Request::Discover)))).await;}
                                });continue;
                            }
                            Ok(Intent::Call(req))=>req,
                            Err(_)=>return,
                        },
                        _=sleep(Duration::from_millis(delay))=>Request::Sync{id:focus.clone(),after,revision,contact:n==0 && host.ssh.is_empty()}
                    };
                    let sync = matches!(req, Request::Sync { .. });
                    match c.call(req.clone()).await {
                        Ok(reply) => {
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
                                let _ = out.try_send((
                                    n,
                                    Update::Metrics(focus.clone(), reply.metrics.clone()),
                                ));
                            }
                            if let Some(snapshot) = reply.snapshot {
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
                                        | Request::Preview { .. }
                                        | Request::Tree { .. }
                                ) {
                                    delay = 0;
                                    revision = 0;
                                }
                                let mut reply = reply;
                                if !matches!(req, Request::Extension { .. }) {
                                    reply.id.clear();
                                }
                                if out
                                    .send((n, Update::Result(Box::new(reply), req)))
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
                                    .send((n, Update::Error(format!("{e:#}"), Some(req))))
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
                        Ok(Intent::Retry | Intent::Reconnect)=>{backoff=1;break;},
                        Ok(Intent::Focus(id))=>focus=id,
                        Ok(Intent::Call(req))=>offline(n,req,&out),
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
