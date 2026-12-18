//! Links are undirected, never transitive. Only the Host issues a turn token.
mod attachment;
mod personal;
mod ssh;
use super::*;
use std::collections::BTreeSet;
use tokio::time::{Duration, Instant, sleep};

type Edge = (String, String);
#[derive(Default)]
pub(super) struct Network {
    waits: Arc<Mutex<HashMap<String, String>>>,
    creations: HashMap<String, Vec<Instant>>,
    offers: attachment::Offers,
    mail: HashMap<String, ssh::Mail>,
    edges: BTreeSet<Edge>,
}
fn edge(a: &str, b: &str) -> Edge {
    if a < b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}
// Wait edges exist only for the lifetime of the blocked call, including
// timeout, cancellation and early errors. Independent tools are not counted.
struct WaitingEdge {
    graph: Arc<Mutex<HashMap<String, String>>>,
    source: String,
}
impl Drop for WaitingEdge {
    fn drop(&mut self) {
        self.graph
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.source);
    }
}
impl Network {
    fn wait(&self, from: &str, to: &str) -> Result<WaitingEdge> {
        let mut graph = self.waits.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(!graph.contains_key(from), "Already waiting for a peer");
        let mut cursor = to;
        loop {
            ensure!(cursor != from, "Circular wait");
            let Some(next) = graph.get(cursor) else { break };
            cursor = next;
        }
        graph.insert(from.into(), to.into());
        Ok(WaitingEdge {
            graph: self.waits.clone(),
            source: from.into(),
        })
    }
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
            ssh::hosts(id)?
                .iter()
                .any(|g| g["host"] == host && g["session"] == from)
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
struct Origin {
    sender: String,
    agent: String,
    chain: Vec<String>,
    token: Option<String>,
    grant: Option<ssh::Grant>,
    cancel: CancellationToken,
}
impl Origin {
    fn check(&self, st: &State) -> Result<()> {
        if let Some(g) = &self.grant {
            g.verify()
        } else {
            st.sender(self.token.as_deref().unwrap_or_default())
                .map(|_| ())
        }
    }
    fn linked(&self, st: &State, id: &str) -> bool {
        self.grant
            .as_ref()
            .map_or_else(|| st.network.linked(&self.sender, id), |g| id == g.session)
    }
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
        let (sender, agent, chain, cancel) = {
            let st = self.lock();
            let (sender, run) = st.sender(token)?;
            (
                sender.to_owned(),
                run.agent.clone(),
                run.chain.clone(),
                run.cancel.clone(),
            )
        };
        if matches!(name, "read_attachment" | "search_attachment") {
            let text = tokio::select! {_=cancel.cancelled()=>anyhow::bail!("Cancelled"),r=self.attachment_read(&sender,name,args)=>r?};
            self.lock().sender(token)?;
            return Ok(Reply {
                text,
                ..Default::default()
            });
        }
        check_peer_arguments(name, &args)?;
        if self.lock().store.get(&sender)?.personal {
            return tokio::select! {_=cancel.cancelled()=>anyhow::bail!("Cancelled"),r=self.personal(token,&sender,&agent,name,args)=>r};
        }
        ensure!(
            args.get("attachments").is_none(),
            "Only Personal sessions can delegate attachments"
        );
        ensure!(
            args.get("workspace").is_none()
                && args.get("wake").is_none()
                && args.get("task").is_none()
                && args.get("tier").is_none()
                && args.get("effort").is_none()
                && args.get("user_override").is_none()
                && args.get("binding").is_none(),
            "Personal coordination is unavailable to a project session"
        );
        if let Some(host) = args["host"].as_str().map(str::to_owned) {
            let packet = ssh::Packet {
                agent,
                chain,
                name: name.into(),
                args,
            };
            return tokio::select! {_=cancel.cancelled()=>anyhow::bail!("Cancelled"),r=self.forward(&sender,&host,packet)=>r};
        }
        self.dispatch_peer(
            Origin {
                sender,
                agent,
                chain,
                cancel,
                token: Some(token.into()),
                grant: None,
            },
            name,
            args,
        )
        .await
    }
    async fn dispatch_peer(&self, origin: Origin, name: &str, args: Value) -> Result<Reply> {
        if let Some(grant) = &origin.grant {
            ensure!(
                !self
                    .lock()
                    .store
                    .get(&grant.session)
                    .is_ok_and(|s| s.personal),
                "Personal session is private"
            );
        }
        let sender = origin.sender.clone();
        let agent = &origin.agent;
        let mut chain = origin.chain.clone();
        let cancel = &origin.cancel;
        let target = args["session"].as_str().unwrap_or(&sender);
        match name {
            "list_sessions" => {
                let st = self.lock();
                let (_, _, agents) = st.registry.catalog(&self.providers, &st.config);
                let (links, hosts) = if let Some(g) = &origin.grant {
                    (vec![g.session.clone()], vec![])
                } else {
                    (st.network.links(&sender), ssh::hosts(&sender)?)
                };
                let peers:Vec<_>=links.iter().filter_map(|id|st.store.get(id).ok()).map(|s|json!({"session":s.id,"title":s.title,"state":s.state,"model":s.model,"queued":s.queued})).collect();
                let agents: Vec<_> = agents
                    .iter()
                    .map(|a| json!({"agent":a.id,"routes":a.routes}))
                    .collect();
                return Ok(reply(
                    json!({"self":sender,"hosts":hosts,"sessions":peers,"agents":agents}),
                ));
            }
            "read_session" => {
                let after = args["after"].as_i64().unwrap_or_default();
                let limit = args["limit"].as_u64().unwrap_or(12).clamp(1, 50) as usize;
                let plan = {
                    let st = self.lock();
                    ensure!(
                        target == sender || origin.linked(&st, target),
                        "Not connected"
                    );
                    if st.store.get(&sender).is_ok_and(|s| s.personal) && origin.token.is_some() {
                        st.store.public_page(
                            target,
                            after,
                            limit,
                            args["tail"] == true,
                            workspaces::window(&args)?,
                        )?
                    } else {
                        st.store.page(target, after, limit)?
                    }
                };
                let page = tokio::task::spawn_blocking(move || -> Result<_> {
                    Ok(plan
                        .load(|_| {})?
                        .iter()
                        .filter(|e| e.id > after && visible(e))
                        .take(limit)
                        .map(public)
                        .collect::<Vec<_>>())
                })
                .await??;
                let st = self.lock();
                origin.check(&st)?;
                ensure!(
                    target == sender || origin.linked(&st, target),
                    "Link revoked"
                );
                return Ok(reply(
                    json!({"entries":page,"state":st.store.get(target)?.state}),
                ));
            }
            "start_session" | "send_message" => {}
            _ => anyhow::bail!("Unknown communication tool"),
        }
        let message = str_arg(&args, "message")?;
        let key = str_arg(&args, "key")?;
        ensure!(
            key.len() <= 128 && message.len() <= 64000,
            "Message too large"
        );
        let wait = args["wait"].as_u64().unwrap_or(0).min(110);
        let start = name == "start_session";
        let steer = match args.get("mode") {
            None => true,
            Some(v) if v == "steer" => true,
            Some(v) if v == "follow" => false,
            _ => anyhow::bail!("unknown mode"),
        };
        let mid = context::fingerprint(&json!([sender, name, key]).to_string());
        let id = if let Some(g) = &origin.grant {
            g.session.clone()
        } else if start {
            {
                use base64::Engine as _;
                let bytes = base64::engine::general_purpose::STANDARD.decode(&mid)?;
                uuid::Uuid::from_slice(&bytes[..16])?.simple().to_string()
            }
        } else {
            target.to_owned()
        };
        ensure!(
            id != sender && chain.len() < 12 && !chain.contains(&sender),
            "Causal loop stopped"
        );
        ensure!(wait == 0 || !chain.contains(&id), "Circular wait");
        let _edge = if wait > 0 {
            Some(self.lock().network.wait(&sender, &id)?)
        } else {
            None
        };
        chain.push(sender.clone());
        let envelope=json!({"host":origin.grant.as_ref().map(|g|&g.host),"from":sender,"agent":agent,"message_id":mid,"chain":chain,"message":message}).to_string();
        let init = if start {
            let path = if let Some(g) = &origin.grant {
                project_path(g.create_in.as_deref().context("Remote creation denied")?)?
                    .display()
                    .to_string()
            } else {
                self.lock().store.get(&sender)?.path
            };
            let instructions = self.lock().config.instructions.clone();
            let project = path.clone();
            Some((
                path,
                tokio::task::spawn_blocking(move || {
                    context::Initialization::new(&project, &instructions)
                })
                .await?,
            ))
        } else {
            None
        };
        {
            let mut st = self.lock();
            ensure!(!self.shutdown.is_cancelled(), "Host stopping");
            origin.check(&st)?;
            if let Some((path, init)) = init {
                let _gate = self
                    .route_gate
                    .try_read()
                    .context("Model catalog changing; try again")?;
                let (cat, _, agents) = st.registry.catalog(&self.providers, &st.config);
                let choice = st.start_choice(&args, &agents, &cat)?;
                let route = choice.model;
                let mut params = std::collections::BTreeMap::new();
                if choice.effort.is_some() {
                    params.insert(choice.route, (choice.effort, None));
                }
                let hash = context::fingerprint(&json!([message, route]).to_string());
                if !st.store.published(&id, &hash)? {
                    st.network.admit_creation(&chain[0])?;
                    let s = Session {
                        id: id.clone(),
                        path,
                        title: clip(message, 80),
                        model: route.clone(),
                        state: "idle".into(),
                        updated: now(),
                        ..Default::default()
                    };
                    if origin.grant.is_none() {
                        st.network.link(&sender, &id, true)?;
                    }
                    st.store.start(
                        s,
                        init,
                        params,
                        hash,
                        Pending {
                            id: 1,
                            text: envelope,
                            mode: "peer".into(),
                            ..Default::default()
                        },
                        vec![],
                    )?;
                    self.spawn_worker(&mut st, &id);
                }
            } else {
                ensure!(origin.linked(&st, &id), "Not connected");
                if !st.store.received(&id, &mid, message)? {
                    let mode = if steer && st.can_steer(&id)? {
                        "peer_steer"
                    } else {
                        "peer"
                    };
                    st.store.enqueue(&id, envelope, mode.into(), vec![], None)?;
                    st.wake(&id);
                    if !st.runs.contains_key(&id) {
                        self.spawn_worker(&mut st, &id);
                    }
                }
            }
            st.rev += 1;
        }
        let deadline = Instant::now() + Duration::from_secs(wait);
        loop {
            let state = {
                let st = self.lock();
                origin.check(&st)?;
                ensure!(origin.linked(&st, &id), "Link revoked");
                st.store.get(&id)?.state
            };
            if wait == 0 || state != "running" || Instant::now() >= deadline {
                let mut result = json!({"session":id,"message_id":mid,"state":state});
                if wait > 0 && state != "running" {
                    let plan = self.lock().store.history(&id, 0)?;
                    let answer = tokio::task::spawn_blocking(move || -> Result<_> {
                        let entries = plan.load(|_| {})?;
                        Ok(entries
                            .iter()
                            .skip_while(|e| e.data["source"]["message_id"] != mid)
                            .skip(1)
                            // Adjacent steering nodes share one model response.
                            .skip_while(|e| matches!(e.kind.as_str(), "user" | "peer"))
                            .take_while(|e| !matches!(e.kind.as_str(), "user" | "peer"))
                            .filter(|e| e.kind == "assistant" && !e.text.is_empty())
                            .map(public)
                            .last())
                    })
                    .await??;
                    {
                        let st = self.lock();
                        origin.check(&st)?;
                        ensure!(origin.linked(&st, &id), "Link revoked");
                    }
                    result["reply"] = json!(answer);
                }
                return Ok(reply(result));
            }
            tokio::select! {_=cancel.cancelled()=>anyhow::bail!("Wait cancelled"),_=sleep(Duration::from_millis(250))=>{}}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waiting_edges_are_scoped_and_bursts_are_not_global() -> Result<()> {
        let mut net = Network::default();
        let ab = net.wait("a", "b")?;
        let _bc = net.wait("b", "c")?;
        assert!(net.wait("c", "a").is_err());
        drop(ab);
        let _ca = net.wait("c", "a")?;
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
