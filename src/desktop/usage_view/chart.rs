use super::*;
const SERIES: [&str; 3] = ["Cache read", "Uncached input", "Output"];
fn panel(p: &Ink) -> Div {
    col()
        .flex_shrink_0()
        .border_1()
        .border_color(p.border.default)
        .rounded(px(12.))
        .px(px(18.))
        .py(px(16.))
        .mb(px(22.))
}
fn tip(t: &Totals, bucket: &str, hidden: [bool; 3]) -> Div {
    let mut box_ = col()
        .min_w(px(142.))
        .text_size(px(12.))
        .line_height(px(22.))
        .child(format!("{bucket} · {}", requests::count(t.requests)));
    if t.requests == 0 {
        return box_.child(tr("No requests"));
    }
    if t.missing == t.requests {
        return box_.child(tr("Usage unknown"));
    }
    for (i, n) in t.series().into_iter().enumerate() {
        if !hidden[i] {
            box_ = box_.child(
                row()
                    .justify_between()
                    .gap_3()
                    .child(tr(SERIES[i]))
                    .child(number(n)),
            );
        }
    }
    box_.when(t.partial + t.missing > 0, |s| {
        s.child(tr("Some usage is unknown"))
    })
}
fn visible_total(t: &Totals, hidden: [bool; 3]) -> Option<u64> {
    t.series()
        .into_iter()
        .zip(hidden)
        .filter_map(|(n, hide)| n.filter(|_| !hide))
        .reduce(u64::saturating_add)
}
impl UsageView {
    pub(super) fn summary(&self, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let t = &self.report.total;
        let mut cards = row().flex_wrap().gap(px(10.));
        let fields = [
            ("Input tokens", short(t.input), number(t.input)),
            ("Output tokens", short(t.output), number(t.output)),
            ("Cache hit rate", pct(t.rate()), pct(t.rate())),
            (
                "Requests",
                number(Some(t.requests)),
                number(Some(t.requests)),
            ),
        ];
        for (i, pair) in fields.chunks(2).enumerate() {
            let mut group = row().gap(px(10.)).min_w(px(238.)).flex_1();
            for (j, (title, value, full)) in pair.iter().enumerate() {
                let exact = full.clone();
                group = group.child(
                    col()
                        .id(("usage-stat", i * 2 + j))
                        .flex_1()
                        .min_w_0()
                        .border_1()
                        .border_color(p.border.default)
                        .rounded(px(10.))
                        .p(px(12.))
                        .child(
                            label(tr(title), p.foreground.secondary)
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .truncate(),
                        )
                        .child(
                            div()
                                .text_size(px(21.))
                                .line_height(px(33.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(value.clone()),
                        )
                        .tooltip(move |w, cx| Tooltip::new(exact.clone()).build(w, cx)),
                );
            }
            cards = cards.child(group);
        }
        let mut note = Vec::new();
        if t.missing > 0 {
            note.push(
                tr("{n} requests reported no usage and count only as requests.")
                    .replace("{n}", &number(Some(t.missing))),
            );
        }
        if t.partial > 0 {
            note.push(
                tr("Some fields were not reported. Totals include only known values.").into(),
            );
        }
        if !note.is_empty() {
            note.push(tr("Cache hit rate is weighted by known input.").into());
        }
        col().mb(px(14.)).child(cards).when(!note.is_empty(), |s| {
            s.child(
                label(note.join(" "), p.foreground.secondary)
                    .mt(px(15.))
                    .text_size(px(13.))
                    .line_height(px(20.)),
            )
        })
    }
    pub(super) fn chart(&self, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let colors = [p.data.tools, p.data.system, p.data.messages];
        let mut legend = row().flex_wrap().gap(px(13.));
        let hidden = self.hidden;
        for (i, s) in SERIES.iter().enumerate() {
            legend = legend.child(
                control(("usage-series", i), Edit::Series(i), cx)
                    .p(px(4.))
                    .rounded_md()
                    .text_size(px(12.))
                    .text_color(p.foreground.secondary)
                    .when(hidden[i], |d| d.opacity(0.45))
                    .child(div().size(px(9.)).rounded(px(3.)).bg(colors[i]))
                    .child(tr(s)),
            );
        }
        let chart = panel(p).child(
            row()
                .flex_wrap()
                .justify_between()
                .gap(px(10.))
                .child(title("Usage trend"))
                .child(legend),
        );
        let buckets = &self.report.buckets;
        let Some(max) = buckets
            .iter()
            .filter_map(|(_, t)| visible_total(t, hidden))
            .max()
        else {
            return chart.child(empty("Usage is unknown for this selection.", p));
        };
        let mut plot = row().relative().h(px(150.)).mt(px(3.)).gap(px(3.));
        for i in 0..4 {
            plot = plot.child(
                div()
                    .absolute()
                    .bottom(relative(i as f32 / 4.))
                    .h(px(1.))
                    .w_full()
                    .bg(p.border.default.opacity(0.6)),
            );
        }
        let mut axis = row()
            .justify_between()
            .mt(px(6.))
            .text_size(px(11.))
            .text_color(p.foreground.secondary);
        for (j, (bucket, t)) in buckets.iter().enumerate() {
            if self.filter.days == 7 || j % 6 == 0 || j + 1 == buckets.len() {
                axis = axis.child(bucket.clone());
            }
            let mut column = col()
                .id(("usage-bucket", j))
                .tab_index(0)
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .justify_end()
                .cursor(CursorStyle::Crosshair)
                .hover(|s| s.bg(p.interaction.hover))
                .focus_visible(|s| s.bg(p.interaction.selected));
            let mut top = true;
            for (i, n) in t.series().into_iter().enumerate().rev() {
                if let Some(value) = n.filter(|&v| !hidden[i] && v > 0) {
                    column = column.child(
                        div()
                            .w(relative(0.64))
                            .max_w(px(30.))
                            .h(relative(value as f32 / max.max(1) as f32))
                            .bg(colors[i])
                            .when(top, |s| s.rounded_t(px(4.))),
                    );
                    top = false;
                }
            }
            let bucket = bucket.clone();
            let t = t.clone();
            plot = plot.child(
                column
                    .tooltip_show_delay(Duration::ZERO)
                    .tooltip(move |w, cx| {
                        let bucket = bucket.clone();
                        let t = t.clone();
                        let p = cx.ink();
                        Tooltip::element(move |_, _| tip(&t, &bucket, hidden))
                            .bg(p.foreground.primary)
                            .text_color(p.surface.elevated)
                            .rounded(px(9.))
                            .px(px(14.))
                            .py(px(10.))
                            .build(w, cx)
                    }),
            );
        }
        chart
            .child(
                label(
                    format!("{} Tokens", short(Some(max))),
                    p.foreground.secondary,
                )
                .mt(px(9.)),
            )
            .child(plot)
            .child(axis)
    }
    pub(super) fn distribution(&self, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let by = self.filter.by_requests;
        let base = self.report.total.score(by);
        let mut card = panel(p).child(
            row()
                .justify_between()
                .flex_wrap()
                .child(title("Usage by model"))
                .child(self.select(Field::Sort, cx)),
        );
        for (i, (model, m)) in self.report.models.iter().enumerate() {
            let score = m.total.score(by);
            let share = score
                .zip(base)
                .filter(|(_, n)| *n > 0)
                .map(|(s, n)| s as f64 / n as f64);
            let text = name(model).to_owned();
            let hint = format!("{} · {}", text, tr("View model details"));
            card = card.child(
                control(("usage-model", i), Edit::Model(i), cx)
                    .gap(px(8.))
                    .mt(px(12.))
                    .rounded_md()
                    .line_height(px(20.))
                    .child(
                        row()
                            .w(relative(0.25))
                            .max_w(px(135.))
                            .gap_1()
                            .child(div().min_w_0().truncate().child(text))
                            .child("›"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded_full()
                            .bg(p.surface.subtle)
                            .h(px(8.))
                            .when_some(share, |s, value| {
                                s.child(
                                    div()
                                        .rounded_full()
                                        .h_full()
                                        .w(relative(value as f32))
                                        .bg(p.accent.fill),
                                )
                            }),
                    )
                    .child(div().w(px(70.)).text_right().truncate().child(short(score)))
                    .child(
                        label(
                            share.map_or_else(|| "—".into(), |n| pct(Some(n * 100.))),
                            p.foreground.secondary,
                        )
                        .text_right()
                        .w(px(52.)),
                    )
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx)),
            );
        }
        card
    }
}
