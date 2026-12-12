//! Separate connection pumps keep an unreachable host from blocking other workspaces.
use async_channel::{Receiver, Sender};
use cosmos_agent::{
    transport::{Client, Rejected},
    *,
};
use std::time::Duration;
use tokio::time::sleep;

pub enum Intent {
    Focus(String),
    Call(Request),
    Dispatch {
        path: String,
        model: String,
        text: String,
    },
}
pub enum Update {
    Sync(Box<Snapshot>),
    Result(Box<Reply>, Request),
    Offline(String),
    Error(String, Option<Request>),
}
pub fn connect(hosts: Vec<Host>) -> (Vec<Sender<Intent>>, Receiver<(usize, Update)>) {
    let (tx, rx) = async_channel::unbounded();
    let mut senders = vec![];
    let mut workers = vec![];
    for (n, h) in hosts.into_iter().enumerate() {
        let (s, r) = async_channel::unbounded();
        senders.push(s);
        workers.push(pump(n, h, r, tx.clone()));
    }
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(futures_util::future::join_all(workers));
    });
    (senders, rx)
}
async fn pump(n: usize, host: Host, inbox: Receiver<Intent>, out: Sender<(usize, Update)>) {
    let mut focus = String::new();
    let mut backoff = 1;
    loop {
        if inbox.is_closed() {
            return;
        }
        let err = match Client::connect(&host).await {
            Err(e) => e,
            Ok(mut c) => {
                let (mut revision, mut after, mut delay) = (0, 0, 0);
                loop {
                    let req = tokio::select! {
                        biased;
                        event=inbox.recv()=>match event {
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
                            Ok(Intent::Call(req))=>req,
                            Ok(Intent::Dispatch{path,model,text})=>{
                                match c.call(Request::New{path:path.clone(),model,title:String::new()}).await{
                                    Ok(reply)=>Request::Submit{branch:None,images:vec![],id:reply.id,text,mode:"follow".into()},
                                    Err(e)=>{
                                        let _=out.send((n,Update::Error(format!("{path}: {e:#}"),None))).await;
                                        if e.is::<Rejected>() {continue;}
                                        break e;
                                    }
                                }
                            },
                            Err(_)=>return,
                        },
                        _=sleep(Duration::from_millis(delay))=>Request::Sync{id:focus.clone(),after,revision}
                    };
                    let sync = matches!(req, Request::Sync { .. });
                    match c.call(req.clone()).await {
                        Ok(reply) => {
                            backoff = 1;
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
                                    .send((n, Update::Sync(Box::new(snapshot))))
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            } else if !sync {
                                if !matches!(
                                    req,
                                    Request::Extension { .. }
                                        | Request::Browse { .. }
                                        | Request::Search { .. }
                                        | Request::Preview { .. }
                                        | Request::Tree { .. }
                                ) {
                                    delay = 0;
                                    revision = 0;
                                }
                                let mut reply = reply;
                                if !matches!(req, Request::New { .. } | Request::Extension { .. }) {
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
                    let req=match intent {
                        Err(_)=>return,
                        Ok(Intent::Focus(id))=>{focus=id;continue;},
                        Ok(Intent::Call(req))=>Some(req),
                        Ok(Intent::Dispatch{..})=>None,
                    };
                    if out.send((n,Update::Error("Offline · request not sent".into(),req))).await.is_err(){return;}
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
