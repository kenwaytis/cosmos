use super::*;
use cosmos_agent::{recollection::Route, transport::Client};
#[derive(Clone)]
pub(super) enum Action {
    Send,
    Cycle,
    End,
}
pub(super) struct Chat {
    pub input: Entity<TextareaState>,
    pub routes: Vec<Route>,
    pub index: Option<usize>,
    pub messages: Vec<String>,
    pub busy: bool,
    pub failed: bool,
    pub scroll: ScrollHandle,
    nonce: String,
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
            failed: false,
            scroll: Default::default(),
            nonce: uuid::Uuid::new_v4().to_string(),
        });
        self.temporary_request(None, cx);
    }
    pub(super) fn temporary_action(&mut self, a: Action, win: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = &mut self.temporary else {
            return;
        };
        match a {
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
                if text.is_empty() || t.input.read(cx).is_composing() {
                    return;
                }
                t.input.update(cx, |q, cx| q.set_value("", win, cx));
                self.temporary_request(Some(text), cx);
            }
            _ => {}
        }
        cx.notify();
    }
    fn temporary_request(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        let t = self.temporary.as_mut().unwrap();
        if let Some(text) = text {
            t.messages.push(text);
            t.scroll.scroll_to_bottom();
        }
        t.busy = true;
        t.failed = false;
        let nonce = t.nonce.clone();
        let request = Request::Temporary {
            nonce: nonce.clone(),
            route: t.index.map(|i| t.routes[i].key.clone()).unwrap_or_default(),
            messages: t.messages.clone(),
        };
        let host = self.hosts[0].clone();
        let job = self.pool.runtime.spawn(async move {
            let mut c = Client::connect(&host).await?;
            c.call(request).await
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |desk, cx| {
                let Some(t) = desk.temporary.as_mut().filter(|t| t.nonce == nonce) else {
                    return;
                };
                t.busy = false;
                match result {
                    Ok(Ok(r)) if r.error.is_empty() => {
                        if t.messages.is_empty() {
                            t.routes = serde_json::from_str(&r.text).unwrap_or_default();
                        } else {
                            t.messages.push(r.text);
                            t.scroll.scroll_to_bottom();
                        }
                    }
                    _ => {
                        t.failed = true;
                        t.messages.pop();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
