use super::*;
use cosmos_agent::ask::{Answer, Questions};

#[derive(Clone)]
pub(super) enum Action {
    Reveal,
    Page(usize),
    Pick(usize, Option<usize>),
    Submit,
    Cancel,
}

pub(super) struct Draft {
    pub selected: Vec<String>,
    pub custom: bool,
    pub text: Entity<TextareaState>,
}
impl Draft {
    fn answer(&self, cx: &App) -> Answer {
        Answer {
            selected: self.selected.clone(),
            custom: if self.custom {
                self.text.read(cx).value().to_string()
            } else {
                String::new()
            },
        }
    }
    pub fn ready(&self, cx: &App) -> bool {
        if self.custom {
            !self.text.read(cx).value().trim().is_empty()
        } else {
            !self.selected.is_empty()
        }
    }
}

pub(super) struct Editor {
    pub node: i64,
    pub index: usize,
    pub input: Questions,
    pub drafts: Vec<Draft>,
    pub sending: bool,
}

impl Desk {
    pub fn question(&self) -> Option<&Editor> {
        let node = self.data().live.question?;
        self.questions
            .get(&(self.host, self.id.clone()))
            .filter(|e| e.node == node && self.data().id == self.id)
    }

    // Only drafts are local. Switching sessions or rebuilding the virtual list
    // must not recreate the editors for an outstanding Host request.
    pub fn sync_question(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let key = (self.host, self.id.clone());
        let node = self.data().live.question;
        let old = self.questions.get(&key).map(|e| e.node);
        if old == node {
            return;
        }
        if let Some(old) = old
            && let Some(i) = self.timeline.question_row(self.data(), old)
        {
            self.toggled.remove(&i);
            self.list.remeasure_items(i..i + 1);
        }
        self.questions.remove(&key);
        let Some(node) = node else { return };
        let Some(i) = self.timeline.question_row(self.data(), node) else {
            return;
        };
        let tool = self.timeline.tool(i, self.data(), true);
        let Ok(input) = Questions::parse(tool.raw.unwrap_or_default()) else {
            return;
        };
        let drafts = input
            .questions
            .iter()
            .map(|q| {
                let text = cx.new(|cx| {
                    TextareaState::new(win, cx)
                        .auto_grow(1, 5)
                        .placeholder(tr("Your answer"))
                });
                cx.subscribe(&text, move |desk, _, event, cx| {
                    if matches!(event, InputEvent::Change)
                        && desk.question().is_some_and(|e| e.node == node)
                        && let Some(i) = desk.timeline.question_row(desk.data(), node)
                    {
                        desk.list.remeasure_items(i..i + 1);
                        cx.notify();
                    }
                })
                .detach();
                Draft {
                    selected: vec![],
                    custom: q.options.is_empty(),
                    text,
                }
            })
            .collect();
        self.questions.insert(
            key,
            Editor {
                node,
                index: 0,
                input,
                drafts,
                sending: false,
            },
        );
        self.toggled.remove(&i);
        self.list.remeasure_items(i..i + 1);
    }

    pub fn question_action(
        &mut self,
        node: i64,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(i) = self.timeline.question_row(self.data(), node) else {
            return;
        };
        if self.data().live.question != Some(node) {
            return;
        }
        let Some(e) = self
            .questions
            .get_mut(&(self.host, self.id.clone()))
            .filter(|e| e.node == node)
        else {
            return;
        };
        match action {
            Action::Reveal => {
                self.rail_jump = None;
                self.toggled.remove(&i);
                self.list.scroll_to(ListOffset {
                    item_ix: i,
                    offset_in_item: px(0.),
                });
            }
            Action::Page(n) if n < e.drafts.len() => e.index = n,
            Action::Pick(n, opt) if n == e.index && !e.sending => {
                let q = &e.input.questions[n];
                let d = &mut e.drafts[n];
                if !q.multi_select {
                    d.selected.clear();
                    d.custom = false;
                }
                if let Some(opt) = opt {
                    let label = &q.options[opt].label;
                    if let Some(pos) = d.selected.iter().position(|s| s == label) {
                        d.selected.remove(pos);
                    } else {
                        d.selected.push(label.clone());
                    }
                } else {
                    d.custom = !d.custom;
                    if d.custom {
                        d.text.update(cx, |v, cx| v.focus(win, cx));
                    }
                }
            }
            Action::Submit | Action::Cancel if !e.sending && self.machines[self.host].online => {
                let id = self.id.clone();
                let req = if matches!(action, Action::Cancel) {
                    Request::CancelQuestion { id, node }
                } else {
                    if !e.drafts.iter().all(|d| d.ready(cx)) {
                        return;
                    }
                    Request::Answer {
                        id,
                        node,
                        answers: e.drafts.iter().map(|d| d.answer(cx)).collect(),
                    }
                };
                e.sending = self.links[self.host].try_send(Intent::Call(req)).is_ok();
            }
            _ => return,
        }
        self.list.remeasure_items(i..i + 1);
    }
}
