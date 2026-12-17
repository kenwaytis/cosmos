//! One offer, then only reverse reads, on a dedicated outbound SSH stream.
//! No resume token: a new connection (even to the same daemon) cannot poll an
//! old offer. Neither the grant file nor the model-facing protocol is involved.
use super::*;
use attachments::{Attachment, Query};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

const OFFLINE: &str = "Attachment source offline or disconnected; select the file again";
const TTL: Duration = Duration::from_secs(3600);
pub(super) fn instance() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| format!("attachment-v1:{}", uuid::Uuid::new_v4()))
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "attachment_v1", deny_unknown_fields)]
enum Frame {
    Offer {
        request: Box<Request>,
        files: Vec<Attachment>,
    },
    Poll {
        answer: Option<(String, Result<String, String>)>,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    target: String,
    name: String,
    args: Value,
}
struct Job {
    read: Read,
    tx: oneshot::Sender<Result<String, String>>,
}
pub(crate) struct Inbox {
    target: String,
    files: Vec<Attachment>,
    tx: mpsc::Sender<Job>,
}
impl Inbox {
    pub(crate) async fn read(
        &self,
        target: &str,
        file: &Attachment,
        name: &str,
        args: Value,
    ) -> Result<String> {
        ensure!(
            self.target == target && self.files.contains(file),
            "Attachment outside this session"
        );
        let (tx, rx) = oneshot::channel();
        let read = Read {
            target: target.into(),
            name: name.into(),
            args,
        };
        self.tx.try_send(Job { read, tx }).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => anyhow::anyhow!("Attachment source busy; retry"),
            _ => anyhow::anyhow!(OFFLINE),
        })?;
        timeout(Duration::from_secs(25), rx)
            .await
            .context(OFFLINE)?
            .context(OFFLINE)?
            .map_err(anyhow::Error::msg)
    }
}
struct Poller {
    inbox: std::sync::Arc<Inbox>,
    rx: mpsc::Receiver<Job>,
    pending: Option<(String, Job)>,
}
impl Poller {
    fn new(target: String, files: Vec<Attachment>) -> Self {
        let (tx, rx) = mpsc::channel(4);
        Self {
            inbox: std::sync::Arc::new(Inbox { target, files, tx }),
            rx,
            pending: None,
        }
    }
    async fn poll(&mut self, answer: Option<(String, Result<String, String>)>) -> Result<Reply> {
        match (self.pending.take(), answer) {
            (Some((id, job)), Some((key, result))) if id == key => {
                ensure!(
                    match &result {
                        Ok(s) => s.len() <= 48000,
                        Err(s) => s.len() <= 2048,
                    },
                    "Excessive attachment reply"
                );
                let _ = job.tx.send(result);
            }
            (None, None) => (),
            _ => anyhow::bail!("Unexpected attachment reply"),
        }
        while let Ok(Some(job)) = timeout(Duration::from_secs(4), self.rx.recv()).await {
            if job.tx.is_closed() {
                continue;
            }
            let id = uuid::Uuid::new_v4().to_string();
            let text = serde_json::to_string(&job.read)?;
            self.pending = Some((id.clone(), job));
            return Ok(Reply {
                id,
                text,
                ..Default::default()
            });
        }
        Ok(Reply::default())
    }
}
fn destination(request: &Request) -> Result<String> {
    let id = match request {
        Request::Start { id, mode, .. } | Request::Submit { id, mode, .. }
            if matches!(mode.as_str(), "follow" | "steer") =>
        {
            id
        }
        Request::Coordinate { request }
            if !request.args["message"]
                .as_str()
                .unwrap_or_default()
                .is_empty() =>
        {
            match request.name.as_str() {
                "start_session" | "start_routed_v1" => &request.message_id,
                "send_message" => request.args["session"].as_str().context("Missing target")?,
                _ => anyhow::bail!("Invalid attachment operation"),
            }
        }
        _ => anyhow::bail!("Remote attachments require a project chat message"),
    };
    ensure!(crate::valid_name(id), "Invalid target");
    Ok(id.to_owned())
}

/// The socket itself owns the mailbox; an ordinary request cannot redeem it.
#[derive(Default)]
pub(super) struct Channel(Option<Poller>);
impl Channel {
    pub(super) fn active(&self) -> bool {
        self.0.is_some()
    }
    pub(super) async fn receive(&mut self, engine: &Engine, line: &str) -> Result<Reply> {
        let Ok((VERSION, frame)) = serde_json::from_str::<(u32, Frame)>(line) else {
            anyhow::bail!("Protocol mismatch. Update cosmos on both hosts.")
        };
        match frame {
            Frame::Offer { request, files } if self.0.is_none() => {
                let target = destination(&request)?;
                ensure!(
                    !files.is_empty()
                        && files.len() <= 64
                        && serde_json::to_vec(&files)?.len() <= 65536,
                    "Invalid attachment offer"
                );
                let mut seen = std::collections::HashSet::new();
                for a in &files {
                    ensure!(
                        a.source == "remote"
                            && a.path.is_empty()
                            && a.identity.is_empty()
                            && a.targets.is_empty()
                            && uuid::Uuid::parse_str(&a.id).is_ok()
                            && seen.insert(&a.id)
                            && !a.name.contains(['/', '\\']),
                        "Invalid remote reference"
                    );
                }
                let poller = Poller::new(target, files.clone());
                let reply = engine.accept_offer(*request, files, &poller.inbox).await?;
                self.0 = Some(poller);
                Ok(reply)
            }
            Frame::Poll { answer } => self.0.as_mut().context(OFFLINE)?.poll(answer).await,
            _ => anyhow::bail!("Attachment channel already in use"),
        }
    }
}

