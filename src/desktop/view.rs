#[path = "personal_panel.rs"]
pub(super) mod personal_panel;
use super::*;
#[path = "session_status.rs"]
mod session_status;
use session_status::{Status, Summary};
#[path = "metrics_bar.rs"]
mod metrics_bar;
#[path = "right_bar.rs"]
mod right_bar;
#[path = "sidebars.rs"]
mod sidebars;
pub(super) use metrics_bar::Bar;
pub(super) use right_bar::{ProjectAction, Tools};
pub(super) use sidebars::{SidebarResize, drawer_needed};

// Host snapshots sort by updated, which advances on every streamed event.
// Remember the first timestamp seen for each running turn, not its latest output.
#[derive(Default)]
pub(super) struct SidebarOrder(HashMap<String, (Option<i64>, i64)>);

impl SidebarOrder {
    pub(super) fn refresh(&mut self, sessions: &[Session]) {
        let mut running = HashMap::new();
        for s in sessions
            .iter()
            .filter(|s| !s.personal && s.state == "running")
        {
            let start = self
                .0
                .get(&s.id)
                .filter(|(worker, _)| *worker == s.worker)
                .map_or(s.updated, |(_, at)| *at);
            running.insert(s.id.clone(), (s.worker, start));
        }
        self.0 = running;
    }

    fn rows<'a>(&self, sessions: &'a [Session]) -> Vec<&'a Session> {
        let mut rows: Vec<_> = sessions.iter().filter(|s| !s.personal).collect();
        if !self.0.is_empty() {
            rows.sort_by_key(|s| {
                let at = self.0.get(&s.id).map_or(s.updated, |(_, at)| *at);
                (std::cmp::Reverse((s.pinned, at)), &s.id)
            });
        }
        rows
    }
}

const PROJECT_PAGE: usize = 5;

#[derive(Default)]
pub(super) struct ProjectPages(HashMap<(usize, String), usize>);

impl ProjectPages {
    fn limit(&self, key: &(usize, String)) -> usize {
        self.0.get(key).copied().unwrap_or(PROJECT_PAGE)
    }

    pub(super) fn more(&mut self, key: (usize, String)) {
        *self.0.entry(key).or_insert(PROJECT_PAGE) += PROJECT_PAGE;
    }

    fn reveal(&mut self, key: (usize, String), index: usize) {
        if index >= self.limit(&key) {
            self.0
                .insert(key, (index / PROJECT_PAGE + 1) * PROJECT_PAGE);
        }
    }
}

