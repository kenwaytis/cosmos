//! A grant pins exactly one session at each end. No Desktop trust inheritance.
//! The dialing Host maintains a reverse mailbox over the same SSH transport;
//! the receiving Host does not need credentials for a return SSH connection.
use super::*;
use tokio::sync::oneshot;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    pub host: String,
    pub session: String,
    pub peer: String,
    pub key: String,
    #[serde(default)]
    pub create_in: Option<String>,
    #[serde(default)]
    pub dial: bool,
}
fn grants() -> Result<Vec<Grant>> {
    let path = home().join("peer-hosts.json");
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let rows: Vec<Grant> = serde_json::from_slice(&fs::read(path)?)
        .map_err(|_| anyhow::anyhow!("Invalid peer-hosts.json"))?;
    let mut keys = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    for g in &rows {
        ensure!(
            g.key.len() >= 32
                && keys.insert(&g.key)
                && pairs.insert((&g.session, &g.host))
                && g.session != g.peer
                && [&g.session, &g.peer]
                    .iter()
                    .all(|v| matches!(v.len(), 12 | 32) && v.bytes().all(|b| b.is_ascii_hexdigit()))
                && !g.host.is_empty(),
            "Invalid or duplicate peer grant"
        );
    }
    Ok(rows)
}
impl Grant {
    pub fn verify(&self) -> Result<()> {
        ensure!(grants()?.contains(self), "Host authorization revoked");
        Ok(())
    }
    pub fn find(key: &str) -> Result<Self> {
        grants()?
            .into_iter()
            .find(|g| g.key == key)
            .context("Host not authorized")
    }
}
pub(super) fn hosts(id: &str) -> Result<Vec<Value>> {
    Ok(grants()?
        .iter()
        .filter(|g| g.session == id)
        .map(|g| json!({"host":g.host,"session":g.peer}))
        .collect())
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Packet {
    pub agent: String,
    pub chain: Vec<String>,
    pub name: String,
    pub args: Value,
}
pub(super) struct Mail {
    request: Packet,
    response: oneshot::Sender<Reply>,
    id: String,
}
impl Engine {
    pub(in crate::engine) fn launch_links(&self) {
        let engine = self.clone();
        tokio::spawn(async move {
            let mut active: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
            loop {
                active.retain(|_, t| !t.is_finished());
                for g in grants().unwrap_or_default().into_iter().filter(|g| g.dial) {
                    if active.contains_key(&g.key) {
                        continue;
                    }
                    let e = engine.clone();
                    active.insert(
                        g.key.clone(),
                        tokio::spawn(async move {
                            let _ = e.poll_host(g).await;
                        }),
                    );
                }
                tokio::select! {_=engine.shutdown.cancelled()=>break,_=sleep(Duration::from_secs(5))=>{}}
            }
        });
    }
    fn peer_host(&self, g: &Grant) -> Result<Host> {
        self.lock()
            .config
            .hosts
            .iter()
            .find(|h| h.name == g.host && !h.ssh.is_empty())
            .cloned()
            .context("Unknown SSH peer")
    }
    async fn poll_host(&self, g: Grant) -> Result<()> {
        let host = self.peer_host(&g)?;
        let mut client = transport::Client::connect(&host).await?;
        let mut response = None;
        loop {
            g.verify()?;
            ensure!(!self.shutdown.is_cancelled(), "stopping");
            let r = client
                .call(Request::Mailbox {
                    key: g.key.clone(),
                    response: response.take(),
                })
                .await?;
            if !r.id.is_empty() {
                let packet: Packet = serde_json::from_str(&r.text)?;
                let answer = self
                    .inbound(g.clone(), packet)
                    .await
                    .unwrap_or_else(|e| Reply {
                        error: e.to_string(),
                        ..Default::default()
                    });
                response = Some((r.id, answer.text, answer.error));
            }
        }
    }
    pub(in crate::engine) async fn mailbox(
        &self,
        key: String,
        response: Option<(String, String, String)>,
    ) -> Result<Reply> {
        let g = Grant::find(&key)?;
        ensure!(!g.dial, "Invalid direction");
        if let Some((id, text, error)) = response {
            let mut st = self.lock();
            let q = &mut st.network.mail;
            if q.get(&key).is_some_and(|m| m.id == id)
                && let Some(mail) = q.remove(&key)
            {
                let _ = mail.response.send(Reply {
                    text,
                    error,
                    ..Default::default()
                });
            }
        }
        for _ in 0..20 {
            {
                let mut st = self.lock();
                if let Some(m) = st.network.mail.get(&key) {
                    if m.response.is_closed() {
                        st.network.mail.remove(&key);
                    } else {
                        g.verify()?;
                        return Ok(Reply {
                            id: m.id.clone(),
                            text: serde_json::to_string(&m.request)?,
                            ..Default::default()
                        });
                    }
                }
            }
            sleep(Duration::from_millis(250)).await;
        }
        Ok(Reply::default())
    }
    pub(super) async fn forward(&self, sender: &str, host: &str, packet: Packet) -> Result<Reply> {
        let g = grants()?
            .into_iter()
            .find(|g| g.host == host && g.session == sender)
            .context("Host not authorized for this session")?;
        let result = if g.dial {
            let mut client = transport::Client::connect(&self.peer_host(&g)?).await?;
            g.verify()?;
            client
                .call(Request::Relay {
                    key: g.key.clone(),
                    packet: serde_json::to_value(packet)?,
                })
                .await?
        } else {
            let (tx, rx) = oneshot::channel();
            {
                let mut st = self.lock();
                let q = &mut st.network.mail;
                ensure!(
                    q.get(&g.key).is_none_or(|m| m.response.is_closed()),
                    "Host link busy; retry with same key"
                );
                q.insert(
                    g.key.clone(),
                    Mail {
                        request: packet,
                        response: tx,
                        id: uuid::Uuid::new_v4().to_string(),
                    },
                );
            }
            tokio::time::timeout(Duration::from_secs(125), rx)
                .await
                .context("Offline; retry with same key")??
        };
        g.verify()?;
        ensure!(result.error.is_empty(), "{}", result.error);
        Ok(result)
    }
    pub(in crate::engine) async fn relay(&self, key: String, packet: Value) -> Result<Reply> {
        let grant = Grant::find(&key)?;
        ensure!(!grant.dial, "Invalid direction");
        self.inbound(grant, serde_json::from_value(packet)?).await
    }
    async fn inbound(&self, g: Grant, packet: Packet) -> Result<Reply> {
        g.verify()?;
        ensure!(
            packet.args["session"]
                .as_str()
                .is_none_or(|id| id == g.session),
            "Session outside grant"
        );
        ensure!(packet.args.is_object(), "Invalid tool arguments");
        let mut args = packet.args;
        args["session"] = json!(g.session);
        self.dispatch_peer(
            Origin {
                sender: g.peer.clone(),
                agent: packet.agent,
                chain: packet.chain,
                token: None,
                grant: Some(g),
                cancel: self.shutdown.clone(),
            },
            &packet.name,
            args,
        )
        .await
    }
}
