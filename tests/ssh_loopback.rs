//! Started by tests/ssh_loopback.sh with a disposable OpenSSH server.
#![cfg(target_os = "linux")]
use anyhow::{Context, Result, ensure};
use cosmos_agent::{
    Coordination, Host, Request, Snapshot, VERSION,
    transport::{Client, Rejected, UpdatePolicy, manage_remote},
};
use std::{env, path::PathBuf, time::Duration};
use tokio::time::{sleep, timeout};

fn coordinate() -> Request {
    Request::Coordinate {
        request: Coordination {
            name: "list_sessions".into(),
            args: serde_json::json!({}),
            source: "fixture".into(),
            agent: "cell".into(),
            message_id: String::new(),
        },
    }
}

async fn snapshot(c: &mut Client, id: &str, version: &str) -> Result<Snapshot> {
    let reply = c.call(Request::sync(id)).await?;
    assert_eq!(reply.host_version, version);
    let s = reply.snapshot.context("no snapshot")?;
    assert_eq!(s.sessions.len(), 1);
    assert_eq!(s.sessions[0].id, id);
    Ok(s)
}

async fn wait_for(c: &mut Client, id: &str, state: &str, queued: usize) -> Result<()> {
    timeout(Duration::from_secs(20), async {
        loop {
            let s = snapshot(c, id, "0.7.2").await?;
            if s.sessions[0].state == state && s.queue.len() == queued {
                return Ok(());
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .with_context(|| format!("waiting for {state}, queue={queued}"))?
}

async fn drain(host: &Host, mut c: Client, id: &str) -> Result<Client> {
    for text in ["sleep 90", "echo resumed >> drain-proof"] {
        c.call(Request::Submit {
            id: id.into(),
            text: text.into(),
            mode: "shell".into(),
            branch: None,
            images: vec![],
        })
        .await?;
    }
    wait_for(&mut c, id, "running", 1).await?;
    let busy = manage_remote(host, UpdatePolicy::Auto, false).await?;
    assert!(
        busy.pending && !busy.updated && busy.busy == Some(true),
        "{busy:?}"
    );
    // Lose the data tunnel. The old daemon, its turn and its queue must survive.
    drop(c);
    let mut c = Client::connect(host).await?;
    wait_for(&mut c, id, "running", 1).await?;
    c.call(Request::Stop { id: id.into() }).await?;
    wait_for(&mut c, id, "stopped", 1).await?;
    let paused = manage_remote(host, UpdatePolicy::Manual, true).await?;
    assert!(
        paused.pending && !paused.updated && paused.busy == Some(true),
        "{paused:?}"
    );
    c.call(Request::Resume { id: id.into() }).await?;
    wait_for(&mut c, id, "idle", 0).await?;
    Ok(c)
}

#[tokio::test]
#[ignore = "requires the disposable loopback server from tests/ssh_loopback.sh"]
async fn ssh_legacy_cutover() -> Result<()> {
    let root = PathBuf::from(env::var("COSMOS_LOOPBACK_ROOT")?);
    let config = root.join("client.conf");
    ensure!(config.is_file() && env::var_os("COSMOS_HOST_DIR").is_some());
    let host = Host {
        name: "loopback".into(),
        ssh: "127.0.0.1".into(),
        ssh_config: Some(config),
        ..Default::default()
    };
    let mut c = Client::connect(&host).await?;
    let id = c
        .call(Request::New {
            path: root.join("work").display().to_string(),
            model: String::new(),
            title: "loopback".into(),
        })
        .await?
        .id;
    ensure!(!id.is_empty());
    let e = c.call(coordinate()).await.unwrap_err();
    assert!(
        e.is::<Rejected>() && e.to_string().contains("newer remote Host"),
        "{e:#}"
    );
    snapshot(&mut c, &id, "0.7.2").await?;
    let available = manage_remote(&host, UpdatePolicy::Ask, false).await?;
    assert_eq!(available.version, "0.7.2");
    assert_eq!(available.protocol, VERSION);
    assert!(
        available.compatible
            && available.managed
            && available.pending
            && !available.updated
            && available.busy == Some(false),
        "{available:?}"
    );
    let c = match env::var("COSMOS_LOOPBACK_CASE")?.as_str() {
        "idle" => c,
        "busy" => drain(&host, c, &id).await?,
        _ => anyhow::bail!("unknown loopback scenario"),
    };
    let done = manage_remote(&host, UpdatePolicy::Auto, false).await?;
    assert!(done.updated && !done.pending, "{done:?}");
    assert_eq!(done.version, env!("CARGO_PKG_VERSION"));
    drop(c);
    let mut c = Client::connect(&host).await?;
    assert!(snapshot(&mut c, &id, &done.version).await?.queue.is_empty());
    assert!(c.call(coordinate()).await?.text.contains(&id));
    c.call(Request::Shutdown).await?;
    Ok(())
}
