//! Desktop-only preferences and transient state for the settings window.
use super::*;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    General,
    Appearance,
    Models,
    Agents,
    Hosts,
    Keys,
}
impl Page {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Appearance,
        Self::Models,
        Self::Agents,
        Self::Hosts,
        Self::Keys,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Agents => "Agent management",
            Self::Models => "Model center",
            Self::Hosts => "Hosts & connections",
            Self::Keys => "Keyboard shortcuts",
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Picker {
    Language,
    Startup,
    SendTiming,
    Theme,
    Channel,
    Visibility,
    Host,
    Model,
    TitleModel,
    TitleEffort,
}
#[derive(Clone)]
pub(crate) enum Sheet {
    EditHost(Option<usize>),
    RemoveHost(usize),
    SignOut(String, String),
    RemoveKey,
    Channel(String),
    RemoveChannel(String, String),
}
#[derive(Clone)]
pub(crate) enum Setting {
    Tab(bool),
    SelectModel(String),
    SelectAgent(String),
    ConfirmUninstall(String),
    ConfirmInstall(bool),
    Agent(usize, String, &'static str, String),
    FoldProvider(String),
    ChannelFilter(String),
    Visibility(usize),
    SaveChannel(String),
    SaveModel(String),
    ModelState(u8),
    DefaultEffort(Option<String>),
    Fast,
    Favorite,
    Auto,
    AutoUpdates,
    Sidebar,
    Tools,
    Follow,
    Startup(Startup),
    SendTiming(SendTiming),
    Theme(Mode),
    Search,
    Clear,
    Back,
    Sheet(Sheet),
    SaveHost,
    RemoveHost(usize),
    Reload(usize),
}
pub(crate) struct Settings {
    pub query: Entity<InputState>,
    pub accent: Entity<InputState>,
    pub theme_message: String,
    pub theme_scroll: ScrollHandle,
    pub channels: bool,
    pub filter: String,
    pub visibility: usize,
    pub model: cosmos_agent::ModelPreferences,
    pub selected_agent: String,
    pub uninstall_version: String,
    pub confirm_install: bool,
    pub agent_path: Entity<InputState>,
    pub selected_model: String,
    pub folded: HashSet<String>,
    pub tokens: Entity<InputState>,
    pub channel_key: Entity<InputState>,
    pub channel_name: Entity<InputState>,
    pub base: Entity<InputState>,
    pub picker: Option<(Picker, Bounds<Pixels>)>,
    pub sheet: Option<Sheet>,
    pub scope: usize,
    pub name: Entity<InputState>,
    pub address: Entity<InputState>,
    pub configured: Vec<Host>,
    pub host_error: bool,
    pub message: String,
    pub scroll: ScrollHandle,
}
impl Settings {
    pub fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        let query = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search all settings…")));
        cx.subscribe_in(&query, win, |desk, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                desk.settings.top();
                cx.notify();
            }
        })
        .detach();
        let tokens = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Auto · tokens, K or M")));
        cx.subscribe(&tokens, |desk, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                desk.settings.message.clear();
                cx.notify()
            }
        })
        .detach();
        let accent = cx.new(|cx| InputState::new(win, cx).placeholder("#RRGGBB"));
        cx.subscribe(&accent, |d, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                d.accent_changed(cx)
            }
        })
        .detach();
        Self {
            query,
            accent,
            theme_message: String::new(),
            theme_scroll: ScrollHandle::new(),
            visibility: 0,
            channels: false,
            filter: String::new(),
            model: Default::default(),
            selected_agent: String::new(),
            uninstall_version: String::new(),
            confirm_install: false,
            agent_path: cx.new(|cx| {
                InputState::new(win, cx).placeholder(tr("Absolute executable path on host"))
            }),
            selected_model: String::new(),
            folded: HashSet::new(),
            tokens,
            channel_key: cx.new(|cx| {
                InputState::new(win, cx)
                    .masked(true)
                    .placeholder(tr("Optional API key"))
            }),
            channel_name: cx.new(|cx| InputState::new(win, cx).placeholder(tr("Channel name"))),
            base: cx.new(|cx| InputState::new(win, cx).placeholder("http://127.0.0.1:11434/v1")),
            picker: None,
            sheet: None,
            scope: 0,
            name: cx.new(|cx| InputState::new(win, cx).placeholder("devbox")),
            address: cx.new(|cx| InputState::new(win, cx).placeholder("dev@example.org")),
            configured: Vec::new(),
            host_error: false,
            message: String::new(),
            scroll: ScrollHandle::new(),
        }
    }
    pub fn reset_directory(&mut self) {
        self.selected_model.clear();
        self.selected_agent.clear();
        self.uninstall_version.clear();
        self.confirm_install = false;
        self.folded.clear();
        self.message.clear();
    }
    pub fn includes(&self, c: &cosmos_agent::Capability) -> bool {
        (self.filter.is_empty() || self.filter == c.provider)
            && match self.visibility {
                1 => c.preferences.favorite,
                2 => c.visible(),
                3 => c.preferences.hidden,
                4 => c.preferences.disabled,
                _ => true,
            }
    }
    pub fn top(&mut self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.picker = None;
    }
    pub fn composing(&self, cx: &App) -> bool {
        [
            &self.query,
            &self.accent,
            &self.tokens,
            &self.agent_path,
            &self.channel_key,
            &self.channel_name,
            &self.base,
            &self.name,
            &self.address,
        ]
        .iter()
        .any(|i| i.read(cx).is_composing())
    }
    pub fn refresh_hosts(&mut self) {
        match Config::load() {
            Ok(c) => {
                self.configured = c.hosts;
                self.host_error = false;
            }
            Err(_) => {
                self.configured.clear();
                self.host_error = true;
            }
        }
    }
    pub fn clear(&mut self, w: &mut Window, cx: &mut Context<Desk>) {
        self.query.update(cx, |i, cx| i.set_value("", w, cx));
        self.channel_key.update(cx, |i, cx| i.set_value("", w, cx));
        self.channels = false;
        self.reset_directory();
        self.filter.clear();
        self.visibility = 0;
        self.top();
        self.sheet = None;
        self.message.clear();
    }
}

