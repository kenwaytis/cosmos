use super::*;
use gpui_component::scroll::{Scrollbar, ScrollbarMode};

pub(super) fn kind(s: &str) -> &'static str {
    tr(match s {
        "first" => "First request",
        "append" => "Follow-up",
        "epoch" => "Context handoff",
        "compact" => "Context compaction",
        "same" => "Same history",
        "shorter" => "Shorter history",
        "history" => "History changed",
        "tools" => "Tools changed",
        "system" => "Instructions changed",
        "route" => "Route changed",
        "options" => "Parameters changed",
        "memory" => "Memory organization",
        "coding" => "Engineering task",
        "subagent" => "Sub Agents",
        "title" => "Title generation",
        "temporary" => "Temporary chat",
        "test" => "Test connection",
        "chat" => "Chats",
        _ => "Unknown",
    })
}
pub(super) fn count(n: u64) -> String {
    tr("{n} requests").replace("{n}", &number(Some(n)))
}
fn signature(provider: &str, config: &str) -> String {
    format!("{} · {}", name(provider), name(config))
}
fn detail(p: &Ink) -> Div {
    col()
        .bg(p.surface.subtle)
        .rounded(px(7.))
        .px(px(15.))
        .py(px(12.))
        .text_size(px(13.))
        .line_height(px(26.))
}
fn line(key: &'static str, value: String, p: &Ink) -> Div {
    row()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_shrink_0()
                .text_color(p.foreground.secondary)
                .child(tr(key)),
        )
        .child(
            div()
                .min_w_0()
                .text_right()
                .font_weight(FontWeight::MEDIUM)
                .child(value),
        )
}
fn info(r: &UsageRow, p: &Ink) -> Div {
    let mut desc = kind(&r.kind).to_owned();
    if matches!(r.kind.as_str(), "append" | "epoch" | "first") {
        desc.push_str(&format!(" ({})", r.kind));
    }
    detail(p)
        .child(line("Request source", source(&r.source).into(), p))
        .child(line(
            "Provider · configuration",
            signature(&r.provider, &r.config),
            p,
        ))
        .child(line("Request type", desc, p))
        .child(line(
            "Local prefix stability",
            r.stable_percent
                .map_or_else(|| tr("Unknown").to_owned(), |n| formatter::percent(Some(n))),
            p,
        ))
        .child(div().my(px(12.)).h(px(1.)).bg(p.border.default))
        .child(line("Input tokens", number(r.input), p))
        .child(line("Cache read", number(r.cached), p).pl(px(13.)))
        .child(line("Cache write", number(r.written), p).pl(px(13.)))
        .child(line("Uncached input", number(r.uncached), p).pl(px(13.)))
        .child(line("Output tokens", number(r.output), p))
        .child(label(
            tr("Local prefix stability is not the provider cache hit rate."),
            p.foreground.secondary,
        ))
}
fn cells(values: [String; 5], date: Option<String>) -> Div {
    let mut cells = row().w_full().text_size(px(13.)).line_height(px(20.));
    for (i, value) in values.into_iter().enumerate() {
        let cell = col()
            .min_w_0()
            .w(relative([0.15, 0.29, 0.20, 0.16, 0.20][i]))
            .when(i >= 2, |d| d.text_right())
            .child(div().truncate().child(value));
        cells = cells.child(cell.when(i == 0, |e| e.children(date.clone())));
    }
    cells
}
fn header(p: &Ink) -> Div {
    row()
        .mt(px(10.))
        .flex_shrink_0()
        .bg(p.surface.subtle)
        .text_color(p.foreground.secondary)
        .rounded_md()
        .px(px(6.))
        .py(px(9.))
        .child(cells(
            ["Time", "Model", "Input", "Output", "Cached"].map(|s| tr(s).to_owned()),
            None,
        ))
}
impl UsageView {
    pub(super) fn search(&mut self, cx: &App) {
        let q = self.query.read(cx).value().trim().to_lowercase();
        self.matches = self
            .report
            .ids
            .iter()
            .copied()
            .filter(|&id| {
                let r = &self.rows[id];
                self.kind.as_ref().is_none_or(|s| s == &r.kind)
                    && (q.is_empty()
                        || [
                            name(&r.model),
                            name(&r.provider),
                            name(&r.config),
                            source(&r.source),
                            &r.source,
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q)))
            })
            .collect();
        self.list
            .reset_with_uniform_height(self.matches.len(), px(44.));
    }
    fn request(&self, id: usize, all: bool, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let r = &self.rows[id];
        let time = chrono::DateTime::from_timestamp_millis(r.at)
            .unwrap()
            .with_timezone(&Local);
        let date = (time.date_naive() != self.today).then(|| time.format("%-m/%-d").to_string());
        let model = name(&r.model).to_owned();
        let values = [
            time.format("%H:%M").to_string(),
            model.clone(),
            number(r.input),
            number(r.output),
            pct(cache_rate(r.input, r.cached)),
        ];
        let (key, expanded) = if all {
            ("usage-request", &self.expanded)
        } else {
            ("usage-recent", &self.recent)
        };
        col()
            .w_full()
            .flex_shrink_0()
            .child(
                control((key, id), Edit::Expand(id, all), cx)
                    .border_b_1()
                    .border_color(p.border.default.opacity(0.65))
                    .py(px(9.))
                    .px(px(6.))
                    .child(cells(values, date))
                    .tooltip(move |w, cx| Tooltip::new(model.clone()).build(w, cx)),
            )
            .when(expanded.contains(&id), |s| s.child(info(r, p)))
    }
    pub(super) fn recent_requests(&self, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        col()
            .child(
                row()
                    .justify_between()
                    .child(title("Recent requests"))
                    .child(
                        control("usage-all", Edit::All, cx)
                            .rounded_md()
                            .p_1()
                            .text_color(p.accent.text)
                            .child(tr("View all"))
                            .child("›"),
                    ),
            )
            .child(header(p))
            .children(
                self.report
                    .ids
                    .iter()
                    .take(10)
                    .map(|&id| self.request(id, false, cx)),
            )
    }
    fn all_requests(&self, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let note = tr(
            "Uses the page filters. Only usage and diagnostics are recorded, not request bodies.",
        );
        let filters = row()
            .mt(px(14.))
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.query).bg(p.surface.input)),
            )
            .child(self.select(Field::Kind, cx));
        let body = col()
            .min_h_0()
            .child(label(note, p.foreground.secondary).text_size(px(13.)))
            .child(filters)
            .child(header(p));
        let results = col().relative().min_h_0().h(px(390.));
        if self.matches.is_empty() {
            return body.child(results.child(empty("No matches", p)));
        }
        // Variable-height virtual rows: opening details invalidates only that row.
        body.child(
            results
                .child(
                    list(
                        self.list.clone(),
                        cx.processor(|desk, i, _, cx| {
                            let v = &desk.usage_view;
                            v.matches
                                .get(i)
                                .map_or_else(div, |&id| v.request(id, true, cx))
                                .into_any_element()
                        }),
                    )
                    .w_full()
                    .flex_1()
                    .min_h_0(),
                )
                .child(Scrollbar::vertical(&self.list).mode(ScrollbarMode::Scrolling)),
        )
    }
    fn model(&self, model: &str, cx: &Context<Desk>) -> AnyElement {
        let p = cx.ink();
        let Some((_, m)) = self.report.models.iter().find(|(n, _)| n == model) else {
            return empty("No matches", p).into_any_element();
        };
        let mut body = col()
            .id("usage-model-details")
            .overflow_y_scroll()
            .min_h_0()
            .gap(px(12.))
            .child(
                label(
                    format!(
                        "{} · {}",
                        count(m.total.requests),
                        tr("By provider and configuration")
                    ),
                    p.foreground.secondary,
                )
                .text_size(px(13.)),
            );
        for (i, ((provider, config), t)) in m.groups.iter().enumerate() {
            let open = !self.collapsed.contains(&i);
            let text = signature(provider, config);
            let mut card = col()
                .flex_shrink_0()
                .rounded(px(10.))
                .border_1()
                .border_color(p.border.default)
                .px(px(15.))
                .py(px(10.))
                .child(
                    control(("usage-group", i), Edit::Group(i), cx)
                        .rounded_md()
                        .h(px(28.))
                        .child(glyph(
                            if open {
                                I::ChevronDown
                            } else {
                                I::ChevronRight
                            },
                            15.,
                        ))
                        .child(div().min_w_0().truncate().child(text.clone()))
                        .child(count(t.requests))
                        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx)),
                );
            if open {
                let mut details = detail(p);
                if t.missing == t.requests {
                    details = details.child(tr("The executor did not report usage"));
                } else {
                    details = details
                        .child(line("Input", number(t.input), p))
                        .child(line("Output", number(t.output), p))
                        .child(line("Cache read", number(t.cached), p))
                        .child(line("Cache hit rate", pct(t.rate()), p))
                        .when(t.partial + t.missing > 0, |s| {
                            s.child(label(tr("Some usage is unknown"), p.foreground.secondary))
                        });
                }
                card = card.child(details);
            }
            body = body.child(card);
        }
        body.into_any_element()
    }
    pub(super) fn modal(&self, dialog: &Dialog, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let (title, width, body) = match dialog {
            Dialog::Model(model) => (name(model), 436., self.model(model, cx)),
            Dialog::All => (
                tr("All requests"),
                630.,
                self.all_requests(cx).into_any_element(),
            ),
        };
        let card = col()
            .occlude()
            .tab_group()
            .track_focus(&self.modal_focus)
            .w(px(width))
            .max_w(relative(0.95))
            .max_h(relative(0.85))
            .p(px(24.))
            .rounded(px(16.))
            .bg(p.surface.elevated)
            .text_color(p.foreground.primary)
            .shadow_lg()
            .child(
                row()
                    .flex_shrink_0()
                    .justify_between()
                    .mb(px(12.))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title.to_owned()),
                    )
                    .child(
                        control("usage-modal-close", Edit::Close, cx)
                            .rounded_md()
                            .p_1()
                            .text_color(p.foreground.secondary)
                            .child(glyph(I::X, 16.)),
                    ),
            )
            .child(body);
        row()
            .absolute()
            .inset_0()
            .occlude()
            .bg(p.overlay.scrim)
            .justify_center()
            .child(dismiss_layer(
                "usage-backdrop",
                Do::UsageView(Edit::Close),
                cx,
            ))
            .child(card)
    }
}
