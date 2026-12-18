//! Operator-only protocol. A tool can request a path but cannot supply a decision.
use super::*;
const EXPIRED: &str = "Directory request expired or Host changed";
const DECLINED: &str = "Directory access cancelled. Do not retry or request another path without new user instructions.";
impl State {
    pub(in crate::engine) fn directory_probe(&self, target: DirectoryTarget) -> Result<Reply> {
        let (path, create, registered) = match target {
            DirectoryTarget::Path { path, create } => (path, create, false),
            DirectoryTarget::Workspace(query) => (
                self.workspaces.resolve(&self.store.all()?, &query)?,
                false,
                true,
            ),
            DirectoryTarget::Session(id) => (self.developer(&id)?.path, false, true),
        };
        // Existing manually registered workspaces keep their original permission model.
        if registered && !self.workspaces.guarded(&path) {
            return Ok(Reply::default());
        }
        let grant = Scope::probe(&self.config, &path, create)?;
        Ok(Reply {
            id: self.directory_revision.clone(),
            text: grant.unwrap_or_default(),
            ..Default::default()
        })
    }
    pub(in crate::engine) fn directory_update(
        &mut self,
        revision: &str,
        change: DirectoryChange,
    ) -> Result<()> {
        ensure!(revision == self.directory_revision, EXPIRED);
        workspaces::directories::update(&mut self.config, change)?;
        self.directory_revision = uuid::Uuid::new_v4().to_string();
        self.config_epoch += 1;
        self.rev += 1;
        Ok(())
    }
    fn check_destination(&self, host: &Host, token: &str) -> Result<()> {
        self.sender(token)?;
        ensure!(
            endpoint(&self.destination(&host.name)?) == endpoint(host),
            EXPIRED
        );
        Ok(())
    }
}
impl Engine {
    pub(super) async fn authorize_directory(
        &self,
        host: &Host,
        packet: &Coordination,
        token: &str,
        mut client: Option<&mut transport::Client>,
    ) -> Result<()> {
        let args = &packet.args;
        let source = &packet.source;
        let target = match packet.name.as_str() {
            "browse_directories" | "search_directories" | "add_workspace" => {
                let Some(path) = args["path"].as_str() else {
                    return Ok(());
                };
                DirectoryTarget::Path {
                    path: path.into(),
                    create: packet.name == "add_workspace" && args["create_if_missing"] == true,
                }
            }
            "start_session" | "start_routed_v1" => {
                DirectoryTarget::Workspace(str_arg(args, "workspace")?.into())
            }
            "send_message" => DirectoryTarget::Session(str_arg(args, "session")?.into()),
            _ => return Ok(()),
        };
        let probe = if let Some(c) = client.as_mut() {
            c.call(Request::DirectoryProbe { target }).await?
        } else {
            self.lock().directory_probe(target)?
        };
        if probe.text.is_empty() {
            return Ok(());
        }
        let path = probe.text;
        let target = if packet.name == "add_workspace" {
            args["path"].as_str().unwrap_or(&path)
        } else {
            &path
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        let nonce = uuid::Uuid::new_v4().to_string();
        {
            let mut st = self.lock();
            st.check_destination(host, token)?;
            let run = st.runs.get_mut(source).context(EXPIRED)?;
            ensure!(!run.declined.contains(&host.name), DECLINED);
            ensure!(
                run.directory_answer.is_none(),
                "Another directory request is pending"
            );
            run.live.directory_prompt = Some(DirectoryPrompt {
                host: host.name.clone(),
                path: path.clone(),
                target: target.into(),
                nonce: nonce.clone(),
            });
            run.directory_answer = Some(tx);
            st.rev += 1;
        }
        let choice = timeout(std::time::Duration::from_secs(600), rx).await;
        {
            let mut st = self.lock();
            st.check_destination(host, token)?;
            let run = st.runs.get_mut(source).context(EXPIRED)?;
            if run
                .live
                .directory_prompt
                .as_ref()
                .is_some_and(|p| p.nonce == nonce)
            {
                run.live.directory_prompt = None;
                run.directory_answer = None;
            }
            if !matches!(
                choice,
                Ok(Ok(DirectoryChoice::Allow | DirectoryChoice::AllowDefault))
            ) {
                run.declined.insert(host.name.clone());
                st.rev += 1;
                anyhow::bail!(DECLINED)
            }
        }
        let change = DirectoryChange::Grant {
            path,
            preferred: matches!(choice, Ok(Ok(DirectoryChoice::AllowDefault))),
        };
        if let Some(c) = client {
            self.lock().check_destination(host, token)?;
            c.call(Request::DirectoryUpdate {
                revision: probe.id,
                change,
            })
            .await?;
        } else {
            let mut st = self.lock();
            st.check_destination(host, token)?;
            st.directory_update(&probe.id, change)?;
        }
        Ok(())
    }
}