fn editor_selection<'a>(
    data: &'a Snapshot,
    route: &str,
    includes: impl Fn(&cosmos_agent::Capability) -> bool,
) -> Option<&'a cosmos_agent::Capability> {
    let mut fallback = None;
    for name in &data.catalog.directory {
        let Some(c) = data.catalog.metadata.get(name).filter(|c| includes(c)) else {
            continue;
        };
        if c.route == route {
            return Some(c);
        }
        if fallback.is_none() || data.models.first() == Some(name) {
            fallback = Some(c);
        }
    }
    fallback
}
impl Desk {
    pub fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.error = format!("{}: {e}", tr("Could not save preferences"));
        }
    }
    pub fn expanded(&self, i: usize) -> bool {
        self.timeline
            .default_open(i, self.data(), self.prefs.expand_tools)
            ^ self.toggled.contains(&i)
    }
    // A host can publish its first catalog (or replace it) while settings is open.
    // Never reuse another route's draft, or overwrite typing on ordinary redraws.
    pub fn sync_model_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let settings = &mut self.settings;
        if self.menu != Menu::Settings(Page::Models)
            || settings.channels
            || !settings.query.read(cx).value().trim().is_empty()
        {
            return;
        }
        self.load_model("", w, cx);
    }
    fn load_model(&mut self, requested: &str, w: &mut Window, cx: &mut Context<Self>) {
        let settings = &mut self.settings;
        let data = &self.machines[settings.scope].data;
        let selected = if requested.is_empty() {
            &settings.selected_model
        } else {
            requested
        };
        let Some(c) = editor_selection(data, selected, |c| settings.includes(c)) else {
            settings.selected_model.clear();
            return;
        };
        if settings.selected_model == c.route {
            return;
        }
        settings.selected_model.clone_from(&c.route);
        settings.message.clear();
        settings.model = c.preferences.clone();
        settings.model.fast &= c.priority;
        settings.model.effort = settings
            .model
            .effort
            .take()
            .filter(|id| c.levels.contains(id));
        let value = c
            .preferences
            .context
            .map_or(String::new(), |n| n.to_string());
        settings
            .tokens
            .update(cx, |i, cx| i.set_value(value, w, cx));
    }
    pub fn setting(&mut self, action: Setting, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            Setting::SelectAgent(id) => {
                if !matches!(self.menu, Menu::Settings(_)) {
                    self.settings.scope = self.host;
                    self.settings.refresh_hosts();
                }

                self.settings.clear(w, cx);
                self.menu = Menu::Settings(Page::Agents);
                let path = self.machines[self.settings.scope]
                    .data
                    .agents
                    .iter()
                    .find(|a| a.id == id)
                    .map(|a| a.custom_path.clone())
                    .unwrap_or_default();
                self.settings
                    .agent_path
                    .update(cx, |i, cx| i.set_value(path, w, cx));
                self.settings.selected_agent = id;
                self.focus.focus(w, cx);
                return;
            }
            Setting::ConfirmInstall(open) => {
                self.settings.confirm_install = open;
                return;
            }
            Setting::ConfirmUninstall(version) => {
                self.settings.uninstall_version = version;
                return;
            }
            Setting::Agent(n, id, action, mut value) => {
                // Never redirect an already-rendered action after a host switch.
                if self.menu != Menu::Settings(Page::Agents)
                    || n != self.settings.scope
                    || id != self.settings.selected_agent
                {
                    return;
                }
                let machine = &self.machines[n];
                if !machine.online {
                    self.error = tr("Offline · request not sent").into();
                    return;
                }
                let req = if action == "discover" {
                    Request::Discover
                } else {
                    let Some(agent) = machine.data.agents.iter().find(|a| a.id == id) else {
                        return;
                    };
                    if action == "uninstall"
                        && (agent.managed.is_empty()
                            || self.settings.uninstall_version != agent.managed)
                    {
                        return;
                    }
                    if action == "select" && value.is_empty() {
                        value = self.settings.agent_path.read(cx).value().trim().to_owned();
                        // SSH may target a different OS. The host validates the actual file.
                        if !agent_absolute_path(&value) {
                            self.error = tr("Enter an absolute executable path").into();
                            return;
                        }
                    }
                    Request::Agent {
                        id,
                        action: action.into(),
                        value,
                    }
                };
                self.settings.uninstall_version.clear();
                self.settings.confirm_install = false;
                self.error.clear();
                if self.links[n].try_send(Intent::Call(req)).is_err() {
                    self.error = tr("Request not sent").into();
                }
                self.focus.focus(w, cx);
                return;
            }
            Setting::SelectModel(route) => {
                if !self.settings.query.read(cx).value().trim().is_empty() {
                    self.settings.clear(w, cx);
                    self.menu = Menu::Settings(Page::Models);
                }
                if self.settings.selected_model != route {
                    self.load_model(&route, w, cx);
                }
                self.focus.focus(w, cx);
                return;
            }
            Setting::FoldProvider(provider) => {
                if !self.settings.folded.remove(&provider) {
                    self.settings.folded.insert(provider);
                }
                return;
            }
            Setting::Visibility(index) => {
                self.settings.visibility = index;
                self.settings.top();
                return;
            }
            Setting::Tab(channels) => {
                self.settings.visibility = 0;
                self.settings.channels = channels;
                self.settings.filter.clear();
                self.settings.top();
                return;
            }
            Setting::ChannelFilter(id) => {
                self.settings.channels = false;
                self.settings.folded.remove(&id);
                self.settings.filter = id;
                self.settings.top();
                return;
            }
            Setting::ModelState(state) => {
                self.settings.message.clear();
                let data = &self.machines[self.settings.scope].data;
                if state != 0
                    && data
                        .models
                        .first()
                        .and_then(|name| data.catalog.metadata.get(name))
                        .is_some_and(|c| c.route == self.settings.selected_model)
                {
                    self.settings.message = tr("Choose another default model first").into();
                    return;
                }
                self.settings.model.hidden = state == 1;
                self.settings.model.disabled = state == 2;
                return;
            }
            Setting::DefaultEffort(e) => {
                self.settings.model.effort = e;
                return;
            }
            Setting::Fast => {
                self.settings.model.fast = !self.settings.model.fast;
                return;
            }
            Setting::Favorite => {
                self.settings.model.favorite = !self.settings.model.favorite;
                return;
            }
            Setting::Auto => {
                self.settings.model.effort = None;
                self.settings.model.fast = false;
                self.settings
                    .tokens
                    .update(cx, |i, cx| i.set_value("", w, cx));
                self.settings.message.clear();
                return;
            }
            Setting::SaveModel(route) => {
                if route != self.settings.selected_model {
                    return;
                }
                self.settings.message.clear();
                let raw = self.settings.tokens.read(cx).value();
                let Some(c) = self.machines[self.settings.scope]
                    .data
                    .catalog
                    .metadata
                    .values()
                    .find(|c| c.route == route)
                else {
                    self.settings.message = tr("model not found").into();
                    return;
                };
                let mut prefs = self.settings.model.clone();
                prefs.context = if raw.trim().is_empty() {
                    None
                } else if let Some(n) = tokens(&raw).filter(|n| c.valid_window(*n)) {
                    Some(n)
                } else {
                    self.settings.message = tr("Invalid context length").into();
                    return;
                };
                self.act(
                    Do::Manage(
                        "preferences".into(),
                        serde_json::json!([route, prefs]).to_string(),
                    ),
                    w,
                    cx,
                );
                return;
            }
            Setting::SaveChannel(id) => {
                let name = self.settings.channel_name.read(cx).value();
                let url = self.settings.base.read(cx).value();
                if name.trim().is_empty() || url.trim().is_empty() {
                    self.settings.message = tr("Invalid channel").into();
                    return;
                }
                let value = serde_json::json!({"id":id,"name":name.trim(),"url":url.trim(),"key":self.settings.channel_key.read(cx).value().trim()});
                self.settings
                    .channel_key
                    .update(cx, |i, cx| i.set_value("", w, cx));
                self.act(Do::Manage("channel".into(), value.to_string()), w, cx);
                return;
            }
            Setting::SendTiming(timing) => self.prefs.send_timing = timing,
            Setting::Startup(mode) => {
                self.prefs.start_overview = false;
                self.prefs.startup = mode;
            }
            Setting::AutoUpdates => {
                self.prefs.disable_update_checks = !self.prefs.disable_update_checks;
                if !self.prefs.disable_update_checks {
                    self.check_updates(false, cx);
                }
            }
            Setting::Sidebar => {
                let hidden = self.prefs.engineering_sidebar_hidden();
                if self.prefs.showing_cosmos {
                    self.prefs.other_layout.hide_sidebar = !hidden;
                } else {
                    self.prefs.hide_sidebar = !hidden;
                }
            }
            Setting::Tools => {
                self.prefs.expand_tools = !self.prefs.expand_tools;
                self.toggled.retain(|i| {
                    !matches!(
                        self.timeline.rows.get(*i).map(|r| &r.part),
                        Some(timeline::Part::Tool { .. })
                    )
                });
                self.list.remeasure();
            }
            Setting::Follow => {
                self.prefs.manual_scroll = !self.prefs.manual_scroll;
                self.list.set_follow_mode(self.prefs.follow_mode());
            }
            Setting::Theme(mode) => {
                self.prefs.theme.mode = mode;
                theme::commit(&self.prefs.theme, cx);
            }
            Setting::Search => {
                self.settings.query.update(cx, |i, cx| i.focus(w, cx));
                return;
            }
            Setting::Clear => {
                self.settings.clear(w, cx);
                self.focus.focus(w, cx);
                return;
            }
            Setting::Back => {
                self.settings
                    .channel_key
                    .update(cx, |i, cx| i.set_value("", w, cx));
                self.settings.sheet = None;
                self.settings.message.clear();
                self.focus.focus(w, cx);
                return;
            }
            Setting::Sheet(sheet) => {
                self.settings.message.clear();
                self.focus.focus(w, cx);
                if let Sheet::Channel(ref id) = sheet {
                    let c = self.machines[self.settings.scope]
                        .data
                        .catalog
                        .channels
                        .iter()
                        .find(|c| &c.id == id)
                        .cloned()
                        .unwrap_or_default();
                    self.settings
                        .channel_name
                        .update(cx, |i, cx| i.set_value(c.name, w, cx));
                    self.settings
                        .base
                        .update(cx, |i, cx| i.set_value(c.url, w, cx));
                    self.settings
                        .channel_key
                        .update(cx, |i, cx| i.set_value("", w, cx));
                }
                if let Sheet::EditHost(index) = sheet {
                    let host = index
                        .map(|i| self.settings.configured[i].clone())
                        .unwrap_or_default();
                    self.settings.name.update(cx, |v, cx| {
                        v.set_value(host.name, w, cx);
                        v.focus(w, cx)
                    });
                    self.settings
                        .address
                        .update(cx, |v, cx| v.set_value(host.ssh, w, cx));
                }
                self.settings.sheet = Some(sheet);
                return;
            }
            Setting::SaveHost | Setting::RemoveHost(_) => {
                let (index, new) = match (&self.settings.sheet, action) {
                    (Some(Sheet::EditHost(n)), Setting::SaveHost) => {
                        let name = self.settings.name.read(cx).value().trim().to_owned();
                        let ssh = self.settings.address.read(cx).value().trim().to_owned();
                        if !valid_host(&name, &ssh)
                            || self
                                .settings
                                .configured
                                .iter()
                                .enumerate()
                                .any(|(i, h)| Some(i) != *n && h.name == name)
                        {
                            self.settings.message = tr("Check host name and address").into();
                            return;
                        }
                        (*n, Some((name, ssh)))
                    }
                    (Some(Sheet::RemoveHost(i)), Setting::RemoveHost(n)) if *i == n => {
                        (Some(n), None)
                    }
                    _ => return,
                };
                match update_hosts(
                    &home().join("config.toml"),
                    &self.settings.configured,
                    index,
                    new,
                ) {
                    Ok(hosts) => {
                        // Appending preserves every live session/draft index. Never
                        // reuse a name still pointing to an edited or removed host.
                        if index.is_none()
                            && let Some(h) = hosts.last()
                            && !self.hosts.iter().any(|old| old.name == h.name)
                        {
                            self.links
                                .push(self.pool.connect(self.hosts.len(), h.clone()));
                            self.machines.push(Machine::default());
                            self.hosts.push(h.clone());
                        }
                        // The coordinator is the local Host, not this window. It
                        // must see removals and new SSH destinations as well.
                        let _ = self.links[0].try_send(Intent::Call(Request::Reload));
                        for (h, m) in self.hosts.iter().zip(&mut self.machines) {
                            m.remote.removed = !hosts.iter().any(|v| same_host(h, v));
                        }
                        self.settings.configured = hosts;
                        self.settings.sheet = None;
                        self.settings.message.clear();
                        self.focus.focus(w, cx);
                    }
                    Err(e) => self.settings.message = diagnostic(&e.to_string()),
                }
                return;
            }
            Setting::Reload(n) => {
                self.error.clear();
                let _ = self.links[n].try_send(Intent::Call(Request::Reload));
                return;
            }
        }
        self.save_prefs();
    }
}

