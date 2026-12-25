#![cfg_attr(windows, windows_subsystem = "windows")]
const CUSTOM_TITLE_BAR: bool = cfg!(any(windows, target_os = "linux"));
const WINDOW_TITLE: &str = concat!("Cosmos ", env!("CARGO_PKG_VERSION"));

mod appearance;
mod attachments;
mod files;
use cosmos_agent::attachments::Attachment;
mod blobatar;
mod drafts;
mod home;
mod identity;
use home::Startup;
use view::personal_panel;
mod remote;
mod theme;
mod updates;
mod usage_view;
#[cfg(windows)]
mod windows_motion;
use appearance::ColorAction;
use theme::{Appearance, Ink, Mode, Palette as _};
mod formatter;
mod link;
mod login;
mod markdown_view;
mod media;
mod project_tools;
mod questions;
mod targets;
use cosmos_agent::i18n::{self, diagnostic, tr};
mod shortcuts;
use shortcuts::Shortcut;
mod settings;
use settings::{Page, Picker, Setting, Settings, Sheet};
mod shell_facts;
mod timeline;
mod tree;
mod view;
use cosmos_agent::{Config, Entry, Host, Request, Session, Snapshot, clip, home};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, Theme,
    input::{InputEvent, InputState, TextareaState},
};
use link::{Intent, Update};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq)]
enum Menu {
    Closed,
    New,
    Projects,
    Drawer,
    Find,
    Tree,
    Rename(usize, String),
    Delete(usize, String, i64),
    Model,
    Effort,
    Agents,
    Links,
    Actions,
    Settings(Page),
    Panel(String),
    Dispatch,
}
#[derive(Clone)]
enum Do {
    Child(view::subagents::Action),
    Guide(bool),
    ProjectGuide,
    CancelLogin(usize),
    Connect(settings::Connection),
    Directory(usize, Request),
    Project(view::ProjectAction),
    Upgrade(updates::Action),
    Remote(usize, remote::Action),
    Select(usize, String),
    HostNew(usize),
    NewHere,
    Suggest(&'static str),
    Question(i64, questions::Action),
    Navigate(usize),
    Mark(usize, String),
    Dispatch,
    InspectHit(String, i64),
    Tree(tree::Action),
    Home,
    ChatTiming,
    ToggleDiscussion,
    Personal(personal_panel::Action),
    Overview,
    Open(Menu),
    Create(usize, String),
    Pick,
    Attach,
    File(files::Action),
    RemoveImage(usize),
    Language(String),
    Login(String),
    Manage(String, String),
    Usage,
    UsageView(usage_view::Edit),
    ProviderHost(usize),
    Confirm,
    ConfirmDelete,
    Send(bool),
    Recall(i64),
    Colors(ColorAction),
    ToggleBar,
    ToggleGroup(usize, String),
    ShowMore(usize, String),
    ToggleTool(usize),
    Change(String, String),
    Cursor,
    Parameter(&'static str, String),
    Extension(String),
    Call(Request),
    Copy(String),
    Bottom,
    Config,
    Setting(Setting),
    Browse(String),
    Reload,
    Retry(usize),
    CloseError,
}
#[derive(Default)]
struct Machine {
    runtime: updates::Runtime,
    remote: remote::State,
    image_connection: media::Connection,
    data: Snapshot,
    focused: Option<usize>,
    sidebar_order: view::SidebarOrder,
    error: String,
    stage: &'static str,
    online: bool,
    pending: bool,
    registered: HashSet<String>,
    login: Option<Task<()>>,
}
impl Machine {
    fn status(&self) -> &'static str {
        tr(if self.online {
            "online"
        } else if !self.error.is_empty() {
            "Offline"
        } else if !self.stage.is_empty() {
            self.stage
        } else {
            "Connecting…"
        })
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(from = "bool", into = "bool")]
enum SendTiming {
    #[default]
    AfterTools,
    AfterRun,
}
impl From<bool> for SendTiming {
    fn from(follow: bool) -> Self {
        if follow {
            Self::AfterRun
        } else {
            Self::AfterTools
        }
    }
}
impl From<SendTiming> for bool {
    fn from(timing: SendTiming) -> Self {
        timing == SendTiming::AfterRun
    }
}
impl SendTiming {
    fn label(self) -> &'static str {
        match self {
            Self::AfterTools => "Send immediately after tool calls",
            Self::AfterRun => "Send when the run finishes",
        }
    }
    fn resolve(self, alternate: bool, supports_steer: bool) -> Self {
        if supports_steer && (self == Self::AfterTools) != alternate {
            Self::AfterTools
        } else {
            Self::AfterRun
        }
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Prefs {
    shortcuts: shortcuts::Bindings,
    auto_expand_work: bool,
    work_expansion_migrated: bool,
    fold_intermediate: bool,
    disable_update_checks: bool,
    remote_updates: HashMap<String, cosmos_agent::transport::UpdatePolicy>,
    last_update_check: Option<i64>,
    pending_version: Option<String>,
    startup: Startup,
    #[serde(default = "activity_tab")]
    personal_tab: usize,
    // Immutable receipt id -> terminal timestamp. No private task content.
    acknowledged_tasks: HashMap<String, i64>,
    seen_heads: HashMap<String, i64>,
    hide_sidebar: bool,
    left_width: Option<f32>,
    right_open: bool,
    right_git: bool,
    right_width: Option<f32>,
    expand_tools: bool,
    manual_scroll: bool,
    #[serde(rename = "follow_on_enter")]
    send_timing: SendTiming,
    language: String,
    #[serde(alias = "dark", deserialize_with = "theme::preferences")]
    theme: theme::Preferences,
    host: String,
    session: String,
    seen: HashMap<String, i64>,
}
fn activity_tab() -> usize {
    1
}
impl Prefs {
    fn follow_mode(&self) -> FollowMode {
        if self.manual_scroll {
            FollowMode::Normal
        } else {
            FollowMode::Tail
        }
    }
    fn save(&self) -> anyhow::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(home())?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.persist(home().join("desktop.json"))?;
        Ok(())
    }
}

// Give off-screen rows a scroll range until the virtual list measures them.
const TIMELINE_ROW_HINT: Pixels = px(80.);

#[derive(Default)]
struct DirectoryBrowse {
    generation: u64,
    pending: Option<(usize, String)>,
}

impl DirectoryBrowse {
    fn start(&mut self, host: usize, field: String) -> u64 {
        self.generation += 1;
        self.pending = Some((host, field));
        self.generation
    }

    fn edited(&mut self, field: &str) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, expected)| expected != field)
        {
            self.pending = None;
        }
    }

    fn complete(&mut self, generation: u64, host: usize, field: &str) -> bool {
        if generation != self.generation
            || self
                .pending
                .as_ref()
                .is_none_or(|(n, expected)| *n != host || expected != field)
        {
            return false;
        }
        self.pending = None;
        true
    }
}

const DISCUSSION_SUFFIX: &str = "\n\n---\n\n希望我们先经过几轮互动确定这个 problem/feature/fix 如何实现（Ask the questions one at a time. If a question can be answered by exploring the codebase, explore the codebase instead.），然后再开始实施。讨论互动使用 ask_user 工具。";

fn outgoing_text(mut text: String, mode: &str, discussion: bool) -> String {
    if discussion && mode != "shell" && !text.ends_with(DISCUSSION_SUFFIX) {
        text.push_str(DISCUSSION_SUFFIX);
    }
    text
}

