//! Local Cosmos inspector. Project tools and these controls never share inputs,
//! scroll handles or selection. Only the local Host can supply conversations.
use super::*;
use crate::blobatar::{self, State};
#[path = "personal_panel/chats.rs"]
mod chats;
#[path = "personal_panel/memory.rs"]
mod memory;
#[path = "personal_panel/preferences.rs"]
mod preferences;

const TABS: [(I, &str); 4] = [
    (I::MessageCircle, "Chats"),
    (I::Activity, "Activity"),
    (I::Brain, "Memory"),
    (I::SlidersHorizontal, "Settings"),
];
#[derive(Clone)]
pub(crate) enum Action {
    Tab(usize),
    New,
    Menu(String),
    Receipts(String),
    Manage(Menu),
    Tree(String),
    Main(String),
    Edit,
    Preset(usize),
    Save,
    Motion,
    Preview,
    Pose(usize),
    Style(&'static str),
    Memory(memory::Operation),
}
use Do::Personal as PA;

pub(crate) struct Panel {
    query: Entity<InputState>,
    history: chats::History,
    actions: Option<String>,
    deliveries: Option<String>,
    scroll: [ScrollHandle; 4],
    memory: memory::Memory,
    name: Entity<InputState>,
    preset: Option<usize>,
    pose: Option<usize>,
    preview: bool,
}
impl Panel {
    pub(crate) fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        let query = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search chats")));
        cx.subscribe(&query, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.pa_panel.actions = None;
                desk.search_chats(cx);
                desk.pa_panel.scroll[0].set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        })
        .detach();
        let name = cx.new(|cx| InputState::new(win, cx).placeholder("Cosmos"));
        cx.subscribe_in(&name, win, |desk, _, event, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && desk.pa_panel.preset.is_some() {
                desk.act(PA(Action::Save), win, cx);
            }
        })
        .detach();
        Self {
            query,
            history: Default::default(),
            name,
            actions: None,
            deliveries: None,
            scroll: Default::default(),
            memory: memory::Memory::new(win, cx),
            preset: None,
            pose: None,
            preview: false,
        }
    }
    pub(crate) fn is_composing(&self, cx: &App) -> bool {
        self.query.read(cx).is_composing()
            || self.name.read(cx).is_composing()
            || self.memory.composing(cx)
    }
}
fn header(text: &'static str, p: &Ink) -> Div {
    label(tr(text), p.foreground.muted)
        .px(px(6.))
        .pt(px(18.))
        .pb(px(7.))
        .font_weight(FontWeight::MEDIUM)
}
fn hint(text: &'static str, p: &Ink) -> Div {
    label(tr(text), p.foreground.secondary)
        .text_size(px(13.))
        .line_height(px(22.))
        .px(px(6.))
        .pt(px(12.))
}
impl Desk {
    pub(crate) fn open_chats(&mut self, cx: &mut Context<Self>) {
        self.pa_tab(0, cx);
    }
    fn pa_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.pa_panel.actions = None;
        self.pa_panel.preset = None;
        self.pa_panel.preview = false;
        self.pa_panel.pose = None;
        self.prefs.personal_tab = tab;
        if tab == 2 {
            self.refresh_memory(cx);
        }
        self.save_prefs();
        cx.notify();
    }
    pub(crate) fn personal_action(
        &mut self,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.personal() {
            return;
        }
        match action {
            Action::Tab(tab) => self.pa_tab(tab, cx),
            Action::New => {
                self.pa_panel
                    .query
                    .update(cx, |q, cx| q.set_value("", win, cx));
                self.act(Do::NewPersonal, win, cx);
            }
            Action::Receipts(id) => {
                self.pa_panel.deliveries =
                    (self.pa_panel.deliveries.as_ref() != Some(&id)).then_some(id);
            }
            Action::Menu(id) => {
                self.pa_panel.actions = (self.pa_panel.actions.as_ref() != Some(&id)).then_some(id);
            }
            Action::Manage(menu) => {
                self.pa_panel.actions = None;
                self.act(Do::Open(menu), win, cx);
            }
            Action::Tree(id) => {
                self.pa_panel.actions = None;
                if self.machines[0]
                    .data
                    .sessions
                    .iter()
                    .any(|s| s.personal && s.id == id)
                {
                    if self.id != id {
                        self.act(Do::Select(0, id), win, cx);
                    }
                    self.act(Do::Open(Menu::Tree), win, cx);
                }
            }
            Action::Main(id) => {
                self.pa_panel.actions = None;
                self.make_main(&id);
            }
            Action::Memory(op) => self.memory_action(op, win, cx),
            Action::Edit => {
                self.pa_tab(3, cx);
                self.pa_panel.scroll[3].set_offset(point(px(0.), px(0.)));
                self.pa_panel.preset = Some(self.identity.preset);
                self.pa_panel.name.update(cx, |q, cx| {
                    q.set_value(self.identity.name.clone(), win, cx);
                    q.focus(win, cx);
                });
            }
            Action::Preset(index) => self.pa_panel.preset = Some(index),
            Action::Save => {
                let Some(index) = self.pa_panel.preset else {
                    return;
                };
                let name: String = self
                    .pa_panel
                    .name
                    .read(cx)
                    .value()
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(20)
                    .collect();
                if self.edit_identity(|i| {
                    i.name = if name.is_empty() {
                        "Cosmos".into()
                    } else {
                        name
                    };
                    if i.preset != index {
                        i.preset = index;
                        i.generation = i.generation.saturating_add(1);
                    }
                }) {
                    self.pa_panel.preset = None;
                }
            }
            Action::Motion => {
                self.edit_identity(|i| i.motion = !i.motion);
            }
            Action::Style(style) => {
                self.edit_identity(|i| i.style = style.into());
            }
            Action::Preview => {
                self.pa_tab(3, cx);
                self.pa_panel.scroll[3].set_offset(point(px(0.), px(0.)));
                self.pa_panel.preview = true;
            }
            Action::Pose(index) => self.pa_panel.pose = Some(index),
        }
        cx.notify();
    }
    pub(crate) fn personal_panel(
        &self,
        width: Pixels,
        reserve: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = self.prefs.personal_tab.min(TABS.len() - 1);
        let compact = width <= px(315.);
        let size = if compact { 84. } else { 96. };
        let status = self.current().map_or(Status::Idle, |s| self.status(0, s));
        let preview = self
            .pa_panel
            .pose
            .and_then(|index| preferences::POSES.get(index).copied());
        let face = if let Some((pose, _)) = preview {
            blobatar::avatar(
                &self.identity.seed,
                self.identity.preset as u8,
                size,
                pose,
                self.identity.motion,
                cx,
            )
            .into_any_element()
        } else {
            self.cosmos_avatar(size, cx)
        };
        let text = preview.map_or_else(
            || match status {
                Status::Idle => "online",
                Status::Running if !self.data().live.tools.is_empty() => "Working",
                Status::Running => "Thinking",
                other => other.title(),
            },
            |(_, text)| text,
        );
        let body = match tab {
            0 => self.chat_threads(width, cx),
            1 => self.personal_activity(cx),
            2 => self.memory_view(cx),
            _ => self.pa_preferences(cx),
        };
        let p = cx.ink();
        let tabs = row()
            .mx(px(if compact { 10. } else { 16. }))
            .p(px(4.))
            .gap(px(3.))
            .flex_shrink_0()
            .rounded_full()
            .bg(p.surface.subtle)
            .children(TABS.iter().enumerate().map(|(i, &(icon, title))| {
                let selected = tab == i;
                let show_icon =
                    width > px(265.) && (width > px(355.) || tr(title).chars().count() <= 3);
                click(("cosmos-tab", i), PA(Action::Tab(i)), cx)
                    .min_w_0()
                    .flex_1()
                    .justify_center()
                    .rounded_full()
                    .h(px(31.))
                    .gap(px(if compact { 4. } else { 5. }))
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(if compact { 12. } else { 13. }))
                    .text_color(p.foreground.secondary)
                    .when(selected, |d| {
                        d.bg(p.surface.canvas)
                            .shadow_sm()
                            .text_color(p.foreground.primary)
                    })
                    .when(!selected, |d| d.hover(|d| d.bg(p.interaction.hover)))
                    .when(show_icon, |d| {
                        d.child(glyph(icon, if compact { 14. } else { 16. }))
                    })
                    .child(div().min_w_0().truncate().child(tr(title)))
            }));
        col()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .relative()
            .bg(p.surface.base)
            .border_l_1()
            .border_color(p.border.default)
            .pt(reserve)
            .child(tabs)
            .child(
                div()
                    .id(("pa-tab-body", tab))
                    .flex_1()
                    .min_h_0()
                    .px(px(if compact { 12. } else { 16. }))
                    .pb(px(18.))
                    .track_scroll(&self.pa_panel.scroll[tab])
                    .overflow_y_scroll()
                    .when(tab == 3, |d| {
                        d.child(
                            col()
                                .items_center()
                                .flex_shrink_0()
                                .pt_4()
                                .pb_2()
                                .child(
                                    div()
                                        .relative()
                                        .size(px(size))
                                        .child(
                                            click("pa-portrait", Do::TogglePersonal, cx)
                                                .rounded_full()
                                                .child(face),
                                        )
                                        .child(
                                            self.button(
                                                "pa-edit",
                                                I::Pencil,
                                                "",
                                                PA(Action::Edit),
                                                cx,
                                            )
                                            .absolute()
                                            .bottom_0()
                                            .right_0()
                                            .size(px(29.))
                                            .px_0()
                                            .rounded_full()
                                            .shadow_sm()
                                            .border_1()
                                            .border_color(p.border.default)
                                            .bg(p.surface.canvas)
                                            .tooltip(
                                                |w, cx| {
                                                    gpui_component::tooltip::Tooltip::new(tr(
                                                        "Name and avatar",
                                                    ))
                                                    .build(w, cx)
                                                },
                                            ),
                                        ),
                                )
                                .child(
                                    click("pa-name", Do::TogglePersonal, cx)
                                        .mt(px(5.))
                                        .px_3()
                                        .max_w_full()
                                        .text_size(px(21.))
                                        .line_height(px(29.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .child(self.identity.name.clone()),
                                        ),
                                )
                                .child(
                                    click("pa-state", PA(Action::Preview), cx)
                                        .h(px(24.))
                                        .gap(px(6.))
                                        .text_size(px(13.))
                                        .text_color(p.foreground.secondary)
                                        .child(dot(if status == Status::Idle {
                                            p.status.success
                                        } else {
                                            status.color(p)
                                        }))
                                        .child(tr(text)),
                                ),
                        )
                    })
                    .child(body),
            )
    }
}