pub(crate) fn same_host(a: &Host, b: &Host) -> bool {
    a.name == b.name && a.ssh == b.ssh && a.binary == b.binary && a.ssh_config == b.ssh_config
}
fn agent_absolute_path(path: &str) -> bool {
    !path.chars().any(char::is_control)
        && (path.starts_with('/')
            || path.starts_with(r"\\")
            || matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic()))
}
fn valid_host(name: &str, ssh: &str) -> bool {
    !name.is_empty()
        && name != "local"
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        && !ssh.is_empty()
        && !ssh.starts_with('-')
        && !ssh.chars().any(|c| c.is_control() || c.is_whitespace())
}

// Edit only the selected SSH entry, never regenerate the rest of the user's file.
// Host indices include the virtual local entry, which is not in the document.
fn update_hosts(
    path: &Path,
    expected: &[Host],
    index: Option<usize>,
    new: Option<(String, String)>,
) -> anyhow::Result<Vec<Host>> {
    use anyhow::{Context as _, ensure};
    use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};
    const CONFLICT: &str = "Configuration changed on disk; reopen to avoid overwriting changes";
    const INVALID: &str = "Could not update hosts";
    // Persist to the actual file, not over a symlink used for shared dotfiles.
    let target = path.canonicalize().context(INVALID)?;
    let path = target.as_path();
    let original = std::fs::read_to_string(path).context(INVALID)?;
    let current = Config::parse(&original).context(INVALID)?.hosts;
    ensure!(
        current.len() == expected.len()
            && current.iter().zip(expected).all(|(a, b)| same_host(a, b)),
        CONFLICT
    );
    ensure!(index.is_none_or(|i| i > 0 && i < current.len()), INVALID);
    let mut doc = original.parse::<DocumentMut>().context(INVALID)?;
    let hosts = doc
        .entry("hosts")
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
    let index = index
        .map(|i| i.checked_sub(1).context(INVALID))
        .transpose()?;
    if let Some(array) = hosts.as_array_of_tables_mut() {
        if let Some((name, ssh)) = new {
            let mut table = Table::new();
            let entry = if let Some(i) = index {
                array.get_mut(i).context(INVALID)?
            } else {
                &mut table
            };
            for (key, text) in [("name", name), ("ssh", ssh)] {
                let mut field = value(text);
                if let Some(old) = entry.get(key).and_then(Item::as_value) {
                    *field.as_value_mut().unwrap().decor_mut() = old.decor().clone();
                }
                entry[key] = field;
            }
            if index.is_none() {
                array.push(table);
            }
        } else {
            array.remove(index.context(INVALID)?);
        }
    } else {
        let array = hosts.as_array_mut().context(INVALID)?;
        if let Some((name, ssh)) = new {
            let mut table = toml_edit::InlineTable::new();
            let entry = if let Some(i) = index {
                array
                    .get_mut(i)
                    .and_then(|v| v.as_inline_table_mut())
                    .context(INVALID)?
            } else {
                &mut table
            };
            entry.insert("name", name.into());
            entry.insert("ssh", ssh.into());
            if index.is_none() {
                array.push(table);
            }
        } else {
            array.remove(index.context(INVALID)?);
        }
    }
    let mut text = doc.to_string();
    if original.contains("\r\n") {
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    let parsed = Config::parse(&text).context(INVALID)?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context(INVALID)?)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    ensure!(std::fs::read_to_string(path)? == original, CONFLICT);
    tmp.persist(path).context(INVALID)?;
    Ok(parsed.hosts)
}

