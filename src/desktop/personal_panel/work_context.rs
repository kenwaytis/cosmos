//! Main conversation settings are local-host only. Keep the last snapshot during
//! refresh and never let an Inspect response authorize or overwrite a draft.
use super::*;
use cosmos_agent::{
    continuity::{Control, Settings as Policy},
    recollection::{Book, Route},
    transport::Client,
};
use std::{cell::Cell, rc::Rc, time::Duration};
#[path = "work_context/controls.rs"]
mod controls;
#[path = "work_context/dialog.rs"]
mod dialog;
#[path = "work_context/panels.rs"]
mod panels;
use controls::*;

#[derive(serde::Deserialize)]
struct View {
    #[serde(default)]
    memory_documents: bool,
    book: Book,
    routes: Vec<Route>,
    cell: bool,
    context: Option<SnapshotUsage>,
    released: Option<u64>,
    before: Option<u64>,
}
#[derive(serde::Deserialize)]
struct SnapshotUsage {
    used: u64,
    window: Option<u64>,
    estimated: bool,
    at: i64,
    parts: [Option<u64>; 5],
    last: Option<Last>,
}
#[derive(serde::Deserialize)]
struct Last {
    at: i64,
    before: Option<u64>,
    after: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Idle,
    Recent,
    Model,
    Effort,
    Frequency,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormKind {
    Custom(Field),
    Memory,
    Reset,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Inspect,
    Configure,
    Organize,
    Reset,
}
#[derive(Default)]
pub(super) struct Work {
    owner: String,
    polling: bool,
    generation: u64,
    focus: Option<(AnyWindowHandle, FocusHandle, Option<FocusHandle>)>,
    busy: Option<Job>,
    error: Option<(Job, String)>,
    result: String,
    completed: bool,
    view: Option<View>,
    details: bool,
    drag: Option<u32>,
    menu: Option<(Field, Bounds<Pixels>)>,
    form: Option<FormKind>,
    draft: Policy,
    custom: bool,
    number: Option<Entity<InputState>>,
    invalid: bool,
}
impl Work {
    fn locked(&self) -> bool {
        matches!(self.busy, Some(Job::Configure | Job::Organize | Job::Reset))
    }
    fn open(&mut self, kind: FormKind, win: &mut Window, cx: &mut Context<Desk>) {
        self.close();
        self.form = Some(kind);
        let focus = cx.focus_handle();
        self.focus = Some((win.window_handle(), focus.clone(), win.focused(cx)));
        focus.focus(win, cx);
    }
    fn finish(&mut self, cx: &mut Context<Desk>) {
        if let Some((window, focus, Some(previous))) = self.focus.take() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, win, cx| {
                    if win.focused(cx).is_none() || focus.contains_focused(win, cx) {
                        previous.focus(win, cx);
                    }
                });
            });
        }
        self.close();
    }
    fn close(&mut self) {
        self.focus = None;
        self.form = None;
        self.menu = None;
        self.number = None;
        self.invalid = false;
        self.drag = None;
    }
    fn active(&self) -> bool {
        self.form.is_some() || self.menu.is_some() || self.drag.is_some()
    }
    fn number_input(&mut self, value: String, win: &mut Window, cx: &mut Context<Desk>) {
        let number = cx.new(|cx| {
            let mut input = InputState::new(win, cx);
            input.set_value(value, win, cx);
            input.focus(win, cx);
            input
        });
        cx.subscribe_in(&number, win, |d, _, event, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && d.pa_panel.memory.work.menu.is_none()
            {
                d.edit_work(Edit::Confirm, win, cx);
            }
        })
        .detach();
        self.number = Some(number);
    }
}
#[derive(Clone)]
pub(crate) enum Edit {
    Load,
    Change(Policy),
    Reports,
    Cancel,
    Confirm,
    Organize,
    Open(FormKind),
    Select(Field, usize),
}
fn op(e: Edit) -> Do {
    action(Op::Context(e))
}
fn positive(value: &str) -> Option<u32> {
    let s = value.trim();
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
        .filter(|&n| n > 0)
}

