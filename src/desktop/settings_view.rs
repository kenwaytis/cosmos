//! Settings use the same surface, text, colors and commands as the workspace.
use super::*;
use std::{cell::Cell, rc::Rc};
#[path = "settings_accounts.rs"]
mod accounts;
#[path = "appearance_view.rs"]
mod appearance;
#[path = "model_center.rs"]
mod model_center;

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
fn toggle(id: &'static str, on: bool, a: Setting, p: &Ink, cx: &Context<Desk>) -> Stateful<Div> {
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
                Picker::Host | Picker::Channel | Picker::Model | Picker::Visibility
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
        let mut group = stack().child(heading(self.title, p).mb_1());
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
impl Desk {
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
            &["Overview", "Last session"],
            picker(
                Picker::Startup,
                tr(if prefs.start_overview {
                    "Overview"
                } else {
                    "Last session"
                }),
                p,
                cx,
            ),
        );
        workspace.setting(
            "Show sidebar",
            &["Toggle sidebar"],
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
            "Expand tool details",
            &[],
            toggle("expand-tools", prefs.expand_tools, Setting::Tools, p, cx),
        );
        conversation.setting(
            "Follow new messages",
            &[],
            toggle("follow", !prefs.manual_scroll, Setting::Follow, p, cx),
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
    fn shortcuts(&self, q: &str, cx: &App) -> Vec<Div> {
        let p = cx.ink();
        let mut workspace = Group::new(Page::Keys, "Workspace", q);
        let mut composer = Group::new(Page::Keys, "Conversations", q);
        for (key, chord) in [
            ("New session", "Ctrl N"),
            ("Find session", "Ctrl K"),
            ("Choose a model", "Ctrl M"),
            ("Toggle sidebar", "Ctrl B"),
            ("Settings", "Ctrl ,"),
            ("Search all settings…", "Ctrl F"),
            ("Dismiss", "Esc"),
            ("Send", "Enter"),
            ("New line", "Shift Enter"),
            ("Steer", "Ctrl Enter"),
        ] {
            let group = if chord.ends_with("Enter") {
                &mut composer
            } else {
                &mut workspace
            };
            if group.matches(&[key, chord, &chord.replace(' ', "+")]) {
                group.push(line().min_h(px(44.)).child(text(tr(key)).flex_1()).child(
                    row().gap_1().children(chord.split_whitespace().map(|part| {
                        label(
                            if cfg!(target_os = "macos") && part == "Ctrl" {
                                "⌘"
                            } else {
                                part
                            },
                            p.foreground.primary,
                        )
                        .rounded_md()
                        .border_1()
                        .border_color(p.border.default)
                        .bg(p.surface.canvas)
                        .px_2()
                    })),
                ));
            }
        }
        [workspace, composer]
            .into_iter()
            .filter_map(|g| g.render(p))
            .collect()
    }
    pub(super) fn settings_window(&self, page: Page, cx: &Context<Self>) -> AnyElement {
        let p = cx.ink();
        if let Some(preview) = theme::current_preview(cx) {
            return self.theme_preview(preview, cx).into_any_element();
        }
        let q = self.settings.query.read(cx).value().trim().to_lowercase();
        let search = !q.is_empty();
        let mut nav = col()
            .id("settings-nav")
            .overflow_y_scroll()
            .min_h_0()
            .h_full()
            .w(px(206.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(p.border.default)
            .rounded_bl_xl()
            .bg(p.surface.canvas)
            .p_2()
            .gap_1();
        let mut body = stack()
            .w_full()
            .max_w(px(560.))
            .px_4()
            .pt_4()
            .pb_5()
            .gap_4();
        let mut found = false;
        for category in Page::ALL {
            let ic = match category {
                Page::General => I::SlidersHorizontal,
                Page::Appearance => I::Palette,
                Page::Models => I::Boxes,
                Page::Hosts => I::Server,
                Page::Keys => I::Keyboard,
            };
            let selected = !search && page == category;
            nav = nav.child(
                click(
                    ("category", category as usize),
                    Do::Open(Menu::Settings(category)),
                    cx,
                )
                .gap_2()
                .px_3()
                .py_2()
                .rounded_lg()
                .flex_shrink_0()
                .when(selected, |d| {
                    d.bg(p.interaction.selected)
                        .text_color(p.interaction.selected_foreground)
                })
                .when(!selected, |d| d.hover(move |s| s.bg(p.interaction.hover)))
                .child(
                    div()
                        .text_color(if selected {
                            p.interaction.selected_foreground
                        } else {
                            p.foreground.secondary
                        })
                        .child(glyph(ic, 16.)),
                )
                .child(text(tr(category.title())).flex_1()),
            );
            if !search && category != page {
                continue;
            }
            let groups = match category {
                Page::General => self.general(&q, cx),
                Page::Appearance => self.appearance(&q, cx),
                Page::Models => self.models(&q, cx),
                Page::Hosts => self.connections(&q, cx),
                Page::Keys => self.shortcuts(&q, cx),
            };
            if groups.is_empty() {
                continue;
            }
            found = true;
            if category == Page::Models && !search {
                body = body.gap_3().children(groups);
                continue;
            }
            body = body
                .child(
                    text(tr(category.title()))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(17.)),
                )
                .children(groups);
        }
        if !found {
            body = body.child(
                label(tr("No matching settings"), p.foreground.secondary)
                    .text_center()
                    .mt_6(),
            );
        }
        let header = row()
            .pl_4()
            .pr_2()
            .h(px(68.))
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border.default)
            .child(
                grow()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child(tr("Settings")),
            )
            .child(
                row()
                    .gap_2()
                    .px_2()
                    .w(px(318.))
                    .h(px(41.))
                    .rounded_lg()
                    .border_1()
                    .border_color(p.border.default)
                    .bg(p.surface.input)
                    .child(
                        div()
                            .text_color(p.foreground.secondary)
                            .child(glyph(I::Search, 15.)),
                    )
                    .child(
                        grow().child(
                            Input::new(&self.settings.query)
                                .bg(p.surface.input)
                                .cleanable(true)
                                .appearance(false)
                                .bordered(false),
                        ),
                    ),
            )
            .child(self.button("close-settings", I::X, "", Do::Open(Menu::Closed), cx));
        let content = col()
            .id("settings-content")
            .track_scroll(&self.settings.scroll)
            .overflow_y_scroll()
            .items_center()
            .min_h_0()
            .min_w_0()
            .h_full()
            .flex_1()
            .child(body);
        let surface = col()
            .w(px(768.))
            .h(px(678.))
            .max_w(relative(0.95))
            .max_h(relative(0.90))
            .rounded_xl()
            .bg(p.surface.elevated)
            .border_1()
            .border_color(p.border.default)
            .shadow_lg()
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
            .child(row().flex_1().min_h_0().w_full().child(nav).child(content));
        row()
            .absolute()
            .inset_0()
            .justify_center()
            .occlude()
            .bg(p.overlay.scrim)
            .child(surface)
            .when_some(self.settings.picker, |s, (kind, b)| {
                s.child(self.options(kind, b, cx))
            })
            .when_some(self.settings.sheet.as_ref(), |s, sheet| {
                s.child(self.sheet(sheet, cx))
            })
            .into_any_element()
    }
    fn options(&self, kind: Picker, bounds: Bounds<Pixels>, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let mut list = stack()
            .id(("setting-items", kind as usize))
            .overflow_y_scroll()
            .max_h(px(268.))
            .w(px(if kind == Picker::Model { 386. } else { 222. }))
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
            Picker::Startup => [false, true]
                .into_iter()
                .map(|b| {
                    (
                        tr(if b { "Overview" } else { "Last session" }).into(),
                        self.prefs.start_overview == b,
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
            Picker::Channel => {
                let cat = &self.machines[selected].data.catalog;
                let names = cat
                    .directory
                    .iter()
                    .filter_map(|name| cat.metadata.get(name))
                    .map(|c| &c.provider)
                    .collect::<std::collections::BTreeSet<_>>();
                let mut options = vec![(
                    tr("All channels").into(),
                    self.settings.filter.is_empty(),
                    Do::Setting(Setting::ChannelFilter(String::new())),
                )];
                options.extend(names.into_iter().map(|name| {
                    (
                        name.clone(),
                        self.settings.filter == *name,
                        Do::Setting(Setting::ChannelFilter(name.clone())),
                    )
                }));
                options
            }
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
            Picker::Model => self.machines[selected]
                .data
                .models
                .iter()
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
                model_lines(&self.machines[selected].data, &name, p)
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
            .child(
                click("dismiss-picker", Do::Setting(Setting::Back), cx)
                    .absolute()
                    .inset_0()
                    .cursor_default(),
            )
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
    use super::{Group, Page};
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