// Keep the session tree out of metric ticks and popover repaints.
pub(super) struct Sidebar(pub(super) WeakEntity<Desk>, pub(super) Sweep);
impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0
            .update(cx, |desk, cx| desk.sidebar(&self.1, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}
use gpui_component::input::{Input, Textarea};
use gpui_kit_assets::IconName as I;

const DEFAULT_LEFT_WIDTH: f32 = 266.;
const PAGE_INSET: f32 = 12.;
const TOOLS_INSET: f32 = 5.;
const PAGE_RADIUS: f32 = 20.;

#[path = "cosmos_view.rs"]
mod cosmos_view;
#[path = "guide.rs"]
mod guide;
#[path = "task_dock.rs"]
pub(super) mod task_dock;

pub(crate) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(crate) fn col() -> Div {
    div().flex().flex_col()
}
fn grow() -> Div {
    div().flex_1().min_w_0()
}
fn mark(sz: f32) -> impl IntoElement {
    use std::sync::{Arc, LazyLock};
    static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../assets/cosmos.png").to_vec(),
        ))
    });
    img(LOGO.clone()).size(px(sz)).flex_shrink_0()
}
pub(crate) fn glyph(i: I, sz: f32) -> impl IntoElement {
    row().flex_shrink_0().text_size(px(sz)).child(i)
}
fn dot(color: Hsla) -> Div {
    div().size(px(7.)).rounded_full().bg(color).flex_shrink_0()
}
pub(crate) fn label(s: impl Into<SharedString>, color: Hsla) -> Div {
    div().text_size(px(12.)).text_color(color).child(s.into())
}
fn model_title(data: &Snapshot, name: &str) -> String {
    data.catalog.metadata.get(name).map_or_else(
        || name.to_owned(),
        |c| format!("{} · {}", c.provider, c.display),
    )
}
fn model_lines(data: &Snapshot, name: &str, p: &Ink) -> Div {
    let mut lines = col().min_w_0().flex_1();
    if let Some(c) = data.catalog.metadata.get(name) {
        let n = |v: Option<u64>| v.map_or("—".into(), |n| n.to_string());
        lines = lines
            .child(div().truncate().child(model_title(data, name)))
            .child(
                label(
                    format!(
                        "{} {}{}   ·   {} {}   {}",
                        tr("Context"),
                        n(c.window()),
                        c.maximum
                            .filter(|_| c.reported_maximum)
                            .map_or(String::new(), |v| format!(" ({} {v})", tr("max"))),
                        tr("Output"),
                        n(c.output),
                        if c.vision { tr("Image") } else { "" }
                    ),
                    p.foreground.secondary,
                )
                .truncate(),
            );
    } else {
        lines = lines.child(name.to_owned());
    }
    lines
}
fn leaf(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}
fn clock(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}
fn session_title(name: &str) -> String {
    if name == "New session" {
        tr(name).into()
    } else {
        timeline::single_line(name)
    }
}
fn activity(text: &str) -> String {
    let action = text.split("  ").next().unwrap_or_default();
    timeline::single_line(conversation::tool_name(action).1)
}
fn sidebar_time(ms: i64) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_millis(ms) else {
        return String::new();
    };
    let time = time.with_timezone(&chrono::Local);
    match (chrono::Local::now().date_naive() - time.date_naive()).num_days() {
        0 => time.format("%H:%M").to_string(),
        1 => tr("Yesterday").to_owned(),
        _ => time.format("%m/%d").to_string(),
    }
}
fn age(ms: i64) -> String {
    let d = (chrono::Utc::now().timestamp_millis() - ms) / 1000;
    match d {
        ..60 => tr("now").into(),
        60..3600 => format!("{}{}", d / 60, tr("m")),
        3600..86400 => format!("{}{}", d / 3600, tr("h")),
        _ => format!("{}{}", d / 86400, tr("d")),
    }
}
fn action_row(id: impl Into<ElementId>, action: Do, cx: &Context<Desk>) -> Stateful<Div> {
    row().id(id).on_click(cx.listener(move |desk, _, win, cx| {
        cx.stop_propagation();
        desk.act(action.clone(), win, cx);
    }))
}
pub(crate) fn click(id: impl Into<ElementId>, action: Do, cx: &Context<Desk>) -> Stateful<Div> {
    action_row(id, action, cx)
        .active(|d| d.bg(cx.ink().interaction.pressed))
        .cursor_pointer()
}
// A button's pressed background would flash across the entire window.
pub(crate) fn dismiss_layer(
    id: impl Into<ElementId>,
    action: Do,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    action_row(id, action, cx)
        .absolute()
        .inset_0()
        .cursor_default()
}
impl Desk {
    fn settings_button(&self, mini: bool, cx: &Context<Self>) -> Stateful<Div> {
        self.button(
            if mini { "settings-mini" } else { "settings" },
            I::Settings,
            if mini { "" } else { "Settings" },
            Do::Upgrade(updates::Action::Open),
            cx,
        )
        .relative()
        .when(!mini, |d| d.w_full().justify_start())
        .when(self.update_notice(), |d| {
            d.child(
                div()
                    .size(px(6.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(cx.ink().status.success)
                    .when(mini, |d| d.absolute().top(px(3.)).right(px(3.))),
            )
        })
    }
    pub(crate) fn button(
        &self,
        id: impl Into<ElementId>,
        icon: I,
        text: &str,
        action: Do,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        let tip = match icon {
            I::House => "Cosmos",
            I::Plus | I::HousePlus if matches!(action, Do::NewPersonal) => "New chat",
            I::Undo2 if matches!(action, Do::Select(..)) => "Source chat",
            I::Plus if matches!(action, Do::File(_)) => "Delegation access",
            I::Plus if matches!(action, Do::Attach) => tr("Attach files by reference"),
            I::Plus if matches!(action, Do::Project(_)) => "Stage",
            I::Plus if matches!(action, Do::Open(Menu::Actions)) => "Session actions",
            I::Plus => "New session",
            I::Pencil if matches!(action, Do::Open(Menu::Rename(..))) => "Rename session",
            I::Trash => "Delete session",
            I::Settings => "Settings",
            I::PanelRight => "Toggle right sidebar",
            I::Files => "Explorer",
            I::GitBranch => "Source Control",
            I::RefreshCw if matches!(action, Do::Project(_)) => "Refresh",
            I::Copy if matches!(action, Do::Project(_)) => "Copy path",
            I::FolderOpen if matches!(action, Do::Project(_)) => "Reveal in file manager",
            I::Minus if matches!(action, Do::Project(_)) => "Unstage",
            I::Pin if matches!(action, Do::PinPersonal) => {
                if self.prefs.personal_pinned {
                    "Unpin personal project"
                } else {
                    "Pin personal project"
                }
            }
            I::PanelLeft => "Toggle sidebar",
            I::Search => "Find session",
            I::LayoutGrid => "All workspaces",
            I::Command | I::Ellipsis => "Session actions",
            I::Square => "Stop",
            I::Clock => "After completion",
            I::Undo2 => "Recall",
            I::ArrowLeftRight => "Switch delivery",
            I::SlidersHorizontal if matches!(action, Do::Open(Menu::Effort)) => "Reasoning",
            I::Copy if matches!(action, Do::Colors(ColorAction::Copy(_))) => "Copy to theme folder",
            I::Copy => "Copy",
            I::GitFork => "Conversation Tree",
            I::ArrowDown => "Jump to latest",
            I::RefreshCw => "Reload host configuration",
            I::X => "Dismiss",
            _ => "",
        };
        let hover_color = if matches!(icon, I::Trash) {
            p.status.error
        } else {
            p.foreground.primary
        };
        click(id, action, cx)
            .when(text.is_empty() && !tip.is_empty(), |d| {
                d.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tr(tip)).build(w, cx))
            })
            .flex_shrink_0()
            .justify_center()
            .h(px(30.))
            .px_2()
            .gap_2()
            .rounded_md()
            .text_color(p.foreground.secondary)
            .text_size(px(13.))
            .hover(move |d| d.bg(p.interaction.hover).text_color(hover_color))
            .child(glyph(icon, 15.))
            .when(!text.is_empty(), |d| {
                d.child(div().min_w_0().truncate().child(tr(text).to_owned()))
            })
    }
    pub(crate) fn primary(
        &self,
        id: &'static str,
        icon: I,
        text: &str,
        action: Do,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        click(id, action, cx)
            .h(px(32.))
            .px_3()
            .gap_2()
            .rounded_lg()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .bg(p.accent.fill)
            .text_color(p.accent.on_fill)
            .hover(|d| d.bg(p.accent.fill_hover))
            .active(|d| d.bg(p.accent.fill_pressed))
            .child(glyph(icon, 16.))
            .when(!text.is_empty(), |d| d.child(tr(text).to_owned()))
    }
    fn find_sessions(&self, value: &str) -> Vec<(I, String, Do)> {
        let mut matches = Vec::new();
        let query = value.to_lowercase();
        let project = self.personal_project_name();
        for s in self
            .global_session()
            .into_iter()
            .chain(self.personal_topics())
        {
            let title = self.personal_session_title(s);
            if format!("{project} {title} {}", s.title)
                .to_lowercase()
                .contains(&query)
            {
                matches.push((
                    I::MessageSquare,
                    format!("{project}   /   {title}"),
                    Do::Select(0, s.id.clone()),
                ));
                if matches.len() == 30 {
                    break;
                }
            }
        }
        for (n, m) in self.machines.iter().enumerate() {
            let mut seen = HashSet::new();
            for s in m
                .data
                .sessions
                .iter()
                .filter(|s| !s.personal)
                .chain(self.blank_projects(n))
                .filter(|s| {
                    seen.insert(&s.id)
                        && format!("{} {}", s.path, s.title)
                            .to_lowercase()
                            .contains(&query)
                })
                .take(30)
            {
                matches.push((
                    I::MessageSquare,
                    format!("{}   /   {}", leaf(&s.path), session_title(&s.title)),
                    Do::Select(n, s.id.clone()),
                ));
            }
        }
        matches
    }
    fn projects(&self, n: usize) -> impl Iterator<Item = &String> {
        self.project_paths(n, self.machines[n].data.sessions.iter())
    }
    fn project_paths<'a>(
        &'a self,
        n: usize,
        sessions: impl Iterator<Item = &'a Session>,
    ) -> impl Iterator<Item = &'a String> {
        let mut paths = HashSet::new();
        sessions
            .chain(self.blank_projects(n))
            .filter(|s| !s.personal)
            .map(|s| &s.path)
            .chain(&self.machines[n].data.workspaces)
            .filter(move |path| paths.insert(*path))
    }
    fn status(&self, n: usize, s: &Session) -> Status {
        Status::resolve(
            s,
            self.machines[n].online,
            self.prefs.seen.get(&s.id).copied(),
        )
    }
    fn session_row(
        &self,
        n: usize,
        item: &Session,
        clock: &Sweep,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        let blank = if item.personal {
            self.blanks.find(&item.id)
        } else {
            self.blank().filter(|d| d.session.id == item.id)
        };
        let global = n == 0 && item.personal && self.identity.main_id == item.id;
        let editable = !global
            && match blank {
                Some(d) => item.personal && !d.sending && !self.blanks.read_only,
                None => self.machines[n].online,
            };
        let selected = self.host == n && self.id == item.id;
        let state = self.status(n, item);
        let tint = state.color(p);
        let color = if selected {
            p.interaction.selected_foreground
        } else {
            p.foreground.primary
        };
        let icon = if item.pinned && state == Status::Idle {
            I::Pin
        } else {
            state.icon()
        };
        let title = if item.personal {
            self.personal_session_title(item)
        } else {
            session_title(&item.title)
        };
        click(
            format!("session-{n}-{}", item.id),
            Do::Select(n, item.id.clone()),
            cx,
        )
        .group("session-row")
        .flex_shrink_0()
        .h(px(35.))
        .pl(px(if item.personal { 16. } else { 32. }))
        .pr(px(10.))
        .rounded_md()
        .gap_2()
        .text_size(px(14.))
        .text_color(color)
        .relative()
        .when(global, |d| {
            d.h(px(46.))
                .my(px(7.))
                .rounded(px(12.))
                .border_1()
                .border_color(if selected {
                    p.accent.text
                } else {
                    p.border.default
                })
                .bg(p.surface.elevated)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(selected, |d| {
            d.bg(p.interaction.selected)
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!selected, |d| d.hover(move |e| e.bg(p.interaction.hover)))
        .when(state.active(), |d| d.child(state.tide(clock.clone())))
        .when(state != Status::Idle, |d| {
            d.tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(tr(state.title())).build(w, cx)
            })
        })
        .when(global, |d| {
            d.child(
                row()
                    .text_color(p.accent.text)
                    .child(glyph(I::Sparkles, 17.)),
            )
        })
        .child(grow().truncate().child(title))
        .child(
            row()
                .gap_1()
                .flex_shrink_0()
                .when(editable, |d| {
                    d.group_hover("session-row", |d| d.invisible())
                })
                .when(state != Status::Idle || (item.pinned && !global), |d| {
                    d.text_color(tint).child(if state == Status::Running {
                        gpui::svg()
                            .path(icon.path())
                            .size(px(14.))
                            .flex_shrink_0()
                            .text_color(tint)
                            .with_timed_transformation(gpui::TimedTransformation::rotation(
                                std::time::Duration::from_secs(1),
                                gpui::Transformation::default(),
                            ))
                            .into_any_element()
                    } else {
                        glyph(icon, 14.).into_any_element()
                    })
                })
                .when(
                    item.queued > 0 || (state == Status::Idle && (global || blank.is_none())),
                    |d| {
                        let text = if item.queued > 0 {
                            format!("+{}", item.queued)
                        } else if global {
                            tr("Chat anytime").to_owned()
                        } else {
                            sidebar_time(item.updated)
                        };
                        d.child(
                            label(text, if selected { color } else { p.foreground.muted })
                                .text_size(px(11.)),
                        )
                    },
                )
                .when(global, |d| {
                    d.child(
                        row()
                            .text_color(p.accent.text)
                            .child(glyph(I::ChevronRight, 13.)),
                    )
                }),
        )
        .when(editable, |d| {
            d.child(
                row()
                    .bg(if selected {
                        p.surface.base.blend(p.interaction.selected)
                    } else {
                        p.surface.base.blend(p.interaction.hover)
                    })
                    .absolute()
                    .right_1()
                    .invisible()
                    .group_hover("session-row", |d| d.visible())
                    .child(
                        self.button(
                            format!("rename-{n}-{}", item.id),
                            I::Pencil,
                            "",
                            Do::Open(Menu::Rename(n, item.id.clone())),
                            cx,
                        )
                        .px_1()
                        .h(px(26.)),
                    )
                    .child(
                        self.button(
                            format!("delete-{n}-{}", item.id),
                            I::Trash,
                            "",
                            Do::Open(Menu::Delete(n, item.id.clone(), item.last)),
                            cx,
                        )
                        .px_1()
                        .h(px(26.)),
                    ),
            )
        })
    }
    // Only explicit navigation should reopen a group. Snapshot refreshes and
    // status animations must respect a manual collapse of the current project.
    pub(super) fn reveal_sidebar_group(&mut self) {
        if let Some(s) = self.current() {
            let group = if s.personal {
                cosmos_view::personal_group_key()
            } else {
                (self.host, s.path.clone())
            };
            self.collapsed.remove(&group);
        }
    }
    fn sidebar(&mut self, clock: &Sweep, cx: &mut Context<Self>) -> AnyElement {
        if self.personal() && !self.main_chat() {
            let active = self.personal_topics().position(|s| s.id == self.id);
            if let Some(index) = active {
                self.project_pages
                    .reveal(cosmos_view::personal_group_key(), index);
            }
        }
        let mut personal = Some(self.personal_group(clock, cx));
        let fixed = if self.prefs.personal_pinned {
            personal.take()
        } else {
            None
        };
        let p = cx.ink();
        let mut tree = col()
            .id("tree")
            .track_scroll(&self.project_scroll)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .px(px(14.))
            .children(personal);
        for (n, m) in self.machines.iter().enumerate() {
            let host = &self.hosts[n];
            let counts: Summary = m
                .data
                .sessions
                .iter()
                .filter(|s| !s.personal)
                .map(|s| self.status(n, s))
                .collect();
            tree = tree.child(
                row()
                    .h(px(35.))
                    .flex_shrink_0()
                    .mt_4()
                    .gap_1()
                    .pl_2()
                    .child(dot(if m.online {
                        p.status.success
                    } else {
                        p.foreground.muted
                    }))
                    .child(
                        grow()
                            .pl_1()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if n == 0 {
                                tr("This computer").into()
                            } else {
                                host.name.clone()
                            }),
                    )
                    .when(counts.waiting > 0, |d| {
                        d.child(label(
                            format!("{} {}", counts.waiting, tr("Awaiting reply")),
                            Status::Waiting.color(p),
                        ))
                    })
                    .when(counts.running > 0, |d| {
                        d.child(label(
                            format!("{} {}", counts.running, tr("running")),
                            Status::Running.color(p),
                        ))
                    })
                    .child(self.button(("plus", n), I::Plus, "", Do::HostNew(n), cx)),
            );
            if let Some(message) = m.remote.notice(self.remote_policy(n))
                && (self.remote_policy(n) != cosmos_agent::transport::UpdatePolicy::Manual
                    || m.remote.updating
                    || !m.online)
            {
                tree = tree.child(
                    click(
                        ("remote-update", n),
                        Do::Open(Menu::Settings(Page::Updates)),
                        cx,
                    )
                    .px_2()
                    .py_1()
                    .gap_1()
                    .rounded_md()
                    .hover(|d| d.bg(p.interaction.hover))
                    .child(glyph(I::RefreshCw, 13.))
                    .child(label(tr(message), p.accent.text).truncate()),
                );
            }
            if !m.online {
                tree = tree.child(
                    label(
                        if m.error.is_empty() {
                            m.status().into()
                        } else {
                            clip(&diagnostic(&m.error), 220)
                        },
                        if m.error.is_empty() {
                            p.foreground.secondary
                        } else {
                            p.status.error
                        },
                    )
                    .px_2()
                    .pb_2(),
                );
            }
            if !m.error.is_empty() {
                tree = tree.child(self.button(
                    ("retry-host", n),
                    I::RefreshCw,
                    "Retry",
                    Do::Retry(n),
                    cx,
                ));
            }
            let ordered = m.sidebar_order.rows(&m.data.sessions);
            // Reveal selections using the same order as the paginated rows.
            if n == self.host
                && let Some(active) = ordered.iter().find(|s| s.id == self.id)
            {
                let index = ordered
                    .iter()
                    .take_while(|s| s.id != self.id)
                    .filter(|s| s.path == active.path)
                    .count();
                self.project_pages.reveal((n, active.path.clone()), index);
            }
            let blank = self.blank().filter(|_| n == self.host).map(|d| &d.session);
            for path in self.project_paths(n, ordered.iter().copied()) {
                let project = (n, path.clone());
                let folded = self.collapsed.contains(&project);
                let sessions = ordered.iter().copied().filter(|v| v.path == *path);
                let badge = if folded {
                    sessions
                        .clone()
                        .map(|v| self.status(n, v))
                        .collect::<Summary>()
                        .badge()
                } else {
                    None
                };
                let key = format!("group-{n}-{}", path);
                tree = tree.child(
                    click(key, Do::ToggleGroup(n, path.clone()), cx)
                        .pl_3()
                        .flex_shrink_0()
                        .h(px(35.))
                        .rounded_md()
                        .gap_2()
                        .text_size(px(14.))
                        .text_color(p.foreground.primary)
                        .hover(move |d| d.bg(p.interaction.hover))
                        .child(glyph(if folded { I::Folder } else { I::FolderOpen }, 15.))
                        .child(
                            grow()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(leaf(path)),
                        )
                        .when_some(badge, |d, (status, count, key)| {
                            let color = status.color(p);
                            d.child(
                                label(format!("{} {count}", tr(key)), color)
                                    .text_size(px(11.))
                                    .px_1()
                                    .rounded_md()
                                    .bg(color.alpha(0.12)),
                            )
                        })
                        .child(self.button(
                            format!("new-{n}-{path}"),
                            I::Plus,
                            "",
                            Do::Create(n, path.clone()),
                            cx,
                        )),
                );
                if folded {
                    continue;
                }
                let mut rows = blank
                    .into_iter()
                    .filter(|v| !v.personal && v.path == *path)
                    .chain(sessions);
                for item in rows.by_ref().take(self.project_pages.limit(&project)) {
                    tree = tree.child(self.session_row(n, item, clock, cx));
                }
                if rows.next().is_some() {
                    tree = tree.child(
                        self.button(
                            format!("more-{n}-{path}"),
                            I::ChevronDown,
                            "Show more",
                            Do::ShowMore(n, project.1),
                            cx,
                        )
                        .ml_3()
                        .justify_start()
                        .text_size(px(12.))
                        .text_color(p.foreground.muted),
                    );
                }
            }
        }
        tree = tree.when(
            !self
                .machines
                .iter()
                .any(|m| m.data.sessions.iter().any(|s| !s.personal)),
            |d| {
                d.child(
                    col()
                        .px_3()
                        .child(
                            self.button("first-folder", I::FolderOpen, "Open folder", Do::Pick, cx)
                                .justify_start(),
                        )
                        .child(
                            self.button(
                                "first-host",
                                I::Server,
                                "Connect over SSH",
                                Do::Open(Menu::Settings(Page::Hosts)),
                                cx,
                            )
                            .justify_start(),
                        ),
                )
            },
        );
        col()
            .size_full()
            .flex_shrink_0()
            .child(
                self.button(
                    "search",
                    I::Search,
                    "Find session",
                    Do::Open(Menu::Find),
                    cx,
                )
                .mx(px(17.))
                .mb_4()
                .px(px(10.))
                .h(px(35.))
                .rounded_lg()
                .border_1()
                .border_color(p.border.default)
                .justify_start()
                .child(grow())
                .child(label(
                    if cfg!(target_os = "macos") {
                        "⌘ K"
                    } else {
                        "Ctrl K"
                    },
                    p.foreground.muted,
                )),
            )
            .when_some(fixed, |d, panel| {
                d.child(panel.mx(px(14.)).max_h(relative(0.55)))
            })
            .child(tree)
            .child(
                row()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .child(self.settings_button(false, cx)),
            )
            .into_any_element()
    }
    fn overview(&self, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        let mut all: Vec<_> = self
            .machines
            .iter()
            .enumerate()
            .flat_map(|(n, m)| {
                m.data
                    .sessions
                    .iter()
                    .filter(|s| !s.personal)
                    .map(move |s| (n, s, self.status(n, s)))
            })
            .collect();
        all.sort_by_key(|(_, s, state)| {
            (
                *state != Status::Waiting,
                !state.active(),
                !s.pinned,
                -s.updated,
            )
        });
        let counts: Summary = all.iter().map(|(_, _, state)| *state).collect();
        let live = counts.running;
        let waiting = if counts.waiting > 0 {
            format!("{} {}   /   ", counts.waiting, tr("Awaiting reply"))
        } else {
            String::new()
        };
        let mut content=col().max_w(px(760.)).w_full().gap_2().pb_12().pt(px(62.))
            .child(row().gap_2().child(mark(26.)).child(label(tr("COSMOS   /   OVERVIEW"),p.accent.text).font_weight(FontWeight::SEMIBOLD)))
            .child(div().mt_3().text_size(px(31.)).font_weight(FontWeight::MEDIUM).child(if all.is_empty(){tr("Where shall we work?")}else{tr("Across your workspaces")}))
            .child(div().text_size(px(15.)).text_color(p.foreground.secondary).child(if all.is_empty(){tr("Choose a project to start. Your sessions stay on the machine that runs them.").into()}else{{let online=self.machines.iter().filter(|m|m.online).count();format!("{online} {}   /   {waiting}{live} {}   /   {} {}",tr("online"),tr("running"),all.len(),tr("sessions"))}}))
            .child(row().mt_4().mb_8().gap_2().flex_wrap().when(all.iter().any(|(_,s,_)|!s.personal),|d|d.child(self.primary("batch",I::Layers,"Run across projects",Do::Open(Menu::Dispatch),cx))).child(self.button("open",I::FolderOpen,"Open folder",Do::Pick,cx)).child(self.button("ssh",I::Server,"Connect over SSH",Do::Open(Menu::Settings(Page::Hosts)),cx)));
        if all.is_empty() {
            for (i, (icon, title, body)) in [
                (
                    I::SlidersHorizontal,
                    "Choose a model",
                    "Connect OpenAI, DeepSeek or a local model.",
                ),
                (
                    I::Terminal,
                    "Work directly",
                    "Tools operate with your OS permissions, without approval prompts.",
                ),
                (
                    I::Layers,
                    "Keep going",
                    "Close the window and return later. The host keeps working.",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                content = content.child(
                    click(
                        ("tip", i),
                        Do::Open(if i == 0 {
                            Menu::Settings(Page::Models)
                        } else {
                            Menu::Settings(Page::General)
                        }),
                        cx,
                    )
                    .w_full()
                    .gap_4()
                    .py_4()
                    .border_t_1()
                    .border_color(p.border.default)
                    .child(div().text_color(p.accent.text).child(glyph(icon, 18.)))
                    .child(
                        col()
                            .gap_1()
                            .flex_1()
                            .child(div().font_weight(FontWeight::MEDIUM).child(tr(title)))
                            .child(label(tr(body), p.foreground.secondary).text_size(px(13.))),
                    )
                    .child(glyph(I::ChevronRight, 14.)),
                );
            }
        } else {
            for (n, s, state) in all {
                content = content.child(
                    click(
                        format!("overview-{}", s.id),
                        Do::Select(n, s.id.clone()),
                        cx,
                    )
                    .rounded_lg()
                    .border_1()
                    .border_color(p.border.default)
                    .bg(p.surface.elevated)
                    .px_4()
                    .py_3()
                    .gap_3()
                    .hover(move |d| d.bg(p.interaction.hover))
                    .child(
                        row()
                            .text_color(state.color(p))
                            .child(glyph(state.icon(), 16.)),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(session_title(&s.title)),
                            )
                            .child(label(
                                format!(
                                    "{}  /  {}   ·   {}",
                                    if n == 0 {
                                        tr("This computer")
                                    } else {
                                        &self.hosts[n].name
                                    },
                                    if s.personal {
                                        tr("Cosmos").to_owned()
                                    } else {
                                        leaf(&s.path)
                                    },
                                    model_title(&self.machines[n].data, &s.model)
                                ),
                                p.foreground.secondary,
                            )),
                    )
                    .when(state == Status::Running && !s.activity.is_empty(), |d| {
                        d.child(
                            label(activity(&s.activity), state.color(p))
                                .truncate()
                                .max_w(relative(0.32)),
                        )
                    })
                    .child(label(tr(state.title()), state.color(p)))
                    .child(
                        label(age(s.updated), p.foreground.muted)
                            .w(px(44.))
                            .text_right(),
                    ),
                );
            }
        }
        div()
            .id("overview")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_8()
            .child(row().justify_center().child(content))
            .into_any_element()
    }
}
#[path = "conversation.rs"]
mod conversation;
#[path = "navigation.rs"]
mod navigation;
#[path = "sweep.rs"]
mod sweep;
pub(super) use sweep::Sweep;
#[path = "model_menu.rs"]
mod model_menu;
#[path = "settings_view.rs"]
mod settings_view;
pub(crate) use model_menu::ModelMenu;
#[path = "tree_view.rs"]
mod tree_view;
#[path = "workspace.rs"]
mod workspace;
fn mono() -> &'static str {
    if cfg!(windows) {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "monospace"
    }
}