impl Desk {
    pub(crate) fn work_modal_key(
        &mut self,
        k: &Keystroke,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let work = &self.pa_panel.memory.work;
        if !work.active() {
            return false;
        }
        let command = k.modifiers.control || k.modifiers.platform;
        match k.key.as_str() {
            "escape" => self.dismiss_work(cx),
            "tab" => {
                if !command
                    && work.menu.is_none()
                    && let Some(input) = &work.number
                {
                    input.update(cx, |i, cx| i.focus(win, cx));
                }
                true
            }
            "f" if command => true,
            _ => false,
        }
    }
    pub(crate) fn close_work(&mut self) {
        self.pa_panel.memory.work.close()
    }
    pub(crate) fn dismiss_work(&mut self, cx: &mut Context<Self>) -> bool {
        let w = &mut self.pa_panel.memory.work;
        if w.menu.take().is_none() {
            if !w.active() {
                return false;
            }
            w.finish(cx);
        }
        cx.notify();
        true
    }
    pub(crate) fn load_work(&mut self, action: Control, cx: &mut Context<Self>) {
        let id = self.identity.main_id.clone();
        let w = &mut self.pa_panel.memory.work;
        if w.owner != id {
            *w = Work {
                owner: id.clone(),
                generation: w.generation,
                ..Default::default()
            };
        }
        let job = match &action {
            Control::Inspect => Job::Inspect,
            Control::Organize => Job::Organize,
            Control::Reset => Job::Reset,
            Control::Configure { .. } => Job::Configure,
            _ => return,
        };
        if self.menu == Menu::Settings(Page::Context) && !w.polling {
            w.polling = true;
            let owner = id.clone();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(8)).await;
                    if !this
                        .update(cx, |d, cx| {
                            let w = &mut d.pa_panel.memory.work;
                            if w.owner != owner {
                                return false;
                            }
                            if d.menu != Menu::Settings(Page::Context) {
                                w.polling = false;
                                return false;
                            }
                            if !w.active()
                                && w.busy.is_none()
                                && !matches!(w.error, Some((Job::Configure | Job::Reset, _)))
                            {
                                d.load_work(Control::Inspect, cx);
                            }
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        if id.is_empty() || !self.hosts[0].ssh.is_empty() {
            w.error = Some((job, tr("Offline").into()));
            cx.notify();
            return;
        }
        if w.locked() || (job == Job::Inspect && (w.busy.is_some() || w.active())) {
            return;
        }
        // A user action may supersede a refresh. An old reply must not
        // replace a later snapshot, even if another refresh has started.
        w.generation = w.generation.wrapping_add(1);
        let generation = w.generation;
        w.busy = Some(job);
        if job != Job::Inspect {
            w.error = None;
            w.result.clear();
            w.completed = false;
        }
        let source = id.clone();
        let host = self.hosts[0].clone();
        let request = self.pool.runtime.spawn(async move {
            let mut c = Client::connect(&host).await?;
            let r = c.call(Request::Continuity { id, action }).await?;
            anyhow::ensure!(r.error.is_empty(), "{}", r.error);
            let view: View = serde_json::from_str(&r.text)?;
            anyhow::ensure!(
                view.memory_documents,
                "Update your local Host to manage memory."
            );
            Ok::<View, anyhow::Error>(view)
        });
        cx.spawn(async move |this, cx| {
            let response = request.await.unwrap_or_else(|_| Err(anyhow::anyhow!("Offline")));
            let completed = this.update(cx, |d, cx| {
                let w = &mut d.pa_panel.memory.work;
                if w.owner != source || w.generation != generation {
                    return false;
                }
                w.busy = None;
                if job == Job::Inspect && w.active() {
                    return false;
                }
                match response {
                    Ok(v) => {
                        if !matches!(w.error, Some((Job::Organize, _))) {
                            w.error = None;
                        }
                        match job {
                            Job::Organize => {
                                w.completed = v.released.is_some_and(|n| n > 0);
                                w.result = release_text(v.released, v.before);
                            }
                            Job::Reset => {
                                let message = "Context reset. System instructions and long-term memory were kept.";
                                w.result = tr(message).into();
                            }
                            _ => {}
                        }
                        w.view = Some(v);
                    }
                    Err(err) => w.error = Some((job, diagnostic(&err.to_string()))),
                }
                cx.notify();
                job == Job::Organize && w.completed
            }).unwrap_or(false);
            if completed {
                cx.background_executor().timer(Duration::from_millis(2600)).await;
                let _ = this.update(cx, |d, cx| {
                    let w = &mut d.pa_panel.memory.work;
                    if w.owner == source {
                        w.completed = false;
                        cx.notify();
                    }
                });
            }
        }).detach();
        cx.notify();
    }
    pub(crate) fn edit_work(&mut self, e: Edit, win: &mut Window, cx: &mut Context<Self>) {
        if matches!(e, Edit::Load) {
            return self.load_work(Control::Inspect, cx);
        }
        if matches!(e, Edit::Cancel) {
            self.dismiss_work(cx);
            return;
        }
        let w = &mut self.pa_panel.memory.work;
        if w.owner != self.identity.main_id {
            return;
        }
        let Some(v) = w.view.as_ref() else {
            return;
        };
        if matches!(e, Edit::Reports) {
            w.details = !w.details;
            cx.notify();
            return;
        }
        if w.locked() {
            return;
        }
        if !v.cell && matches!(e, Edit::Open(FormKind::Reset) | Edit::Organize) {
            return;
        }
        let mut next = v.book.policy.clone();
        let version = v.book.version.clone();
        let mut consent = false;
        match e {
            Edit::Open(kind) => {
                w.open(kind, win, cx);
                w.custom = !INTERVALS.contains(&next.interval_minutes);
                w.draft = next;
                if kind == FormKind::Memory && w.custom {
                    w.number_input(w.draft.interval_minutes.to_string(), win, cx);
                }
                cx.notify();
                return;
            }
            Edit::Select(field, index) => {
                w.menu = None;
                w.invalid = false;
                match field {
                    Field::Idle | Field::Recent => {
                        let values = context_values(field, &next);
                        let Some(&n) = values.get(index) else {
                            w.open(FormKind::Custom(field), win, cx);
                            w.number_input(String::new(), win, cx);
                            cx.notify();
                            return;
                        };
                        if field == Field::Idle {
                            next.idle_minutes = n;
                        } else {
                            next.recent_turns = n;
                        }
                    }
                    Field::Model => {
                        if let Some(route) = v.routes.get(index)
                            && w.draft.route != route.key
                        {
                            w.draft.route.clone_from(&route.key);
                            w.draft.effort = route.efforts.first().cloned().unwrap_or_default();
                        }
                        cx.notify();
                        return;
                    }
                    Field::Effort => {
                        if let Some(effort) = v
                            .routes
                            .iter()
                            .find(|r| r.key == w.draft.route)
                            .and_then(|r| r.efforts.get(index))
                        {
                            w.draft.effort.clone_from(effort);
                        }
                        cx.notify();
                        return;
                    }
                    Field::Frequency => {
                        w.custom = index >= INTERVALS.len();
                        if let Some(&n) = INTERVALS.get(index) {
                            w.draft.interval_minutes = n;
                        } else if w.number.is_none() {
                            w.number_input(w.draft.interval_minutes.to_string(), win, cx);
                        }
                        cx.notify();
                        return;
                    }
                }
            }
            Edit::Organize => return self.load_work(Control::Organize, cx),
            Edit::Change(settings) => next = settings,
            Edit::Confirm => {
                let Some(kind) = w.form else {
                    return;
                };
                let n = w
                    .number
                    .as_ref()
                    .and_then(|i| positive(&i.read(cx).value()));
                match kind {
                    FormKind::Reset => {
                        w.finish(cx);
                        return self.load_work(Control::Reset, cx);
                    }
                    FormKind::Custom(field) => {
                        let Some(n) = n else {
                            w.invalid = true;
                            cx.notify();
                            return;
                        };
                        if field == Field::Idle {
                            next.idle_minutes = n;
                        } else {
                            next.recent_turns = n;
                        }
                    }
                    FormKind::Memory => {
                        if !v.routes.iter().any(|r| r.key == w.draft.route) {
                            return;
                        }
                        next = w.draft.clone();
                        if w.custom {
                            let Some(n) = n else {
                                w.invalid = true;
                                cx.notify();
                                return;
                            };
                            next.interval_minutes = n;
                        }
                        next.enabled = true;
                        consent = true;
                    }
                }
            }
            _ => return,
        }
        let changed = next != v.book.policy;
        w.finish(cx);
        if changed {
            self.load_work(
                Control::Configure {
                    settings: next,
                    version,
                    consent,
                },
                cx,
            );
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::positive;
    #[test]
    fn custom_counts_are_strictly_positive_and_fit_the_protocol() {
        for s in ["", "-1", "1.5", "+10", "0", "4294967296", "1e3"] {
            assert_eq!(positive(s), None);
        }
        assert_eq!(positive(" 31 "), Some(31));
    }
}
