use super::*;
use gpui_component::{
    input::{Input, Textarea},
    text::TextView,
};
use gpui_kit_assets::IconName as I;

#[derive(Clone, Copy)]
struct Ink {
    paper: u32,
    sidebar: u32,
    card: u32,
    fg: u32,
    dim: u32,
    soft: u32,
    line: u32,
    hover: u32,
    selected: u32,
    accent: u32,
    button: u32,
    green: u32,
    red: u32,
}
impl Ink {
    fn palette(dark: bool) -> Self {
        if dark {
            Self {
                paper: 0x191b20,
                sidebar: 0x14161b,
                card: 0x20232a,
                fg: 0xe4e5e9,
                dim: 0xa5a9b3,
                soft: 0x898e9b,
                line: 0x323640,
                hover: 0x2b2f39,
                selected: 0x41302a,
                accent: 0xf29970,
                button: 0xba5834,
                green: 0x66c7a4,
                red: 0xff827c,
            }
        } else {
            Self {
                paper: 0xfdfcf9,
                sidebar: 0xf3f2ed,
                card: 0xffffff,
                fg: 0x292c2c,
                dim: 0x666963,
                soft: 0x81847d,
                line: 0xe5e4de,
                hover: 0xecebe5,
                selected: 0xf7e5d8,
                accent: 0xa74525,
                button: 0xba512d,
                green: 0x258262,
                red: 0xbb3735,
            }
        }
    }
    fn status(self, s: &str) -> u32 {
        match s {
            "running" => self.green,
            "failed" | "interrupted" => self.red,
            "stopped" => self.accent,
            _ => self.soft,
        }
    }
}
fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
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
fn glyph(i: I, sz: f32) -> impl IntoElement {
    row().flex_shrink_0().text_size(px(sz)).child(i)
}
fn dot(color: u32) -> Div {
    div()
        .size(px(7.))
        .rounded_full()
        .bg(rgb(color))
        .flex_shrink_0()
}
fn label(s: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(s.into())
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
fn age(ms: i64) -> String {
    let d = (chrono::Utc::now().timestamp_millis() - ms) / 1000;
    match d {
        ..60 => "now".into(),
        60..3600 => format!("{}m", d / 60),
        3600..86400 => format!("{}h", d / 3600),
        _ => format!("{}d", d / 86400),
    }
}
fn click(id: impl Into<ElementId>, action: Do, cx: &Context<Desk>) -> Stateful<Div> {
    row()
        .id(id)
        .cursor_pointer()
        .on_click(cx.listener(move |desk, _, win, cx| {
            cx.stop_propagation();
            desk.act(action.clone(), win, cx);
        }))
}
impl Desk {
    fn ink(&self) -> Ink {
        Ink::palette(self.prefs.dark)
    }
    fn button(
        &self,
        id: impl Into<ElementId>,
        icon: I,
        text: &str,
        action: Do,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.ink();
        let tip = match icon {
            I::Plus => "New session",
            I::Settings => "Settings",
            I::PanelLeft => "Toggle sidebar",
            I::Search => "Find session",
            I::Moon => "Dark theme",
            I::Sun => "Light theme",
            I::LayoutGrid => "All workspaces",
            I::Command | I::Ellipsis => "Session actions",
            I::Copy => "Copy",
            I::GitFork => "Fork through here",
            I::ArrowDown => "Jump to latest",
            I::RefreshCw => "Reload host configuration",
            I::X => "Dismiss",
            _ => "",
        };
        click(id, action, cx)
            .when(text.is_empty() && !tip.is_empty(), |d| {
                d.tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip).build(w, cx))
            })
            .flex_shrink_0()
            .justify_center()
            .h(px(30.))
            .px_2()
            .gap_2()
            .rounded_md()
            .text_color(rgb(p.dim))
            .text_size(px(13.))
            .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.fg)))
            .child(glyph(icon, 15.))
            .when(!text.is_empty(), |d| d.child(text.to_owned()))
    }
    fn primary(
        &self,
        id: &'static str,
        icon: I,
        text: &str,
        action: Do,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.ink();
        click(id, action, cx)
            .h(px(32.))
            .px_3()
            .gap_2()
            .rounded_lg()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .bg(rgb(p.button))
            .text_color(rgb(0xffffff))
            .hover(|d| d.bg(rgb(0xa64626)))
            .child(glyph(icon, 16.))
            .when(!text.is_empty(), |d| d.child(text.to_owned()))
    }
    fn sidebar(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let mut tree = col()
            .id("tree")
            .overflow_y_scroll()
            .min_h_0()
            .flex_1()
            .px_2()
            .gap_1();
        for (n, m) in self.machines.iter().enumerate() {
            let host = &self.hosts[n];
            let active = m
                .data
                .sessions
                .iter()
                .filter(|s| s.state == "running")
                .count();
            tree = tree.child(
                row()
                    .h(px(32.))
                    .flex_shrink_0()
                    .mt_3()
                    .gap_1()
                    .pl_2()
                    .child(dot(if m.online { p.green } else { p.soft }))
                    .child(
                        grow()
                            .pl_1()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if n == 0 {
                                "This computer".into()
                            } else {
                                host.name.clone()
                            }),
                    )
                    .when(active > 0, |d| {
                        d.child(label(format!("{active} live"), p.green))
                    })
                    .child(self.button(("plus", n), I::Plus, "", Do::HostNew(n), cx)),
            );
            if !m.online {
                tree = tree.child(
                    label(
                        if m.error.is_empty() {
                            "Connecting…".into()
                        } else {
                            clip(&m.error, 170)
                        },
                        p.red,
                    )
                    .px_2()
                    .pb_2(),
                );
            }
            let mut paths = HashSet::new();
            for s in m
                .data
                .sessions
                .iter()
                .filter(|s| s.archived == self.archive)
            {
                if !paths.insert(&s.path) {
                    continue;
                }
                let folded = self.collapsed.contains(&(n, s.path.clone()));
                let key = format!("group-{n}-{}", s.path);
                tree = tree.child(
                    click(key, Do::ToggleGroup(n, s.path.clone()), cx)
                        .px_2()
                        .mt_1()
                        .flex_shrink_0()
                        .h(px(30.))
                        .rounded_md()
                        .gap_2()
                        .text_size(px(13.))
                        .text_color(rgb(p.dim))
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(glyph(if folded { I::Folder } else { I::FolderOpen }, 15.))
                        .child(
                            grow()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(leaf(&s.path)),
                        )
                        .child(self.button(
                            format!("new-{}", s.id),
                            I::Plus,
                            "",
                            Do::Create(n, s.path.clone()),
                            cx,
                        )),
                );
                if folded {
                    continue;
                }
                for item in m
                    .data
                    .sessions
                    .iter()
                    .filter(|v| v.path == s.path && v.archived == self.archive)
                {
                    let selected = self.host == n && self.id == item.id;
                    let unseen = self
                        .prefs
                        .seen
                        .get(&item.id)
                        .is_some_and(|k| *k < item.last);
                    let color = if selected { p.accent } else { p.fg };
                    let indicator = if item.state == "running" || item.state == "failed" || unseen {
                        dot(if unseen && item.state == "idle" {
                            p.accent
                        } else {
                            p.status(&item.state)
                        })
                        .into_any_element()
                    } else {
                        glyph(
                            if item.pinned {
                                I::Pin
                            } else if item.parent.is_some() {
                                I::GitBranch
                            } else {
                                I::MessageSquare
                            },
                            13.,
                        )
                        .into_any_element()
                    };
                    tree = tree.child(
                        click(
                            format!("session-{}", item.id),
                            Do::Select(n, item.id.clone()),
                            cx,
                        )
                        .flex_shrink_0()
                        .h(px(34.))
                        .pl_5()
                        .pr_2()
                        .rounded_md()
                        .gap_2()
                        .text_size(px(13.))
                        .text_color(rgb(color))
                        .when(selected, |d| {
                            d.bg(rgb(p.selected)).font_weight(FontWeight::MEDIUM)
                        })
                        .when(!selected, |d| d.hover(move |e| e.bg(rgb(p.hover))))
                        .child(
                            row()
                                .w(px(14.))
                                .justify_center()
                                .text_color(rgb(if selected { p.accent } else { p.soft }))
                                .child(indicator),
                        )
                        .child(grow().truncate().child(item.title.clone()))
                        .child(
                            label(
                                if item.queued > 0 {
                                    format!("+{}", item.queued)
                                } else {
                                    age(item.updated)
                                },
                                if selected { p.accent } else { p.soft },
                            )
                            .text_size(px(11.)),
                        ),
                    );
                }
            }
        }
        col()
            .w(px(254.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(p.sidebar))
            .border_r_1()
            .border_color(rgb(p.line))
            .child(
                row()
                    .h(px(62.))
                    .px_5()
                    .gap_2()
                    .child(mark(25.))
                    .child(
                        grow()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Cosmos"),
                    )
                    .child(self.button("search", I::Search, "", Do::Open(Menu::Find), cx)),
            )
            .child(
                row()
                    .px_3()
                    .gap_2()
                    .child(
                        self.primary("new", I::Plus, "New session", Do::Open(Menu::New), cx)
                            .flex_1()
                            .justify_center(),
                    )
                    .child(
                        self.button("index", I::LayoutGrid, "", Do::Home, cx)
                            .border_1()
                            .border_color(rgb(p.line)),
                    ),
            )
            .child(tree)
            .child(
                row()
                    .p_3()
                    .gap_1()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(self.button(
                        "archive",
                        I::Archive,
                        if self.archive { "Active" } else { "Archive" },
                        Do::ToggleArchive,
                        cx,
                    ))
                    .child(grow())
                    .child(self.button(
                        "theme",
                        if self.prefs.dark { I::Sun } else { I::Moon },
                        "",
                        Do::ToggleTheme,
                        cx,
                    ))
                    .child(self.button("settings", I::Settings, "", Do::Open(Menu::Settings), cx)),
            )
            .into_any_element()
    }
    fn overview(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let mut all: Vec<_> = self
            .machines
            .iter()
            .enumerate()
            .flat_map(|(n, m)| {
                m.data
                    .sessions
                    .iter()
                    .filter(|s| !s.archived)
                    .map(move |s| (n, s))
            })
            .collect();
        all.sort_by_key(|(_, s)| (s.state != "running", !s.pinned, -s.updated));
        let live = all.iter().filter(|(_, s)| s.state == "running").count();
        let mut content=col().max_w(px(760.)).w_full().gap_2().pb_12().pt(px(62.))
            .child(row().gap_2().child(mark(26.)).child(label("COSMOS   /   OVERVIEW",p.accent).font_weight(FontWeight::SEMIBOLD)))
            .child(div().mt_3().text_size(px(31.)).font_weight(FontWeight::MEDIUM).child(if all.is_empty(){"Where shall we work?"}else{"Across your workspaces"}))
            .child(div().text_size(px(15.)).text_color(rgb(p.dim)).child(if all.is_empty(){"Choose a project to start. Your sessions stay on the machine that runs them.".into()}else{{let online=self.machines.iter().filter(|m|m.online).count();format!("{online} host{} online     /     {live} running     /     {} session{}",if online==1{""}else{"s"},all.len(),if all.len()==1{""}else{"s"})}}))
            .child(row().mt_4().mb_8().gap_2().flex_wrap().when(!all.is_empty(),|d|d.child(self.primary("batch",I::Layers,"Run across projects",Do::Open(Menu::Dispatch),cx))).child(self.button("open",I::FolderOpen,"Open folder",Do::Pick,cx)).child(self.button("ssh",I::Server,"Connect over SSH",Do::Open(Menu::Settings),cx)));
        if all.is_empty() {
            for (i, (icon, title, body)) in [
                (
                    I::SlidersHorizontal,
                    "Choose a model",
                    "Configure an API or a local model in config.toml.",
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
                    click(("tip", i), Do::Open(Menu::Settings), cx)
                        .w_full()
                        .gap_4()
                        .py_4()
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .child(div().text_color(rgb(p.accent)).child(glyph(icon, 18.)))
                        .child(
                            col()
                                .gap_1()
                                .flex_1()
                                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                                .child(label(body, p.dim).text_size(px(13.))),
                        )
                        .child(glyph(I::ChevronRight, 14.)),
                );
            }
        } else {
            for (n, s) in all {
                content = content.child(
                    click(
                        format!("overview-{}", s.id),
                        Do::Select(n, s.id.clone()),
                        cx,
                    )
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.card))
                    .px_4()
                    .py_3()
                    .gap_3()
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(dot(p.status(&s.state)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(s.title.clone()),
                            )
                            .child(label(
                                format!(
                                    "{}  /  {}   ·   {}",
                                    self.hosts[n].name,
                                    leaf(&s.path),
                                    s.model
                                ),
                                p.dim,
                            )),
                    )
                    .when(!s.activity.is_empty(), |d| {
                        d.child(
                            label(s.activity.clone(), p.green)
                                .truncate()
                                .max_w(relative(0.32)),
                        )
                    })
                    .child(label(s.state.clone(), p.status(&s.state)))
                    .child(label(age(s.updated), p.soft).w(px(44.)).text_right()),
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
    fn timeline_item(&self, ix: usize, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let snap = self.data();
        let mut item = col().w_full().max_w(px(858.)).gap_2().px_7().py_3();
        let Some(e) = snap.entries.get(ix) else {
            if !snap.live.action.is_empty() {
                item = item
                    .child(
                        row()
                            .gap_2()
                            .child(dot(p.green))
                            .child(label(snap.live.action.clone(), p.green).truncate()),
                    )
                    .child(div().child(snap.live.text.clone()));
            } else if ix == 0 {
                item=item.pt(px(64.)).child(div().text_color(rgb(p.accent)).child(glyph(I::Orbit,26.))).child(div().text_size(px(25.)).font_weight(FontWeight::MEDIUM).child("A fresh session")).child(label("Describe a task below. Use Shift + Enter for a new line, or ! to run a command.",p.dim).text_size(px(14.)));
                if let Some(s) = self.current() {
                    item = item.child(label(s.path.clone(), p.soft).mt_2());
                }
            }
            return row().justify_center().child(item).into_any_element();
        };
        let kind = e.kind.as_str();
        if kind == "assistant" && e.text.is_empty() {
            return div().h(px(1.)).into_any_element();
        }
        if kind == "tool" {
            let name = e.data["name"].as_str().unwrap_or("tool");
            let arg = e.data["args"].as_str().unwrap_or_default();
            let parsed = serde_json::from_str::<serde_json::Value>(arg).unwrap_or_default();
            let detail = parsed["path"]
                .as_str()
                .or(parsed["command"].as_str())
                .unwrap_or(arg);
            let open = self.expanded.contains(&e.seq);
            let bad = e.data["failed"] == true;
            let mut block = col()
                .rounded_lg()
                .bg(rgb(p.sidebar))
                .border_1()
                .border_color(rgb(p.line));
            block = block.child(
                click(("tool", ix), Do::ToggleTool(e.seq), cx)
                    .px_3()
                    .gap_2()
                    .h(px(35.))
                    .text_size(px(13.))
                    .text_color(rgb(if bad { p.red } else { p.dim }))
                    .child(glyph(
                        if open {
                            I::ChevronDown
                        } else {
                            I::ChevronRight
                        },
                        14.,
                    ))
                    .child(glyph(
                        if name == "shell" {
                            I::Terminal
                        } else {
                            I::FileCode
                        },
                        14.,
                    ))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name.to_owned()))
                    .child(grow().truncate().child(clip(detail, 180)))
                    .when(bad, |d| d.child(label("Failed", p.red)))
                    .child(label(format!("{} ms", e.data["ms"]), p.soft))
                    .child(glyph(if bad { I::X } else { I::Check }, 13.)),
            );
            if open {
                block = block.child(
                    col()
                        .px_4()
                        .pb_3()
                        .gap_2()
                        .text_size(px(13.))
                        .child(row().child(label("OUTPUT", p.soft)).child(grow()).child(
                            self.button(
                                ("copytool", ix),
                                I::Copy,
                                "Copy",
                                Do::Copy(e.text.clone()),
                                cx,
                            ),
                        ))
                        .child(if matches!(name, "edit" | "write") && !bad {
                            col()
                                .font_family(mono())
                                .children(e.text.lines().map(|line| {
                                    let color = if line.starts_with('+') {
                                        p.green
                                    } else if line.starts_with('-') {
                                        p.red
                                    } else if line.starts_with("@@") {
                                        p.accent
                                    } else {
                                        p.dim
                                    };
                                    div().text_color(rgb(color)).child(line.to_owned())
                                }))
                                .into_any_element()
                        } else {
                            div()
                                .font_family(mono())
                                .child(if e.text.is_empty() {
                                    "No output".into()
                                } else {
                                    e.text.clone()
                                })
                                .into_any_element()
                        }),
                );
            }
            item = item.py_1().child(block);
        } else {
            let (who, color) = match kind {
                "user" => ("You", p.fg),
                "assistant" => (e.data["model"].as_str().unwrap_or("Agent"), p.accent),
                "error" => ("Error", p.red),
                "summary" => ("Context summary", p.accent),
                "command" => ("Command", p.green),
                "output" => ("Output", p.dim),
                "partial" => ("Partial", p.dim),
                _ => ("Host", p.dim),
            };
            let head = row()
                .gap_2()
                .text_color(rgb(color))
                .child(glyph(
                    if kind == "assistant" {
                        I::Orbit
                    } else if kind == "user" {
                        I::UserRound
                    } else {
                        I::Terminal
                    },
                    16.,
                ))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(who.to_owned()),
                )
                .child(label(clock(e.at), p.soft))
                .child(grow())
                .child(self.button(
                    ("fork", ix),
                    I::GitFork,
                    "",
                    Do::Call(Request::Fork {
                        id: self.id.clone(),
                        through: e.seq,
                    }),
                    cx,
                ))
                .child(self.button(("copy", ix), I::Copy, "", Do::Copy(e.text.clone()), cx));
            item = item.child(head);
            if matches!(kind, "assistant" | "summary") {
                item = item.child(
                    TextView::markdown(format!("md-{}-{}", self.id, e.seq), e.text.clone())
                        .selectable(true),
                );
            } else {
                item = item.child(
                    div()
                        .when(kind == "user", |d| d.bg(rgb(p.sidebar)).rounded_lg().p_3())
                        .when(kind == "error", |d| d.text_color(rgb(p.red)))
                        .when(matches!(kind, "command" | "output"), |d| {
                            d.font_family(mono()).text_size(px(13.))
                        })
                        .child(e.text.clone()),
                );
            }
        }
        row()
            .w_full()
            .justify_center()
            .child(item)
            .into_any_element()
    }
}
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
