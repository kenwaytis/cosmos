//! Local Cosmos inspector. Project tools and these controls never share inputs,
//! scroll handles or selection. Only the local Host can supply conversations.
use super::*;
use crate::blobatar::{self, State};
#[path = "personal_panel/chats.rs"]
mod chats;
#[path = "personal_panel/memory.rs"]
mod memory;
#[path = "personal_panel/policy.rs"]
mod policy;
#[path = "personal_panel/preferences.rs"]
mod preferences;
#[path = "personal_panel/routes.rs"]
mod routes;

// Preserve persisted tab IDs while arranging the four pages in display order.
const TABS: [(usize, &str); 4] = [
    (1, "Activity"),
    (2, "Memory"),
    (0, "History"),
    (3, "Persona"),
];
#[derive(Clone)]
pub(crate) enum Action {
    Policy(policy::Edit),
    Route(routes::Edit),
    Tab(usize),
    History(u64, chats::Operation),
    Receipts(String),
    Activity(bool),
    MoreActivity,
    Acknowledge(String, i64),
    OpenChat(String),
    Customize,
    Edit,
    Preset(usize),
    Save,
    Motion,
    Preview,
    Pose(usize),
    Document(&'static str),
    Memory(memory::Operation),
}
use Do::Personal as PA;
const ACTIVITY_PAGE: usize = 30;

pub(crate) struct Panel {
    policy: Option<policy::Editor>,
    route: Option<(routes::Target, bool)>,
    model_query: Entity<InputState>,
    query: Entity<InputState>,
    history: chats::History,
    deliveries: Option<String>,
    activity_limit: usize,
    scroll: [ScrollHandle; 4],
    memory: memory::Memory,
    name: Entity<InputState>,
    preset: Option<usize>,
    pose: Option<usize>,
    preview: bool,
    soul: Option<String>,
}
impl Panel {
    pub(crate) fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        let model_query = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search models")));
        cx.subscribe(&model_query, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.settings.top();
                desk.pa_panel.scroll[3].set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        })
        .detach();
        let query = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search global chat")));
        cx.subscribe(&query, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.pa_panel.history.reset();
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
            policy: None,
            route: None,
            model_query,
            query,
            history: Default::default(),
            name,
            deliveries: None,
            activity_limit: 0,
            scroll: Default::default(),
            memory: memory::Memory::new(win, cx),
            preset: None,
            pose: None,
            preview: false,
            soul: None,
        }
    }
    pub(crate) fn close_picker(&mut self) {
        self.route = None;
    }
    pub(crate) fn is_composing(&self, cx: &App) -> bool {
        self.model_query.read(cx).is_composing()
            || self.query.read(cx).is_composing()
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
    pub(super) fn restore_persona(&mut self, cx: &mut Context<Self>) {
        if self.prefs.personal_tab == 3 && self.pa_panel.soul.is_none() {
            self.load_soul(cx);
        }
    }
    fn pa_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.pa_panel.policy = None;
        self.pa_panel.preset = None;
        self.pa_panel.preview = false;
        self.pa_panel.pose = None;
        self.pa_panel.activity_limit = 0;
        self.pa_panel.deliveries = None;
        self.pa_panel.scroll[1].set_offset(point(px(0.), px(0.)));
        self.tools.project = false;
        self.prefs.personal_tab = tab;
        if tab != 0 {
            self.pa_panel.history.invalidate();
        }
        if tab == 2 {
            self.refresh_memory(cx);
        } else if tab == 3 {
            self.load_soul(cx);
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
        let global = matches!(self.menu, Menu::Settings(_));
        if global
            && !matches!(&action, Action::Memory(_))
            && !matches!(action, Action::Pose(_) | Action::Motion)
        {
            self.settings.top();
        }
        match action {
            Action::Route(e) => self.route_action(e, win, cx),
            Action::Tab(3) if global => {
                self.pa_panel.preview = false;
                self.pa_panel.pose = None;
                self.pa_panel.preset = None;
                self.focus.focus(win, cx);
            }
            Action::Policy(e) => self.edit_policy(e, win, cx),
            Action::Tab(tab) => self.pa_tab(tab, cx),
            Action::History(generation, op) => self.history_action(generation, op, win, cx),
            Action::Activity(history) => {
                self.pa_panel.activity_limit = if history { ACTIVITY_PAGE } else { 0 };
                self.pa_panel.deliveries = None;
                self.pa_panel.scroll[1].set_offset(point(px(0.), px(0.)));
            }
            Action::MoreActivity => self.pa_panel.activity_limit += ACTIVITY_PAGE,
            Action::Acknowledge(id, at) => {
                self.prefs.acknowledged_tasks.insert(id, at);
                self.save_prefs();
                self.sync_dock(cx);
            }
            Action::Receipts(id) => {
                self.pa_panel.deliveries =
                    (self.pa_panel.deliveries.as_ref() != Some(&id)).then_some(id);
            }
            Action::OpenChat(id) => {
                self.pa_panel.history.reset();
                self.pa_panel.scroll[0].set_offset(point(px(0.), px(0.)));
                if self.host != 0 || id != self.id {
                    self.act(Do::Select(0, id), win, cx);
                }
            }
            Action::Memory(op) => self.memory_action(op, win, cx),
            Action::Customize => {
                self.act(Do::Open(Menu::Settings(Page::Cosmos)), win, cx);
                self.personal_action(Action::Edit, win, cx);
            }
            Action::Edit => {
                if !global {
                    self.pa_tab(3, cx);
                }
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
            Action::Document(name) => self.open_profile_document(name, cx),
            Action::Preview => {
                if !global {
                    self.pa_tab(3, cx);
                }
                self.pa_panel.scroll[3].set_offset(point(px(0.), px(0.)));
                self.pa_panel.preview = true;
            }
            Action::Pose(index) => self.pa_panel.pose = Some(index),
        }
        cx.notify();
    }
    pub(crate) fn enter_personal_settings(
        &mut self,
        page: Page,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pa_panel.route = None;
        match page {
            Page::Memory => self.refresh_memory(cx),
            Page::Context => self.load_work(cosmos_agent::continuity::Control::Inspect, cx),
            Page::Usage => self.refresh_usage(cx),
            Page::Delegation => self.edit_policy(policy::Edit::Open(self.settings.scope), win, cx),
            _ => {}
        }
    }
    pub(crate) fn back_personal_settings(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.route_picker_open() {
            self.route_action(routes::Edit::Close, win, cx);
            return true;
        }
        match self.menu {
            Menu::Settings(Page::Memory) if self.pa_panel.memory.editing() => {
                self.memory_action(memory::Operation::Cancel, win, cx);
                self.settings.modal.focus(win, cx);
                return true;
            }
            Menu::Settings(Page::Cosmos)
                if self.pa_panel.preset.is_some() || self.pa_panel.preview =>
            {
                self.personal_action(Action::Tab(3), win, cx)
            }
            Menu::Settings(Page::Delegation)
                if self
                    .pa_panel
                    .policy
                    .as_ref()
                    .is_some_and(policy::Editor::nested) =>
            {
                self.edit_policy(policy::Edit::Back, win, cx)
            }
            _ => return false,
        }
        self.focus.focus(win, cx);
        self.settings.top();
        true
    }
    pub(crate) fn personal_settings(&self, page: Page, cx: &mut Context<Self>) -> Div {
        match page {
            Page::Cosmos => self.pa_preferences(cx),
            Page::Memory => self.memory_view(cx),
            Page::Context => self.context_view(cx),
            Page::Usage => self.usage_page(cx),
            Page::Delegation => self.pa_panel.policy.as_ref().map_or_else(
                || {
                    col().child(self.button(
                        "policy-edit",
                        I::Pencil,
                        "Delegation policy",
                        PA(Action::Policy(policy::Edit::Open(self.settings.scope))),
                        cx,
                    ))
                },
                |ed| self.policy_page(ed, cx),
            ),
            _ => unreachable!(),
        }
    }
    pub(super) fn personal_panel(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let tab = self.prefs.personal_tab.min(TABS.len() - 1);
        // Neither presence nor the selected inspector page depends on the active host.
        let local = &self.machines[0];
        let mut active = local
            .data
            .sessions
            .iter()
            .filter(|s| s.personal && s.state == "running")
            .peekable();
        let (status, state, text) = if !local.online {
            (Status::Offline, State::Disconnected, "Offline")
        } else if active.peek().is_none() {
            (Status::Idle, State::Idle, "online")
        } else if active.any(|s| s.activity == cosmos_agent::ask::WAITING) {
            (Status::Waiting, State::Waiting, "Awaiting reply")
        } else {
            (Status::Running, State::Working, "Working")
        };
        let face = blobatar::avatar(
            &self.identity.seed,
            self.identity.preset as u8,
            68.,
            state,
            self.identity.motion,
            cx,
        )
        .into_any_element();
        let body = match tab {
            0 => self.chat_threads(width, cx),
            1 => self.personal_activity(cx),
            // An InputState cannot be mounted twice while settings are open.
            2 if self.menu == Menu::Settings(Page::Memory) => col(),
            2 => col()
                .child(self.profile_document("USER.md", "About me", I::UserRound, cx))
                .child(self.memory_view(cx)),
            _ => self.persona(cx),
        };
        let p = cx.ink();
        let settings = Do::Open(Menu::Settings(Page::Cosmos));
        let tabs = row()
            .h(px(42.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border.default)
            .children(TABS.iter().map(|&(i, title)| {
                let selected = tab == i;
                click(("cosmos-tab", i), PA(Action::Tab(i)), cx)
                    .min_w_0()
                    .flex_1()
                    .justify_center()
                    .h_full()
                    .text_size(px(if width < px(240.) { 12. } else { 14. }))
                    .text_color(p.foreground.secondary)
                    .when(!selected, |d| d.hover(|d| d.bg(p.interaction.hover)))
                    .when(selected, |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent.text)
                    })
                    .child(
                        row()
                            .justify_center()
                            .h_full()
                            .w(relative(if tr(title).chars().count() > 3 {
                                1.
                            } else {
                                0.74
                            }))
                            .when(selected, |d| d.border_b_2().border_color(p.accent.fill))
                            .child(div().truncate().child(tr(title))),
                    )
            }));
        col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                col()
                    .relative()
                    .items_center()
                    .flex_shrink_0()
                    .pt(px(24.))
                    .pb(px(14.))
                    .child(
                        self.button(
                            "pa-settings",
                            I::SlidersHorizontal,
                            "",
                            settings.clone(),
                            cx,
                        )
                        .absolute()
                        .right_0()
                        .top(px(18.))
                        .text_color(p.foreground.secondary)
                        .tooltip(|w, cx| {
                            gpui_component::tooltip::Tooltip::new(tr("Agent settings")).build(w, cx)
                        }),
                    )
                    .child(
                        click("pa-portrait", PA(Action::Customize), cx)
                            .rounded_full()
                            .child(face),
                    )
                    .child(
                        click("pa-name", PA(Action::Customize), cx)
                            .mt(px(6.))
                            .px_3()
                            .max_w_full()
                            .text_size(px(17.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().min_w_0().truncate().child(self.identity.name.clone())),
                    )
                    .child(
                        row()
                            .h(px(23.))
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(p.foreground.secondary)
                            .child(dot(if status == Status::Idle {
                                p.status.success
                            } else {
                                status.color(p)
                            }))
                            .child(format!("{} · {}", tr(text), tr("This computer"))),
                    ),
            )
            .child(tabs)
            .child(
                div()
                    .id(("pa-tab-body", tab))
                    .flex_1()
                    .min_h_0()
                    .pb_3()
                    .track_scroll(&self.pa_panel.scroll[tab])
                    .overflow_y_scroll()
                    .child(body),
            )
            .child(
                click("pa-agent-settings", settings, cx)
                    .flex_shrink_0()
                    .rounded_lg()
                    .h(px(42.))
                    .mb_1()
                    .px(px(6.))
                    .gap(px(10.))
                    .text_size(px(14.))
                    .hover(|d| d.bg(p.interaction.hover))
                    .child(glyph(I::SlidersHorizontal, 15.))
                    .child(tr("Agent settings"))
                    .child(grow())
                    .child(glyph(I::ChevronRight, 13.)),
            )
    }
}
