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

const TABS: [(I, &str); 4] = [
    (I::MessageCircle, "Timeline"),
    (I::Activity, "Activity"),
    (I::Brain, "Memory"),
    (I::SlidersHorizontal, "Settings"),
];
#[derive(Clone)]
pub(crate) enum Action {
    Policy(policy::Edit),
    Route(routes::Edit),
    Tab(usize),
    New,
    Temporary,
    History(u64, chats::Operation),
    Menu(String),
    Receipts(String),
    Activity(bool),
    MoreActivity,
    Acknowledge(String, i64),
    Manage(Menu),
    Main(String),
    OpenChat(String),
    Customize,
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
const ACTIVITY_PAGE: usize = 30;

pub(crate) struct Panel {
    policy: Option<policy::Editor>,
    route: Option<(routes::Target, bool)>,
    model_query: Entity<InputState>,
    query: Entity<InputState>,
    history: chats::History,
    actions: Option<String>,
    deliveries: Option<String>,
    activity_limit: usize,
    scroll: [ScrollHandle; 4],
    memory: memory::Memory,
    name: Entity<InputState>,
    preset: Option<usize>,
    pose: Option<usize>,
    preview: bool,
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
        let query = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search main history")));
        cx.subscribe(&query, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.pa_panel.actions = None;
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
            actions: None,
            deliveries: None,
            activity_limit: 0,
            scroll: Default::default(),
            memory: memory::Memory::new(win, cx),
            preset: None,
            pose: None,
            preview: false,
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
    pub(crate) fn focus_chat_search(&self, win: &mut Window, cx: &mut Context<Self>) {
        if self.id != self.identity.main_id || self.identity.needs_review() {
            return;
        }
        self.pa_panel
            .query
            .update(cx, |input, cx| input.focus(win, cx));
    }
    pub(crate) fn open_chats(&mut self, cx: &mut Context<Self>) {
        self.pa_panel.history.reset();
        self.pa_panel.scroll[0].set_offset(point(px(0.), px(0.)));
        self.pa_tab(0, cx);
    }
    fn pa_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.pa_panel.actions = None;
        self.pa_panel.policy = None;
        self.pa_panel.preset = None;
        self.pa_panel.preview = false;
        self.pa_panel.pose = None;
        self.pa_panel.activity_limit = 0;
        self.pa_panel.scroll[1].set_offset(point(px(0.), px(0.)));
        self.prefs.personal_tab = tab;
        if tab != 0 {
            self.pa_panel.history.invalidate();
        }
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
        let global = matches!(self.menu, Menu::Settings(_));
        if !self.personal() && !global {
            return;
        }
        if global
            && !matches!(&action, Action::Memory(_))
            && !matches!(action, Action::Pose(_) | Action::Style(_) | Action::Motion)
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
            Action::Temporary => {
                self.pa_panel.history.reset();
                self.begin_temporary(win, cx);
            }
            Action::New => {
                self.pa_panel
                    .query
                    .update(cx, |q, cx| q.set_value("", win, cx));
                self.act(Do::NewPersonal, win, cx);
            }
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
            Action::Menu(id) => {
                self.pa_panel.actions = (self.pa_panel.actions.as_ref() != Some(&id)).then_some(id);
            }
            Action::Manage(menu) => {
                self.pa_panel.actions = None;
                self.act(Do::Open(menu), win, cx);
            }
            Action::OpenChat(id) => {
                self.pa_panel.actions = None;
                self.pa_panel.history.reset();
                self.pa_panel.scroll[0].set_offset(point(px(0.), px(0.)));
                if id != self.id {
                    self.act(Do::Select(0, id), win, cx);
                }
            }
            Action::Main(id) => {
                self.pa_panel.actions = None;
                if self.make_main(&id) {
                    self.pa_panel.history.reset();
                    self.pa_panel
                        .query
                        .update(cx, |q, cx| q.set_value("", win, cx));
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
            Action::Style(style) => {
                self.edit_identity(|i| i.style = style.into());
            }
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
    pub(crate) fn personal_panel(&self, width: Pixels, cx: &mut Context<Self>) -> Div {
        let tab = self.prefs.personal_tab.min(TABS.len() - 1);
        let compact = width <= px(315.);
        let size = if compact { 112. } else { 120. };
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
        // Do not mount the same editor Entity in both layers of the window.
        let body = match tab {
            2 if self.menu == Menu::Settings(Page::Memory) => col(),
            3 if matches!(self.menu, Menu::Settings(_)) => self.quick_settings(cx),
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
            .bg(p.surface.canvas)
            .border_l_1()
            .border_color(p.border.default)
            .child(div().h(relative(0.05)).min_h(px(24.)).max_h(px(62.)))
            .child(
                col()
                    .items_center()
                    .flex_shrink_0()
                    .pb(px(if compact { 24. } else { 36. }))
                    .child(
                        div()
                            .relative()
                            .size(px(size))
                            .child(
                                click("pa-portrait", PA(Action::Edit), cx)
                                    .rounded_full()
                                    .child(face),
                            )
                            .child(
                                self.button("pa-edit", I::Pencil, "", PA(Action::Edit), cx)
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
                                    .tooltip(|w, cx| {
                                        gpui_component::tooltip::Tooltip::new(tr("Name and avatar"))
                                            .build(w, cx)
                                    }),
                            ),
                    )
                    .child(
                        click("pa-name", PA(Action::Edit), cx)
                            .mt(px(5.))
                            .px_3()
                            .max_w_full()
                            .text_size(px(21.))
                            .line_height(px(29.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().min_w_0().truncate().child(self.identity.name.clone())),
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
                    .child(body),
            )
    }
}
