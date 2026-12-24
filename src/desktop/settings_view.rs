//! Settings use the same surface, text, colors and commands as the workspace.
use super::*;
use crate::settings::{ChannelKey, ModelPage, QuickChange};
use std::{cell::Cell, rc::Rc};
#[path = "settings_accounts.rs"]
mod accounts;
#[path = "settings_agents.rs"]
mod agents;
#[path = "appearance_view.rs"]
mod appearance;
#[path = "model_center.rs"]
mod model_center;
#[path = "remote_view.rs"]
mod remote_view;
#[path = "settings_subagents.rs"]
mod subagents;
#[path = "update_view.rs"]
mod update_view;

const MODEL_FILTERS: [&str; 5] = ["All models", "Favorites", "Enabled", "Hidden", "Disabled"];
fn stack() -> Div {
    col().flex_shrink_0().min_w_0()
}
fn line() -> Div {
    row().flex_shrink_0().min_w_0().gap_3()
}
fn text(s: impl Into<SharedString>) -> Div {
    div().min_w_0().text_size(px(14.)).child(s.into())
}
fn heading(s: &'static str, p: &Ink) -> Div {
    text(tr(s)).text_color(p.foreground.secondary)
}
fn command(
    id: impl Into<ElementId>,
    title: &str,
    action: Do,
    p: &Ink,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    click(id, action, cx)
        .flex_shrink_0()
        .max_w_full()
        .h(px(36.))
        .rounded_lg()
        .border_1()
        .border_color(p.border.default)
        .px_3()
        .gap_2()
        .text_size(px(13.))
        .justify_center()
        .hover(move |s| s.bg(p.interaction.hover))
        .child(div().truncate().child(tr(title).to_owned()))
}
fn action(
    id: impl Into<ElementId>,
    title: &str,
    a: Do,
    p: &Ink,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    click(id, a, cx)
        .py_1()
        .px_2()
        .rounded_md()
        .text_size(px(13.))
        .text_color(p.accent.text)
        .hover(move |s| s.bg(p.interaction.hover))
        .child(tr(title).to_owned())
}
fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    a: Setting,
    p: &Ink,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    click(id, Do::Setting(a), cx)
        .h(px(21.))
        .w(px(35.))
        .flex_shrink_0()
        .rounded_full()
        .p(px(3.))
        .bg(if on {
            p.accent.fill
        } else {
            p.foreground.muted
        }
        .opacity(if on { 1. } else { 0.62 }))
        .when(on, |s| s.justify_end())
        .hover(|s| s.opacity(0.87))
        .child(
            div()
                .size(px(15.))
                .rounded_full()
                .bg(if on {
                    p.accent.on_fill
                } else {
                    p.surface.elevated
                })
                .shadow_sm(),
        )
}
fn picker(kind: Picker, value: &str, p: &Ink, cx: &Context<Desk>) -> Div {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let anchor = bounds.clone();
    let trigger = row()
        .id(("setting-select", kind as usize))
        .cursor_pointer()
        .px_2()
        .gap_3()
        .h(px(
            if matches!(
                kind,
                Picker::Host
                    | Picker::Model
                    | Picker::Visibility
                    | Picker::TitleModel
                    | Picker::SubagentLimit
                    | Picker::SubagentModel
                    | Picker::SubagentEffort
                    | Picker::TitleEffort
            ) {
                32.
            } else {
                40.
            },
        ))
        .max_w_full()
        .rounded_lg()
        .border_1()
        .border_color(p.border.default)
        .hover(move |s| s.bg(p.interaction.hover))
        .on_click(cx.listener(move |d, _, w, cx| {
            d.focus.focus(w, cx);
            d.settings.picker = Some((kind, anchor.get()));
            cx.stop_propagation();
            cx.notify();
        }))
        .child(text(value.to_owned()).truncate())
        .child(
            div()
                .text_color(p.foreground.secondary)
                .child(glyph(I::ChevronsUpDown, 14.)),
        );
    div()
        .max_w(relative(0.6))
        .on_children_prepainted(move |b, _, _| {
            if let Some(b) = b.first() {
                bounds.set(*b)
            }
        })
        .child(trigger)
}