type SourceCheck = dyn Fn(&Attachment) -> Result<()> + Send + Sync;

/// Source-only state. The original IDs and paths never enter a transport frame.
struct Source {
    target: String,
    files: Vec<(String, Attachment)>,
    check: Box<SourceCheck>,
}
impl Source {
    fn offer(
        target: String,
        files: Vec<Attachment>,
        check: impl Fn(&Attachment) -> Result<()> + Send + Sync + 'static,
    ) -> (Self, Vec<Attachment>) {
        let mut public = Vec::new();
        let files = files
            .into_iter()
            .map(|a| {
                let mut reference = a.clone();
                reference.id = uuid::Uuid::new_v4().simple().to_string();
                reference.path.clear();
                reference.identity.clear();
                reference.targets.clear();
                reference.source = "remote".into();
                let key = reference.id.clone();
                public.push(reference);
                (key, a)
            })
            .collect();
        (
            Self {
                target,
                files,
                check: Box::new(check),
            },
            public,
        )
    }
    async fn answer(&self, read: Read) -> Result<String> {
        ensure!(read.target == self.target, "Attachment target changed");
        let q = Query::parse(&read.name, read.args.clone())?;
        let (_, a) = self
            .files
            .iter()
            .find(|(id, _)| *id == q.id)
            .context("Unknown attachment reference")?;
        (self.check)(a)?;
        let mut args = read.args;
        args["id"] = json!(a.id);
        let text = attachments::execute(std::slice::from_ref(a), &read.name, args).await?;
        (self.check)(a)?;
        Ok(text)
    }
    async fn serve(self, mut client: Client) -> Result<()> {
        let mut answer = None;
        loop {
            let r = timeout(
                Duration::from_secs(20),
                client.exchange(
                    VERSION,
                    Frame::Poll {
                        answer: answer.take(),
                    },
                ),
            )
            .await??;
            if !r.id.is_empty() {
                let read = serde_json::from_str(&r.text)?;
                let result = self
                    .answer(read)
                    .await
                    .map_err(|e| clip(&e.to_string(), 480));
                answer = Some((r.id, result));
            }
        }
    }
}
impl Client {
    pub(crate) async fn offer(
        mut self,
        request: Request,
        files: Vec<Attachment>,
        lifetime: CancellationToken,
        check: impl Fn(&Attachment) -> Result<()> + Send + Sync + 'static,
    ) -> Result<Reply> {
        if self.attachment_instance.is_none() {
            return Err(Rejected("Remote attachments require a newer Host".into()).into());
        }
        static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
        let permit = SLOTS
            .try_acquire()
            .map_err(|_| Rejected("Too many active attachment relays; retry later".into()))?;
        let target = destination(&request)?;
        let (source, files) = Source::offer(target, files, check);
        let reply = self
            .exchange(
                VERSION,
                Frame::Offer {
                    request: Box::new(request),
                    files,
                },
            )
            .await?;
        tokio::spawn(async move {
            let _permit = permit;
            tokio::select! {biased;
                _=lifetime.cancelled()=>{},
                _=timeout(TTL,source.serve(self))=>{},
            }
        });
        Ok(reply)
    }
    pub(super) async fn direct(
        &mut self,
        request: Request,
        files: Vec<Attachment>,
    ) -> Result<Reply> {
        let instance = self
            .attachment_instance
            .clone()
            .ok_or_else(|| Rejected("Remote attachments require a newer Host".into()))?;
        let host = self
            .attachment_host
            .clone()
            .context("Missing SSH endpoint")?;
        ensure!(
            matches!(
                request,
                Request::Start {
                    personal: false,
                    ..
                } | Request::Submit { .. }
            ),
            "Remote attachments require a project chat message"
        );
        let files = tokio::task::spawn_blocking(move || attachments::validate(files))
            .await?
            .map_err(|e| Rejected(e.to_string()))?;
        let mut stream = Client::open(&host, &|_| {}, "relay").await?;
        let hello = stream.call_protocol(VERSION, Request::sync("")).await?;
        ensure!(
            hello.capabilities.contains(&instance),
            "SSH Host changed or restarted; reconnect and select files again"
        );
        stream.attachment_instance = Some(instance);
        stream
            .offer(request, files, self.attachment_cancel.clone(), |_| Ok(()))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn read(id: &str) -> Read {
        Read {
            target: "dest".into(),
            name: "read_attachment".into(),
            args: json!({"id":id,"limit":1}),
        }
    }

    #[tokio::test]
    async fn offer_has_no_source_paths_and_reads_only_the_selected_window() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("example.txt");
        fs::write(&path, "first-private\nsecond-private\n")?;
        let mut original = attachments::select(&path)?;
        original.targets.push("test-host".into());
        let (source, files) = Source::offer("dest".into(), vec![original.clone()], |_| Ok(()));
        let file = &files[0];
        assert!(file.targets.is_empty() && file.path.is_empty() && file.identity.is_empty());
        let wire = serde_json::to_string(&files)?;
        assert!(
            !wire.contains("private")
                && !wire.contains(&original.id)
                && !wire.contains("test-host")
        );
        assert!(attachments::subset(&files, &json!([file.id]), "local", "another").is_err());
        assert!(source.answer(read(&original.id)).await.is_err());
        let mut forged = read(&file.id);
        forged.target = "other".into();
        assert!(source.answer(forged).await.is_err());
        let mut forged = read(&file.id);
        forged.args["path"] = json!(path);
        assert!(source.answer(forged).await.is_err());
        let mut forged = read(&file.id);
        forged.name = "shell".into();
        assert!(source.answer(forged).await.is_err());
        let result = source.answer(read(&file.id)).await?;
        assert!(result.contains("first-private") && !result.contains("second-private"));
        let mut search = read(&file.id);
        search.name = "search_attachment".into();
        search.args["query"] = json!("second");
        let result = source.answer(search).await?;
        assert!(result.contains("second-private") && !result.contains("first-private"));
        fs::write(&path, "changed")?;
        assert!(source.answer(read(&file.id)).await.is_err());
        fs::remove_file(&path)?;
        assert!(source.answer(read(&file.id)).await.is_err());
        Ok(())
    }
    #[tokio::test]
    async fn changed_owner_after_read_withholds_result() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        fs::write(&path, "secret")?;
        let calls = AtomicUsize::new(0);
        let (source, files) = Source::offer(
            "dest".into(),
            vec![attachments::select(&path)?],
            move |_| {
                ensure!(calls.fetch_add(1, Ordering::SeqCst) == 0, "Branch changed");
                Ok(())
            },
        );
        assert_eq!(
            source
                .answer(read(&files[0].id))
                .await
                .unwrap_err()
                .to_string(),
            "Branch changed"
        );
        Ok(())
    }
    #[tokio::test]
    async fn mailbox_rejects_wrong_session_and_replay_and_dies_with_stream() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        fs::write(&path, "content")?;
        let (_, files) =
            Source::offer("dest".into(), vec![attachments::select(&path)?], |_| Ok(()));
        let mut poller = Poller::new("dest".into(), files.clone());
        let inbox = poller.inbox.clone();
        let file = &files[0];
        let request = |target| inbox.read(target, file, "read_attachment", read(&file.id).args);
        assert!(request("other").await.is_err());
        let first = request("dest");
        tokio::pin!(first);
        let r = tokio::select! {biased;_= &mut first=>panic!(),r=poller.poll(None)=>r?};
        let mut new = Poller::new("dest".into(), files.clone());
        assert!(
            new.poll(Some((r.id.clone(), Ok("replay".into()))))
                .await
                .is_err()
        );
        tokio::select! {biased;_=poller.poll(Some((r.id,Ok("valid".into()))))=>panic!(),v=&mut first=>assert_eq!(v?,"valid")};
        drop(poller);
        assert!(
            request("dest")
                .await
                .unwrap_err()
                .to_string()
                .contains("offline")
        );
        Ok(())
    }
    #[tokio::test]
    async fn dedicated_temporary_disconnect_cancels_and_wins_ready_race() -> Result<()> {
        let (client, server) = tokio::io::duplex(64);
        let mut lines = BufReader::new(server).lines();
        let (tx, rx) = oneshot::channel::<()>();
        {
            let work = while_connected(&mut lines, rx);
            tokio::pin!(work);
            tokio::select! {biased;_=&mut work=>panic!(),_=tokio::task::yield_now()=>{}}
            drop(client);
            assert!(work.await.is_none());
        }
        assert!(tx.send(()).is_err());
        assert_eq!(while_connected(&mut lines, async { 42 }).await, None);
        let temp = Request::Temporary {
            route: "route".into(),
            nonce: String::new(),
            messages: vec!["turn".into()],
        };
        let wrapped = |r| Request::Attached {
            request: Box::new(r),
            attachments: vec![],
        };
        assert!(ephemeral(&temp) && ephemeral(&wrapped(temp)));
        let submit = Request::Submit {
            id: "id".into(),
            branch: None,
            text: "message".into(),
            mode: "follow".into(),
            images: vec![],
        };
        assert!(!ephemeral(&submit) && !ephemeral(&wrapped(submit)));
        Ok(())
    }
}
