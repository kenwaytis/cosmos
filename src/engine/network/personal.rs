//! An operator already trusts IPC and configured SSH accounts. Home gets a
//! narrowly shaped, one-hop view of them. A developer turn never inherits it.
use super::*;
use crate::workspaces::directories::Scope;
use attachments::Attachment;
use base64::Engine as _;
use tokio::time::timeout;
mod access;
mod follow;

use crate::delegation::endpoint;
fn task_id(source: &str, key: &str) -> String {
    let digest = context::fingerprint(&json!(["personal", source, key]).to_string());
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(digest)
        .unwrap();
    uuid::Uuid::from_slice(&bytes[..16])
        .unwrap()
        .simple()
        .to_string()
}
fn title(args: &Value, default: &str) -> String {
    clip(
        args["title"]
            .as_str()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(default)
            .lines()
            .next()
            .unwrap_or_default(),
        100,
    )
}
fn summary(t: &Task) -> Value {
    let mut v = json!({"task":t.id,"host":t.host,"session":t.session,"state":t.state,"wake":t.wake,"title":t.title});
    if !t.group.is_empty() {
        v["group"] = json!(t.group);
    }
    if t.finished() {
        v["node"] = json!(t.node);
        v["result"] = json!(t.result);
        if t.base.is_some() || t.delivery.is_some() {
            v["base"] = json!(t.base);
            v["delivery"] = json!(t.delivery);
        }
    }
    v
}
impl State {
    fn destination(&self, name: &str) -> Result<Host> {
        self.config
            .hosts
            .iter()
            .find(|h| h.name == name)
            .cloned()
            .context("Unknown host")
    }
    fn developer(&self, id: &str) -> Result<Session> {
        let s = self.store.get(id)?;
        ensure!(!s.personal, "Personal session is private");
        Ok(s)
    }
    fn receipt(&self, id: &str, key: &str) -> Result<Task> {
        let s = self.developer(id)?;
        let mut t = self.store.receipt(id, key).context("No such delivery")?;
        t.path = s.path;
        t.session = s.id;
        if !t.finished() && self.runs.get(id).is_some_and(|r| r.waiting.is_some()) {
            t.state = "waiting".into();
        }
        Ok(t)
    }
}
impl Engine {
    /// This entry point is only available on the operator protocol. A model
    /// cannot submit a nested request or choose its own sender via Peer.
    pub(in crate::engine) async fn coordinate(&self, request: Coordination) -> Result<Reply> {
        self.local_coordination(request, None, vec![]).await
    }
    pub(super) async fn local_coordination(
        &self,
        request: Coordination,
        token: Option<&str>,
        files: Vec<Attachment>,
    ) -> Result<Reply> {
        let Coordination {
            name,
            args,
            source,
            agent,
            message_id: mid,
        } = request;
        match name.as_str() {
            "browse_directories" | "search_directories" | "add_workspace" => {
                let (config, epoch, paths) = {
                    let st = self.lock();
                    if let Some(token) = token {
                        st.sender(token)?;
                    }
                    (
                        st.config.clone(),
                        st.config_epoch,
                        st.workspaces.paths(&st.store.all()?),
                    )
                };
                if name != "add_workspace" {
                    return Ok(reply(
                        tokio::task::spawn_blocking(move || {
                            Scope::new(&config).list(name == "search_directories", args, paths)
                        })
                        .await??,
                    ));
                }
                let path = str_arg(&args, "path")?.to_owned();
                let create = match args.get("create_if_missing") {
                    None => false,
                    Some(v) => v.as_bool().context("Expected boolean create_if_missing")?,
                };
                let (workspace, created) =
                    tokio::task::spawn_blocking(move || Scope::new(&config).project(&path, create))
                        .await??;
                let mut st = self.lock();
                if let Some(token) = token {
                    st.sender(token)?;
                }
                ensure!(
                    epoch == st.config_epoch,
                    "Host configuration changed; retry"
                );
                let added = !st.workspaces.paths(&st.store.all()?).contains(&workspace)
                    && st.workspaces.register(&workspace, true)?;
                if added {
                    st.rev += 1;
                }
                return Ok(reply(
                    json!({"workspace":workspace,"created":created,"added":added}),
                ));
            }
            "discover" | "list_sessions" => {
                let window = workspaces::window(&args)?;
                let (registry, sessions, agents, activity, config) = {
                    let st = self.lock();
                    let mut sessions = st.store.all()?;
                    for s in &mut sessions {
                        if let Some(run) = st.runs.get(&s.id) {
                            s.activity = run.live.action.clone();
                            if let Some(model) = &run.steering_route {
                                s.model.clone_from(model);
                            }
                        }
                    }
                    (
                        st.workspaces.clone(),
                        sessions,
                        st.registry.catalog(&self.providers, &st.config).2,
                        st.store.activity(window),
                        st.config.clone(),
                    )
                };
                return Ok(reply(
                    tokio::task::spawn_blocking(move || {
                        let scope = Scope::new(&config);
                        let mut result = workspaces::query(
                            &registry, &sessions, &agents, &name, &args, &activity, &scope,
                        )?;
                        if name == "discover" {
                            result["directories"] = scope.locations();
                        }
                        Ok::<_, anyhow::Error>(result)
                    })
                    .await??,
                ));
            }
            "read_session" => {
                let id = str_arg(&args, "session")?;
                let after = args["after"].as_i64().unwrap_or_default();
                let limit = args["limit"].as_u64().unwrap_or(12).clamp(1, 50) as usize;
                let (s, plan) = {
                    let st = self.lock();
                    let s = st.developer(id)?;
                    let plan = st.store.public_page(
                        id,
                        after,
                        limit,
                        args["tail"] == true,
                        workspaces::window(&args)?,
                    )?;
                    (s, plan)
                };
                let entries = tokio::task::spawn_blocking(move || -> Result<Vec<_>> {
                    Ok(plan
                        .load(|_| {})?
                        .iter()
                        .filter(|e| visible(e))
                        .map(public)
                        .collect())
                })
                .await??;
                return Ok(reply(
                    json!({"session":id,"head":s.head,"branch":s.branch,"state":s.state,"entries":entries}),
                ));
            }
            "status" => {
                let st = self.lock();
                let keys: Vec<(String, String)> = serde_json::from_value(args)?;
                let rows: Vec<_> = keys
                    .iter()
                    .map(|(session, key)| st.receipt(session, key).ok())
                    .collect();
                return Ok(reply(json!(rows)));
            }
            "start_session" | "start_routed_v1" | "send_message" => {}
            _ => anyhow::bail!("Unknown operation"),
        }
        let start = name != "send_message";
        ensure!(
            name == "start_routed_v1"
                || !start
                || (args.get("effort").is_none() && args.get("binding").is_none()),
            "Routed start required"
        );
        let id = if start {
            mid.clone()
        } else {
            str_arg(&args, "session")?.to_owned()
        };
        let message = args["message"].as_str().unwrap_or_default();
        ensure!(
            !mid.is_empty() && !source.is_empty() && id != source && message.len() <= 64000,
            "Invalid delegation"
        );
        let (path, branch) = {
            let st = self.lock();
            if start {
                (
                    st.workspaces
                        .resolve(&st.store.all()?, str_arg(&args, "workspace")?)?,
                    0,
                )
            } else {
                let target = st.developer(&id)?;
                (target.path, target.branch)
            }
        };
        let (config, guarded, epoch) = {
            let st = self.lock();
            (
                st.config.clone(),
                st.workspaces.guarded(&path),
                st.config_epoch,
            )
        };
        let project = path.clone();
        let (init, base) = tokio::task::spawn_blocking(move || -> Result<_> {
            if guarded {
                Scope::new(&config).project(&project, false)?;
            }
            let init = if start {
                let dir = project_path(&project)?;
                ensure!(
                    dir.canonicalize()?
                        != PathBuf::from(personal_path()?)
                            .canonicalize()
                            .unwrap_or_else(|_| home().join("personal")),
                    "Select a development workspace"
                );
                Some(context::Initialization::new(&project, &config.instructions))
            } else {
                None
            };
            Ok((init, workspaces::git(&project)))
        })
        .await??;
        let mut st = self.lock();
        ensure!(
            !guarded || epoch == st.config_epoch,
            "Host configuration changed; retry"
        );
        if let Some(token) = token {
            st.sender(token)?;
        }
        ensure!(!self.shutdown.is_cancelled(), "Host stopping");
        let envelope=json!({"personal":true,"from":source,"agent":agent,"message_id":mid,"chain":[source],"message":message,"base":base}).to_string();
        if let Some(init) = init {
            let (catalog, _, agents) = st.registry.catalog(&self.providers, &st.config);
            let _gate = self
                .route_gate
                .try_read()
                .context("Model catalog changing; try again")?;
            let choice = st.start_choice(&args, &agents, &catalog)?;
            let binding = (name == "start_routed_v1").then(|| Box::new(choice.clone()));
            let route = choice.model;
            let mut signature = json!(["personal", source, path, message, route]);
            if name == "start_routed_v1" {
                signature = json!([signature, choice.route, choice.effort]);
            }
            if !files.is_empty() {
                signature = json!([signature, files]);
            }
            let hash = context::fingerprint(&signature.to_string());
            let mut params = std::collections::BTreeMap::new();
            if choice.effort.is_some() {
                params.insert(choice.route, (choice.effort, None));
            }
            if !st.store.published(&id, &hash)? {
                st.network.admit_creation(&source)?;
                let s = Session {
                    id: id.clone(),
                    path,
                    title: title(&args, message),
                    model: route,
                    state: "idle".into(),
                    updated: now(),
                    ..Session::default()
                };
                st.store.start(
                    s,
                    init,
                    params,
                    hash,
                    Pending {
                        attachments: files,
                        delegation: binding,
                        id: 1,
                        text: envelope,
                        mode: "peer".into(),
                        ..Pending::default()
                    },
                    vec![],
                )?;
                self.spawn_worker(&mut st, &id);
            }
        } else {
            let s = st.developer(&id)?;
            ensure!(
                s.path == path && s.branch == branch,
                "Workspace or branch changed; review before sending"
            );
            if message.is_empty() {
                st.store.observe(&id, &mid, base)?;
            } else if !st.store.received(&id, &mid, message)? {
                let mode = if args["mode"] != "follow" && st.can_steer(&id)? {
                    "peer_steer"
                } else {
                    "peer"
                };
                st.store
                    .enqueue_attached(&id, envelope, mode.into(), vec![], None, files)?;
                st.wake(&id);
                if !st.runs.contains_key(&id) {
                    self.spawn_worker(&mut st, &id);
                }
            }
        }
        st.rev += 1;
        Ok(reply(json!(st.receipt(&id, &mid)?)))
    }
    async fn route(
        &self,
        host: &Host,
        packet: Coordination,
        token: Option<&str>,
        files: Vec<Attachment>,
    ) -> Result<Reply> {
        if host.ssh.is_empty() {
            if let Some(token) = token {
                self.authorize_directory(host, &packet, token, None).await?;
            }
            let refs = files
                .iter()
                .map(|a| attachment::local_ref(&packet.message_id, a))
                .collect();
            return self.local_coordination(packet, token, refs).await;
        }
        let mut client = transport::Client::connect(host).await?;
        {
            let st = self.lock();
            if let Some(token) = token {
                st.sender(token)?;
            }
            ensure!(
                endpoint(&st.destination(&host.name)?) == endpoint(host),
                "Host changed"
            );
        }
        if client.directories
            && let Some(token) = token
        {
            self.authorize_directory(host, &packet, token, Some(&mut client))
                .await?;
        }
        if files.is_empty() {
            return client.call(Request::Coordinate { request: packet }).await;
        }
        let engine = self.clone();
        let owner = packet.source.clone();
        let mid = packet.message_id.clone();
        let target = if packet.name == "send_message" {
            str_arg(&packet.args, "session")?.to_owned()
        } else {
            mid.clone()
        };
        client
            .offer(
                Request::Coordinate { request: packet },
                files,
                self.shutdown.clone(),
                move |a| {
                    ensure!(!engine.shutdown.is_cancelled(), "Source Host stopping");
                    let st = engine.lock();
                    let t = st.check_source(&owner, &mid, &target)?;
                    let selected = attachments::subset(
                        &st.store.attachments(&owner)?,
                        &json!([a.id]),
                        &t.host,
                        &target,
                    )?;
                    ensure!(selected.first() == Some(a), "Source attachment changed");
                    Ok(())
                },
            )
            .await
    }
}

