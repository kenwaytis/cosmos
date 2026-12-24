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
    child_tokens: u64,
    key: (usize, String),
    data: Option<Box<Metrics>>,
    open: Option<Group>,
    width: Pixels,
    external: Option<NativeUsage>,
    has_quota: bool,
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
        // conversation::column has 18 px of padding on each side.
        self.width = (width.min(px(712.)) - px(36.)).max(px(0.));
        self.child_tokens = desk.data().child_tokens;
        let session = desk.current();
        let agent = session.and_then(|s| desk.data().agent(&s.model));
        self.external = agent
            .filter(|a| a.id != "cell")
            .zip(session)
            .map(|(a, s)| NativeUsage::new(&a.name, s));
        self.has_quota = agent.is_none_or(|a| matches!(a.id.as_str(), "cell" | "codex"));
        if self.quota.configure(desk)
            && desk.machines[desk.host].online
            && !desk.id.is_empty()
            && self.has_quota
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
    if let Some(window) = values.window {
        details = details.child(item(
            "Remaining",
            fmt::tokens(window.saturating_sub(values.used)),
            None,
            p,
        ));
    }
    result.child(bar).child(details)
}
// External executors report request/turn counters, not Cell session totals.
// Preserve their original scopes; e.g. Claude input excludes cache reads.
struct NativeUsage {
    name: String,
    scope: String,
    counts: [Option<u64>; 3],
}
impl NativeUsage {
    fn new(name: &str, s: &Session) -> Self {
        Self {
            name: name.to_owned(),
            scope: s.usage["scope"].as_str().unwrap_or_default().into(),
            counts: ["input", "output", "cache"].map(|k| s.usage[k].as_u64()),
        }
    }
    fn summary(&self) -> String {
        let [input, output, _] = self.counts;
        [
            input.map(|n| format!("↑{}", fmt::tokens(n))),
            output.map(|n| format!("↓{}", fmt::tokens(n))),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    }
    fn card(&self, p: &Ink) -> Div {
        let mut card = col()
            .gap_1()
            .child(label(self.name.clone(), p.foreground.primary).truncate());
        if !self.scope.is_empty() {
            card = card.child(label(tr(&self.scope).to_owned(), p.foreground.secondary));
        }
        for (title, n) in ["Input", "Output", "Cache read"]
            .into_iter()
            .zip(self.counts)
        {
            if let Some(n) = n {
                card = card.child(item(title, n.to_string(), None, p));
            }
        }
        card
    }
}

// Keep icons and the clock even if long numeric labels do not fit.
// Measure the actual mono font instead of reserving fixed pixel slots.
fn fit_labels(labels: &mut [(Group, String)], width: Pixels, measure: impl Fn(&str) -> Pixels) {
    let fits = |labels: &[(Group, String)]| {
        let mut total = px(0.);
        for (_, text) in labels {
            total += px(27.); // icon + padding + inter-button gap
            if !text.is_empty() {
                total += px(4.) + measure(text);
            }
        }
        total <= width
    };
    for (which, secondary) in [
        (Group::Quota, false),
        (Group::Performance, true),
        (Group::Usage, true),
        (Group::Usage, false),
        (Group::Context, false),
    ] {
        if fits(labels) {
            return;
        }
        if let Some((_, text)) = labels.iter_mut().find(|(g, _)| *g == which) {
            if !secondary {
                text.clear();
            } else if let Some(i) = text.find(" · ") {
                text.truncate(i);
            }
        }
    }
}

impl Render for Bar {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.ink();
        let size = px(if self.width < px(500.) { 11. } else { 12. });
        let m = self.data.as_deref().copied().unwrap_or_default();
        let t = m.session;
        let u = t.usage;
        let time = |us| {
            if t.turns == 0 {
                UNKNOWN.into()
            } else {
                fmt::clock(us)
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
        let mut labels = Vec::new();
        if let Some(native) = &self.external {
            if native.counts.iter().any(Option::is_some) {
                labels.push((Group::Usage, native.summary()));
            }
        } else {
            if t.turns > 0 {
                let mut text = fmt::short_clock(t.active_us);
                if m.mean_tps.is_some() {
                    text.push_str(" · ");
                    text.push_str(&tps);
                }
                labels.push((Group::Performance, text));
            }
            if let Some(context) = m.context {
                labels.push((
                    Group::Context,
                    if context.percent.is_some() {
                        percent
                    } else {
                        fmt::tokens(context.used)
                    },
                ));
            }
            if u.samples > 0 {
                let total = count(u.total);
                labels.push((
                    Group::Usage,
                    if m.hit_rate.is_some() {
                        format!("{total} · {rate}")
                    } else {
                        total
                    },
                ));
            }
        }
        if self.has_quota {
            labels.push((Group::Quota, self.quota.summary(false)));
        }
        let measure = |text: &str| {
            let mut run = win.text_style().to_run(text.len());
            run.font.family = mono().into();
            win.text_system()
                .shape_line(text.to_owned().into(), size, &[run], None)
                .width()
        };
        // Two hairlines and their gaps separate the right-hand groups on wide pages.
        let separators = if self.width >= px(500.) {
            px(10.)
        } else {
            px(0.)
        };
        fit_labels(&mut labels, self.width - separators, measure);
        if !labels.iter().any(|(group, _)| Some(*group) == self.open) {
            self.open = None;
        }
        let mut bar = row()
            .relative()
            .w_full()
            .min_w_0()
            .when(!labels.is_empty(), |d| d.pb_2())
            .gap(px(4.))
            .text_size(size)
            .line_height(px(20.))
            .text_color(p.foreground.secondary);
        let mut right = false;
        let mut right_count = 0;
        let mut popup = None;
        for (group, text) in labels {
            if group != Group::Performance && !right {
                bar = bar.child(grow());
                right = true;
            }
            if right_count > 0 && self.width >= px(500.) {
                bar = bar.child(div().h(px(12.)).w(px(1.)).bg(p.border.default));
            }
            if right {
                right_count += 1;
            }
            let expanded = self.open == Some(group);
            let button = row()
                .id(("metrics", group as usize))
                .gap(px(4.))
                .px(px(4.))
                .flex_shrink_0()
                .rounded_md()
                .h(px(23.))
                .cursor_pointer()
                .hover(|d| d.bg(p.interaction.hover).text_color(p.foreground.primary))
                .when(expanded, |d| {
                    d.bg(p.interaction.selected)
                        .text_color(p.interaction.selected_foreground)
                })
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
                .when(group == Group::Quota, |d| d.child(glyph(I::Layers, 15.)))
                .when(!text.is_empty(), |d| d.child(number(text)))
                .when(!expanded, |d| {
                    d.tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tr(match group {
                            Group::Context => "Context",
                            Group::Usage => "Usage",
                            Group::Performance => "Session time",
                            Group::Quota => "Subscription quota",
                        }))
                        .build(w, cx)
                    })
                });
            bar = bar.child(button);
            if expanded {
                let content = match group {
                    Group::Quota => self.quota_card(cx),
                    Group::Context => context_card(m.context, p),
                    Group::Performance => col()
                        .gap_1()
                        .child(
                            item("Session time", time(t.active_us), None, p)
                                .font_weight(FontWeight::SEMIBOLD)
                                .mb_1(),
                        )
                        .child(item("Model time", time(t.model_us), None, p))
                        .child(item("Tool time", time(t.tools_us), None, p))
                        .child(item("Mean TTFT", fmt::ttft(m.mean_ttft_us), None, p))
                        .child(item("Mean TPS", tps.clone(), None, p)),
                    Group::Usage if let Some(native) = &self.external => native.card(p),
                    Group::Usage => col()
                        .gap_1()
                        .child(item(
                            if self.child_tokens == 0 {
                                "Total tokens"
                            } else {
                                "Parent model"
                            },
                            count(u.total),
                            None,
                            p,
                        ))
                        .when(self.child_tokens > 0, |d| {
                            d.child(item("Sub Agents", count(self.child_tokens), None, p))
                                .child(item(
                                    "Total tokens",
                                    count(u.total.saturating_add(self.child_tokens)),
                                    None,
                                    p,
                                ))
                        })
                        .child(item("Cache hit rate", rate.clone(), None, p))
                        .child(item("Input", count(u.input), None, p))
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
                    .bottom(px(36.))
                    .w(self
                        .width
                        .min(px(if group == Group::Quota { 288. } else { 268. })))
                    .p_3()
                    .gap_1()
                    .when_else(
                        group == Group::Performance,
                        |d| d.left(px(0.)),
                        |d| d.right(px(0.)),
                    )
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
                popup = Some(panel);
            }
        }
        bar.children(popup)
    }
}

