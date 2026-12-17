use super::*;
use cosmos_agent::{recollection::Route, transport::Client};
#[derive(Clone)]
pub(super) enum Action {
    Send,
    Attach,
    File(files::Action),
    Cycle,
    Cancel,
    End,
}
pub(super) struct Chat {
    pub input: Entity<TextareaState>,
    pub routes: Vec<Route>,
    pub index: Option<usize>,
    pub messages: Vec<String>,
    pub busy: bool,
    pub failure: String,
    pub files: Vec<Attachment>,
    pub errors: Vec<files::Failure>,
    pub scroll: ScrollHandle,
    scope: RequestScope,
}

// Each call owns a dedicated Client. A detached GPUI waiter must not keep its
// socket alive after Cancel, End, replacement or window destruction.
struct RequestScope {
    nonce: String,
    cancel: tokio_util::sync::CancellationToken,
}
impl RequestScope {
    fn new() -> Self {
        Self {
            nonce: uuid::Uuid::new_v4().to_string(),
            cancel: Default::default(),
        }
    }
    fn accepts(&self, nonce: &str) -> bool {
        self.nonce == nonce && !self.cancel.is_cancelled()
    }
    fn bind<T, F: Future<Output = T> + 'static>(
        &self,
        work: F,
    ) -> impl Future<Output = Option<T>> + use<T, F> {
        let cancel = self.cancel.clone();
        async move {
            tokio::select! {biased; _=cancel.cancelled()=>None, result=work=>Some(result)}
        }
    }
}
impl Drop for RequestScope {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
impl Desk {
    pub(crate) fn begin_temporary(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.hosts[0].ssh.is_empty() {
            return;
        }
        self.focus.focus(win, cx);
        self.temporary = Some(Chat {
            input: cx.new(|cx| TextareaState::new(win, cx).rows(3)),
            routes: vec![],
            index: None,
            messages: vec![],
            busy: false,
            failure: String::new(),
            files: vec![],
            errors: vec![],
            scroll: Default::default(),
            scope: RequestScope::new(),
        });
        self.temporary_request(None, win, cx);
    }
    pub(super) fn temporary_action(&mut self, a: Action, win: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &mut self.temporary else {
            return;
        };
        match a {
            Action::File(a) if !t.busy => match a {
                files::Action::Remove(id) => t.files.retain(|f| f.id != id),
                files::Action::Dismiss(i) if i < t.errors.len() => {
                    t.errors.remove(i);
                }
                _ => {}
            },
            Action::Attach if !t.busy => {
                let nonce = t.scope.nonce.clone();
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some(tr("Attach files by reference").into()),
                });
                cx.spawn_in(win, async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await {
                        let _ = cx.update(|win, cx| {
                            this.update(cx, |desk, cx| {
                                if desk
                                    .temporary
                                    .as_ref()
                                    .is_some_and(|t| t.scope.accepts(&nonce))
                                {
                                    desk.temporary_files(paths, win, cx);
                                }
                            })
                        });
                    }
                })
                .detach();
            }
            Action::Cancel if t.busy => {
                t.scope = RequestScope::new();
                if t.messages.len() % 2 == 1 {
                    t.messages.pop();
                }
                t.busy = false;
                t.failure.clear();
            }
            Action::End => {
                self.temporary = None;
                self.focus.focus(win, cx);
            }
            Action::Cycle if !t.busy && !t.routes.is_empty() && t.messages.is_empty() => {
                t.index = Some(t.index.map_or(0, |i| (i + 1) % t.routes.len()));
                t.input.update(cx, |q, cx| q.focus(win, cx));
            }
            Action::Send if !t.busy && t.index.is_some() => {
                let text = t.input.read(cx).value().trim().to_owned();
                if text.is_empty() {
                    t.failure = tr("Please include a message").into();
                    cx.notify();
                    return;
                }
                if t.input.read(cx).is_composing() {
                    return;
                }
                if t.files.is_empty() {
                    self.temporary_request(Some(text), win, cx);
                } else {
                    self.temporary_batch(vec![], Some(text), win, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }
    pub(crate) fn temporary_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.temporary_batch(paths, None, win, cx);
    }
    fn temporary_batch(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        text: Option<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(t) = self
            .temporary
            .as_mut()
            .filter(|t| !t.busy && t.index.is_some())
        else {
            return;
        };
        let nonce = t.scope.nonce.clone();
        t.busy = true;
        cx.notify();
        let cancel = t.scope.cancel.clone();
        let existing = if text.is_some() {
            t.files.clone()
        } else {
            vec![]
        };
        cx.spawn_in(win, async move |this, cx| {
            let batch = cx
                .background_executor()
                .spawn(async move {
                    if existing.is_empty() {
                        paths
                            .into_iter()
                            .take_while(|_| !cancel.is_cancelled())
                            .map(files::register_one)
                            .collect()
                    } else {
                        existing
                            .into_iter()
                            .take_while(|_| !cancel.is_cancelled())
                            .map(files::check)
                            .collect()
                    }
                })
                .await;
            let _ = cx.update(|win, cx| {
                this.update(cx, |desk, cx| {
                    let Some(t) = desk.temporary.as_mut().filter(|t| t.scope.accepts(&nonce))
                    else {
                        return;
                    };
                    t.busy = false;
                    if text.is_some() {
                        t.files.clear();
                    }
                    t.errors.extend(files::merge(&mut t.files, batch));
                    if text.is_some() && !t.files.is_empty() {
                        desk.temporary_request(text, win, cx);
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn temporary_request(
        &mut self,
        text: Option<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = self.temporary.as_mut().unwrap();
        if let Some(text) = text {
            t.messages.push(text);
            t.scroll.scroll_to_bottom();
        }
        t.busy = true;
        t.failure.clear();
        let nonce = t.scope.nonce.clone();
        let request = Request::Temporary {
            nonce: nonce.clone(),
            route: t.index.map(|i| t.routes[i].key.clone()).unwrap_or_default(),
            messages: t.messages.clone(),
        }
        .with_attachments(t.files.clone());
        let host = self.hosts[0].clone();
        let job = self.pool.runtime.spawn(t.scope.bind(async move {
            let mut c = Client::connect(&host).await?;
            c.call(request).await
        }));
        cx.spawn_in(win, async move |this, cx| {
            let result = job.await;
            let _ = cx.update(|win, cx| {
                this.update(cx, |desk, cx| {
                    let Some(t) = desk.temporary.as_mut().filter(|t| t.scope.accepts(&nonce))
                    else {
                        return;
                    };
                    t.busy = false;
                    match result {
                        Ok(Some(Ok(r))) if r.error.is_empty() => {
                            if t.messages.is_empty() {
                                t.routes = serde_json::from_str(&r.text).unwrap_or_default();
                            } else {
                                t.input.update(cx, |q, cx| q.set_value("", win, cx));
                                t.messages.push(r.text);
                                t.scroll.scroll_to_bottom();
                            }
                        }
                        error => {
                            t.failure = match error {
                                Ok(Some(Ok(r))) => diagnostic(&r.error),
                                Ok(Some(Err(e))) => diagnostic(&e.to_string()),
                                _ => tr("Temporary response unavailable").into(),
                            };
                            t.messages.pop();
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::RequestScope;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

    #[tokio::test]
    async fn close_cancel_and_reopen_disconnect_only_the_old_call() {
        for cancel in [false, true] {
            let mut scope = Some(RequestScope::new());
            let old = scope.as_ref().unwrap().nonce.clone();
            let (mut client, mut server) = duplex(64);
            let job = tokio::spawn(scope.as_ref().unwrap().bind(async move {
                client.write_u8(1).await.unwrap();
                client.read_u8().await
            }));
            assert_eq!(server.read_u8().await.unwrap(), 1);
            if cancel {
                scope = Some(RequestScope::new());
            } else {
                drop(scope.take());
            }
            assert!(
                tokio::time::timeout(std::time::Duration::from_secs(2), job)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_none()
            );
            assert_eq!(server.read(&mut [0; 1]).await.unwrap(), 0);
            let reopened = scope.get_or_insert_with(RequestScope::new);
            assert!(!reopened.accepts(&old));
            assert_eq!(reopened.bind(async { 42 }).await, Some(42));
        }
    }
    #[tokio::test]
    async fn cancellation_before_start_prevents_even_a_ready_call() {
        let scope = RequestScope::new();
        let job = scope.bind(async { panic!("cancelled work must not start") });
        drop(scope);
        assert!(job.await.is_none());
    }
}
