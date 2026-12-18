//! Global, local usage inspector. No session selection or request bodies here.
mod chart;
mod requests;
mod stats;
use super::*;
use crate::view::{click, col, dismiss_layer, glyph, label, row};
use chrono::{Days, Local, NaiveDate, TimeZone};
use cosmos_agent::metrics::{UsageRow, cache_rate, usage_since};
use gpui_component::{input::Input, tooltip::Tooltip};
use gpui_kit_assets::IconName as I;
use stats::{Filter, Report, Totals};
use std::{cell::Cell, collections::BTreeSet, rc::Rc, time::Duration};

const SOURCES: [(&str, &str); 3] = [
    ("", "All"),
    ("cosmos", "Cosmos"),
    ("coding", "Coding Agent"),
];
fn source(s: &str) -> &'static str {
    // Keep historical usage rows identifiable.
    if s == "memory" {
        return tr("Memory organization");
    }
    tr(SOURCES
        .iter()
        .find(|(id, _)| *id == s)
        .map_or("Unknown", |(_, label)| label))
}
fn name(s: &str) -> &str {
    if s.is_empty() { tr("Unknown") } else { s }
}
fn number(n: Option<u64>) -> String {
    let Some(n) = n else {
        return tr("Unknown").into();
    };
    let mut s = n.to_string();
    for i in (1..s.len()).rev().skip(2).step_by(3) {
        s.insert(i, ',');
    }
    s
}
fn short(n: Option<u64>) -> String {
    match n {
        Some(n) if n >= 1_000_000 => format!("{:.2}M", n as f64 / 1e6),
        Some(n) if n >= 1000 => format!("{:.1}K", n as f64 / 1e3),
        _ => number(n),
    }
}
fn pct(n: Option<f64>) -> String {
    n.map_or_else(|| tr("Unknown").into(), |v| format!("{v:.1}%"))
}
fn empty(message: &'static str, p: &Ink) -> Div {
    label(tr(message), p.foreground.secondary)
        .text_size(px(13.))
        .py(px(14.))
        .text_center()
}
fn title(s: &'static str) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .child(tr(s))
}
fn control(id: impl Into<ElementId>, edit: Edit, cx: &Context<Desk>) -> Stateful<Div> {
    let p = cx.ink();
    click(id, Do::UsageView(edit), cx)
        .min_w_0()
        .gap(px(6.))
        .text_size(px(13.))
        .tab_index(0)
        .focus_visible(|s| s.bg(p.interaction.selected))
        .hover(|s| s.bg(p.interaction.hover))
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Field {
    Days,
    Model,
    Provider,
    Sort,
    Kind,
}
#[derive(Clone)]
pub(crate) enum Edit {
    Refresh,
    Source(&'static str),
    Open(Field, Rc<Cell<Bounds<Pixels>>>),
    Choose(Field, Option<String>),
    Series(usize),
    Model(usize),
    Group(usize),
    All,
    Expand(usize, bool),
    Close,
}
enum Dialog {
    Model(String),
    All,
}
pub(crate) struct UsageView {
    rows: Vec<UsageRow>,
    today: NaiveDate,
    loading: bool,
    failed: bool,
    models: BTreeSet<String>,
    providers: BTreeSet<String>,
    filter: Filter,
    report: Report,
    hidden: [bool; 3],
    warning: Option<Task<()>>,
    picker: Option<(Field, Bounds<Pixels>)>,
    highlight: usize,
    option_scroll: ScrollHandle,
    modal_focus: FocusHandle,
    previous: Option<FocusHandle>,
    dialog: Option<Dialog>,
    collapsed: HashSet<usize>,
    recent: HashSet<usize>,
    query: Entity<InputState>,
    kind: Option<String>,
    matches: Vec<usize>,
    list: ListState,
    expanded: HashSet<usize>,
}
impl UsageView {
    pub(crate) fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        let query = cx.new(|cx| InputState::new(win, cx));
        cx.subscribe(&query, |d, _, event, cx| {
            if matches!(event, InputEvent::Change)
                && matches!(d.usage_view.dialog, Some(Dialog::All))
            {
                d.usage_view.search(cx);
                cx.notify();
            }
        })
        .detach();
        Self {
            rows: vec![],
            today: Local::now().date_naive(),
            loading: false,
            failed: false,
            models: BTreeSet::new(),
            providers: BTreeSet::new(),
            filter: Filter::default(),
            report: Report::default(),
            hidden: [false; 3],
            warning: None,
            picker: None,
            highlight: 0,
            option_scroll: ScrollHandle::new(),
            modal_focus: cx.focus_handle(),
            previous: None,
            dialog: None,
            collapsed: HashSet::new(),
            recent: HashSet::new(),
            query,
            kind: None,
            matches: vec![],
            list: ListState::new(0, ListAlignment::Top, px(240.)),
            expanded: HashSet::new(),
        }
    }
    fn replace(&mut self, today: NaiveDate, rows: Vec<UsageRow>, cx: &App) {
        let remap = |id| stats::refreshed_index(&self.rows, &rows, id);
        self.recent = self.recent.drain().filter_map(remap).collect();
        self.expanded = self.expanded.drain().filter_map(remap).collect();
        let mut top = self.list.logical_scroll_top();
        let anchor = self.matches.get(top.item_ix).copied().and_then(remap);
        self.today = today;
        self.models = rows.iter().map(|r| r.model.clone()).collect();
        self.providers = rows.iter().map(|r| r.provider.clone()).collect();
        self.rows = rows;
        self.rebuild();
        if matches!(self.dialog, Some(Dialog::All)) {
            self.search(cx);
            if let Some(i) = anchor.and_then(|id| self.matches.binary_search(&id).ok()) {
                top.item_ix = i;
                self.list.scroll_to(top);
            }
        }
    }
    fn rebuild(&mut self) {
        self.report = Report::build(&self.rows, self.today, &self.filter);
    }
    fn toggle(set: &mut HashSet<usize>, id: usize) {
        if !set.remove(&id) {
            set.insert(id);
        }
    }
    fn selected(&self, k: Field) -> (String, Option<String>) {
        let f = &self.filter;
        match k {
            Field::Days => match f.days {
                1 => (tr("Today").into(), Some("1".into())),
                30 => (tr("Last 30 days").into(), Some("30".into())),
                _ => (tr("Last 7 days").into(), Some("7".into())),
            },
            Field::Sort => {
                if f.by_requests {
                    (tr("By requests").into(), Some("requests".into()))
                } else {
                    (tr("By total usage").into(), None)
                }
            }
            Field::Model => (
                f.model.as_deref().map_or(tr("All models"), name).into(),
                f.model.clone(),
            ),
            Field::Provider => (
                f.provider
                    .as_deref()
                    .map_or(tr("All providers"), name)
                    .into(),
                f.provider.clone(),
            ),
            Field::Kind => (
                self.kind
                    .as_deref()
                    .map_or(tr("All types"), requests::kind)
                    .into(),
                self.kind.clone(),
            ),
        }
    }
    fn options(&self, k: Field) -> Vec<(String, Option<String>)> {
        let (label, values) = match k {
            Field::Days => {
                return [("Today", "1"), ("Last 7 days", "7"), ("Last 30 days", "30")]
                    .into_iter()
                    .map(|(s, n)| (tr(s).into(), Some(n.into())))
                    .collect();
            }
            Field::Sort => {
                return vec![
                    (tr("By total usage").into(), None),
                    (tr("By requests").into(), Some("requests".into())),
                ];
            }
            Field::Model => ("All models", &self.models),
            Field::Provider => ("All providers", &self.providers),
            Field::Kind => ("All types", &self.report.types),
        };
        let mut result = vec![(tr(label).into(), None)];
        result.extend(values.iter().map(|v| {
            (
                (if k == Field::Kind {
                    requests::kind(v)
                } else {
                    name(v)
                })
                .into(),
                Some(v.clone()),
            )
        }));
        result
    }
    fn select(&self, k: Field, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let anchor = Rc::new(Cell::new(Bounds::default()));
        let trigger = control(
            ("usage-field", k as usize),
            Edit::Open(k, anchor.clone()),
            cx,
        )
        .w_full()
        .h(px(34.))
        .px(px(11.))
        .rounded(px(7.))
        .border_1()
        .border_color(p.border.default)
        .bg(p.surface.input)
        .child(div().flex_1().truncate().child(self.selected(k).0))
        .child(glyph(I::ChevronDown, 14.));
        div()
            .min_w(px(105.))
            .when(k == Field::Sort, |s| s.w(px(148.)))
            .when(k != Field::Sort, |s| s.flex_1())
            .on_children_prepainted(move |b, _, _| {
                if let Some(b) = b.first() {
                    anchor.set(*b)
                }
            })
            .child(trigger)
    }
    fn dropdown(&self, k: Field, b: Bounds<Pixels>, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let chosen = self.selected(k).1;
        let mut menu = col()
            .id(("usage-options", k as usize))
            .track_scroll(&self.option_scroll)
            .w(b.size.width.max(px(176.)))
            .max_h(px(268.))
            .overflow_y_scroll()
            .occlude()
            .rounded_lg()
            .p_1()
            .border_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated)
            .shadow_lg();
        for (i, (text, value)) in self.options(k).into_iter().enumerate() {
            let selected = value == chosen;
            menu = menu.child(
                control(("usage-choice", i), Edit::Choose(k, value), cx)
                    .rounded_md()
                    .when(i == self.highlight, |s| s.bg(p.interaction.selected))
                    .px_2()
                    .py_2()
                    .flex_shrink_0()
                    .child(div().flex_1().truncate().child(text.clone()))
                    .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
                    .when(selected, |s| {
                        s.text_color(p.accent.text).child(glyph(I::Check, 14.))
                    }),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(dismiss_layer(
                "usage-dismiss",
                Do::UsageView(Edit::Close),
                cx,
            ))
            .child(
                anchored()
                    .anchor(Anchor::TopRight)
                    .attach(b, Anchor::BottomRight)
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
    }
}
impl Desk {
    pub(crate) fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        let v = &mut self.usage_view;
        if v.loading {
            return;
        }
        v.loading = true;
        v.failed = false;
        let today = Local::now().date_naive();
        let job = cx.background_executor().spawn(async move {
            let start = (today - Days::new(30)).and_hms_opt(0, 0, 0).unwrap();
            let since = Local.from_local_datetime(&start).earliest().map_or_else(
                || (start.and_utc() - Days::new(1)).timestamp_millis(),
                |t| t.timestamp_millis(),
            );
            usage_since(since)
        });
        cx.spawn(async move |desk, cx| {
            let result = job.await;
            let _ = desk.update(cx, |d, cx| {
                let v = &mut d.usage_view;
                v.loading = false;
                match result {
                    Err(_) => v.failed = true,
                    Ok(rows) => v.replace(today, rows, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    // Workspace shortcuts run before the focused input. Keep them in the top
    // layer, without capturing unmodified text keys in the request search.
    pub(crate) fn usage_modal_key(
        &mut self,
        k: &Keystroke,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let v = &mut self.usage_view;
        if !matches!(self.menu, Menu::Settings(Page::Usage))
            || (v.picker.is_none() && v.dialog.is_none())
        {
            return false;
        }
        let command = k.modifiers.control || k.modifiers.platform;
        let key = k.key.as_str();
        if key == "escape" {
            self.usage_action(Edit::Close, win, cx);
            return true;
        }
        if let Some((field, _)) = v.picker {
            let choices = v.options(field);
            let len = choices.len();
            match key {
                "up" | "down" | "tab" if !command => {
                    let back = key == "up" || (key == "tab" && k.modifiers.shift);
                    v.highlight = (v.highlight + if back { len - 1 } else { 1 }) % len;
                    v.option_scroll.scroll_to_item(v.highlight);
                    cx.notify();
                }
                "enter" | "space" if !command => {
                    if let Some((_, value)) = choices.into_iter().nth(v.highlight) {
                        self.usage_action(Edit::Choose(field, value), win, cx);
                    }
                }
                _ => {}
            }
            return true;
        }
        match key {
            "tab" => {
                if !command {
                    if k.modifiers.shift {
                        win.focus_prev(cx)
                    } else {
                        win.focus_next(cx)
                    }
                    if !v.modal_focus.contains_focused(win, cx) {
                        v.modal_focus.focus(win, cx);
                    }
                }
            }
            "f" if command => {
                if matches!(v.dialog, Some(Dialog::All)) {
                    v.query.update(cx, |i, cx| i.focus(win, cx));
                }
            }
            "," | "b" | "n" | "k" | "m" | "t" if command => {}
            _ => return false,
        }
        true
    }
    pub(crate) fn dismiss_usage(&mut self, cx: &mut Context<Self>) -> bool {
        let v = &mut self.usage_view;
        if v.picker.take().is_none() {
            if v.dialog.take().is_none() {
                return false;
            }
            v.previous = None;
        }
        cx.notify();
        true
    }
    pub(crate) fn usage_action(&mut self, e: Edit, win: &mut Window, cx: &mut Context<Self>) {
        let v = &mut self.usage_view;
        match e {
            Edit::Refresh => self.refresh_usage(cx),
            Edit::Close => {
                if v.picker.is_none()
                    && let Some(previous) = v.previous.take()
                {
                    previous.focus(win, cx);
                }
                self.dismiss_usage(cx);
            }
            Edit::Source(s) => {
                v.filter.source = s;
                v.rebuild();
            }
            Edit::Open(k, b) => {
                let chosen = v.selected(k).1;
                v.highlight = v
                    .options(k)
                    .iter()
                    .position(|(_, key)| *key == chosen)
                    .unwrap_or_default();
                v.option_scroll.scroll_to_item(v.highlight);
                v.picker = Some((k, b.get()));
            }
            Edit::Choose(k, value) => {
                v.picker = None;
                match k {
                    Field::Days => {
                        v.filter.days = match value.as_deref() {
                            Some("1") => 1,
                            Some("30") => 30,
                            _ => 7,
                        }
                    }
                    Field::Model => v.filter.model = value,
                    Field::Provider => v.filter.provider = value,
                    Field::Sort => {
                        v.filter.by_requests = value.is_some();
                        v.report.sort(v.filter.by_requests);
                    }
                    Field::Kind => {
                        v.kind = value;
                        v.search(cx);
                    }
                }
                if !matches!(k, Field::Sort | Field::Kind) {
                    v.rebuild();
                }
            }
            Edit::Series(i) => {
                if !v.hidden[i] && v.hidden.iter().filter(|&&b| !b).count() == 1 {
                    v.warning = Some(cx.spawn(async move |desk, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(2500))
                            .await;
                        let _ = desk.update(cx, |d, cx| {
                            d.usage_view.warning = None;
                            cx.notify();
                        });
                    }));
                } else {
                    v.warning = None;
                    v.hidden[i] = !v.hidden[i];
                }
            }
            Edit::Model(i) => {
                if let Some((model, _)) = v.report.models.get(i) {
                    v.collapsed.clear();
                    v.dialog = Some(Dialog::Model(model.clone()));
                    v.previous = win.focused(cx);
                    v.modal_focus.focus(win, cx);
                }
            }
            Edit::Group(i) => UsageView::toggle(&mut v.collapsed, i),
            Edit::All => {
                v.kind = None;
                v.expanded.clear();
                v.query.update(cx, |i, cx| {
                    i.set_placeholder(tr("Search model, source or provider"), win, cx);
                    i.set_value("", win, cx);
                });
                v.dialog = Some(Dialog::All);
                v.previous = win.focused(cx);
                v.query.update(cx, |i, cx| i.focus(win, cx));
                v.search(cx);
            }
            Edit::Expand(id, false) => UsageView::toggle(&mut v.recent, id),
            Edit::Expand(id, true) => {
                UsageView::toggle(&mut v.expanded, id);
                if let Ok(i) = v.matches.binary_search(&id) {
                    v.list.remeasure_items(i..i + 1);
                }
            }
        }
        cx.notify();
    }
    pub(crate) fn usage_page(&self, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let v = &self.usage_view;
        let mut tabs = row()
            .rounded(px(9.))
            .bg(p.surface.subtle)
            .p(px(3.))
            .gap(px(1.));
        for (i, (s, text)) in SOURCES.into_iter().enumerate() {
            tabs = tabs.child(
                control(("usage-source", i), Edit::Source(s), cx)
                    .flex_1()
                    .h(px(31.))
                    .rounded(px(7.))
                    .justify_center()
                    .text_color(p.foreground.secondary)
                    .when(s == v.filter.source, |e| {
                        e.bg(p.surface.elevated)
                            .shadow_sm()
                            .text_color(p.accent.text)
                    })
                    .child(div().truncate().child(tr(text))),
            );
        }
        let mut page = col()
            .flex_shrink_0()
            .w_full()
            .min_w_0()
            .text_color(p.foreground.primary)
            .text_size(px(13.))
            .child(tabs)
            .child(
                row()
                    .flex_wrap()
                    .gap(px(8.))
                    .mt(px(15.))
                    .mb(px(16.))
                    .children(
                        [Field::Days, Field::Model, Field::Provider].map(|k| v.select(k, cx)),
                    ),
            );
        if v.failed {
            page = page.child(
                row()
                    .justify_between()
                    .text_color(p.status.error)
                    .child(tr("Could not load usage."))
                    .child(
                        control("usage-retry", Edit::Refresh, cx)
                            .px_2()
                            .py_1()
                            .text_color(p.accent.text)
                            .child(tr("Retry")),
                    ),
            );
        }
        if v.report.ids.is_empty() {
            return if v.failed {
                page
            } else {
                page.child(empty(
                    if v.loading {
                        "Loading…"
                    } else {
                        "No requests match these filters."
                    },
                    p,
                ))
            };
        }
        page.child(v.summary(cx))
            .child(v.chart(cx))
            .child(v.distribution(cx))
            .child(v.recent_requests(cx))
    }
    pub(crate) fn usage_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let v = &self.usage_view;
        let p = cx.ink();
        if v.dialog.is_none() && v.picker.is_none() && v.warning.is_none() {
            return None;
        }
        let mut overlay = div().absolute().inset_0();
        if let Some(dialog) = &v.dialog {
            overlay = overlay.child(v.modal(dialog, cx));
        }
        if let Some((k, b)) = v.picker {
            overlay = overlay.child(v.dropdown(k, b, cx));
        }
        if v.warning.is_some() {
            overlay = overlay.child(
                row()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(relative(0.1))
                    .justify_center()
                    .child(
                        label(tr("Keep at least one series visible"), p.surface.elevated)
                            .bg(p.foreground.primary)
                            .rounded_lg()
                            .px_4()
                            .py_2(),
                    ),
            );
        }
        Some(overlay.into_any_element())
    }
}
