//! References are useful only on the active path of their destination. Local
//! delegations resolve through the issuing task, never a path in the receiver.
use super::*;
use attachments::Attachment;
use std::sync::Weak;
use transport::attachment::Inbox;

#[derive(Default)]
pub(super) struct Offers(HashMap<String, Weak<Inbox>>);

pub(super) fn local_ref(mid: &str, original: &Attachment) -> Attachment {
    use ring::digest::{SHA256, digest};
    let mut a = original.clone();
    a.source = format!("delegated:{mid}");
    let hash = digest(&SHA256, json!([mid, original]).to_string().as_bytes());
    a.id = uuid::Uuid::from_slice(&hash.as_ref()[..16])
        .unwrap()
        .simple()
        .to_string();
    a.path.clear();
    a.identity.clear();
    a.targets.clear();
    a
}
impl State {
    pub(super) fn check_source(&self, owner: &str, mid: &str, target: &str) -> Result<&Task> {
        let t = self
            .store
            .task(owner, mid)
            .context("Attachment delegation no longer available")?;
        let host = self
            .config
            .hosts
            .iter()
            .find(|h| h.name == t.host)
            .context("Attachment Host removed")?;
        ensure!(
            t.session == target && t.endpoint == delegation::endpoint(host),
            "Attachment endpoint or session changed"
        );
        let s = self.store.get(owner)?;
        ensure!(
            s.personal && s.branch == t.branch,
            "Attachment source branch changed"
        );
        Ok(t)
    }
    fn original(&self, target: &str, file: &Attachment) -> Result<Attachment> {
        let mid = file
            .source
            .strip_prefix("delegated:")
            .context("Unknown attachment source")?;
        let t = self
            .store
            .tasks()
            .find(|t| t.id == mid)
            .context("Attachment delegation no longer available")?;
        self.check_source(&t.source, mid, target)?;
        let allowed = self.store.attachments(&t.source)?;
        for a in &allowed {
            if a.source != "local" {
                continue;
            }
            let mut original = a.clone();
            original.targets.clear();
            if local_ref(mid, &original) == *file {
                let selected = attachments::subset(&allowed, &json!([a.id]), &t.host, target)?;
                return Ok(selected.into_iter().next().unwrap());
            }
        }
        anyhow::bail!("Attachment unavailable on source branch")
    }
}
impl Engine {
    pub(crate) async fn accept_offer(
        &self,
        request: Request,
        files: Vec<Attachment>,
        inbox: &Arc<Inbox>,
    ) -> Result<Reply> {
        {
            let mut st = self.lock();
            let map = &mut st.network.offers.0;
            map.retain(|_, w| w.strong_count() != 0);
            ensure!(
                map.len() + files.len() <= 4096 && files.iter().all(|a| !map.contains_key(&a.id)),
                "Too many or duplicate attachment references"
            );
            for a in &files {
                map.insert(a.id.clone(), Arc::downgrade(inbox));
            }
        }
        if let Request::Coordinate { request } = request {
            let _guard = self
                .admission
                .try_read()
                .context("Host switching; request not sent")?;
            return self.local_coordination(request, None, files).await;
        }
        self.handle_files(request, files).await
    }
    pub(super) async fn attachment_read(
        &self,
        target: &str,
        name: &str,
        mut args: Value,
    ) -> Result<String> {
        let q = attachments::Query::parse(name, args.clone())?;
        let file = {
            let st = self.lock();
            let allowed = st.store.attachments(target)?;
            let mut matches = allowed.into_iter().filter(|a| a.id == q.id);
            let a = matches
                .next()
                .context("Attachment unavailable on this branch")?;
            ensure!(matches.all(|b| b == a), "Ambiguous attachment ID");
            a
        };
        match file.source.as_str() {
            "local" => attachments::execute(&[file], name, args).await,
            "remote" => {
                let inbox = self
                    .lock()
                    .network
                    .offers
                    .0
                    .get(&file.id)
                    .and_then(Weak::upgrade)
                    .context(
                        "Attachment source offline, expired or disconnected; select it again",
                    )?;
                inbox.read(target, &file, name, args).await
            }
            _ => {
                let original = self.lock().original(target, &file)?;
                args["id"] = json!(original.id);
                let text = attachments::execute(&[original], name, args).await?;
                self.lock().original(target, &file)?;
                Ok(text)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delegation_has_no_model_defined_origin_or_implicit_scope() {
        for name in ["start_session", "send_message"] {
            let args = json!({"message":"m","attachments":["id"]});
            assert!(check_peer_arguments(name, &args).is_ok());
            for field in [
                "identity", "source", "targets", "path", "from", "token", "task",
            ] {
                let mut forged = args.clone();
                forged[field] = json!("spoof");
                assert!(check_peer_arguments(name, &forged).is_err());
            }
            assert!(
                check_peer_arguments(name, &json!({"message":"m","attachments":[{"id":"id"}]}))
                    .is_err()
            );
            assert!(check_peer_arguments(name, &json!({"attachments":["id"]})).is_err());
        }
    }
    #[test]
    fn local_refs_are_bound_to_task_and_file_and_not_transferable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("example.txt");
        fs::write(&path, "sample")?;
        let mut original = attachments::select(&path)?;
        original.targets = vec!["local/session".into()];
        let ids = json!([original.id]);
        let allowed = [original];
        for (host, target) in [("local", "other"), ("remote", "session")] {
            assert!(attachments::subset(&allowed, &ids, host, target).is_err());
        }
        let mut selected = attachments::subset(&allowed, &ids, "local", "session")?.remove(0);
        let file = local_ref("first", &selected);
        assert_ne!(file.id, selected.id);
        assert!(file.path.is_empty() && file.identity.is_empty() && file.targets.is_empty());
        assert_ne!(file, local_ref("next", &selected));
        selected.identity.push('0');
        assert_ne!(file, local_ref("first", &selected));
        let ids = json!([file.id]);
        assert!(attachments::subset(&[file], &ids, "local", "session").is_err());
        Ok(())
    }
}