fn agent_icon(id: &str) -> I {
    match id {
        "cell" => I::Atom,
        "pi" => I::Terminal,
        "codex" => I::Boxes,
        "claude" => I::Star,
        _ => I::Orbit,
    }
}

#[cfg(test)]
mod sidebar_order_tests {
    use super::{Session, SidebarOrder};

    fn running(id: &str, path: &str, updated: i64) -> Session {
        Session {
            id: id.into(),
            path: path.into(),
            state: "running".into(),
            worker: Some(1),
            updated,
            ..Default::default()
        }
    }

    fn ids(order: &mut SidebarOrder, sessions: &[Session]) -> Vec<String> {
        order.refresh(sessions);
        order.rows(sessions).iter().map(|s| s.id.clone()).collect()
    }

    #[test]
    fn interleaved_output_keeps_projects_and_sibling_rows_stable() {
        let mut order = SidebarOrder::default();
        let mut sessions = [
            running("a", "app", 2),
            running("b", "lib", 2),
            running("c", "app", 1),
        ];
        assert_eq!(ids(&mut order, &sessions), ["a", "b", "c"]);
        for time in 3..9 {
            sessions.rotate_right(1);
            sessions[0].updated = time;
            assert_eq!(ids(&mut order, &sessions), ["a", "b", "c"]);
        }
    }