// Decimal K and M; no floating point rounding and no fractional tokens.
pub(crate) fn tokens(raw: &str) -> Option<u64> {
    let s = raw.trim().to_ascii_lowercase();
    let (digits, scale) = if let Some(v) = s.strip_suffix('k') {
        (v, 1000u64)
    } else if let Some(v) = s.strip_suffix('m') {
        (v, 1000000)
    } else {
        (s.as_str(), 1)
    };
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || digits.ends_with('.')
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let denom = 10u64.checked_pow(frac.len().try_into().ok()?)?;
    let n = format!("{whole}{frac}")
        .parse::<u64>()
        .ok()?
        .checked_mul(scale)?;
    (n > 0 && n % denom == 0).then_some(n / denom)
}
#[cfg(test)]
mod tests {
    use super::{Config, FollowMode, Path, Prefs, update_hosts, valid_host};
    use std::fs;

    #[test]
    fn agent_paths_follow_target_not_desktop_os() {
        for path in [
            "/opt/bin/pi",
            r"C:\Program Files\Codex\codex.exe",
            "D:/tools/pi.exe",
            r"\\host\bin\claude.exe",
        ] {
            assert!(super::agent_absolute_path(path));
        }
        for path in ["auto", "managed", "./pi", "C:pi.exe", "/bin/pi\nargs"] {
            assert!(!super::agent_absolute_path(path));
        }
    }

