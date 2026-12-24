//! Only the Host issues turn tokens. Legacy links apply to pending deliveries only.
mod attachment;
mod personal;
mod ssh;
use super::*;
use std::collections::BTreeSet;
use tokio::time::{Duration, Instant, sleep};

type Edge = (String, String);
#[derive(Default)]
pub(super) struct Network {
    creations: HashMap<String, Vec<Instant>>,
    offers: attachment::Offers,
    edges: BTreeSet<Edge>,
}
fn edge(a: &str, b: &str) -> Edge {
    if a < b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}
impl Network {
    fn admit_creation(&mut self, root: &str) -> Result<()> {
        self.creations.retain(|_, times| {
            times.retain(|t| t.elapsed() < Duration::from_secs(60));
            !times.is_empty()
        });
        let times = self.creations.entry(root.into()).or_default();
        ensure!(
            times.len() < 12,
            "Session creation burst suspended for this causal source; retry later"
        );
        times.push(Instant::now());
        Ok(())
    }
    pub fn load() -> Result<Self> {
        let path = home().join("links.json");
        Ok(Self {
            edges: if path.try_exists()? {
                serde_json::from_slice(&fs::read(path)?)?
            } else {
                Default::default()
            },
            ..Default::default()
        })
    }
    pub fn links(&self, id: &str) -> Vec<String> {
        self.edges
            .iter()
            .filter_map(|(a, b)| {
                if a == id {
                    Some(b.clone())
                } else if b == id {
                    Some(a.clone())
                } else {
                    None
                }
            })
            .collect()
    }
    fn linked(&self, a: &str, b: &str) -> bool {
        self.edges.contains(&edge(a, b))
    }
    pub fn link(&mut self, a: &str, b: &str, connected: bool) -> Result<()> {
        ensure!(a != b, "Cannot link to self");
        let mut next = self.edges.clone();
        if connected {
            next.insert(edge(a, b));
        } else {
            next.remove(&edge(a, b));
        }
        let mut temp = tempfile::NamedTempFile::new_in(home())?;
        serde_json::to_writer(&mut temp, &next)?;
        temp.as_file().sync_all()?;
        temp.persist(home().join("links.json"))?;
        self.edges = next;
        Ok(())
    }
}
pub(super) fn chain(item: &Pending) -> Vec<String> {
    if !item.peer() {
        return vec![];
    }
    serde_json::from_str::<Value>(&item.text)
        .ok()
        .and_then(|v| serde_json::from_value(v["chain"].clone()).ok())
        .unwrap_or_default()
}
fn reply(v: Value) -> Reply {
    Reply {
        text: v.to_string(),
        ..Default::default()
    }
}
fn str_arg<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str()
        .filter(|v| !v.trim().is_empty())
        .with_context(|| format!("Missing {k}"))
}
impl State {
    // A message admitted before revocation may still be queued when the
    // preceding turn finishes. Pause rather than execute or silently delete it.
    pub(super) fn check_delivery(&self, id: &str) -> Result<()> {
        let Some(p) = self.store.next_pending(id)?.filter(|p| p.peer()) else {
            return Ok(());
        };
        self.authorize_peer(id, p)
    }
    pub(super) fn authorize_peer(&self, id: &str, p: &Pending) -> Result<()> {
        let env: Value = serde_json::from_str(&p.text)?;
        let from = str_arg(&env, "from")?;
        // Operator-authorized, one-way delivery. This envelope is only minted
        // by the destination Host, never from raw Peer tool arguments.
        if env["personal"] == true {
            let session = self.store.get(id)?;
            ensure!(!session.personal, "Invalid target");
            if self.workspaces.guarded(&session.path) {
                workspaces::directories::Scope::new(&self.config).project(&session.path, false)?;
            }
            return Ok(());
        }
        let allowed = if let Some(host) = env["host"].as_str() {
            ssh::linked(id, host, from)?
        } else {
            self.network.linked(from, id)
        };
        ensure!(
            allowed,
            "Link revoked: reconnect or remove the queued peer message"
        );
        Ok(())
    }
    fn sender(&self, token: &str) -> Result<(&str, &Run)> {
        ensure!(!token.is_empty(), "Missing capability");
        self.runs
            .iter()
            .find(|(_, r)| r.token == token && !r.cancel.is_cancelled())
            .map(|(id, r)| (id.as_str(), r))
            .context("Expired capability")
    }
}
fn public(e: &Entry) -> Value {
    if let Some(messages) = chat_messages(e) {
        return json!({"id":e.id,"at":e.at,"kind":"assistant","text":clip(&messages.join("\n\n"),8000),"agent":"cell"});
    }
    json!({"id":e.id,"at":e.at,"kind":e.kind,"text":clip(&e.text,8000),"agent":e.data["executor"],"tool":e.data["name"]})
}
fn visible(e: &Entry) -> bool {
    matches!(
        e.kind.as_str(),
        "user" | "peer" | "wake" | "assistant" | "tool" | "error" | "summary" | "output"
    )
}
fn check_peer_arguments(name: &str, args: &Value) -> Result<()> {
    ensure!(
        [
            "source",
            "sender",
            "from",
            "token",
            "identity",
            "targets",
            "message_id",
            "grant",
            "chain",
            "personal"
        ]
        .iter()
        .all(|k| args.get(k).is_none()),
        "Origin and authorization fields are Host-only"
    );
    if let Some(ids) = args.get("attachments") {
        ensure!(
            matches!(name, "start_session" | "send_message")
                && args.get("task").is_none()
                && args.get("message").is_some()
                && args.get("host").is_none_or(Value::is_string)
                && args.get("path").is_none()
                && ids
                    .as_array()
                    .is_some_and(|a| a.len() <= 64 && a.iter().all(Value::is_string)),
            "Expected explicit attachment IDs with a delegated message"
        );
    }
    Ok(())
}
impl Engine {
    pub(super) async fn peer(&self, token: &str, name: &str, args: Value) -> Result<Reply> {
        let (sender, agent, identity, cancel) = {
            let st = self.lock();
            let (sender, run) = st.sender(token)?;
            (
                sender.to_owned(),
                run.agent.clone(),
                peer::Identity::session(&st.store.get(sender)?),
                run.cancel.clone(),
            )
        };
        if name == "tools/list" {
            return Ok(reply(json!({"tools":peer::scoped(identity)})));
        }
        ensure!(identity.allows(name), "Tool not permitted for this session");
        check_peer_arguments(name, &args)?;
        if peer::attachment_tool(name) {
            let text = tokio::select! {_=cancel.cancelled()=>anyhow::bail!("Cancelled"),r=self.attachment_read(&sender,name,args)=>r?};
            self.lock().sender(token)?;
            return Ok(Reply {
                text,
                ..Default::default()
            });
        }
        tokio::select! {_=cancel.cancelled()=>anyhow::bail!("Cancelled"),r=self.personal(token,&sender,&agent,name,args)=>r}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creation_bursts_are_not_global() -> Result<()> {
        let mut net = Network::default();
        for _ in 0..12 {
            net.admit_creation("a")?;
        }
        assert!(net.admit_creation("a").is_err());
        net.admit_creation("other")?;
        Ok(())
    }
    #[test]
    fn edges_are_direct_and_symmetric() {
        let net = Network {
            edges: [edge("a", "b"), edge("c", "b")].into(),
            ..Default::default()
        };
        assert!(net.linked("b", "a"));
        assert!(!net.linked("c", "a"));
        assert_eq!(net.links("b").len(), 2);
    }
}