    #[test]
    fn new_turns_pins_and_completion_still_change_order() {
        let mut order = SidebarOrder::default();
        let mut sessions = [running("a", "app", 2), running("b", "lib", 1)];
        order.refresh(&sessions);
        sessions[1].worker = Some(2);
        sessions[1].updated = 3;
        assert_eq!(ids(&mut order, &sessions), ["b", "a"]);
        sessions[0].pinned = true;
        assert_eq!(ids(&mut order, &sessions), ["a", "b"]);
        sessions[0].pinned = false;
        sessions[0].state = "idle".into();
        sessions[0].updated = 4;
        assert_eq!(ids(&mut order, &sessions), ["a", "b"]);
    }
}

#[cfg(test)]
mod pagination_tests {
    use super::ProjectPages;

    #[test]
    fn project_pages_grow_independently_and_keep_revealed_selections() {
        let mut pages = ProjectPages::default();
        let key = (0, String::from("app"));
        assert_eq!(pages.limit(&key), 5);
        pages.more(key.clone());
        assert_eq!(pages.limit(&key), 10);
        pages.more(key.clone());
        assert_eq!(pages.limit(&key), 15);
        pages.reveal(key.clone(), 15);
        pages.reveal(key.clone(), 0);
        assert_eq!(pages.limit(&key), 20);
        assert_eq!(pages.limit(&(1, String::from("app"))), 5);
        assert_eq!(pages.limit(&(0, String::from("lib"))), 5);
    }
}