    #[test]
    fn model_inspector_follows_routes_not_display_names() {
        let mut data = crate::Snapshot::default();
        for route in ["local", "hosted", "hidden-alias"] {
            data.catalog.metadata.insert(
                route.into(),
                cosmos_agent::Capability {
                    display: "Flash".into(),
                    route: route.into(),
                    ..Default::default()
                },
            );
        }
        data.catalog.directory = vec!["local".into(), "hosted".into()];
        data.models = vec!["hosted".into(), "local".into()];
        let selected = |route, filter: &str| {
            super::editor_selection(&data, route, |c| filter.is_empty() || c.route == filter)
                .map(|c| c.route.as_str())
        };
        assert_eq!(selected("", ""), Some("hosted"));
        assert_eq!(selected("local", ""), Some("local"));
        assert_eq!(selected("hosted", "local"), Some("local"));
        assert_eq!(selected("hidden-alias", ""), Some("hosted"));
        assert_eq!(selected("local", "absent"), None);
    }

    #[test]
    fn existing_preferences_keep_their_behavior() {
        let p: Prefs = serde_json::from_str(
            r#"{"dark":true,"language":"zh-CN","session":"last","seen":{"last":8}}"#,
        )
        .unwrap();
        assert!(p.theme.mode == crate::Mode::Dark && !p.hide_sidebar && !p.start_overview);
        assert!(!p.expand_tools);
        assert!(!p.disable_update_checks && p.pending_version.is_none());
        assert_eq!(p.follow_mode(), FollowMode::Tail);
        assert_eq!(p.send_timing, crate::SendTiming::AfterTools);
        assert_eq!(p.seen[&p.session], 8);
        assert_eq!(p.language, "zh-CN");
    }