// The groups themselves are the search index. Only public labels, aliases and
// explicitly provided display names are searched; never input values or secrets.
struct Group<'a> {
    page: Page,
    title: &'static str,
    query: &'a str,
    rows: Vec<AnyElement>,
}
impl<'a> Group<'a> {
    fn new(page: Page, title: &'static str, query: &'a str) -> Self {
        Self {
            page,
            title,
            query,
            rows: vec![],
        }
    }
    fn matches(&self, keys: &[&str]) -> bool {
        self.matches_row("", keys)
    }
    fn matches_row(&self, label: &str, keys: &[&str]) -> bool {
        self.query.is_empty()
            || self.query.split_whitespace().all(|word| {
                [self.page.title(), self.title, label]
                    .into_iter()
                    .chain(keys.iter().copied())
                    .any(|s| s.to_lowercase().contains(word) || tr(s).to_lowercase().contains(word))
            })
    }
    fn push(&mut self, item: impl IntoElement) {
        self.rows.push(item.into_any_element());
    }
    fn setting(&mut self, key: &'static str, aliases: &[&str], control: impl IntoElement) {
        if self.matches_row(key, aliases) {
            self.push(
                line()
                    .min_h(px(58.))
                    .py_2()
                    .child(text(tr(key)).flex_1())
                    .child(control),
            );
        }
    }
    fn render(self, p: &Ink) -> Option<Div> {
        if self.rows.is_empty() {
            return None;
        }
        let mut group = stack().when(!self.title.is_empty(), |g| {
            g.child(heading(self.title, p).mb_1())
        });
        for (n, r) in self.rows.into_iter().enumerate() {
            group = group.child(
                div()
                    .min_w_0()
                    .flex_shrink_0()
                    .when(n != 0, |s| s.border_t_1().border_color(p.border.default))
                    .child(r),
            );
        }
        Some(group)
    }
}
fn personal_match(page: Page, q: &str) -> bool {
    let labels: &[&str] = match page {
        Page::Cosmos => &[
            "Identity",
            "Personalization",
            "Name and avatar",
            "Blobatar",
            "Default model",
            "Reasoning",
            "Reply preference",
            "Natural",
            "Concise",
            "Detailed",
            "Reduce motion",
            "Preview avatar states",
        ],
        Page::Memory => &[
            "New folder",
            "Documents",
            "Memory index",
            "Working notes",
            "Edit memory",
            "Delete memory",
            "Memory changes",
        ],
        Page::Context => &[
            "Organize context now",
            "Reset context",
            "Input budget threshold",
            "Context length",
            "Idle time",
            "Recent turns",
            "Automatic organization",
        ],
        Page::Usage => &[
            "Request diagnostics",
            "Model",
            "Provider",
            "Coding Agent",
            "Cache hit rate",
            "Cache reads",
            "Usage trend",
            "Tokens",
        ],
        Page::Delegation => &[
            "Host",
            "Choose route",
            "Reasoning",
            "Inherit",
            "Fixed",
            "Auto",
            "Lightweight",
            "Regular",
            "Complex",
        ],
        _ => return false,
    };
    Group::new(page, "Personal Agent", q).matches(labels)
}
impl Desk {
    fn version_group<'a>(&self, q: &'a str, cx: &Context<Self>) -> Group<'a> {
        use updates::Action as A;
        let p = cx.ink();
        let u = &self.updates;
        let mut g = Group::new(Page::Updates, "", q);
        if !g.matches(&[
            "Cosmos Desktop",
            "Version & updates",
            "Current version",
            "Check for updates",
            "Build",
            "Build information",
            "Protocol",
            "Restart and update",
            "Update now",
            "Download update",
            "Release notes",
        ]) {
            return g;
        }
        let title = if let Some(v) = &u.version {
            let phase = if u.progress.is_some() {
                "Downloading"
            } else if u.ready() {
                "Update ready"
            } else {
                "New version"
            };
            format!("{} v{v}", tr(phase))
        } else {
            "Cosmos Desktop".to_owned()
        };
        let mut subtitle = format!("{} v{}", tr("Current version"), updates::PACKAGE);
        if u.version.is_some() {
            subtitle.insert_str(0, "Cosmos Desktop · ");
        }
        let mut status = line().flex_wrap().child(mark(50.)).child(
            stack()
                .flex_1()
                .min_w(px(150.))
                .gap_1()
                .child(
                    text(title)
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(label(subtitle, p.foreground.secondary)),
        );
        let check = || {
            self.button(
                "check-update",
                I::RefreshCw,
                "Check for updates",
                Do::Upgrade(A::Check),
                cx,
            )
            .border_1()
            .border_color(p.border.default)
            .h(px(34.))
        };
        let mut detail = stack().gap_2();
        if u.checking {
            status = status.child(heading("Checking…", p));
        } else if u.version.is_some() {
            if let Some((n, total, speed)) = u.progress {
                status = status.child(command(
                    "cancel-update",
                    "Cancel",
                    Do::Upgrade(A::Cancel),
                    p,
                    cx,
                ));
                let mut desc = format!("{:.1} MB", n as f64 / 1e6);
                if let Some(total) = total.filter(|t| *t > 0) {
                    let fraction = (n as f32 / total as f32).min(1.);
                    desc.push_str(&format!(
                        " / {:.1} MB · {:.0}%",
                        total as f64 / 1e6,
                        fraction * 100.
                    ));
                    detail = detail.child(
                        div().h(px(5.)).rounded_full().bg(p.border.default).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(p.accent.fill)
                                .w(relative(fraction)),
                        ),
                    );
                }
                detail = detail.child(label(
                    format!("{desc} · {:.1} MB/s", speed / 1e6),
                    p.foreground.secondary,
                ));
            } else if u.restarting {
                status = status.child(heading("Preparing update…", p));
            } else if u.ready() && u.updating_local {
                status = status.child(heading("Updating local Host…", p));
            } else if u.ready() && self.machines[0].online && updates::busy(&self.machines[0].data)
            {
                status = status
                    .child(label(tr("Waiting for local tasks"), p.status.warning))
                    .child(action(
                        "desktop-update-tasks",
                        if u.show_tasks {
                            "Hide tasks"
                        } else {
                            "View tasks"
                        },
                        Do::Upgrade(A::Tasks),
                        p,
                        cx,
                    ));
                if u.show_tasks {
                    detail = detail.child(self.local_update_tasks(cx));
                }
            } else {
                let (title, a, icon) = if u.ready() {
                    ("Restart and update", A::Restart, I::RefreshCw)
                } else {
                    ("Download update", A::Download, I::Download)
                };
                status =
                    status.child(self.primary("install-update", icon, title, Do::Upgrade(a), cx));
            }
        } else if !u.restarting {
            if u.checked && u.error.is_empty() && u.check_error.is_empty() {
                status = status.child(label(tr("Up to date"), p.status.success));
            }
            status = status.child(check());
        }
        let mut card = stack()
            .rounded_xl()
            .border_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated)
            .px_4()
            .py_4()
            .gap_3()
            .child(status);
        if u.version.is_some() {
            card = card.child(detail.child(label(
                tr("Downloading does not interrupt tasks. Restart after local tasks finish."),
                p.foreground.secondary,
            )));
        }
        if !u.check_error.is_empty() {
            card = card.child(
                label(
                    format!(
                        "{}: {}",
                        tr("Check failed"),
                        clip(&diagnostic(&u.check_error), 360)
                    ),
                    p.status.error,
                )
                .py_2(),
            );
        }
        if !u.error.is_empty() {
            card = card.child(
                stack()
                    .py_2()
                    .gap_1()
                    .child(
                        text(format!("{}: {}", tr("Update failed"), diagnostic(&u.error)))
                            .text_color(p.status.error),
                    )
                    .child(row().child(action(
                        "manual-download",
                        "Download manually",
                        Do::Upgrade(A::Manual),
                        p,
                        cx,
                    ))),
            );
        }
        let mut foot = line()
            .flex_wrap()
            .gap_1()
            .pt_3()
            .border_t_1()
            .border_color(p.border.default)
            .child(
                self.button(
                    "update-notes",
                    I::BookOpen,
                    "Release notes",
                    Do::Upgrade(A::Notes),
                    cx,
                )
                .text_color(p.accent.text),
            )
            .child(
                action(
                    "update-build",
                    "Build information",
                    Do::Upgrade(A::BuildInfo),
                    p,
                    cx,
                )
                .gap_1()
                .child(glyph(
                    if u.build_info {
                        I::ChevronUp
                    } else {
                        I::ChevronDown
                    },
                    13.,
                )),
            )
            .child(grow());
        if let Some(t) = self
            .prefs
            .last_update_check
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        {
            foot = foot.child(label(
                format!(
                    "{} · {}",
                    tr("Last successful check"),
                    t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
                ),
                p.foreground.secondary,
            ));
        }
        if u.version.is_some() && !u.checking && u.progress.is_none() && !u.restarting {
            foot = foot.child(check());
        }
        card = card.child(foot);
        if u.build_info {
            card = card.child(label(
                format!(
                    "Cosmos Desktop v{} · {} {} · {} {}",
                    updates::PACKAGE,
                    tr("Build"),
                    updates::BUILD,
                    tr("Protocol"),
                    cosmos_agent::VERSION
                ),
                p.foreground.secondary,
            ));
        }
        g.push(card);
        g
    }
    fn general(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        let p = cx.ink();
        let prefs = &self.prefs;
        let language = i18n::LANGUAGES
            .iter()
            .find(|(code, _)| *code == prefs.language)
            .unwrap_or(&i18n::LANGUAGES[0])
            .1;
        let mut workspace = Group::new(Page::General, "Workspace", q);
        workspace.setting(
            "Language",
            &["Automatic", "English", "简体中文", "繁體中文", "日本語"],
            picker(Picker::Language, tr(language), p, cx),
        );
        workspace.setting(
            "On launch",
            &["Last session", "Personal Agent"],
            picker(Picker::Startup, tr(prefs.startup.label()), p, cx),
        );
        workspace.setting(
            "Show sidebar",
            &["Toggle sidebar", "Show sidebar"],
            toggle(
                "sidebar-visible",
                !self.prefs.hide_sidebar,
                Setting::Sidebar,
                p,
                cx,
            ),
        );
        let mut conversation = Group::new(Page::General, "Conversations", q);
        conversation.setting(
            "Automatically expand work in progress",
            &[],
            toggle(
                "auto-expand-work",
                prefs.auto_expand_work,
                Setting::AutoExpandWork,
                p,
                cx,
            ),
        );
        conversation.setting(
            "Fold intermediate replies into work",
            &[],
            toggle(
                "fold-intermediate",
                prefs.fold_intermediate,
                Setting::FoldIntermediate,
                p,
                cx,
            ),
        );
        conversation.setting(
            "Expand tool details",
            &[],
            toggle("expand-tools", prefs.expand_tools, Setting::Tools, p, cx),
        );
        conversation.setting(
            "Follow new messages",
            &[],
            toggle("follow", !prefs.manual_scroll, Setting::Follow, p, cx),
        );
        conversation.setting(
            "Send while running",
            &[SendTiming::AfterTools.label(), SendTiming::AfterRun.label()],
            picker(Picker::SendTiming, tr(prefs.send_timing.label()), p, cx),
        );
        let mut data = Group::new(Page::General, "Local data", q);
        data.setting(
            "Configuration file",
            &["Open folder location", "config"],
            command("open-folder", "Open folder location", Do::Config, p, cx),
        );
        [workspace, conversation, data]
            .into_iter()
            .filter_map(|g| g.render(p))
            .collect()
    }
    fn shortcuts(&self, q: &str, cx: &Context<Self>) -> Vec<Div> {
        use shortcuts::{Edit, Scope};
        let p = cx.ink();
        let bindings = &self.prefs.shortcuts;
        let recorder = &self.settings.recorder;
        let edit = |a| Do::Setting(Setting::Shortcut(a));
        let mut groups = Vec::new();
        if q.is_empty() {
            groups.push(
                line()
                    .child(
                        label(
                            tr("Click a shortcut to change it. Esc cancels recording."),
                            p.foreground.secondary,
                        )
                        .flex_1(),
                    )
                    .when(Shortcut::ALL.iter().any(|&s| bindings.changed(s)), |d| {
                        d.child(action(
                            "reset-shortcuts",
                            "Reset all shortcuts",
                            edit(Edit::ResetAll),
                            p,
                            cx,
                        ))
                    }),
            );
        }
        for (scope, title) in [
            (Scope::Workspace, "Workspace"),
            (Scope::Preferences, "Settings"),
            (Scope::Composer, "Conversations"),
        ] {
            let mut group = Group::new(Page::Keys, title, q);
            for &s in Shortcut::ALL.iter().filter(|s| s.scope() == scope) {
                let key = bindings.label(s);
                let value = key.as_deref().unwrap_or(tr("Unbound"));
                if !group.matches(&[
                    s.title(),
                    value,
                    &value.replace(' ', ""),
                    &value.replace(" + ", " "),
                ]) {
                    continue;
                }
                let active = recorder.active == Some(s);
                let icon = |id: &'static str, i, title: &'static str, a| {
                    click((id, s as usize), edit(a), cx)
                        .size(px(28.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded_md()
                        .text_color(p.foreground.secondary)
                        .hover(|d| d.bg(p.interaction.hover).text_color(p.accent.text))
                        .child(glyph(i, 15.))
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(tr(title)).build(w, cx)
                        })
                };
                let controls = if active {
                    row()
                        .gap_2()
                        .child(label(tr("Press a shortcut…"), p.accent.text))
                        .child(command(
                            ("cancel-shortcut", s as usize),
                            "Cancel",
                            edit(Edit::Cancel),
                            p,
                            cx,
                        ))
                } else {
                    row()
                        .gap_1()
                        .max_w_full()
                        .flex_wrap()
                        .child(
                            command(
                                ("shortcut", s as usize),
                                value,
                                edit(Edit::Record(s)),
                                p,
                                cx,
                            )
                            .bg(p.surface.canvas)
                            .when(bindings.changed(s), |d| d.text_color(p.accent.text)),
                        )
                        .when(key.is_some(), |d| {
                            d.child(icon("clear-shortcut", I::X, "Clear", Edit::Clear(s)))
                        })
                        .when(bindings.changed(s), |d| {
                            d.child(icon("reset-shortcut", I::Undo2, "Reset", Edit::Reset(s)))
                        })
                };
                let mut item = stack().py_2().child(
                    line()
                        .min_h(px(36.))
                        .flex_wrap()
                        .child(text(tr(s.title())).flex_1().min_w(px(100.)))
                        .child(controls),
                );
                if let Some((target, error)) = &recorder.error
                    && *target == s
                {
                    item = item.child(label(error.clone(), p.status.error));
                }
                group.push(item);
            }
            if scope == Scope::Workspace && group.matches(&["Dismiss", "Esc"]) {
                group.push(
                    line()
                        .min_h(px(44.))
                        .child(text(tr("Dismiss")).flex_1())
                        .child(label("Esc", p.foreground.secondary)),
                );
            }
            groups.extend(group.render(p));
        }
        groups
    }
    fn settings_nav(&self, page: Page, selected: bool, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.ink();
        let mut nav = col()
            .id("settings-nav")
            .track_scroll(&self.settings.nav_scroll)
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .px_3()
            .pb_3()
            .gap_1();
        for category in Page::ALL {
            let ic = match category {
                Page::Cosmos => I::Atom,
                Page::Memory => I::Brain,
                Page::Context => I::MessageSquare,
                Page::Usage => I::ChartColumn,
                Page::Delegation => I::GitFork,
                Page::General => I::SlidersHorizontal,
                Page::Appearance => I::Palette,
                Page::Models => I::Boxes,
                Page::Agents => I::Orbit,
                Page::Subagents => I::Layers,
                Page::Hosts => I::Server,
                Page::Keys => I::Keyboard,
                Page::Updates => I::RefreshCw,
            };
            let active = selected && page == category;
            nav = nav.child(
                stack()
                    .when(matches!(category, Page::Models | Page::Usage), |d| {
                        d.mt_2().pt_3().border_t_1().border_color(p.border.default)
                    })
                    .child(
                        click(
                            ("category", category as usize),
                            Do::Open(Menu::Settings(category)),
                            cx,
                        )
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .flex_shrink_0()
                        .when(active, |d| {
                            d.bg(p.interaction.selected)
                                .text_color(p.interaction.selected_foreground)
                                .font_weight(FontWeight::MEDIUM)
                        })
                        .when(!active, |d| d.hover(move |s| s.bg(p.interaction.hover)))
                        .child(
                            div()
                                .text_color(if active {
                                    p.interaction.selected_foreground
                                } else {
                                    p.foreground.secondary
                                })
                                .child(glyph(ic, 16.)),
                        )
                        .child(text(tr(category.title())).flex_1())
                        .when(category == Page::Updates && self.update_notice(), |d| {
                            d.child(dot(p.status.success))
                        }),
                    ),
            );
        }
        nav
    }
    pub(super) fn settings_window(
        &self,
        page: Page,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(preview) = theme::current_preview(cx) {
            return div()
                .absolute()
                .inset_0()
                .track_focus(&self.settings.modal)
                .tab_group()
                .child(self.theme_preview(preview, cx))
                .into_any_element();
        }
        let q = self.settings.query.read(cx).value().trim().to_lowercase();
        let search = !q.is_empty();
        let sheet = self.settings.sheet.as_ref();
        let compact = win.viewport_size().width < px(840.);
        let categories = compact && self.settings.categories;
        let personal = (page.personal() && !search && sheet.is_none())
            .then(|| self.personal_settings(page, cx));
        let p = cx.ink();
        let mut body = stack()
            .w_full()
            .px(px(28.))
            .pt(px(22.))
            .pb(px(36.))
            .gap_4()
            .when(compact, |d| d.px_3());
        let mut found = false;
        if let Some(sheet) = sheet {
            body = body.child(self.sheet(sheet, cx));
            found = true;
        } else if let Some(personal) = personal {
            body = body.child(personal);
            found = true;
        } else {
            for category in Page::ALL {
                if !search && category != page {
                    continue;
                }
                let groups = match category {
                    Page::General => self.general(&q, cx),
                    Page::Updates => self.update_groups(&q, cx),
                    Page::Appearance => self.appearance(&q, cx),
                    Page::Models => self.models(&q, cx),
                    Page::Agents => self.agents(&q, cx),
                    Page::Subagents => self.subagent_settings(&q, cx),
                    Page::Hosts => self.connections(&q, cx),
                    Page::Keys => self.shortcuts(&q, cx),
                    Page::Cosmos
                    | Page::Memory
                    | Page::Context
                    | Page::Usage
                    | Page::Delegation => {
                        if !personal_match(category, &q) {
                            continue;
                        }
                        // Search links to the real editor, never a second copy of its inputs.
                        vec![]
                    }
                };
                if groups.is_empty() && !category.personal() {
                    continue;
                }
                found = true;
                if search {
                    body = body.child(
                        click(
                            ("setting-result", category as usize),
                            Do::Open(Menu::Settings(category)),
                            cx,
                        )
                        .py_2()
                        .px_3()
                        .gap_2()
                        .rounded_lg()
                        .bg(p.surface.subtle)
                        .hover(move |s| s.bg(p.interaction.hover))
                        .child(
                            text(tr(category.title()))
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(glyph(I::ChevronRight, 16.)),
                    );
                }
                body = body
                    .when(category == Page::Models && !search, |d| d.gap_3())
                    .when(category == Page::Hosts, |d| {
                        d.child(label(
                            tr("Cosmos can automatically coordinate work on this Host."),
                            p.foreground.secondary,
                        ))
                    })
                    .children(groups);
            }
        }
        if !found {
            body = body.child(
                label(tr("No matching settings"), p.foreground.secondary)
                    .text_center()
                    .mt_6(),
            );
        }
        let query = || {
            row()
                .min_w_0()
                .gap_2()
                .px_2()
                .h(px(38.))
                .flex_shrink_0()
                .rounded_lg()
                .border_1()
                .border_color(if self.settings.query.focus_handle(cx).is_focused(win) {
                    p.border.focus
                } else {
                    p.border.default
                })
                .bg(p.surface.input)
                .child(
                    div()
                        .text_color(p.foreground.secondary)
                        .child(glyph(I::Search, 15.)),
                )
                .child(
                    grow().child(
                        Input::new(&self.settings.query)
                            .disabled(sheet.is_some())
                            .bg(p.surface.input)
                            .cleanable(true)
                            .appearance(false)
                            .bordered(false),
                    ),
                )
        };
        let header = line()
            .h(px(55.))
            .pl_6()
            .pr_3()
            .border_b_1()
            .border_color(p.border.default)
            .when(compact, |d| {
                d.pl_2()
                    .gap_1()
                    .child(self.button(
                        "settings-categories",
                        I::LayoutGrid,
                        "",
                        Do::Setting(Setting::Categories),
                        cx,
                    ))
                    .child(grow().child(query()))
            })
            .when(!compact, |d| {
                d.child(
                    grow()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.))
                        .child(tr(if search {
                            "Search results"
                        } else {
                            page.title()
                        })),
                )
            })
            .when(
                matches!(page, Page::Models | Page::Subagents) && !search && sheet.is_none(),
                |s| {
                    let n = self.settings.scope;
                    s.child(picker(
                        Picker::Host,
                        if n == 0 {
                            tr("This computer")
                        } else {
                            &self.hosts[n].name
                        },
                        p,
                        cx,
                    ))
                },
            )
            .child(self.button("close-settings", I::X, "", Do::Open(Menu::Closed), cx));
        // Keep search, nested editors and asynchronous refreshes from moving a
        // detail page. Each handle survives both tab changes and palette updates.
        let scroll = match page {
            Page::Memory if !search => &self.settings.detail_scroll[0],
            Page::Context if !search => &self.settings.detail_scroll[1],
            Page::Usage if !search => &self.settings.detail_scroll[2],
            _ => &self.settings.scroll,
        };
        let content = col()
            .id((
                "settings-content",
                if search {
                    Page::ALL.len()
                } else {
                    page.index()
                },
            ))
            .track_scroll(scroll)
            .overflow_y_scroll()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .when(compact, |d| {
                d.child(
                    text(tr(if search {
                        "Search results"
                    } else {
                        page.title()
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(17.))
                    .px_3()
                    .pt_3(),
                )
            })
            .child(body);
        let pane = col()
            .h_full()
            .flex_1()
            .min_w_0()
            .child(header)
            .when(!self.error.is_empty(), |s| {
                s.child(
                    line()
                        .px_4()
                        .py_1()
                        .child(label(clip(&self.error, 190), p.status.error).flex_1())
                        .child(self.button("dismiss-settings-error", I::X, "", Do::CloseError, cx)),
                )
            })
            .when(categories, |d| {
                d.child(self.settings_nav(page, !search, cx))
            })
            .when(!categories, |d| d.child(content));
        let surface = row()
            .w(px(950.))
            .h(px(745.))
            .max_w(relative(if compact { 0.98 } else { 0.95 }))
            .max_h(relative(0.95))
            .rounded_xl()
            .bg(p.surface.elevated)
            .border_1()
            .border_color(p.border.default)
            .shadow_lg()
            .overflow_hidden()
            .when(!compact, |s| {
                s.child(
                    col()
                        .h_full()
                        .w(px(226.))
                        .flex_shrink_0()
                        .border_r_1()
                        .border_color(p.border.default)
                        .bg(p.surface.canvas)
                        .child(
                            line()
                                .px_5()
                                .h(px(55.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(18.))
                                .child(tr("Settings")),
                        )
                        .child(stack().px_3().pb_3().child(query()))
                        .child(self.settings_nav(page, !search, cx)),
                )
            })
            .child(pane);
        row()
            .absolute()
            .inset_0()
            .justify_center()
            .occlude()
            .bg(p.overlay.scrim)
            .track_focus(&self.settings.modal)
            .tab_group()
            .child(surface)
            .children(match page {
                Page::Context if !search => self.work_dialog(cx),
                Page::Memory if !search => self.memory_dialog(cx),
                Page::Usage if !search => self.usage_dialog(cx),
                _ => None,
            })
            .when_some(self.settings.picker, |s, (kind, b)| {
                s.child(self.options(kind, b, cx))
            })
            .into_any_element()
    }
    fn options(&self, kind: Picker, bounds: Bounds<Pixels>, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let mut list = stack()
            .id(("setting-items", kind as usize))
            .overflow_y_scroll()
            .max_h(px(268.))
            .w(px(match kind {
                Picker::Model | Picker::TitleModel | Picker::SubagentModel => 386.,
                Picker::SendTiming => 292.,
                _ => 222.,
            }))
            .occlude()
            .rounded_lg()
            .border_1()
            .border_color(p.border.default)
            .shadow_lg()
            .bg(p.surface.elevated)
            .p_1();
        let selected = self.settings.scope;
        let options: Vec<(String, bool, Do)> = match kind {
            Picker::Language => i18n::LANGUAGES
                .iter()
                .map(|(code, name)| {
                    (
                        tr(name).into(),
                        self.prefs.language == *code
                            || (*code == "auto" && self.prefs.language.is_empty()),
                        Do::Language(code.to_string()),
                    )
                })
                .collect(),
            Picker::SendTiming => [SendTiming::AfterTools, SendTiming::AfterRun]
                .into_iter()
                .map(|timing| {
                    (
                        tr(timing.label()).into(),
                        self.prefs.send_timing == timing,
                        Do::Setting(Setting::SendTiming(timing)),
                    )
                })
                .collect(),
            Picker::Startup => [Startup::Resume, Startup::Global]
                .into_iter()
                .map(|b| {
                    (
                        tr(b.label()).into(),
                        self.prefs.startup == b,
                        Do::Setting(Setting::Startup(b)),
                    )
                })
                .collect(),
            Picker::Theme => [Mode::System, Mode::Light, Mode::Dark]
                .into_iter()
                .map(|m| {
                    (
                        tr(m.label()).into(),
                        self.prefs.theme.mode == m,
                        Do::Setting(Setting::Theme(m)),
                    )
                })
                .collect(),
            Picker::ModelActions => self.model_actions(),
            Picker::Visibility => MODEL_FILTERS
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    (
                        tr(name).into(),
                        self.settings.visibility == i,
                        Do::Setting(Setting::Visibility(i)),
                    )
                })
                .collect(),
            Picker::Host => self
                .hosts
                .iter()
                .enumerate()
                .map(|(n, h)| {
                    (
                        if n == 0 {
                            tr("This computer").into()
                        } else {
                            h.name.clone()
                        },
                        n == selected,
                        Do::ProviderHost(n),
                    )
                })
                .collect(),
            Picker::SubagentLimit | Picker::SubagentModel | Picker::SubagentEffort => {
                self.subagent_options(kind)
            }
            Picker::TitleModel => {
                let data = &self.machines[selected].data;
                let cat = &data.catalog;
                let option = |label: String, route: &str| {
                    (
                        label,
                        cat.title_route == route,
                        Do::Manage("title_route".into(), route.into()),
                    )
                };
                let mut options = vec![
                    option(tr("Same as session").into(), ""),
                    option(tr("Off").into(), "off"),
                ];
                options.extend(
                    cat.title_models()
                        .filter(|(_, c)| c.visible())
                        .map(|(name, c)| option(model_center::model_label(data, name), &c.route)),
                );
                options
            }
            Picker::TitleEffort => {
                let cat = &self.machines[selected].data.catalog;
                let option = |label: String, level: &str| {
                    (
                        label,
                        cat.title_effort == level,
                        Do::Manage("title_effort".into(), level.into()),
                    )
                };
                let mut options = vec![option(tr("Off or lowest").into(), "")];
                options.extend(cat.title_levels().into_iter().map(|level| {
                    option(tr(&super::model_menu::effort_label(level)).into(), level)
                }));
                options
            }
            Picker::Model => self.machines[selected]
                .data
                .models
                .iter()
                .filter(|name| {
                    self.machines[selected]
                        .data
                        .agent(name)
                        .is_none_or(|a| a.id == "cell")
                })
                .enumerate()
                .map(|(i, name)| {
                    (
                        name.clone(),
                        i == 0,
                        Do::Manage("default".into(), name.clone()),
                    )
                })
                .collect(),
        };
        for (i, (name, on, action)) in options.into_iter().enumerate() {
            let lines = if kind == Picker::Model {
                let data = &self.machines[selected].data;
                stack()
                    .flex_1()
                    .child(model_lines(data, &name, p))
                    .when_some(
                        data.catalog
                            .metadata
                            .get(&name)
                            .filter(|c| c.display != c.id),
                        |s, c| s.child(label(c.id.clone(), p.foreground.secondary).truncate()),
                    )
            } else {
                stack().flex_1().child(text(name).truncate())
            };
            list = list.child(
                click(("setting-option", i), action, cx)
                    .px_2()
                    .py_2()
                    .gap_2()
                    .rounded_md()
                    .flex_shrink_0()
                    .hover(move |s| s.bg(p.interaction.hover))
                    .child(lines)
                    .when(on, |s| {
                        s.text_color(p.accent.text).child(glyph(I::Check, 15.))
                    }),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(dismiss_layer(
                "dismiss-picker",
                Do::Setting(Setting::Escape),
                cx,
            ))
            .child(
                anchored()
                    .anchor(Anchor::TopRight)
                    .attach(bounds, Anchor::BottomRight)
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(list),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Group, Page, personal_match};

    #[test]
    fn personal_results_link_by_public_labels_only() {
        assert!(personal_match(Page::Cosmos, "blobatar"));
        assert!(personal_match(Page::Cosmos, "reply detailed"));
        assert!(personal_match(Page::Memory, "working notes"));
        assert!(personal_match(Page::Delegation, "host fixed"));
        assert!(personal_match(Page::Context, "idle threshold"));
        assert!(personal_match(Page::Usage, "request cache"));
        assert!(!personal_match(Page::Memory, "threshold"));
        assert!(!personal_match(Page::Memory, "host fixed"));
    }

    #[test]
    fn keyboard_order_tracks_the_category_list() {
        assert!(Page::ALL[0] == Page::Cosmos);
        assert!(Page::Cosmos.adjacent(true) == Page::Keys);
        for (index, page) in Page::ALL.into_iter().enumerate() {
            assert_eq!(page.index(), index);
            assert!(page.adjacent(false).adjacent(true) == page);
        }
    }
    #[test]
    fn search_combines_section_labels_and_aliases() {
        let matches = |q| {
            Group::new(Page::General, "Workspace", q)
                .matches_row("On launch", &["Last session", "Overview"])
        };
        assert!(matches("general last"));
        assert!(matches("launch overview"));
        assert!(matches("workspace"));
        assert!(!matches("launch ssh"));
    }
}
