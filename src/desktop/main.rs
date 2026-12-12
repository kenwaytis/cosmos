#![cfg_attr(windows, windows_subsystem = "windows")]
mod link;
mod view;
use cosmos_agent::{Config, Entry, Host, Request, Session, Snapshot, clip, home};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState, TextareaState},
};
use link::{Intent, Update};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq)]
enum Menu {
    Closed,
    New,
    Find,
    Rename,
    Model,
    Actions,
    Settings,
    Panel(String),
    EditConfig,
    Dispatch,
}
#[derive(Clone)]
enum Do {
    Select(usize, String),
    HostNew(usize),
    Mark(usize, String),
    Dispatch,
    Jump(String, i64),
    Home,
    Open(Menu),
    Create(usize, String),
    Pick,
    Confirm,
    Send(bool),
    ToggleTheme,
    ToggleBar,
    ToggleArchive,
    ToggleGroup(usize, String),
    ToggleTool(i64),
    Change(String, String),
    Extension(String),
    Call(Request),
    Copy(String),
    Bottom,
    Config,
    SaveConfig,
    Browse(String),
    Reload,
    CloseError,
}
#[derive(Default)]
struct Machine {
    data: Snapshot,
    error: String,
    online: bool,
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Prefs {
    dark: bool,
    host: String,
    session: String,
    seen: HashMap<String, i64>,
}
impl Prefs {
    fn save(&self) {
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = std::fs::write(home().join("desktop.json"), bytes);
        }
    }
}
struct Desk {
    hosts: Vec<Host>,
    machines: Vec<Machine>,
    links: Vec<async_channel::Sender<Intent>>,
    host: usize,
    id: String,
    prefs: Prefs,
    bar: bool,
    archive: bool,
    menu: Menu,
    field: Entity<InputState>,
    settings: Entity<TextareaState>,
    original_config: String,
    directory: Option<cosmos_agent::Directory>,
    marked: HashSet<(usize, String)>,
    task: Entity<TextareaState>,
    jump: Option<i64>,
    focus: FocusHandle,
    editor: Entity<TextareaState>,
    drafts: HashMap<String, String>,
    collapsed: HashSet<(usize, String)>,
    expanded: HashSet<i64>,
    list: ListState,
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
        let (links, rx) = link::connect(hosts.clone());
        let editor = cx.new(|cx| {
            TextareaState::new(win, cx)
                .auto_grow(2, 10)
                .submit_on_enter(true)
                .placeholder("Ask for a change, or type ! to run a command…")
        });
        let field = cx.new(|cx| InputState::new(win, cx));
        cx.subscribe_in(&editor, win, |desk, _, event, win, cx| {
            if let InputEvent::PressEnter {
                secondary,
                shift: false,
            } = event
            {
                desk.act(Do::Send(*secondary), win, cx)
            }
        })
        .detach();
        cx.subscribe_in(&field, win, |desk, _, event, win, cx| match event {
            InputEvent::PressEnter { .. } => desk.act(Do::Confirm, win, cx),
            InputEvent::Change => {
                desk.hits.clear();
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
        let host = hosts.iter().position(|h| h.name == prefs.host).unwrap_or(0);
        let list = ListState::new(0, ListAlignment::Top, px(720.));
        list.set_follow_mode(FollowMode::Tail);
        let machines = (0..hosts.len()).map(|_| Machine::default()).collect();
        let focus = cx.focus_handle();
        focus.focus(win, cx);
        Self {
            hosts,
            machines,
            links,
            host,
            id: String::new(),
            prefs,
            bar: true,
            archive: false,
            menu: Menu::Closed,
            field,
            settings: cx.new(|cx| TextareaState::new(win, cx).rows(14)),
            original_config: String::new(),
            directory: None,
            marked: HashSet::new(),
            task: cx.new(|cx| {
                TextareaState::new(win, cx)
                    .rows(4)
                    .placeholder("One prompt, a fresh session in each selected project…")
            }),
            jump: None,
            focus,
            editor,
            drafts: HashMap::new(),
            collapsed: HashSet::new(),
            expanded: HashSet::new(),
            list,
            error,
            panel: String::new(),
            hits: vec![],
            resume: true,
        }
    }
    fn data(&self) -> &Snapshot {
        &self.machines[self.host].data
    }
    fn current(&self) -> Option<&Session> {
        self.data().sessions.iter().find(|s| s.id == self.id)
    }
    fn request(&self, req: Request) {
        let _ = self.links[self.host].try_send(Intent::Call(req));
    }
    fn apply(&mut self, n: usize, change: Update, win: &mut Window, cx: &mut Context<Self>) {
        match change {
            Update::Sync(d) => {
                let mut d = *d;
                let prev = &mut self.machines[n];
                prev.error.clear();
                prev.online = true;
                let same = d.id == prev.data.id;
                let old = if same { prev.data.entries.len() } else { 0 };
                let active = n == self.host && d.id == self.id && !self.id.is_empty();
                if same
                    && old != 0
                    && d.entries
                        .first()
                        .is_none_or(|e| e.seq > prev.data.entries.last().unwrap().seq)
                {
                    prev.data.entries.append(&mut d.entries);
                    d.entries = std::mem::take(&mut prev.data.entries);
                }
                if active {
                    let follow = self.list.is_following_tail();
                    let len = d.entries.len();
                    if !same || old == 0 || len < old {
                        self.list.reset(len + 1);
                        self.list.scroll_to_end();
                    } else {
                        self.list.splice(old..old + 1, len - old + 1);
                        if follow {
                            self.list.scroll_to_end();
                        }
                    }
                    if let Some(seq) = self.jump.take()
                        && let Some(i) = d.entries.iter().position(|e| e.seq == seq)
                    {
                        self.list.scroll_to_reveal_item(i);
                        if d.entries[i].kind == "tool" {
                            self.expanded.insert(seq);
                        }
                    }
                    if let Some(e) = d.entries.last() {
                        self.prefs.seen.insert(self.id.clone(), e.seq);
                    }
                }
                prev.data = d;
                if self.resume && n == self.host {
                    self.resume = false;
                    if self.current().is_none()
                        && self
                            .data()
                            .sessions
                            .iter()
                            .any(|s| s.id == self.prefs.session && !s.archived)
                    {
                        self.act(Do::Select(n, self.prefs.session.clone()), win, cx);
                    }
                }
            }
            Update::Result(reply, req) => {
                let reply = *reply;
                if let Some(dir) = reply.directory
                    && n == self.host
                    && self.menu == Menu::New
                {
                    self.field
                        .update(cx, |i, cx| i.set_value(dir.path.clone(), win, cx));
                    self.directory = Some(dir);
                }
                match req {
                    Request::Extension { name, input, .. }
                        if n == self.host && self.id == reply.id =>
                    {
                        if self.menu == Menu::Panel(name.clone()) {
                            self.panel = if reply.text.is_empty() {
                                "No output".into()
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
                                self.menu = Menu::Panel(name);
                            }
                        }
                    }
                    Request::New { .. } | Request::Fork { .. } => {
                        self.act(Do::Select(n, reply.id), win, cx)
                    }
                    Request::Change { id, field, value }
                        if n == self.host
                            && self.id == id
                            && field == "archived"
                            && value == "true" =>
                    {
                        self.act(Do::Home, win, cx)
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
                self.machines[n].online = false;
                self.machines[n].error = e;
            }
            Update::Error(e, req) => {
                self.error = format!("{} · {e}", self.hosts[n].name);
                if matches!(self.menu, Menu::Panel(_))
                    && matches!(req, Some(Request::Extension { .. }))
                {
                    self.panel = self.error.clone();
                }
                if let Some(Request::Submit { id, text, mode }) = req
                    && mode != "compact"
                {
                    let text = if mode == "shell" {
                        format!("!{text}")
                    } else {
                        text
                    };
                    if self.id == id && n == self.host {
                        let draft = self.editor.read(cx).value().to_string();
                        let text = if draft.is_empty() {
                            text
                        } else {
                            format!("{text}\n\n{draft}")
                        };
                        self.editor.update(cx, |i, cx| i.set_value(text, win, cx));
                    } else {
                        self.drafts
                            .entry(id)
                            .and_modify(|s| s.insert_str(0, &format!("{text}\n\n")))
                            .or_insert(text);
                    }
                }
            }
        }
        cx.notify();
    }
    fn act(&mut self, action: Do, win: &mut Window, cx: &mut Context<Self>) {
        match action {
            Do::Jump(id, seq) => {
                self.act(Do::Select(self.host, id), win, cx);
                self.jump = Some(seq);
            }
            Do::Mark(n, path) => {
                let key = (n, path);
                if !self.marked.remove(&key) {
                    self.marked.insert(key);
                }
            }
            Do::Dispatch => {
                let text = self.task.read(cx).value().trim().to_owned();
                if text.is_empty() || self.marked.is_empty() {
                    self.error = "Enter a task and select a project".into();
                    cx.notify();
                    return;
                }
                if self.marked.iter().any(|(n, _)| !self.machines[*n].online) {
                    self.error = "A selected host is offline".into();
                    cx.notify();
                    return;
                }
                for (n, path) in self.marked.drain() {
                    let model = self.machines[n]
                        .data
                        .sessions
                        .iter()
                        .find(|s| s.path == path && !s.archived)
                        .map(|s| s.model.clone())
                        .unwrap_or_default();
                    let _ = self.links[n].try_send(Intent::Dispatch {
                        path,
                        model,
                        text: text.clone(),
                    });
                }
                self.error.clear();
                self.task.update(cx, |i, cx| i.set_value("", win, cx));
                self.act(Do::Home, win, cx);
            }
            Do::Select(n, id) => {
                self.jump = None;
                self.resume = false;
                let text = self.editor.read(cx).value().to_string();
                if !self.id.is_empty() {
                    self.drafts.insert(self.id.clone(), text);
                }
                if n != self.host {
                    let _ = self.links[self.host].try_send(Intent::Focus(String::new()));
                }
                self.host = n;
                self.id = id;
                self.menu = Menu::Closed;
                self.expanded.clear();
                let draft = self.drafts.remove(&self.id).unwrap_or_default();
                self.editor.update(cx, |i, cx| {
                    i.set_value(draft, win, cx);
                    i.focus(win, cx);
                });
                self.machines[n].data.entries.clear();
                self.machines[n].data.id.clear();
                self.list.reset(0);
                let _ = self.links[n].try_send(Intent::Focus(self.id.clone()));
                self.prefs.host = self.hosts[n].name.clone();
                self.prefs.session = self.id.clone();
                self.prefs.save();
                if self.id.is_empty() {
                    self.focus.focus(win, cx);
                }
            }
            Do::HostNew(n) => {
                self.act(Do::Select(n, String::new()), win, cx);
                self.act(Do::Open(Menu::New), win, cx);
            }
            Do::Home => self.act(Do::Select(self.host, String::new()), win, cx),
            Do::Open(menu) => {
                self.menu = menu.clone();
                self.hits.clear();
                self.directory = None;
                if menu == Menu::Dispatch {
                    self.task.update(cx, |f, cx| f.focus(win, cx));
                }
                if menu == Menu::EditConfig {
                    match std::fs::read_to_string(home().join("config.toml")) {
                        Ok(text) => {
                            self.original_config = text.clone();
                            self.settings.update(cx, |f, cx| {
                                f.set_value(text, win, cx);
                                f.focus(win, cx);
                            });
                        }
                        Err(e) => {
                            self.error = e.to_string();
                            self.menu = Menu::Closed;
                        }
                    }
                }
                let default = match menu {
                    Menu::New => self.current().map(|s| s.path.clone()).unwrap_or_else(|| {
                        if self.host == 0 {
                            std::env::current_dir()
                                .unwrap_or_default()
                                .display()
                                .to_string()
                        } else {
                            "~".into()
                        }
                    }),
                    Menu::Rename => self.current().map(|s| s.title.clone()).unwrap_or_default(),
                    _ => String::new(),
                };
                if menu == Menu::New && self.host != 0 {
                    self.request(Request::Browse {
                        path: default.clone(),
                    });
                }
                if matches!(menu, Menu::New | Menu::Rename | Menu::Find) {
                    self.field.update(cx, |f, cx| {
                        f.set_value(default, win, cx);
                        f.focus(win, cx);
                    });
                } else if menu == Menu::Closed {
                    if self.id.is_empty() {
                        self.focus.focus(win, cx);
                    } else {
                        self.editor.update(cx, |i, cx| i.focus(win, cx));
                    }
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
                    Menu::Rename => self.act(Do::Change("title".into(), v), win, cx),
                    _ => {}
                }
            }
            Do::Create(n, path) => {
                let model = self
                    .current()
                    .filter(|s| s.path == path && n == self.host)
                    .map(|s| s.model.clone())
                    .unwrap_or_default();
                let _ = self.links[n].try_send(Intent::Call(Request::New {
                    path,
                    model,
                    title: String::new(),
                }));
                self.menu = Menu::Closed;
            }
            Do::Pick => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Open project".into()),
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
            Do::Send(steer) => {
                if self.id.is_empty() || self.menu != Menu::Closed {
                    return;
                }
                let value = self.editor.read(cx).value().trim().to_owned();
                if value.is_empty() || !self.machines[self.host].online {
                    return;
                }
                let (mode, text) = if let Some(cmd) = value.strip_prefix('!') {
                    ("shell", cmd.trim().to_string())
                } else {
                    (if steer { "steer" } else { "follow" }, value)
                };
                if text.is_empty() {
                    return;
                }
                self.request(Request::Submit {
                    id: self.id.clone(),
                    text,
                    mode: mode.into(),
                });
                self.list.scroll_to_end();
                self.editor.update(cx, |i, cx| {
                    i.set_value("", win, cx);
                    i.focus(win, cx);
                });
            }
            Do::Change(field, value) => {
                self.request(Request::Change {
                    id: self.id.clone(),
                    field,
                    value,
                });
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
                self.panel = "Running…".into();
                self.request(Request::Extension {
                    id: self.id.clone(),
                    name,
                    input: self.editor.read(cx).value().to_string(),
                });
            }
            Do::Call(req) => {
                self.request(req);
                self.menu = Menu::Closed;
            }
            Do::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Do::ToggleBar => self.bar = !self.bar,
            Do::ToggleArchive => self.archive = !self.archive,
            Do::ToggleGroup(n, p) => {
                let k = (n, p);
                if !self.collapsed.remove(&k) {
                    self.collapsed.insert(k);
                }
            }
            Do::ToggleTool(seq) => {
                if !self.expanded.remove(&seq) {
                    self.expanded.insert(seq);
                }
                if let Some(i) = self.data().entries.iter().position(|e| e.seq == seq) {
                    self.list.splice(i..i + 1, 1);
                }
            }
            Do::ToggleTheme => {
                self.prefs.dark = !self.prefs.dark;
                self.prefs.save();
                set_theme(self.prefs.dark, cx);
            }
            Do::Bottom => self.list.scroll_to_end(),
            Do::CloseError => self.error.clear(),
            Do::Browse(path) => {
                self.request(Request::Browse { path });
            }
            Do::SaveConfig => {
                let text = self.settings.read(cx).value().to_string();
                let saved = (|| -> anyhow::Result<()> {
                    use std::io::Write;
                    Config::parse(&text)?;
                    let path = home().join("config.toml");
                    anyhow::ensure!(
                        std::fs::read_to_string(&path)? == self.original_config,
                        "Configuration changed on disk; reopen to avoid overwriting changes"
                    );
                    let mut tmp = tempfile::NamedTempFile::new_in(home())?;
                    tmp.write_all(text.as_bytes())?;
                    tmp.as_file().sync_all()?;
                    tmp.persist(path)?;
                    Ok(())
                })();
                match saved {
                    Ok(()) => {
                        self.error.clear();
                        self.menu = Menu::Closed;
                        let _ = self.links[0].try_send(Intent::Call(Request::Reload));
                    }
                    Err(e) => self.error = format!("{e:#}"),
                }
            }
            Do::Config => {
                cx.reveal_path(&home().join("config.toml"));
            }
            Do::Reload => {
                self.error.clear();
                self.request(Request::Reload);
                self.menu = Menu::Closed;
            }
        }
        cx.notify();
    }
}
fn set_theme(dark: bool, cx: &mut App) {
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
}
fn main() {
    let _ = cosmos_agent::init();
    let prefs = std::fs::read(home().join("desktop.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Prefs>(&b).ok())
        .unwrap_or_default();
    let (hosts, error) = match Config::load() {
        Ok(cfg) => (cfg.hosts, String::new()),
        Err(e) => (
            vec![Host {
                name: "local".into(),
                ..Default::default()
            }],
            format!("{e:#}"),
        ),
    };
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            set_theme(prefs.dark, cx);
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
                    window_min_size: Some(size(px(680.), px(500.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Cosmos".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |win, cx| {
                    let view = cx.new(|cx| Desk::new(hosts, prefs, error, win, cx));
                    cx.new(|cx| Root::new(view, win, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