    #[test]
    fn running_send_timing_respects_shortcut_and_agent_support() {
        use crate::SendTiming::*;
        for (primary, other) in [(AfterTools, AfterRun), (AfterRun, AfterTools)] {
            let p = Prefs {
                send_timing: primary,
                ..Default::default()
            };
            let saved: Prefs = serde_json::from_value(serde_json::to_value(p).unwrap()).unwrap();
            assert_eq!(saved.send_timing.resolve(false, true), primary);
            assert_eq!(saved.send_timing.resolve(true, true), other);
            assert_eq!(saved.send_timing.resolve(false, false), AfterRun);
            assert_eq!(saved.send_timing.resolve(true, false), AfterRun);
        }
    }

    #[test]
    fn new_host_input_rejects_empty_names_options_and_whitespace() {
        for (name, ssh) in [
            ("", "alias"),
            ("local", "alias"),
            ("not valid", "alias"),
            ("box", "-v"),
            ("box", ""),
            ("box", "a b"),
        ] {
            assert!(!valid_host(name, ssh));
        }
        assert!(valid_host("my-box_1", "dev@example.org"));
    }

    #[test]
    fn host_edits_preserve_unrelated_settings_and_detect_external_edits() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let base = include_str!("../../config.example.toml");
        let original = format!(
            "{base}\n[[hosts]]\nname = 'build'\nssh = 'box' # keep\nbinary = 'custom'\nssh_config = 'alt'\nother = 42\n"
        );
        fs::write(&path, &original)?;
        let initial = Config::parse(&original)?.hosts;
        let edited = update_hosts(
            &path,
            &initial,
            Some(1),
            Some(("server".into(), "dev".into())),
        )?;
        assert_eq!(edited[1].binary, "custom");
        assert_eq!(edited[1].ssh_config.as_deref(), Some(Path::new("alt")));
        let saved = fs::read_to_string(&path)?;
        assert!(
            saved.contains("# keep")
                && saved.contains("other = 42")
                && saved.contains("# Extensions receive JSON")
        );
        assert!(update_hosts(&path, &initial, Some(1), None).is_err());
        assert!(update_hosts(&path, &edited, Some(0), None).is_err());
        assert_eq!(fs::read_to_string(&path)?, saved);
        let hosts = update_hosts(&path, &edited, None, Some(("second".into(), "two".into())))?;
        let hosts = update_hosts(&path, &hosts, Some(1), None)?;
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[1].name, "second");
        assert_eq!(
            Config::parse(&fs::read_to_string(&path)?)?.models.len(),
            Config::parse(base)?.models.len()
        );
        Ok(())
    }

    #[test]
    fn inline_host_array_and_windows_line_endings_round_trip() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        let initial = "hosts = []\r\nmodels = [{name='A',id='a',url='http://localhost'}]\r\n";
        fs::write(&path, initial)?;
        let hosts = Config::parse(initial)?.hosts;
        let hosts = update_hosts(&path, &hosts, None, Some(("new".into(), "host".into())))?;
        let hosts = update_hosts(&path, &hosts, Some(1), Some(("edit".into(), "host".into())))?;
        assert_eq!(hosts[1].name, "edit");
        update_hosts(&path, &hosts, Some(1), None)?;
        assert_eq!(fs::read_to_string(path)?, initial);
        Ok(())
    }
    #[test]
    fn parse_token_budget() {
        for (s, n) in [
            ("1M", Some(1000000)),
            ("1.5k", Some(1500)),
            ("64000", Some(64000)),
            ("0", None),
            ("1.2", None),
            ("1.k", None),
            ("-2", None),
            ("9999999999999999999M", None),
        ] {
            assert_eq!(super::tokens(s), n);
        }
    }
}