#[cfg(test)]
mod tests {
    use super::{Group, NativeUsage, Session, fit_labels, px};
    #[test]
    fn compact_layout_keeps_the_clock_and_every_entry_point() {
        let mut labels = [
            (Group::Performance, "99:59:59 · 102 TPS".into()),
            (Group::Context, "99.5%".into()),
            (Group::Usage, "98.3K · 87%".into()),
            (Group::Quota, "72%".into()),
        ];
        let width = |s: &str| px(7. * s.chars().count() as f32);
        fit_labels(&mut labels, px(676.), width);
        assert_eq!(labels[0].1, "99:59:59 · 102 TPS");
        assert_eq!(labels[3].1, "72%");
        fit_labels(&mut labels, px(235.), width);
        assert_eq!(labels[0].1, "99:59:59");
        assert!(labels[3].1.is_empty());
        assert!(!labels[1].1.is_empty());
    }
    #[test]
    fn external_usage_keeps_scope_and_does_not_invent_missing_counts() {
        let s = Session {
            usage: serde_json::json!({"input":0,"cache":50,"scope":"Last turn"}),
            ..Session::default()
        };
        let u = NativeUsage::new("Claude", &s);
        assert_eq!(u.scope, "Last turn");
        assert_eq!(u.summary(), "↑0");
        assert_eq!(u.counts, [Some(0), None, Some(50)]);
    }
}
