use super::*;
#[path = "quota_card.rs"]
mod quota_card;
use crate::formatter::{self as fmt, UNKNOWN};
use cosmos_agent::metrics::{ContextMetrics, Metrics};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Context,
    Performance,
    Usage,
    Quota,
}

#[derive(Default)]
pub(crate) struct Bar {
    key: (usize, String),
    data: Option<Box<Metrics>>,
    open: Option<Group>,
    narrow: bool,
    external: bool,
    quota: quota_card::Card,
}
impl Bar {
    pub(crate) fn set(
        &mut self,
        host: usize,
        id: String,
        data: Option<Box<Metrics>>,
        cx: &mut Context<Self>,
    ) {
        let key = (host, id);
        if self.key != key {
            self.open = None;
        }
        self.key = key;
        if self.data != data {
            self.data = data;
            cx.notify();
        }
    }
    pub(super) fn configure(&mut self, desk: &Desk, width: Pixels, cx: &mut Context<Self>) {
        self.narrow = width < px(511.);
        let agent = desk.current().and_then(|s| desk.data().agent(&s.model));
        self.external = agent.is_some_and(|a| a.id == "codex");
        if self.quota.configure(desk)
            && desk.machines[desk.host].online
            && !desk.id.is_empty()
            && agent.is_none_or(|a| matches!(a.id.as_str(), "cell" | "codex"))
        {
            self.request_quota("open", cx);
        }
        if self.open != Some(Group::Quota) {
            self.quota.confirm = false;
        }
        if desk.menu != Menu::Closed {
            self.open = None;
        }
        if self.key.0 != desk.host || self.key.1 != desk.id {
            self.key = (desk.host, desk.id.clone());
            self.open = None;
            self.data = None;
        }
    }
    pub(crate) fn close(&mut self, cx: &mut Context<Self>) -> bool {
        self.quota.confirm = false;
        let open = self.open.take().is_some();
        if open {
            cx.notify();
        }
        open
    }
}
fn icon(group: Group, fraction: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, win, cx| {
            let p = cx.ink();
            let pt = |x: f32, y: f32| point(b.center().x + px(x), b.center().y + px(y));
            let stroke =
                |color: Hsla, width: f32, draw: &dyn Fn(&mut PathBuilder), w: &mut Window| {
                    let mut path = PathBuilder::stroke(px(width));
                    draw(&mut path);
                    if let Ok(path) = path.build() {
                        w.paint_path(path, color);
                    }
                };
            let arc = |path: &mut PathBuilder, rx: f32, ry: f32, y: f32, start: f32, sweep: f32| {
                for i in 0..=48 {
                    let a = start + sweep * i as f32 / 48.;
                    let v = pt(rx * a.cos(), y + ry * a.sin());
                    if i == 0 {
                        path.move_to(v)
                    } else {
                        path.line_to(v)
                    }
                }
            };
            match group {
                Group::Quota => (), // Rendered with the shared icon set.
                Group::Context => {
                    stroke(
                        p.border.default,
                        2.,
                        &|path| arc(path, 5.6, 5.6, 0., -PI / 2., TAU),
                        win,
                    );
                    if fraction > 0. {
                        stroke(
                            p.foreground.secondary,
                            2.,
                            &|path| arc(path, 5.6, 5.6, 0., -PI / 2., TAU * fraction),
                            win,
                        );
                    }
                }
                Group::Performance => stroke(
                    p.foreground.secondary,
                    1.4,
                    &|path| {
                        arc(path, 6., 6., 1., 0.8 * PI, 1.4 * PI);
                        path.move_to(pt(-1., 2.));
                        path.line_to(pt(3., -2.));
                        arc(path, 0.7, 0.7, 1.5, 0., TAU);
                    },
                    win,
                ),
                Group::Usage => stroke(
                    p.foreground.secondary,
                    1.25,
                    &|path| {
                        arc(path, 5., 1.9, -4., 0., TAU);
                        for y in [0., 4.] {
                            arc(path, 5., 1.9, y, 0., PI);
                        }
                        for x in [-5., 5.] {
                            path.move_to(pt(x, -4.));
                            path.line_to(pt(x, 4.));
                        }
                    },
                    win,
                ),
            }
        },
    )
    .size(px(15.))
    .flex_shrink_0()
}
fn number(value: String) -> Div {
    div().font_family(mono()).whitespace_nowrap().child(value)
}
fn item(name: &str, value: String, color: Option<Hsla>, p: &Ink) -> Div {
    row()
        .gap_2()
        .when_some(color, |d, c| d.child(dot(c)))
        .child(label(tr(name).to_owned(), p.foreground.secondary))
        .child(grow())
        .child(number(value))
}
fn approx(n: u64) -> String {
    if n == 0 {
        "0".into()
    } else {
        format!("≈{}", fmt::tokens(n))
    }
}
fn context_card(c: Option<ContextMetrics>, p: &Ink) -> Div {
    let mut result = col().gap_1().child(item(
        "Context",
        fmt::percent(c.and_then(|v| v.percent)),
        None,
        p,
    ));
    let used = c.map_or_else(
        || UNKNOWN.into(),
        |v| {
            if v.estimated {
                approx(v.used)
            } else {
                fmt::tokens(v.used)
            }
        },
    );
    let max = c
        .and_then(|v| v.window)
        .map_or_else(|| UNKNOWN.into(), fmt::tokens);
    result = result.child(number(format!("{used} / {max}")));
    let values = c.unwrap_or_default();
    let mut bar = row()
        .my_1()
        .h(px(6.))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(p.border.default);
    let mut details = col().gap_1();
    // Categories are independent estimates; do not massage the counts to sum to provider usage.
    let scale = values.system + values.messages + values.tools + values.other;
    for (name, n, tint) in [
        ("System prompt", values.system, p.data.system),
        ("Tool definitions", values.tools, p.data.tools),
        ("Conversation messages", values.messages, p.data.messages),
        ("Unclassified", values.other, p.data.other),
    ] {
        if n == 0 && name == "Unclassified" {
            continue;
        }
        if n > 0
            && let Some(percent) = values.percent
        {
            let fraction = (percent.min(100.) / 100.) * n as f64 / scale as f64;
            bar = bar.child(div().h_full().w(relative(fraction as f32)).bg(tint));
        }
        details = details.child(item(
            name,
            if (name == "Tool definitions" && values.measured_tools)
                || (name == "Conversation messages" && values.measured_messages)
            {
                fmt::tokens(n)
            } else if c.is_some() {
                approx(n)
            } else {
                UNKNOWN.into()
            },
            Some(tint),
            p,
        ));
    }
    result.child(bar).child(details)
}
impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.ink();
        let narrow = self.narrow;
        let m = self.data.as_deref().copied().unwrap_or_default();
        let t = m.session;
        let u = t.usage;
        let time = |us| {
            if t.turns == 0 {
                UNKNOWN.into()
            } else {
                fmt::duration(us)
            }
        };
        let count = |n| {
            if u.samples == 0 {
                UNKNOWN.into()
            } else {
                fmt::tokens(n)
            }
        };
        let tps = fmt::tps(m.mean_tps, t.estimated_tps);
        let rate = fmt::percent(m.hit_rate);
        let percent = fmt::percent(m.context.and_then(|c| c.percent));
        let fraction =
            (m.context.and_then(|c| c.percent).unwrap_or_default() / 100.).clamp(0., 1.) as f32;
        let mut bar = row()
            .when(!self.external, |d| d.w_full().pb_2())
            .justify_center()
            .gap(px(if narrow { 4. } else { 14. }))
            .text_size(px(if narrow { 11. } else { 12. }))
            .line_height(px(20.))
            .text_color(p.foreground.secondary);
        for (i, (group, text)) in [
            (Group::Context, percent),
            (
                Group::Performance,
                if t.turns == 0 {
                    UNKNOWN.into()
                } else {
                    fmt::clock(t.active_us)
                },
            ),
            (Group::Usage, format!("{} · {rate}", count(u.total))),
            (Group::Quota, self.quota.summary(narrow)),
        ]
        .into_iter()
        .enumerate()
        {
            if self.external && group != Group::Quota {
                continue;
            }
            let expanded = self.open == Some(group);
            let button = row()
                .id(("metrics", i))
                .gap_1()
                .px_1()
                .h(px(23.))
                .cursor_pointer()
                .hover(|d| d.text_color(p.foreground.primary))
                .when(expanded, |d| d.text_color(p.foreground.primary))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, _, cx| {
                        s.quota.confirm = false;
                        s.open = (!expanded).then_some(group);
                        if group == Group::Quota && !expanded {
                            s.request_quota("open", cx);
                        }
                        cx.notify();
                    }),
                )
                .when(group != Group::Quota, |d| d.child(icon(group, fraction)))
                .when(group == Group::Quota, |d| {
                    d.child(glyph(I::Layers, 15.)).tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new(tr("Subscription quota")).build(w, cx)
                    })
                })
                .when_else(
                    group == Group::Performance,
                    |d| {
                        // Keep the clock and its neighbours anchored across digit and unit changes.
                        d.child(
                            number(text.clone())
                                .w(px(if narrow { 61. } else { 67. }))
                                .flex_shrink_0()
                                .truncate(),
                        )
                        .child("·")
                        .child(
                            number(tps.clone())
                                .w(px(if narrow { 61. } else { 67. }))
                                .flex_shrink_0()
                                .truncate(),
                        )
                    },
                    |d| d.when(!text.is_empty(), |d| d.child(number(text.clone()))),
                );
            let mut anchor = row()
                .relative()
                .justify_center()
                .flex_shrink_0()
                .child(button);
            if expanded {
                let content = match group {
                    Group::Quota => self.quota_card(cx),
                    Group::Context => context_card(m.context, p),
                    Group::Performance => col()
                        .gap_1()
                        .child(item("Session time", time(t.active_us), None, p))
                        .child(item("Model time", time(t.model_us), None, p))
                        .child(item("Tool time", time(t.tools_us), None, p))
                        .child(item("Mean TTFT", fmt::ttft(m.mean_ttft_us), None, p))
                        .child(item("Mean TPS", tps.clone(), None, p)),
                    Group::Usage => col()
                        .gap_1()
                        .child(item("Total tokens", count(u.total), None, p))
                        .child(item("Cache hit rate", rate.clone(), None, p))
                        .child(item(
                            "Uncached input",
                            m.uncached.map_or_else(|| UNKNOWN.into(), fmt::tokens),
                            None,
                            p,
                        ))
                        .child(item(
                            "Cache reads",
                            if u.missing_cache {
                                UNKNOWN.into()
                            } else {
                                count(u.cached)
                            },
                            None,
                            p,
                        ))
                        .child(item(
                            "Output",
                            if u.output_samples == 0 {
                                UNKNOWN.into()
                            } else {
                                count(u.output)
                            },
                            None,
                            p,
                        )),
                };
                let partial = matches!(group, Group::Usage | Group::Performance)
                    && (t.partial || (group == Group::Usage && u.partial));
                let panel = col()
                    .id("metric-details")
                    .occlude()
                    .absolute()
                    .bottom(px(28.))
                    .w(px(if group == Group::Quota { 288. } else { 248. }))
                    .p_3()
                    .gap_1()
                    .when(group == Group::Context, |d| d.left(px(0.)))
                    .when(matches!(group, Group::Usage | Group::Quota), |d| {
                        d.right(px(0.))
                    })
                    .bg(p.surface.elevated)
                    .border_1()
                    .border_color(p.border.default)
                    .rounded_lg()
                    .shadow_md()
                    .text_size(px(13.))
                    .text_color(p.foreground.primary)
                    .child(content)
                    .when(partial, |d| {
                        d.child(label(tr("Partial statistics"), p.foreground.muted))
                    })
                    .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                        s.close(cx);
                    }));
                anchor = anchor.child(panel);
            }
            bar = bar.child(anchor);
        }
        bar
    }
}