impl Engine {
    pub(super) async fn personal(
        &self,
        token: &str,
        source: &str,
        agent: &str,
        name: &str,
        mut args: Value,
    ) -> Result<Reply> {
        // Purpose belongs to the local call record, never to the forwarded
        // delegation, its idempotency signature or another agent's input.
        args.as_object_mut()
            .context("Invalid parameters")?
            .remove("description");
        // Never route personal history through a host packet, even for local.
        if name == "search_personal_history" {
            ensure!(args.get("host").is_none(), "Local personal history only");
            let query = str_arg(&args, "query")?.to_owned();
            ensure!(query.chars().count() <= 512, "Query too long");
            let target = args
                .get("session")
                .map(|_| str_arg(&args, "session"))
                .transpose()?;
            let before = args
                .get("before")
                .map(|v| {
                    v.as_i64()
                        .filter(|n| *n >= 0 && target.is_some())
                        .context("before requires a session and a nonnegative node")
                })
                .transpose()?
                .unwrap_or(0);
            let (plans, branches) = {
                let st = self.lock();
                st.sender(token)?;
                let mut plans = vec![];
                let mut branches = vec![];
                for s in st
                    .store
                    .personal_sessions()
                    .filter(|s| target.is_none_or(|t| t == s.id))
                {
                    let plan = st.store.personal_messages(&s.id, before)?;
                    if !plan.is_empty() {
                        branches.push((s.id.clone(), s.branch, s.head));
                        plans.push((s.id.clone(), plan));
                    }
                }
                (plans, branches)
            };
            let result =
                tokio::task::spawn_blocking(move || history::lookup(plans, &query)).await??;
            {
                let st = self.lock();
                st.sender(token)?;
                for (id, branch, head) in branches {
                    st.store.check_personal_read(&id, branch, head)?;
                }
            }
            return Ok(reply(result));
        }
        let ids = args
            .as_object_mut()
            .unwrap()
            .remove("attachments")
            .unwrap_or_default();
        let mut packet = Coordination {
            name: name.into(),
            args: args.clone(),
            source: source.into(),
            agent: agent.into(),
            message_id: String::new(),
        };
        if name == "discover" && args["tasks"] == true {
            let st = self.lock();
            st.sender(token)?;
            let limit = args["limit"].as_u64().unwrap_or(12).clamp(1, 50) as usize;
            let offset = args["offset"].as_u64().unwrap_or_default() as usize;
            let mut list: Vec<_> = st
                .store
                .tasks()
                .filter(|t| {
                    args["host"].as_str().is_none_or(|h| t.host == h)
                        && args["active"].as_bool().is_none_or(|a| a != t.finished())
                })
                .collect();
            list.sort_by_key(|t| std::cmp::Reverse(t.started));
            let tasks: Vec<_> = list
                .iter()
                .skip(offset)
                .take(limit)
                .map(|t| {
                    let mut v = summary(t);
                    v["owner"] = json!(t.source);
                    v["path"] = json!(t.path);
                    v
                })
                .collect();
            return Ok(reply(
                json!({"self":source,"tasks":tasks,"total":list.len()}),
            ));
        }
        if name == "discover" && args.get("host").is_none() {
            let hosts = self.lock().config.hosts.clone();
            let results=futures_util::future::join_all(hosts.iter().map(|h|{
                let packet=packet.clone();
                async move {
                    let r=timeout(Duration::from_secs(12),self.route(h,packet,Some(token),vec![])).await;
                    match r {
                        Ok(Ok(r))=>{let mut v=serde_json::from_str::<Value>(&r.text).unwrap_or_default();v["host"]=json!(h.name);v["online"]=json!(true);v},
                        Ok(Err(e))=>json!({"host":h.name,"online":e.is::<transport::Rejected>(),"error":clip(&e.to_string(),240)}),
                        Err(_)=>json!({"host":h.name,"online":false,"error":"Timed out"}),
                    }
                }
            })).await;
            self.lock().sender(token)?;
            return Ok(reply(json!({"self":source,"hosts":results})));
        }
        if name == "send_message" && args.get("task").is_some() {
            ensure!(
                args.get("message").is_none() && args.get("wake").is_some(),
                "Use task + wake to change follow-up only"
            );
            let mut st = self.lock();
            let depth = st.sender(token)?.1.depth;
            let mut t = st
                .store
                .task(source, str_arg(&args, "task")?)
                .context("Not a task owned by this conversation")?
                .clone();
            ensure!(!t.notified, "Follow-up already delivered");
            ensure!(
                t.branch == st.store.get(source)?.branch,
                "Task belongs to another branch"
            );
            t.depth = t.depth.max(depth);
            st.configure_follow_up(&mut t, &args)?;
            st.store.save_task(t.clone())?;
            st.rev += 1;
            return Ok(reply(summary(&t)));
        }
        ensure!(
            args.get("host").is_none_or(Value::is_string),
            "Expected host name"
        );
        let host = self
            .lock()
            .destination(args["host"].as_str().unwrap_or("local"))?;
        if crate::peer::personal_tool(name) || matches!(name, "list_sessions" | "read_session") {
            if name == "read_session"
                && host.ssh.is_empty()
                && args["session"].as_str().is_none_or(|s| s == source)
            {
                let origin = {
                    let st = self.lock();
                    let (_, r) = st.sender(token)?;
                    Origin {
                        sender: source.into(),
                        agent: agent.into(),
                        chain: vec![],
                        token: Some(token.into()),
                        grant: None,
                        cancel: r.cancel.clone(),
                    }
                };
                return self.dispatch_peer(origin, name, args).await;
            }
            let result = self.route(&host, packet, Some(token), vec![]).await?;
            self.lock().sender(token)?;
            return Ok(result);
        }
        ensure!(
            matches!(name, "start_session" | "send_message"),
            "Unknown coordination tool"
        );
        let start = name == "start_session";
        if start && delegation::Policy::load(&home(), &host)?.apply(&mut args)? {
            packet.name = "start_routed_v1".into();
        }
        let key = str_arg(&args, "key")?;
        ensure!(key.len() <= 128, "Key too long");
        let id = task_id(source, key);
        let target = if start {
            id.clone()
        } else {
            str_arg(&args, "session")?.to_owned()
        };
        let message = if start || args.get("message").is_some() {
            str_arg(&args, "message")?
        } else {
            ""
        };
        ensure!(
            message.len() <= 64000
                && args["mode"]
                    .as_str()
                    .is_none_or(|m| matches!(m, "follow" | "steer")),
            "Invalid message or mode"
        );
        if start {
            str_arg(&args, "workspace")?;
            str_arg(&args, "agent")?;
        }
        let mut intent = json!([
            name,
            host.name,
            target,
            message,
            args["workspace"],
            args["agent"],
            args["model"],
            args["mode"]
        ]);
        if start && (packet.name != "start_session" || args.get("tier").is_some()) {
            intent = json!([intent, args["binding"], args["effort"], args["tier"]]);
        }
        let files = if ids.is_null() {
            vec![]
        } else {
            ensure!(
                !message.is_empty() && (host.name == "local") == host.ssh.is_empty(),
                "Invalid attachment destination"
            );
            let files = attachments::subset(
                &self.lock().store.attachments(source)?,
                &ids,
                &host.name,
                &target,
            )?;
            if files.is_empty() {
                vec![]
            } else {
                intent = json!([intent, files]);
                tokio::task::spawn_blocking(move || attachments::validate(files)).await??
            }
        };
        let signature = context::fingerprint(&intent.to_string());
        let wait = args["wait"].as_u64().unwrap_or_default().min(110);
        let mut send = true;
        {
            let mut st = self.lock();
            let depth = st.sender(token)?.1.depth;
            let s = st.store.get(source)?;
            if let Some(t) = st.store.task(source, &id) {
                ensure!(
                    signature == t.signature && t.endpoint == endpoint(&host),
                    "Key reused for different delegation"
                );
                send = matches!(t.state.as_str(), "unknown" | "offline");
            } else {
                let mut t = Task {
                    id: id.clone(),
                    source: source.into(),
                    source_node: s.worker.context("Missing input")?,
                    host: host.name.clone(),
                    endpoint: endpoint(&host),
                    path: args["workspace"].as_str().unwrap_or_default().into(),
                    session: target,
                    title: title(
                        &args,
                        if message.is_empty() {
                            args["session"].as_str().unwrap()
                        } else {
                            message
                        },
                    ),
                    tier: if start {
                        args["tier"].as_str().unwrap_or_default().into()
                    } else {
                        String::new()
                    },
                    state: "unknown".into(),
                    branch: s.branch,
                    started: now(),
                    depth,
                    signature,
                    ..Task::default()
                };
                st.configure_follow_up(&mut t, &args)?;
                // Persist intent BEFORE the first possible side effect. A lost
                // reply is reconciled by receipt, never by automatic re-send.
                st.store.save_task(t)?;
                st.rev += 1;
            }
        }
        if send {
            packet.message_id = id.clone();
            packet.args = args.take();
            match self.route(&host, packet, Some(token), files).await {
                Ok(r) => {
                    let result: Task = serde_json::from_str(&r.text)?;
                    self.lock().update_task(source, &id, Some(result), false)?;
                }
                Err(e) => {
                    if host.ssh.is_empty() || e.is::<transport::Rejected>() {
                        let failed = Task {
                            state: "failed".into(),
                            result: clip(&e.to_string(), 512),
                            ..Task::default()
                        };
                        self.lock().update_task(source, &id, Some(failed), false)?;
                    }
                    anyhow::bail!(
                        "Task {id}: {e}. Check discover(tasks=true); reuse key for uncertain delivery"
                    )
                }
            }
        }
        let end = Instant::now() + Duration::from_secs(wait);
        loop {
            {
                let st = self.lock();
                st.sender(token)?;
                let t = st
                    .store
                    .task(source, &id)
                    .context("Task no longer available")?;
                if t.finished() || Instant::now() >= end {
                    return Ok(reply(summary(t)));
                }
            }
            sleep(Duration::from_millis(200)).await;
        }
    }
}