struct Desk {
    guide_open: bool,
    project_guide: bool,
    identity: identity::Identity,
    pa_panel: personal_panel::Panel,
    usage_view: usage_view::UsageView,
    dock: view::task_dock::Dock,
    reader: Option<view::subagents::Reader>,
    child_folds: HashMap<i64, bool>,
    media: media::Media,
    documents: targets::Documents,
    copied: Option<Task<()>>,
    updates: updates::State,
    bar: Entity<view::Bar>,
    sidebar_view: Entity<view::Sidebar>,
    live_only: bool,
    project_scroll: ScrollHandle,
    sidebar_resize: Option<view::SidebarResize>,
    tools: view::Tools,
    hosts: Vec<Host>,
    machines: Vec<Machine>,
    pool: link::Pool,
    links: Vec<link::Link>,
    host: usize,
    id: String,
    prefs: Prefs,
    menu: Menu,
    model_menu: view::ModelMenu,
    project_anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    promoted: Option<std::time::Instant>,
    field: Entity<InputState>,
    settings: Settings,
    key: Entity<InputState>,
    attachments: attachments::Attachments,
    images: HashMap<(usize, String), Vec<String>>,
    recalling: HashSet<(usize, String)>,
    directory: Option<cosmos_agent::Directory>,
    directory_browse: DirectoryBrowse,
    marked: HashSet<(usize, String)>,
    tree: tree::Tree,
    edit: Entity<TextareaState>,
    task: Entity<TextareaState>,
    jump: Option<i64>,
    focus: FocusHandle,
    editor: Entity<TextareaState>,
    blanks: drafts::Drafts,
    replies: home::Replies,
    save_reply: Option<Task<()>>,
    save_draft: Option<Task<()>>,
    drafts: HashMap<(usize, String), String>,
    discussions: HashSet<(usize, String)>,
    project_pages: view::ProjectPages,
    collapsed: HashSet<(usize, String)>,
    completed_at: Option<(String, std::time::Instant)>,
    // Row overrides relative to the tool expansion preference.
    toggled: HashMap<usize, bool>,
    timeline: timeline::Timeline,
    sweep: view::Sweep,
    list: ListState,
    markdown_rows: markdown_view::MarkdownRows,
    questions: HashMap<(usize, String), questions::Editor>,
    rail: UniformListScrollHandle,
    rail_active: std::cell::Cell<Option<usize>>,
    rail_jump: Option<usize>,
    error: String,
    panel: String,
    hits: Vec<(String, Entry)>,
    resume: bool,
}
impl Desk {
    fn new(
        hosts: Vec<Host>,
        prefs: Prefs,
        error: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(windows)]
        windows_motion::observe(win, cx);
        cx.observe_global::<theme::Registry>(|d, cx| {
            if matches!(d.menu, Menu::Settings(_)) {
                cx.notify();
            }
        })
        .detach();
        Self::install_shortcuts(win, cx);
        let (blanks, error) = match drafts::Drafts::load(&home()) {
            Ok(d) => (d, error),
            Err(e) => (
                drafts::Drafts::unreadable(),
                format!("{}: {e}", tr("Could not save preferences")),
            ),
        };
        cx.on_release(|desk, cx| {
            desk.capture_reply(cx);
            desk.save_prefs();
            if desk.blanks_need_flush() {
                desk.persist_blanks();
            }
        })
        .detach();
        cx.observe_window_activation(win, |_, _, cx| cx.notify())
            .detach();
        // Use the local calendar rather than a fixed 24-hour interval (DST,
        // suspend, clock changes). Only repaint when the displayed day changes.
        cx.spawn(async move |this, cx| {
            let mut day = chrono::Local::now().date_naive();
            loop {
                let second = chrono::Timelike::second(&chrono::Local::now());
                cx.background_executor()
                    .timer(std::time::Duration::from_secs((60 - second) as u64))
                    .await;
                if this.upgrade().is_none() {
                    break;
                }
                let today = chrono::Local::now().date_naive();
                if day != today {
                    day = today;
                    let _ = this.update(cx, |desk, cx| {
                        if desk.personal() {
                            cx.notify()
                        }
                    });
                }
            }
        })
        .detach();
        let (pool, rx) = link::Pool::new();
        let links = hosts
            .iter()
            .enumerate()
            .map(|(n, h)| pool.connect(n, h.clone()))
            .collect();
        let editor = cx.new(|cx| {
            TextareaState::new(win, cx)
                .auto_grow(2, 10)
                .submit_on_enter(true)
                .placeholder(tr("Ask for a change, or type ! to run a command…"))
        });
        let edit = cx.new(|cx| TextareaState::new(win, cx).auto_grow(4, 10));
        cx.subscribe(&edit, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.remeasure_edit();
                cx.notify();
            }
        })
        .detach();
        let field = cx.new(|cx| InputState::new(win, cx));
        cx.subscribe_in(&editor, win, |desk, _, event, win, cx| {
            if let InputEvent::PressEnter {
                secondary,
                shift: false,
            } = event
            {
                desk.act(Do::Send(*secondary), win, cx)
            } else if matches!(event, InputEvent::Change) {
                cx.notify();
                let Some(d) = desk
                    .blanks
                    .get_mut(&desk.id)
                    .filter(|d| d.on(&desk.hosts[desk.host]))
                else {
                    if desk.personal() {
                        desk.save_reply = Some(cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(400))
                                .await;
                            let _ = this.update(cx, |desk, cx| desk.capture_reply(cx));
                        }));
                    }
                    return;
                };
                let value = desk.editor.read(cx).value();
                if value.as_ref() != d.text {
                    d.text = value.to_string();
                    // Coalesce typing bursts, especially with large image attachments.
                    desk.save_draft = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(180))
                            .await;
                        let _ = this.update(cx, |desk, cx| {
                            desk.autosave_blanks(cx);
                            cx.notify();
                        });
                    }));
                }
            }
        })
        .detach();
        cx.subscribe_in(&field, win, |desk, _, event, win, cx| match event {
            InputEvent::PressEnter { .. } if desk.menu == Menu::Model => {
                if let Some(action) = desk.model_key("enter", cx) {
                    desk.act(action, win, cx);
                }
            }
            InputEvent::PressEnter { .. } if desk.menu == Menu::Tree => {
                if let Some(first) = desk.tree.rows.first() {
                    desk.act(
                        Do::Tree(tree::Action::Select(desk.tree.nodes[first.index].id)),
                        win,
                        cx,
                    );
                }
            }
            InputEvent::PressEnter { .. } => desk.act(Do::Confirm, win, cx),
            InputEvent::Change => {
                desk.hits.clear();
                if desk.menu == Menu::New {
                    desk.directory_browse.edited(&desk.field.read(cx).value());
                }
                if desk.menu == Menu::Tree {
                    desk.tree.rebuild(&desk.field.read(cx).value());
                    if let Some(first) = desk.tree.rows.first() {
                        desk.tree.reveal(desk.tree.nodes[first.index].id);
                    }
                }
                if desk.menu == Menu::Model {
                    desk.model_cursor(desk.field.read(cx).value().is_empty(), cx);
                }
                cx.notify();
            }
            _ => {}
        })
        .detach();
        cx.spawn_in(win, async move |this, cx| {
            while let Ok((n, change)) = rx.recv().await {
                if cx
                    .update(|win, cx| this.update(cx, |desk, cx| desk.apply(n, change, win, cx)))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let host = prefs.initial_host(&hosts);
        let list = ListState::new(0, ListAlignment::Top, px(720.));
        list.set_follow_mode(prefs.follow_mode());
        list.set_scroll_handler(cx.listener(|desk, _, _, _| desk.rail_jump = None));

        let machines = (0..hosts.len()).map(|_| Machine::default()).collect();
        let focus = cx.focus_handle();
        focus.focus(win, cx);
        let desk = cx.weak_entity();
        let sidebar_view = cx.new(|cx| {
            cx.observe(&desk.upgrade().unwrap(), |_, desk, cx| {
                if !desk.read(cx).live_only {
                    cx.notify()
                }
            })
            .detach();
            view::Sidebar(desk, Default::default())
        });
        remote::watch(cx);
        let updates = updates::State::start(&prefs, cx);
        Self {
            updates,
            guide_open: false,
            project_guide: false,
            identity: Default::default(),
            pa_panel: personal_panel::Panel::new(win, cx),
            usage_view: usage_view::UsageView::new(win, cx),
            dock: Default::default(),
            reader: None,
            child_folds: HashMap::new(),
            media: Default::default(),
            documents: Default::default(),
            copied: None,
            bar: cx.new(|_| view::Bar::default()),
            sidebar_view,
            live_only: false,
            project_scroll: Default::default(),
            sidebar_resize: None,
            tools: Default::default(),
            hosts,
            machines,
            pool,
            links,
            host,
            id: String::new(),
            resume: true,
            replies: home::Replies::load(),
            save_reply: None,
            prefs,
            menu: Menu::Closed,
            field,
            model_menu: Default::default(),
            project_anchor: Default::default(),
            promoted: None,
            settings: Settings::new(win, cx),
            key: cx.new(|cx| {
                InputState::new(win, cx)
                    .masked(true)
                    .placeholder(tr("DeepSeek API Key"))
            }),
            attachments: Default::default(),
            images: HashMap::new(),
            recalling: HashSet::new(),
            directory: None,
            directory_browse: Default::default(),
            marked: HashSet::new(),
            tree: Default::default(),
            edit,
            task: cx.new(|cx| {
                TextareaState::new(win, cx)
                    .rows(4)
                    .placeholder(tr("One prompt, a fresh session in each selected project…"))
            }),
            jump: None,
            focus,
            editor,
            blanks,
            save_draft: None,
            drafts: HashMap::new(),
            discussions: HashSet::new(),
            project_pages: Default::default(),
            collapsed: HashSet::new(),
            completed_at: None,
            toggled: HashMap::new(),
            timeline: Default::default(),
            sweep: Default::default(),
            markdown_rows: markdown_view::MarkdownRows::new(&list),
            list,
            questions: Default::default(),
            rail: Default::default(),
            rail_active: Default::default(),
            rail_jump: None,
            error,
            panel: String::new(),
            hits: vec![],
        }
    }
    fn reset_key(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.key = cx.new(|cx| {
            InputState::new(win, cx)
                .masked(true)
                .placeholder(tr("DeepSeek API Key"))
        });
    }
    fn data(&self) -> &Snapshot {
        &self.machines[self.host].data
    }
    fn running_timing(&self, s: &Session, alternate: bool) -> Option<SendTiming> {
        if s.state != "running" {
            return None;
        }
        let supports = self.data().id == s.id && self.data().can_steer;
        Some(self.prefs.send_timing.resolve(alternate, supports))
    }
    fn current(&self) -> Option<&Session> {
        self.blank()
            .map(|d| &d.session)
            .or_else(|| {
                self.machines[self.host]
                    .focused
                    .and_then(|ix| self.data().sessions.get(ix))
                    .filter(|s| s.id == self.id)
            })
            .or_else(|| self.data().sessions.iter().find(|s| s.id == self.id))
    }
    fn discussing(&self) -> bool {
        self.discussions.contains(&(self.host, self.id.clone()))
    }
    fn restore_input(
        &mut self,
        key: (usize, String),
        text: String,
        mut images: Vec<String>,
        files: Vec<Attachment>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Recalled and rejected messages are editable drafts again.
        let text = if let Some(body) = text.strip_suffix(DISCUSSION_SUFFIX)
            && !text.starts_with('!')
            && self.machines[key.0]
                .data
                .sessions
                .iter()
                .any(|s| s.id == key.1 && !s.personal)
        {
            self.discussions.insert(key.clone());
            body.to_owned()
        } else {
            text
        };
        if !files.is_empty() {
            self.attachments
                .files
                .entry(key.clone())
                .or_default()
                .splice(0..0, files);
        }
        if !images.is_empty() {
            self.attachments.revision += 1;
            let saved = self.images.entry(key.clone()).or_default();
            images.append(saved);
            *saved = images;
        }
        if text.is_empty() {
            if self.host == key.0 && self.id == key.1 {
                self.capture_reply(cx);
            }
            return;
        }
        if self.host == key.0 && self.id == key.1 {
            let draft = self.editor.read(cx).value();
            let merged = if draft.is_empty() {
                text
            } else {
                format!("{text}\n\n{draft}")
            };
            self.editor.update(cx, |i, cx| {
                i.set_value(merged, win, cx);
                if self.menu == Menu::Closed {
                    i.focus(win, cx);
                }
            });
        } else {
            let draft = self.drafts.entry(key).or_default();
            if !draft.is_empty() {
                draft.insert_str(0, "\n\n");
            }
            draft.insert_str(0, &text);
        }
    }
    fn submit_editor(
        &mut self,
        mode: &str,
        text: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sending() || !self.machines[self.host].online {
            return;
        }
        if text.is_empty()
            && (mode == "shell" || (self.attached().is_empty() && self.files().is_empty()))
        {
            return;
        }
        let text = outgoing_text(text, mode, self.discussing() && !self.personal());
        if self.blank().is_some() {
            self.start_blank(mode, text, cx);
            cx.notify();
            return;
        }
        let images = if mode == "shell" {
            vec![]
        } else {
            if !self.attached().is_empty() {
                self.attachments.revision += 1;
            }
            self.images
                .remove(&(self.host, self.id.clone()))
                .unwrap_or_default()
        };
        let req = Request::Submit {
            branch: self.current().map(|s| s.branch),
            images,
            id: self.id.clone(),
            text,
            mode: mode.into(),
        }
        .with_attachments(self.files().to_vec());
        if let Err(e) = self.links[self.host].try_send(Intent::Call(req)) {
            if let Intent::Call(req) = *e {
                let inner = match req {
                    Request::Attached { request, .. } => *request,
                    r => r,
                };
                if let Request::Submit { images, .. } = inner
                    && !images.is_empty()
                {
                    self.images.insert((self.host, self.id.clone()), images);
                }
            }
            self.error = tr("Offline · request not sent").into();
            cx.notify();
            return;
        }
        self.discussions.remove(&(self.host, self.id.clone()));
        self.attachments.files.remove(&(self.host, self.id.clone()));
        if !self.prefs.manual_scroll {
            self.list.set_follow_mode(FollowMode::Tail);
        }
        self.editor.update(cx, |i, cx| {
            i.set_value("", win, cx);
            i.focus(win, cx);
        });
        self.capture_reply(cx);
    }
    fn browse_directory(&mut self, path: String, cx: &Context<Self>) {
        if self.menu != Menu::New || self.host == 0 {
            return;
        }
        let generation = self
            .directory_browse
            .start(self.host, self.field.read(cx).value().to_string());
        if self.links[self.host]
            .try_send(Intent::Browse { path, generation })
            .is_err()
        {
            self.directory_browse.pending = None;
            self.error = tr("Request not sent").into();
        }
    }
    fn complete_directory_browse(
        &mut self,
        generation: u64,
        host: usize,
        cx: &Context<Self>,
    ) -> bool {
        self.menu == Menu::New
            && host == self.host
            && self
                .directory_browse
                .complete(generation, host, &self.field.read(cx).value())
    }
    fn request(&self, req: Request) {
        let _ = self.links[self.host].try_send(Intent::Call(req));
    }
    fn apply(&mut self, n: usize, change: Update, win: &mut Window, cx: &mut Context<Self>) {
        let initial_check = matches!(&change, Update::Sync(..) | Update::Offline(_))
            && self.machines[n].remote.initial();
        match change {
            Update::Remote(result) => self.remote_result(n, result),
            Update::Metrics(frame, id, data) => {
                if self.links[n].generation() == frame.generation && self.host == n && self.id == id
                {
                    self.bar.update(cx, |bar, cx| bar.set(n, id, data, cx));
                }
                return;
            }
            Update::Stage(stage) => {
                let m = &mut self.machines[n];
                m.stage = stage;
                m.error.clear();
            }
            Update::Patch(frame, patch) => {
                if frame.generation != self.links[n].generation() {
                    return;
                }
                let activity = !patch.activities.is_empty();
                let child =
                    !patch.child_activity.is_empty() && self.host == n && self.id == patch.id;
                let live = patch.changes_live() && self.host == n && self.id == patch.id;
                let data = &mut self.machines[n].data;
                if !patch.apply(data) {
                    self.links[n].resync();
                    return;
                }
                if live {
                    let first = self.timeline.update_live(data);
                    let old = self.list.item_count();
                    let len = self.timeline.rows.len();
                    let common = len.min(old);
                    if old != len {
                        self.list.splice(common..old, len - common);
                    }
                    if first < common {
                        self.list.remeasure_items(first..common);
                    }
                }
                if !activity && !live && !child {
                    return;
                }
                if !activity {
                    // The cached sidebar observes Desk notifications. A body-only
                    // update changes neither activity nor the session ordering.
                    self.live_only = true;
                    cx.notify();
                    cx.defer_in(win, |desk, _, _| desk.live_only = false);
                    return;
                }
            }
            Update::Sync(frame, d, runtime) => {
                if n == 0 {
                    self.updates.recovery(true);
                }
                if frame.generation != self.links[n].generation() {
                    return;
                }
                self.machines[n].runtime = runtime;
                let mut d = *d;
                let prev = &mut self.machines[n];
                if !self.hosts[n].ssh.is_empty() {
                    for a in d
                        .agents
                        .iter()
                        .filter(|a| a.pending_proxy && a.auto_update && !a.managed.is_empty())
                    {
                        if !prev.online
                            || !prev
                                .data
                                .agents
                                .iter()
                                .any(|old| old.id == a.id && old.pending_proxy)
                        {
                            let _ = self.links[n].try_send(Intent::Call(Request::Agent {
                                id: a.id.clone(),
                                action: "retry_update".into(),
                                value: String::new(),
                            }));
                        }
                    }
                }
                prev.error.clear();
                let connected = !prev.online;
                if connected {
                    self.media.retry_failed();
                }
                prev.online = true;

                let active = n == self.host && d.id == self.id && !self.id.is_empty();
                // Track background runs even if this desktop has never opened
                // them. Do not light up the entire history on first connection.
                for session in d
                    .sessions
                    .iter()
                    .filter(|s| s.state == "running" || (n == 0 && s.personal))
                {
                    if !self.prefs.seen.contains_key(&session.id) {
                        let initial = if n == 0 && session.personal && !connected {
                            0
                        } else {
                            session.last
                        };
                        self.prefs.seen.insert(session.id.clone(), initial);
                    }
                }
                if active
                    && n == 0
                    && prev
                        .data
                        .sessions
                        .iter()
                        .any(|s| s.id == d.id && s.personal && s.state == "running")
                    && d.sessions
                        .iter()
                        .any(|s| s.id == d.id && s.personal && s.state == "idle")
                {
                    self.completed_at = Some((d.id.clone(), std::time::Instant::now()));
                }
                let reset = link::merge(&mut prev.data, &mut d);
                if active {
                    if reset {
                        self.rail_active.set(None);
                        self.rail_jump = None;
                        self.timeline = Default::default();
                        self.markdown_rows.clear();
                        self.toggled.clear();
                    }
                    let old = self.list.item_count();
                    if reset || old == 0 {
                        self.timeline.read_head = self.prefs.seen_heads.get(&d.id).copied();
                    }
                    let first = self.timeline.update_for_host(&d, n == 0);
                    let len = self.timeline.rows.len();
                    // An external branch switch can remove the row while editing.
                    if let Some(ix) = self.tree.inline_row
                        && self
                            .timeline
                            .rows
                            .get(ix)
                            .and_then(|r| r.entry(&d))
                            .map(|e| e.id)
                            != self.tree.selected
                    {
                        self.tree = Default::default();
                    }
                    if reset || old == 0 {
                        self.list.reset_with_uniform_height(len, TIMELINE_ROW_HINT);
                        self.list.set_follow_mode(self.prefs.follow_mode());
                        if let Some(offset) = self.replies.anchor(n, &d, &self.timeline) {
                            self.list.pause_following_tail();
                            self.list.scroll_to(offset);
                        } else if self.prefs.manual_scroll {
                            self.list.scroll_to_end();
                        }
                    } else {
                        let common = len.min(old);
                        if old != len {
                            self.list.splice(common..old, len - common);
                        }
                        if first < common {
                            self.list.remeasure_items(first..common);
                        }
                        self.toggled.retain(|i, _| {
                            self.timeline.intermediate(*i, &d)
                                || matches!(
                                    self.timeline.rows.get(*i).map(|row| &row.part),
                                    Some(
                                        timeline::Part::Tool { .. }
                                            | timeline::Part::Work(_)
                                            | timeline::Part::Pending
                                    )
                                )
                                || self
                                    .timeline
                                    .rows
                                    .get(*i)
                                    .and_then(|r| r.entry(&d))
                                    .is_some_and(|e| {
                                        e.kind == "notice" && e.data["memory_changes"].is_array()
                                    })
                        });
                    }
                    if let Some(seq) = self.jump.take()
                        && let Some(i) = self.timeline.rows.iter().position(|r| r.matches(&d, seq))
                    {
                        if matches!(
                            self.timeline.rows[i].part,
                            timeline::Part::Tool { .. } | timeline::Part::Work(_)
                        ) || self.timeline.intermediate(i, &d)
                        {
                            self.toggled.insert(i, true);
                            if let timeline::Part::Work(group) = &self.timeline.rows[i].part {
                                for row in group {
                                    if let timeline::Part::Tool { slot, .. } = row.part
                                        && (row.matches(&d, seq)
                                            || self.timeline.row_tool(row, &d, false).call_node
                                                == Some(seq))
                                    {
                                        self.timeline.tool_choices.insert((row.source, slot), true);
                                    }
                                }
                            }
                            self.list.remeasure_items(i..i + 1);
                        }
                        self.rail_jump = None;
                        self.list.scroll_to(ListOffset {
                            item_ix: i,
                            offset_in_item: px(0.),
                        });
                    }
                    if let Some(s) = d.sessions.iter().find(|s| s.id == d.id)
                        && (!s.personal || n != 0)
                    {
                        self.prefs.seen.insert(self.id.clone(), s.last);
                    }
                }
                let refresh_tree = active
                    && self.menu == Menu::Tree
                    && d.sessions
                        .iter()
                        .find(|s| s.id == d.id)
                        .is_some_and(|s| Some(s.last) != self.tree.cursor);
                self.attachments
                    .sync_sessions(n, &prev.data.sessions, &d.sessions);
                prev.sidebar_order.refresh(&d.sessions);
                prev.focused = d.sessions.iter().position(|v| v.id == d.id);
                prev.data = d;
                if n == self.host {
                    self.sync_branch(win, cx);
                }
                if active {
                    self.sync_child(connected, win, cx);
                    self.sync_question(win, cx);
                }
                self.reconcile(n, win, cx);
                if n == 0 {
                    self.sync_dock(cx);
                }
                if refresh_tree {
                    self.request(Request::Tree {
                        id: self.id.clone(),
                    });
                }
                if self.resume && n == self.host {
                    self.restore_page(win, cx);
                }
                if connected {
                    let paths: Vec<_> = self.blank_projects(n).map(|s| s.path.clone()).collect();
                    for path in paths {
                        self.register_project(n, &path);
                    }
                }
            }
            Update::Result(reply, receipt) => {
                let req = receipt.request;
                let reply = *reply;
                if let Some(generation) = receipt.browse
                    && self.complete_directory_browse(generation, n, cx)
                    && let Some(dir) = reply.directory
                {
                    self.field
                        .update(cx, |i, cx| i.set_value(dir.path.clone(), win, cx));
                    self.directory = Some(dir);
                }
                match req {
                    Request::SubAgent { .. } => self.child_response(n, &req, Ok(&reply.text), cx),
                    Request::PersonalFolder if n == 0 && !reply.text.is_empty() => {
                        cx.open_with_system(std::path::Path::new(&reply.text));
                    }
                    Request::DeleteSession { id, .. } => {
                        self.attachments.forget(&(n, id.clone()));
                        self.machines[n].data.sessions.retain(|s| s.id != id);
                        self.prefs.seen.remove(&id);
                        self.prefs.seen_heads.remove(&id);
                        if n == 0 {
                            self.forget_reply(&id);
                        }
                        if self.host == n && self.id == id {
                            self.act(Do::Overview, win, cx);
                        } else {
                            self.save_prefs();
                        }
                        let key = (n, id);
                        self.discussions.remove(&key);
                        self.drafts.remove(&key);
                        self.images.remove(&key);
                        self.questions.remove(&key);
                        self.recalling.remove(&key);
                    }
                    Request::Recall { id, .. } => {
                        let key = (n, id);
                        self.recalling.remove(&key);
                        let files = self.recalled_files(&key, reply.recalled_attachments);
                        self.restore_input(key, reply.text, reply.recalled_images, files, win, cx);
                    }
                    Request::Provider { action, .. } => {
                        self.machines[n].pending = false;
                        if action == "key" && self.settings.saving_key {
                            self.settings.builtin_connected(n, "DeepSeek", cx);
                        }
                        self.settings.provider_done(n, &action, &reply.id);
                    }
                    Request::Extension { name, input, .. }
                        if n == self.host && self.id == reply.id =>
                    {
                        if self.menu == Menu::Panel(name.clone()) {
                            self.panel = if reply.text.is_empty() {
                                tr("No output").into()
                            } else {
                                reply.text
                            };
                        } else if self
                            .data()
                            .extensions
                            .iter()
                            .any(|e| e.name == name && e.slot == "prompt")
                        {
                            if self.editor.read(cx).value().as_ref() == input {
                                self.editor
                                    .update(cx, |i, cx| i.set_value(reply.text, win, cx));
                            } else {
                                self.panel = reply.text;
                                if theme::current_preview(cx).is_some() {
                                    theme::preview(None, cx);
                                }
                                self.menu = Menu::Panel(name);
                            }
                        }
                    }
                    Request::Tree { id }
                        if n == self.host && self.id == id && self.menu == Menu::Tree =>
                    {
                        if self.tree.cursor.is_none()
                            && self.tree.selected.is_none()
                            && reply.head > 0
                        {
                            self.tree.selected = Some(reply.head);
                            self.request(Request::Preview {
                                id,
                                node: reply.head,
                            });
                        }
                        self.tree.update(
                            reply.tree,
                            reply.head,
                            reply.tree_cursor,
                            &self.field.read(cx).value(),
                        );
                    }
                    Request::Preview { id, node }
                        if n == self.host
                            && self.id == id
                            && self.menu == Menu::Tree
                            && self.tree.selected == Some(node) =>
                    {
                        self.tree.expected = reply.head;
                        self.tree.preview = reply.preview;
                    }
                    Request::Branch { ref id, .. }
                    | Request::Edit { ref id, .. }
                    | Request::Jump { ref id, .. }
                        if n == self.host && &self.id == id =>
                    {
                        self.tree.busy = false;
                        if let Request::Jump { node, .. } = req {
                            self.jump = Some(node);
                        }
                        if self.menu == Menu::Tree || self.tree.inline_row.is_some() {
                            self.act(Do::Open(Menu::Closed), win, cx);
                        }
                    }

                    Request::Search { query }
                        if self.menu == Menu::Find
                            && n == self.host
                            && self.field.read(cx).value().trim() == query =>
                    {
                        self.hits = reply.hits
                    }
                    _ => {}
                }
            }
            Update::Offline(e) => {
                if n == 0 {
                    self.updates.recovery(false);
                }
                if n == self.host {
                    self.tree.busy = false;
                }
                self.machines[n].image_connection = Default::default();
                self.machines[n].online = false;
                self.machines[n].registered.clear();
                self.machines[n].error = e;
            }
            Update::Error(e, receipt) => {
                if let Some(generation) = receipt.browse
                    && !self.complete_directory_browse(generation, n, cx)
                {
                    return;
                }
                if matches!(receipt.request, Request::SubAgent { .. }) {
                    self.child_response(n, &receipt.request, Err(&e), cx);
                    cx.notify();
                    return;
                }
                let req = Some(receipt.request);
                let (req, files) = match req {
                    Some(Request::Attached {
                        request,
                        attachments,
                    }) => (Some(*request), attachments),
                    other => (other, vec![]),
                };
                if let Some(Request::Recall { id, .. }) = &req {
                    self.recalling.remove(&(n, id.clone()));
                }
                if let Some(Request::Answer { id, node, .. } | Request::CancelQuestion { id, node }) =
                    &req
                    && let Some(q) = self.questions.get_mut(&(n, id.clone()))
                    && q.node == *node
                {
                    q.sending = false;
                }
                if let Some(Request::Start { id, .. }) = &req
                    && let Some(d) = self.blanks.get_mut(id).filter(|d| d.on(&self.hosts[n]))
                {
                    d.failed(&e);
                }
                if n == self.host
                    && matches!(
                        req,
                        Some(Request::Branch { .. } | Request::Edit { .. } | Request::Jump { .. })
                    )
                {
                    self.tree.busy = false;
                }
                if matches!(req, Some(Request::Provider { .. })) {
                    self.machines[n].pending = false;
                }
                self.error = format!("{} · {}", self.hosts[n].name, diagnostic(&e));
                if matches!(self.menu, Menu::Panel(_))
                    && matches!(req, Some(Request::Extension { .. }))
                {
                    self.panel = self.error.clone();
                }
                if let Some(Request::Submit {
                    id,
                    text,
                    mode,
                    images,
                    ..
                }) = req
                    && mode != "compact"
                {
                    let text = if mode == "shell" {
                        format!("!{text}")
                    } else {
                        text
                    };
                    self.restore_input((n, id), text, images, files, win, cx);
                }
            }
        }
        if initial_check && !self.prefs.disable_update_checks {
            self.check_remote(n, false);
        }
        cx.notify();
    }
    fn act(&mut self, action: Do, win: &mut Window, cx: &mut Context<Self>) {
        if matches!(action, Do::Open(_) | Do::Select(..)) && theme::current_preview(cx).is_some() {
            theme::preview(None, cx);
        }
        if matches!(self.menu, Menu::Settings(_)) && matches!(action, Do::Open(_) | Do::Select(..))
        {
            for machine in &mut self.machines {
                machine.remote.confirm = false;
            }
        }
        if !matches!(action, Do::Setting(Setting::Shortcut(_))) {
            self.settings.recorder = Default::default();
        }
        if !matches!(action, Do::Setting(Setting::Escape)) {
            self.settings.picker = None;
        }
        match action {
            Do::Child(action) => self.child_action(action, win, cx),
            Do::InspectHit(id, seq) => {
                self.act(Do::Select(self.host, id), win, cx);
                self.act(Do::Tree(tree::Action::Locate(seq)), win, cx);
            }
            Do::Project(action) => self.project_action(action, win, cx),
            Do::Tree(action) => self.tree_action(action, win, cx),
            Do::Mark(n, path) => {
                let key = (n, path);
                if !self.marked.remove(&key) {
                    self.marked.insert(key);
                }
            }
            Do::Dispatch => {
                let text = self.task.read(cx).value().trim().to_owned();
                if text.is_empty() || self.marked.is_empty() {
                    self.error = tr("Enter a task and select a project").into();
                    cx.notify();
                    return;
                }
                if self.marked.iter().any(|(n, _)| !self.machines[*n].online) {
                    self.error = tr("A selected host is offline").into();
                    cx.notify();
                    return;
                }
                for (n, path) in std::mem::take(&mut self.marked) {
                    let model = self.machines[n]
                        .data
                        .sessions
                        .iter()
                        .find(|s| !s.personal && s.path == path)
                        .filter(|s| self.machines[n].data.models.contains(&s.model))
                        .map(|s| s.model.clone())
                        .unwrap_or_default();
                    if self.links[n]
                        .try_send(Intent::Call(Request::Start {
                            personal: false,
                            id: uuid::Uuid::new_v4().simple().to_string(),
                            effort: None,
                            fast: None,
                            mode: "follow".into(),
                            images: vec![],
                            path: path.clone(),
                            model,
                            text: text.clone(),
                        }))
                        .is_err()
                    {
                        self.marked.insert((n, path));
                    }
                }
                if !self.marked.is_empty() {
                    cx.notify();
                    return;
                }
                self.error.clear();
                self.task.update(cx, |i, cx| i.set_value("", win, cx));
                self.act(Do::Overview, win, cx);
            }
            Do::Language(language) => {
                self.prefs.language = language;
                self.save_prefs();
                apply_locale(&self.prefs.language, cx);
                for (state, title) in [
                    (&self.settings.base, "http://127.0.0.1:11434/v1"),
                    (&self.settings.tokens, "Auto · tokens, K or M"),
                    (&self.settings.channel_name, "Channel name"),
                    (&self.settings.channel_key, "Optional API key"),
                ] {
                    state.update(cx, |i, cx| i.set_placeholder(tr(title), win, cx));
                }
                self.settings.query.update(cx, |i, cx| {
                    i.set_placeholder(tr("Search all settings…"), win, cx)
                });
                self.reset_key(win, cx);
                let placeholder = self.placeholder();
                self.editor
                    .update(cx, |f, cx| f.set_placeholder(placeholder, win, cx));
                self.task.update(cx, |f, cx| {
                    f.set_placeholder(
                        tr("One prompt, a fresh session in each selected project…"),
                        win,
                        cx,
                    )
                });
                self.list.remeasure();
            }
            Do::ProviderHost(n) => {
                self.pa_panel.close_picker();
                self.reset_key(win, cx);
                self.settings.reset_model_inputs(win, cx);
                self.settings.scope = n;
                self.settings.reset_directory();
                self.settings.visibility = 0;
                self.settings.top();
                self.error.clear();
            }
            Do::UsageView(e) => self.usage_action(e, win, cx),
            Do::Usage => cx.open_url("https://chatgpt.com/settings/usage"),
            Do::CancelLogin(n) => {
                if self.settings.scope == n {
                    self.machines[n].login = None;
                }
            }
            Do::Login(account) => {
                let n = self.settings.scope;
                if self.machines[n].login.is_some() {
                    return;
                }
                self.error.clear();
                let rx = login::start(self.hosts[n].clone(), account);
                self.machines[n].login = Some(cx.spawn(async move |this, cx| {
                    while let Ok(event) = rx.recv().await {
                        if this
                            .update(cx, |desk, cx| match event {
                                login::Event::Browser(url) => cx.open_url(&url),
                                login::Event::Finished(result) => {
                                    desk.machines[n].login = None;
                                    if let Err(e) = result {
                                        desk.error = format!(
                                            "{} · {}",
                                            desk.hosts[n].name,
                                            diagnostic(&format!("{e:#}"))
                                        );
                                    } else {
                                        desk.settings.builtin_connected(n, "OpenAI", cx);
                                    }
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
            }
            Do::Manage(mut action, mut value) => {
                let n = self.settings.scope;
                if self.machines[n].pending || !self.machines[n].online {
                    self.error = tr(if self.machines[n].pending {
                        "Refreshing…"
                    } else {
                        "Offline · request not sent"
                    })
                    .into();
                    self.settings.message.clone_from(&self.error);
                    cx.notify();
                    return;
                }
                self.settings.sheet = None;
                self.error.clear();
                if action == "save" {
                    value = self.key.read(cx).value().trim().to_owned();
                    if value.is_empty() {
                        return;
                    }
                    action = "key".into();
                    self.reset_key(win, cx);
                }
                // Replies omit credential values; remember only whether this is a save.
                self.settings.saving_key = action == "key" && !value.is_empty();
                self.machines[n].pending = self.links[n]
                    .try_send(Intent::Call(Request::Provider { action, value }))
                    .is_ok();
                if !self.machines[n].pending {
                    self.error = tr("Request not sent").into();
                }
            }
            Do::File(a) => self.file_action(a, cx),
            Do::Attach => {
                if !self.accepts_files() {
                    return;
                }
                let key = (self.host, self.id.clone());
                let generation = self.attachments.generation(&key);
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some(tr("Attach files by reference").into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await {
                        let _ = this.update(cx, |desk, cx| {
                            desk.finish_picker(key, generation, paths, cx);
                        });
                    }
                })
                .detach();
            }
            Do::RemoveImage(index) => self.remove_image(index),
            Do::Select(n, id) => {
                self.reader = None;
                self.child_folds.clear();
                self.guide_open = false;
                self.project_guide = false;
                self.save_reply = None;
                self.capture_reply(cx);
                self.reset_key(win, cx);
                self.jump = None;
                self.tree = Default::default();
                self.resume = false;
                let text = self.editor.read(cx).value().to_string();
                if let Some(d) = self
                    .blanks
                    .get_mut(&self.id)
                    .filter(|d| d.on(&self.hosts[self.host]))
                {
                    if d.text != text {
                        d.text = text;
                        self.persist_blanks();
                    }
                } else if !self.id.is_empty() {
                    self.drafts.insert((self.host, self.id.clone()), text);
                }
                if n != self.host {
                    let _ = self.links[self.host].try_send(Intent::Focus(String::new()));
                }
                self.host = n;
                self.id = id;
                self.reveal_sidebar_group();
                self.menu = Menu::Closed;
                self.directory_browse.pending = None;
                self.toggled.clear();
                self.sidebar_resize = None;
                self.restore_reply();
                let placeholder = self.placeholder();
                let draft = if let Some(d) = self.blank() {
                    d.text.clone()
                } else {
                    self.drafts
                        .remove(&(n, self.id.clone()))
                        .unwrap_or_default()
                };
                self.editor.update(cx, |i, cx| {
                    i.set_placeholder(placeholder, win, cx);
                    i.set_value(draft, win, cx);
                    i.focus(win, cx);
                });
                let data = &mut self.machines[n].data;
                data.entries.clear();
                data.subagents.clear();
                data.id.clear();
                data.live = Default::default();
                data.queue.clear();
                data.links.clear();
                data.can_steer = false;
                self.rail_active.set(None);
                self.rail_jump = None;
                self.timeline = Default::default();
                self.markdown_rows.clear();
                let blank = self.blank().is_some();
                self.list.reset(0);
                self.promoted = None;
                let _ = self.links[n].try_send(Intent::Focus(if blank {
                    String::new()
                } else {
                    self.id.clone()
                }));
                self.prefs.host = self.hosts[n].name.clone();
                self.prefs.session = self.id.clone();
                self.save_prefs();
                if self.id.is_empty() {
                    self.focus.focus(win, cx);
                }
            }
            Do::Directory(n, req) => {
                if self.machines[n].online {
                    let _ = self.links[n].try_send(Intent::Call(req));
                }
            }
            Do::Question(node, action) => self.question_action(node, action, win, cx),
            Do::Navigate(ix) => {
                if let Ok(turn) = self.timeline.users.binary_search(&ix) {
                    // A near-end target can be clamped above the top of the viewport.
                    self.rail_jump = Some(turn);
                    self.list.scroll_to(ListOffset {
                        item_ix: ix,
                        offset_in_item: px(0.),
                    });
                }
            }
            Do::ProjectGuide => {
                self.project_guide = !self.project_guide;
            }
            Do::Guide(open) => {
                self.project_guide = false;
                if self.main_chat() {
                    self.act(Do::Open(Menu::Closed), win, cx);
                    if open {
                        self.guide_open = true;
                    } else {
                        self.dismiss_guide();
                    }
                }
            }
            Do::Connect(target) => {
                if self.main_chat() {
                    self.act(Do::Open(Menu::Settings(Page::Models)), win, cx);
                    self.settings.model_page = settings::ModelPage::Connect;
                    self.settings.connection = Some(target);
                }
            }
            Do::Suggest(prompt) => {
                if (self.blank().is_some() || (self.guide_open && self.main_chat()))
                    && !self.sending()
                    && !self.editor.read(cx).is_composing()
                {
                    self.editor.update(cx, |editor, cx| {
                        // Insert like typing: preserve undo and emit Change for draft saving.
                        editor.insert(tr(prompt), win, cx);
                        editor.focus(win, cx);
                    });
                }
            }
            Do::NewHere => {
                if let Some(s) = self.current().filter(|s| !s.personal) {
                    self.open_blank(self.host, s.path.clone(), win, cx);
                } else {
                    self.act(Do::HostNew(self.host), win, cx);
                }
            }
            Do::HostNew(n) => {
                self.act(Do::Select(n, String::new()), win, cx);
                self.act(Do::Open(Menu::New), win, cx);
            }
            Do::Home => self.open_main(win, cx),
            Do::Personal(action) => {
                let rename = matches!(action, personal_panel::Action::Save);
                self.personal_action(action, win, cx);
                if rename {
                    let placeholder = self.placeholder();
                    self.editor
                        .update(cx, |e, cx| e.set_placeholder(placeholder, win, cx));
                }
            }
            Do::ToggleDiscussion => {
                if self.sending() || self.current().is_none_or(|s| s.personal) {
                    return;
                }
                let key = (self.host, self.id.clone());
                if !self.discussions.remove(&key) {
                    self.discussions.insert(key);
                }
                self.editor.update(cx, |i, cx| i.focus(win, cx));
            }
            Do::ChatTiming => {
                self.prefs.send_timing = if self.prefs.send_timing == SendTiming::AfterRun {
                    SendTiming::AfterTools
                } else {
                    SendTiming::AfterRun
                };
                self.save_prefs();
            }
            Do::Overview => self.act(Do::Select(self.host, String::new()), win, cx),
            Do::Open(menu) => {
                let was_settings = matches!(self.menu, Menu::Settings(_));
                if was_settings {
                    self.close_work();
                    self.dismiss_usage(cx);
                    self.reset_key(win, cx);
                    self.pa_panel.close_picker();
                }
                if let Menu::Settings(page) = menu {
                    if !was_settings {
                        self.settings.scope = self.host;
                        self.settings.refresh_hosts();
                    }
                    self.settings.clear(win, cx);
                    self.settings.nav_scroll.scroll_to_item(page.index());
                    self.settings.modal.focus(win, cx);
                } else if was_settings {
                    self.settings.clear(win, cx);
                }
                if self.tree.inline_row.is_some() {
                    self.remeasure_edit();
                    self.tree = Default::default();
                } else if self.menu == Menu::Tree && menu != Menu::Tree {
                    self.tree = Default::default();
                }
                self.menu = menu.clone();
                if let Menu::Settings(page) = menu
                    && page.personal()
                {
                    self.enter_personal_settings(page, win, cx);
                }
                self.model_menu.cancel_drag();
                if menu == Menu::Tree {
                    self.tree = Default::default();
                    self.request(Request::Tree {
                        id: self.id.clone(),
                    });
                }
                if matches!(
                    menu,
                    Menu::Drawer | Menu::Agents | Menu::Projects | Menu::Effort | Menu::Delete(..)
                ) {
                    self.focus.focus(win, cx);
                }
                if menu == Menu::Model {
                    self.field.update(cx, |i, cx| {
                        i.set_placeholder(tr("Search models or channels…"), win, cx);
                        i.set_value("", win, cx);
                        i.focus(win, cx);
                    });
                    self.model_cursor(true, cx);
                }
                self.hits.clear();
                self.directory = None;
                self.directory_browse.pending = None;
                if menu == Menu::Dispatch {
                    self.task.update(cx, |f, cx| f.focus(win, cx));
                }
                let default = match menu {
                    Menu::New => self
                        .current()
                        .filter(|s| !s.personal)
                        .map(|s| s.path.clone())
                        .unwrap_or_else(|| {
                            if self.host == 0 {
                                std::env::current_dir()
                                    .unwrap_or_default()
                                    .display()
                                    .to_string()
                            } else {
                                "~".into()
                            }
                        }),
                    Menu::Rename(n, ref id) => self.machines[n]
                        .data
                        .sessions
                        .iter()
                        .find(|s| s.id == *id)
                        .map(|s| s.title.clone())
                        .or_else(|| {
                            self.blanks
                                .find(id)
                                .filter(|d| {
                                    d.on(&self.hosts[n]) && d.session.title != "New session"
                                })
                                .map(|d| d.session.title.clone())
                        })
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                if matches!(menu, Menu::New | Menu::Rename(..) | Menu::Find | Menu::Tree) {
                    self.field.update(cx, |f, cx| {
                        f.set_placeholder(
                            if menu == Menu::Tree {
                                tr("Find a node")
                            } else {
                                ""
                            },
                            win,
                            cx,
                        );
                        f.set_value(default.clone(), win, cx);
                        f.focus(win, cx);
                    });
                    if menu == Menu::New {
                        self.browse_directory(default, cx);
                    }
                } else if menu == Menu::Closed {
                    if self.resume && self.machines[self.host].online {
                        self.restore_page(win, cx);
                    }
                    if self.id.is_empty() {
                        self.focus.focus(win, cx);
                    } else {
                        self.editor.update(cx, |i, cx| i.focus(win, cx));
                    }
                }
            }
            Do::ConfirmDelete => {
                if let Menu::Delete(n, id, expected) = self.menu.clone() {
                    let _ = self.links[n].try_send(Intent::Call(Request::DeleteSession {
                        id: id.clone(),
                        expected,
                    }));
                    self.act(Do::Open(Menu::Closed), win, cx);
                }
            }
            Do::Confirm => {
                let v = self.field.read(cx).value().trim().to_string();
                if v.is_empty() {
                    return;
                }
                match self.menu {
                    Menu::New => self.act(Do::Create(self.host, v), win, cx),
                    Menu::Find => self.request(Request::Search { query: v }),
                    Menu::Rename(n, ref id) => {
                        let id = id.clone();
                        let _ = self.links[n].try_send(Intent::Call(Request::Change {
                            id: id.clone(),
                            field: "title".into(),
                            value: v,
                        }));
                        self.act(Do::Open(Menu::Closed), win, cx);
                    }
                    _ => {}
                }
            }
            Do::Create(n, path) => self.open_blank(n, path, win, cx),
            Do::Pick => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(tr("Open project").into()),
                });
                cx.spawn_in(win, async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await
                        && let Some(p) = paths.first()
                    {
                        let _ = cx.update(|w, cx| {
                            this.update(cx, |desk, cx| {
                                desk.act(Do::Create(0, p.display().to_string()), w, cx)
                            })
                        });
                    }
                })
                .detach();
            }
            Do::Recall(key) => {
                let k = (self.host, self.id.clone());
                if self.attaching()
                    || self.recalling.contains(&k)
                    || !self.machines[self.host].online
                {
                    return;
                }
                let images = self.images.get(&k).map(Vec::as_slice).unwrap_or_default();
                let req = Request::Recall {
                    id: self.id.clone(),
                    key,
                    count: images.len(),
                    bytes: images.iter().map(String::len).sum(),
                };
                if self.links[self.host].try_send(Intent::Call(req)).is_ok() {
                    self.recalling.insert(k);
                }
            }
            Do::Send(alternate) => {
                self.guide_open = false;
                self.project_guide = false;
                if self.id.is_empty() || self.menu != Menu::Closed {
                    return;
                }
                let value = self.editor.read(cx).value().trim().to_owned();
                if self.attaching() || !self.machines[self.host].online {
                    return;
                }
                let (mode, text) = if let Some(cmd) = value.strip_prefix('!') {
                    ("shell", cmd.trim().to_string())
                } else {
                    let timing = self
                        .current()
                        .and_then(|s| self.running_timing(s, alternate));
                    let mode = if timing == Some(SendTiming::AfterTools) {
                        "steer"
                    } else {
                        "follow"
                    };
                    (mode, value)
                };
                if self.files().is_empty() {
                    self.submit_editor(mode, text, win, cx);
                } else {
                    self.prepare_files(mode, text, win, cx);
                }
            }
            Do::Cursor => {}
            Do::Parameter(field, value) => {
                if self.blank().is_some() {
                    self.set_blank(field, value);
                } else if field != "model"
                    || self
                        .current()
                        .is_none_or(|s| s.model != value || s.follow_personal)
                {
                    self.request(Request::Change {
                        id: self.id.clone(),
                        field: field.into(),
                        value,
                    });
                }
                if field == "model" {
                    self.act(Do::Open(Menu::Effort), win, cx)
                }
            }
            Do::Change(field, value) => {
                if self.blank().is_some() {
                    self.set_blank(&field, value);
                } else {
                    self.request(Request::Change {
                        id: self.id.clone(),
                        field,
                        value,
                    });
                }
                self.menu = Menu::Closed;
            }
            Do::Extension(name) => {
                let panel = self
                    .data()
                    .extensions
                    .iter()
                    .any(|e| e.name == name && e.slot == "panel");
                self.menu = if panel {
                    Menu::Panel(name.clone())
                } else {
                    Menu::Closed
                };
                self.panel = tr("Running…").into();
                self.request(Request::Extension {
                    project: self.blank().map(|d| d.session.path.clone()),
                    id: self.id.clone(),
                    name,
                    input: self.editor.read(cx).value().to_string(),
                });
            }
            Do::Call(Request::Discover) => self.request(Request::Discover),
            Do::Call(req) => {
                self.request(req);
                self.menu = Menu::Closed;
            }
            Do::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Do::Remote(n, a) => self.remote_action(n, a),
            Do::Upgrade(a) => self.upgrade(a, win, cx),
            Do::ToggleBar if self.menu == Menu::Drawer => self.act(Do::Open(Menu::Closed), win, cx),
            Do::ToggleBar
                if view::drawer_needed(win.viewport_size().width, self.tools_visible()) =>
            {
                self.act(Do::Open(Menu::Drawer), win, cx)
            }
            Do::ToggleBar => self.setting(Setting::Sidebar, win, cx),
            Do::ShowMore(n, path) => self.project_pages.more((n, path)),
            Do::ToggleGroup(n, p) => {
                let k = (n, p);
                if !self.collapsed.remove(&k) {
                    self.collapsed.insert(k);
                }
            }
            Do::ToggleTool(i) => {
                if i < self.list.item_count() {
                    let open = !self.expanded(i);
                    self.toggled.insert(i, open);
                    if open {
                        self.list.pause_following_tail();
                    }
                    self.list.remeasure_items(i..i + 1);
                }
            }
            Do::Colors(a) => self.color_action(a, win, cx),
            Do::Bottom => {
                self.rail_jump = None;
                if self.prefs.manual_scroll {
                    self.list.scroll_to_end()
                } else {
                    self.list.set_follow_mode(FollowMode::Tail)
                }
            }
            Do::Retry(n) => {
                let _ = self.links[n].try_send(Intent::Retry);
            }
            Do::CloseError => self.error.clear(),
            Do::Browse(path) => {
                self.browse_directory(path, cx);
            }
            Do::Setting(action) => self.setting(action, win, cx),
            Do::Config => cx.open_with_system(&home()),
            Do::Reload => {
                self.error.clear();
                self.request(Request::Reload);
                self.menu = Menu::Closed;
            }
        }
        cx.notify();
    }
}
fn apply_locale(language: &str, cx: &mut App) {
    let tag = i18n::set(language);
    gpui_component::set_locale(tag);
    let names = cx.text_system().all_font_names();
    // On Linux, GPUI resolves family names, not the CSS generic "monospace".
    #[cfg(target_os = "linux")]
    if let Some(font) = [
        "JetBrains Mono",
        "JetBrainsMono Nerd Font Mono",
        "Noto Sans Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
    ]
    .into_iter()
    .find(|f| names.iter().any(|v| v == *f))
    {
        let _ = view::MONO.set(font);
    }
    let options = match tag {
        "ja" => [
            "Yu Gothic UI",
            "Meiryo",
            "Hiragino Sans",
            "Noto Sans CJK JP",
        ],
        "zh-TW" => [
            "Microsoft JhengHei UI",
            "Microsoft JhengHei",
            "PingFang TC",
            "Noto Sans CJK TC",
        ],
        "zh-CN" => [
            "Microsoft YaHei UI",
            "Microsoft YaHei",
            "PingFang SC",
            "Noto Sans CJK SC",
        ],
        _ => ["Segoe UI", "Helvetica Neue", "Noto Sans", "DejaVu Sans"],
    };
    if let Some(font) = options.iter().find(|f| names.iter().any(|v| v == **f)) {
        Theme::update(cx, |t| t.font_family = (*font).into());
    }
}
fn main() {
    if updates::run_helper() {
        return;
    }
    let initialized = cosmos_agent::init();
    let prefs = match identity::desktop_prefs(&home()) {
        Ok(prefs) => prefs,
        Err(e) => {
            eprintln!("Cannot load or back up desktop preferences: {e:#}");
            return;
        }
    };
    let (hosts, mut error) = match Config::load() {
        Ok(cfg) => (cfg.hosts, String::new()),
        Err(e) => (
            vec![Host {
                name: "local".into(),
                ..Default::default()
            }],
            format!("{e:#}"),
        ),
    };
    // Migrate before the first draft opens the explorer, including on resume
    // (a resumed conversation need not ever send a new Start request).
    if let Err(e) = initialized.and_then(|_| cosmos_agent::personal_files::ensure()) {
        if !error.is_empty() {
            error.push_str(" · ");
        }
        error.push_str(&format!("{e:#}"));
    }
    #[cfg(any(windows, target_os = "linux"))]
    const APP_ID: &str = "io.github.kenwaytis.Cosmos";
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            #[cfg(target_os = "linux")]
            cx.set_app_identity(APP_ID, "Cosmos");
            // Match Setup's shortcuts before opening any window. A portable copy
            // must not inherit another installation's icon or relaunch target.
            #[cfg(windows)]
            if updates::installed_desktop() {
                cx.set_app_identity(APP_ID, "Cosmos");
            }
            gpui_component::init(cx);
            theme::init(&prefs.theme, cx);
            apply_locale(&prefs.language, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1190.), px(796.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    #[cfg(target_os = "linux")]
                    app_id: Some(APP_ID.into()),
                    #[cfg(target_os = "linux")]
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(680.), px(500.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some(WINDOW_TITLE.into()),
                        appears_transparent: CUSTOM_TITLE_BAR,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |win, cx| {
                    theme::observe(win, cx);
                    let view = cx.new(|cx| Desk::new(hosts, prefs, diagnostic(&error), win, cx));
                    cx.new(|cx| Root::new(view, win, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[cfg(test)]
mod discussion_tests {
    use super::outgoing_text;

    #[test]
    fn discussion_appends_one_exact_paragraph_to_followups_and_steering() {
        let expected = "正文

---

希望我们先经过几轮互动确定这个 problem/feature/fix 如何实现（Ask the questions one at a time. If a question can be answered by exploring the codebase, explore the codebase instead.），然后再开始实施。讨论互动使用 ask_user 工具。";
        for mode in ["follow", "steer"] {
            let sent = outgoing_text("正文".into(), mode, true);
            assert_eq!(sent, expected);
            assert_eq!(outgoing_text(sent, mode, true), expected);
        }
    }

    #[test]
    fn disabled_discussion_and_shell_commands_are_unchanged() {
        assert_eq!(outgoing_text("正文".into(), "follow", false), "正文");
        assert_eq!(outgoing_text("pwd".into(), "shell", true), "pwd");
    }
}

#[cfg(test)]
mod layout_tests {
    use super::Prefs;
    #[test]
    fn unified_layout_has_no_second_panel_or_mode() {
        let p:Prefs=serde_json::from_str(r#"{"showing_cosmos":true,"left_width":266,"other_layout":{"left_width":411},"right_width":296,"right_open":true}"#).unwrap();
        assert_eq!(p.left_width, Some(266.));
        assert!(p.right_open);
        assert_eq!(p.personal_tab, 1);
        assert!(!p.fold_intermediate && !p.auto_expand_work);
        let json = serde_json::to_value(&p).unwrap();
        assert!(json.get("other_layout").is_none() && json.get("showing_cosmos").is_none());
    }
}

#[cfg(test)]
mod directory_browse_tests {
    use super::DirectoryBrowse;

    #[test]
    fn editing_the_path_revokes_pending_browse_even_if_original_text_returns() {
        let mut browse = DirectoryBrowse::default();
        let first = browse.start(1, "~".into());
        assert!(!browse.complete(first, 1, "~/edited"));
        browse.edited("~/edited");
        browse.edited("~");
        assert!(!browse.complete(first, 1, "~"));
    }

    #[test]
    fn only_latest_browse_can_update_the_same_hosts_reopened_menu() {
        let mut browse = DirectoryBrowse::default();
        let old = browse.start(1, "~".into());
        browse.pending = None;
        let reopened = browse.start(1, "~".into());
        assert!(!browse.complete(old, 1, "~"));
        let newer = browse.start(1, "~".into());
        assert!(!browse.complete(reopened, 1, "~"));
        assert!(!browse.complete(newer, 2, "~"));
        browse.edited("~"); // The menu's initial set_value may emit Change.
        assert!(browse.complete(newer, 1, "~"));
        assert!(!browse.complete(newer, 1, "~"));
    }
}
