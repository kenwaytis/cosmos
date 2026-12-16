use super::*;
use cosmos_agent::{
    continuity::{Control, Settings as Policy},
    metrics::PrefixReport,
    recollection::{Book, Route},
    transport::Client,
};

#[derive(serde::Deserialize)]
struct View {
    book: Book,
    routes: Vec<Route>,
    reports: Vec<PrefixReport>,
    cell: bool,
}
#[derive(Default)]
pub(super) struct Work {
    owner: String,
    busy: bool,
    error: String,
    view: Option<View>,
    policy: Policy,
    confirm: Option<Control>,
    editing: Option<String>,
    diagnostics: bool,
}
#[derive(Clone)]
pub(crate) enum Edit {
    Load,
    Change(Policy),
    Apply,
    Ask(Control),
    Cancel,
    Confirm,
    Start(String, String),
    Save,
    Reports,
}
fn op(e: Edit) -> Do {
    action(Op::Context(e))
}
fn next(n: u32, values: &[u32]) -> u32 {
    values.iter().copied().find(|&x| x > n).unwrap_or(values[0])
}
fn count(n: Option<u64>) -> String {
    n.map_or_else(|| "—".into(), |v| v.to_string())
}
impl Desk {
    pub(super) fn load_work(&mut self, action: Control, cx: &mut Context<Self>) {
        let id = self.identity.main_id.clone();
        let w = &mut self.pa_panel.memory.work;
        if id.is_empty() || !self.hosts[0].ssh.is_empty() || (w.busy && w.owner == id) {
            return;
        }
        if w.owner != id {
            *w = Work {
                owner: id.clone(),
                ..Default::default()
            };
        }
        w.busy = true;
        w.confirm = None;
        w.editing = None;
        let host = self.hosts[0].clone();
        let source = id.clone();
        let job = self.pool.runtime.spawn(async move {
            let mut c = Client::connect(&host).await?;
            let r = c.call(Request::Continuity { id, action }).await?;
            anyhow::ensure!(r.error.is_empty(), "{}", r.error);
            Ok::<View, anyhow::Error>(serde_json::from_str(&r.text)?)
        });
        cx.spawn(async move |this, cx| {
            let res = job.await;
            let _ = this.update(cx, |desk, cx| {
                let w = &mut desk.pa_panel.memory.work;
                if w.owner != source {
                    return;
                }
                w.busy = false;
                match res {
                    Ok(Ok(v)) => {
                        w.error.clear();
                        w.policy = v.book.policy.clone();
                        w.view = Some(v);
                    }
                    Ok(Err(e)) => {
                        w.view = None;
                        w.error = diagnostic(&e.to_string()).to_string();
                    }
                    _ => {
                        w.view = None;
                        w.error = tr("Offline").into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn edit_work(&mut self, e: Edit, win: &mut Window, cx: &mut Context<Self>) {
        let memory = &mut self.pa_panel.memory;
        let w = &mut memory.work;
        if w.busy {
            return;
        }
        if matches!(e, Edit::Load) {
            return self.load_work(Control::Inspect, cx);
        }
        if w.owner != self.identity.main_id {
            return;
        }
        let Some(v) = &w.view else {
            return;
        };
        let version = v.book.version.clone();
        match e {
            Edit::Change(p) => {
                w.policy = p;
                w.confirm = None;
            }
            Edit::Reports => w.diagnostics = !w.diagnostics,
            Edit::Start(key, text) => {
                w.editing = Some(key);
                memory.text.update(cx, |t, cx| {
                    t.set_value(text, win, cx);
                    t.focus(win, cx);
                });
            }
            Edit::Save => {
                if let Some(key) = w.editing.take() {
                    w.confirm = Some(Control::Edit {
                        key,
                        text: Some(memory.text.read(cx).value().to_string()),
                        version,
                    });
                }
            }
            Edit::Ask(cmd) => w.confirm = Some(cmd),
            Edit::Cancel => {
                w.editing = None;
                w.confirm = None;
            }
            Edit::Apply => {
                w.confirm = Some(Control::Configure {
                    settings: w.policy.clone(),
                    version,
                    consent: true,
                })
            }
            Edit::Confirm => {
                if let Some(cmd) = w.confirm.take() {
                    self.load_work(cmd, cx);
                }
            }
            Edit::Load => {}
        }
        cx.notify();
    }
    pub(super) fn work_view(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let w = &self.pa_panel.memory.work;
        let mut body = col()
            .gap_2()
            .pb_4()
            .border_b_1()
            .border_color(p.border.default)
            .child(
                row()
                    .justify_between()
                    .child(header("Main conversation", p))
                    .child(self.button("work-reload", I::RefreshCw, "Refresh", op(Edit::Load), cx)),
            );
        if w.busy {
            return body.child(hint("Loading…", p));
        }
        if w.owner != self.identity.main_id {
            return body.child(hint("Refresh", p));
        }
        let Some(v) = &w.view else {
            return body.child(label(w.error.clone(), p.status.error));
        };
        let version = v.book.version.clone();
        let s = &w.policy;
        let route = v.routes.iter().find(|r| r.key == s.route);
        if let Some(cmd) = &w.confirm {
            let (title, detail) = match cmd {
                Control::Configure { .. } => (
                    "Save",
                    if s.enabled {
                        "New messages will go to the selected endpoint for memory extraction. This may cost money. No tools."
                    } else {
                        "No new background extraction. Existing memories are kept."
                    },
                ),
                Control::Organize => (
                    "Organize context now",
                    "Keep recent turns and a local handoff. No model call.",
                ),
                Control::Reset => (
                    "Restart working context",
                    "Keep history, tasks and long-term memory. Drop short-term context.",
                ),
                Control::Forget { .. } => (
                    "Forget all extracted memories",
                    "Disable extraction and recall, restart work context. History and Markdown remain.",
                ),
                _ => (
                    "Update memory",
                    "Restart working context to prevent stale recall. History remains.",
                ),
            };
            body = body.child(header(title, p)).child(hint(detail, p));
            if matches!(cmd, Control::Configure { .. }) {
                if s.enabled
                    && let Some(r) = route
                {
                    body = body.child(label(
                        format!(
                            "{} · {} · {} / {} min · {} / UTC",
                            r.label, s.effort, s.batch_tokens, s.interval_minutes, s.daily_requests
                        ),
                        p.foreground.primary,
                    ));
                }
                if s.recall {
                    body=body.child(hint("Keyword matches are sent as data to the main conversation model, including after a model switch.",p));
                }
            }
            return body.child(
                row()
                    .gap_2()
                    .child(self.button("work-cancel", I::X, "Cancel", op(Edit::Cancel), cx))
                    .child(self.primary(
                        "work-confirm",
                        I::Check,
                        "I understand, confirm",
                        op(Edit::Confirm),
                        cx,
                    )),
            );
        }
        if w.editing.is_some() {
            return body
                .child(Textarea::new(&self.pa_panel.memory.text).bg(p.surface.input))
                .child(
                    row()
                        .child(self.button("work-cancel", I::X, "Cancel", op(Edit::Cancel), cx))
                        .child(self.button("work-save-note", I::Check, "Save", op(Edit::Save), cx)),
                );
        }
        if !v.cell {
            body = body.child(hint(
                "Cell only. External agents manage their own prompts, caches and retention.",
                p,
            ));
        } else {
            body = body.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(self.button(
                        "work-organize",
                        I::RefreshCw,
                        "Organize context now",
                        op(Edit::Ask(Control::Organize)),
                        cx,
                    ))
                    .child(self.button(
                        "work-reset",
                        I::Undo2,
                        "Restart working context",
                        op(Edit::Ask(Control::Reset)),
                        cx,
                    )),
            );
        }
        let change = |id: &'static str, title: &'static str, value: String, update: Policy| {
            preferences::preference(id, title, op(Edit::Change(update)), cx)
                .justify_between()
                .child(label(value, p.accent.text))
        };
        let on = |b| tr(if b { "On" } else { "Off" }).to_string();
        body = body
            .child(change(
                "work-auto",
                "Idle organization",
                on(s.auto),
                Policy {
                    auto: !s.auto,
                    ..s.clone()
                },
            ))
            .child(change(
                "work-soft",
                "Input budget threshold",
                format!("{}%", s.soft_percent),
                Policy {
                    soft_percent: next(s.soft_percent, &[55, 65, 75, 85, 95]),
                    ..s.clone()
                },
            ))
            .child(change(
                "work-recent",
                "Recent turns",
                s.recent_turns.to_string(),
                Policy {
                    recent_turns: next(s.recent_turns, &[1, 2, 4, 8, 12]),
                    ..s.clone()
                },
            ))
            .child(header("Active memory", p))
            .child(hint(
                "Only new messages after activation. No tools. Model usage may incur charges.",
                p,
            ));
        if !v.routes.is_empty() {
            let i = v
                .routes
                .iter()
                .position(|r| r.key == s.route)
                .map_or(0, |i| (i + 1) % v.routes.len());
            let r = &v.routes[i];
            body = body.child(change(
                "work-model",
                "Model",
                route.map_or_else(|| tr("Choose a model").into(), |r| r.label.clone()),
                Policy {
                    route: r.key.clone(),
                    effort: r.efforts.first().cloned().unwrap_or_default(),
                    enabled: false,
                    ..s.clone()
                },
            ));
            if let Some(r) = route
                && !r.efforts.is_empty()
            {
                let i = r
                    .efforts
                    .iter()
                    .position(|l| l == &s.effort)
                    .map_or(0, |i| (i + 1) % r.efforts.len());
                body = body.child(change(
                    "work-effort",
                    "Reasoning",
                    s.effort.clone(),
                    Policy {
                        effort: r.efforts[i].clone(),
                        ..s.clone()
                    },
                ));
            }
        } else {
            body = body.child(hint("No compatible model", p));
        }
        if route.is_none() && !s.enabled {
            body = body.child(
                row()
                    .justify_between()
                    .px(px(6.))
                    .child(label(tr("Background extraction"), p.foreground.secondary))
                    .child(label(tr("Off"), p.foreground.muted)),
            );
        }
        if route.is_some() || s.enabled {
            body = body.child(change(
                "work-enable",
                "Background extraction",
                on(s.enabled),
                Policy {
                    enabled: !s.enabled,
                    ..s.clone()
                },
            ));
        }
        body = body
            .child(change(
                "work-interval",
                "Minimum interval (minutes)",
                s.interval_minutes.to_string(),
                Policy {
                    interval_minutes: next(s.interval_minutes, &[5, 15, 30, 60, 180, 720]),
                    ..s.clone()
                },
            ))
            .child(change(
                "work-budget",
                "Excerpt budget (bytes)",
                s.batch_tokens.to_string(),
                Policy {
                    batch_tokens: next(s.batch_tokens, &[512, 1024, 2048, 4096, 8192]),
                    ..s.clone()
                },
            ))
            .child(change(
                "work-day",
                "Requests per UTC day",
                s.daily_requests.to_string(),
                Policy {
                    daily_requests: next(s.daily_requests, &[1, 2, 4, 8, 16]),
                    ..s.clone()
                },
            ))
            .child(change(
                "work-recall",
                "Keyword recall",
                on(s.recall),
                Policy {
                    recall: !s.recall,
                    ..s.clone()
                },
            ));
        if s != &v.book.policy {
            body = body.child(self.primary(
                "work-apply",
                I::Check,
                "Review and save",
                op(Edit::Apply),
                cx,
            ));
        }
        body = body.child(self.button(
            "work-reports",
            I::Activity,
            "Request diagnostics",
            op(Edit::Reports),
            cx,
        ));
        if w.diagnostics {
            body=body.child(hint("Local prefix % ≠ provider cache. Input / read / write / uncached / output. — means unknown.",p)).child(label(format!("{} · {} · #{} · {} / {}",tr("Active memory"),tr(match v.book.status.as_str(){"pending"=>"Pending","failed"=>"Failed","ok"=>"Completed",_=>"—"}),v.book.cursor,count(v.book.input),count(v.book.output)),p.foreground.secondary));
            for r in v.reports.iter().rev() {
                body = body.child(
                    label(
                        format!(
                            "{} · {} · {} · {} / {} / {} / {} / {}",
                            clock(r.at),
                            r.reason,
                            r.stable_percent
                                .map_or_else(|| "—".into(), |n| format!("{n:.1}%")),
                            count(r.input),
                            count(r.cached),
                            count(r.written),
                            count(r.uncached),
                            count(r.output)
                        ),
                        if r.success {
                            p.foreground.secondary
                        } else {
                            p.status.error
                        },
                    )
                    .text_size(px(12.)),
                );
            }
        }
        if !v.book.notes.is_empty() {
            body = body.child(self.button(
                "work-forget",
                I::Trash,
                "Forget all extracted memories",
                op(Edit::Ask(Control::Forget {
                    version: version.clone(),
                })),
                cx,
            ));
        }
        for (i, n) in v.book.notes.iter().rev().enumerate() {
            body = body.child(
                col()
                    .gap_1()
                    .child(label(
                        format!(
                            "{} · {} · {} · #{}{}",
                            tr(if n.fact { "Statement" } else { "Candidate" }),
                            n.topic,
                            n.project,
                            n.sources.first().copied().unwrap_or_default(),
                            n.previous_source
                                .map_or_else(String::new, |id| format!(" ← #{id}"))
                        ),
                        p.foreground.muted,
                    ))
                    .child(label(n.text.clone(), p.foreground.primary))
                    .child(
                        row()
                            .child(self.button(
                                ("work-edit", i),
                                I::Pencil,
                                "Edit",
                                op(Edit::Start(n.key.clone(), n.text.clone())),
                                cx,
                            ))
                            .child(self.button(
                                ("work-forget-one", i),
                                I::Trash,
                                "Forget",
                                op(Edit::Ask(Control::Edit {
                                    key: n.key.clone(),
                                    text: None,
                                    version: version.clone(),
                                })),
                                cx,
                            )),
                    ),
            );
        }
        body
    }
}
