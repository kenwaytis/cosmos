//! Desktop-only preferences and transient state for the settings window.
use super::*;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChannelKey {
    Builtin(String),
    Custom(String),
}
impl ChannelKey {
    pub fn for_model(c: &cosmos_agent::Capability) -> Self {
        if c.channel.is_empty() {
            Self::Builtin(c.provider.clone())
        } else {
            Self::Custom(c.channel.clone())
        }
    }
}
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) enum ModelPage {
    #[default]
    Directory,
    Defaults,
    Connect,
    Manage(ChannelKey),
    AddBuiltin(String),
    Detail,
}
#[derive(Clone, Copy)]
pub(crate) enum QuickChange {
    Favorite,
    Visibility,
}

fn protected(data: &Snapshot, route: &str) -> bool {
    data.catalog.title_route == route
        || data
            .models
            .first()
            .and_then(|name| data.catalog.metadata.get(name))
            .is_some_and(|c| c.route == route)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Connection {
    Providers,
    DeepSeek,
    OpenAI,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Cosmos,
    Memory,
    Context,
    Usage,
    Delegation,
    General,
    Appearance,
    Models,
    Agents,
    Subagents,
    Hosts,
    Updates,
    Keys,
}
impl Page {
    pub const ALL: [Self; 13] = [
        Self::Cosmos,
        Self::Memory,
        Self::Context,
        Self::Delegation,
        Self::Models,
        Self::Agents,
        Self::Subagents,
        Self::Hosts,
        Self::Usage,
        Self::Appearance,
        Self::General,
        Self::Updates,
        Self::Keys,
    ];
    pub fn personal(self) -> bool {
        matches!(
            self,
            Self::Cosmos | Self::Memory | Self::Context | Self::Usage | Self::Delegation
        )
    }
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&p| p == self).unwrap()
    }
    pub fn adjacent(self, reverse: bool) -> Self {
        let n = Self::ALL.len();
        Self::ALL[(self.index() + if reverse { n - 1 } else { 1 }) % n]
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Cosmos => "Cosmos",
            Self::Memory => "Memory",
            Self::Context => "Context",
            Self::Usage => "Usage",
            Self::Delegation => "Delegation policy",
            Self::General => "General",
            Self::Updates => "Updates",
            Self::Appearance => "Appearance",
            Self::Agents => "Agent management",
            Self::Subagents => "Sub Agents",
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
    Visibility,
    ModelActions,
    Host,
    Model,
    TitleModel,
    TitleEffort,
    SubagentLimit,
    SubagentModel,
    SubagentEffort,
}
#[derive(Clone)]
pub(crate) enum Sheet {
    EditHost(Option<usize>),
    RemoveHost(usize),
    SignOut(String, String),
    RemoveKey,
    Channel(String),
    RemoveChannel(String, String),
    Catalog(String),
    CopyProfile(String),
    RemoveProfile(String),
    TestModel(String),
}
#[derive(Clone)]
pub(crate) enum Setting {
    Shortcut(shortcuts::Edit),
    ModelPage(ModelPage),
    QuickModel(usize, String, QuickChange),
    SelectModel(String),
    SelectAgent(String),
    Subagents(usize, Box<Request>),
    ConfirmUninstall(String),
    ConfirmInstall(bool),
    Agent(usize, String, &'static str, String),
    FoldProvider(ChannelKey),
    Visibility(usize),
    PresetChannel(&'static str, &'static str),
    SaveChannel(usize, String),
    PickCatalog(String),
    AddModels(usize, String),
    CopyProfile(usize, String),
    ModelRequest(usize, &'static str, String),
    SaveModel(usize, String),
    ModelState(u8),
    DefaultEffort(Option<String>),
    Fast,
    Favorite,
    Auto,
    AutoUpdates,
    Sidebar,
    Tools,
    AutoExpandWork,
    FoldIntermediate,
    Follow,
    Startup(Startup),
    SendTiming(SendTiming),
    Theme(Mode),
    Search,
    Categories,
    Escape,
    Back,
    Sheet(Sheet),
    SaveHost,
    RemoveHost(usize),
    Reload(usize),
}
pub(crate) struct Settings {
    pub recorder: shortcuts::Recorder,
    pub modal: FocusHandle,
    pub categories: bool,
    pub nav_scroll: ScrollHandle,
    pub query: Entity<InputState>,
    pub accent: Entity<InputState>,
    pub theme_message: String,
    pub theme_scroll: ScrollHandle,
    pub connection: Option<Connection>,
    pub model_page: ModelPage,
    adding_channel: bool,
    pub saving_key: bool,
    pub action_route: String,
    new_channel: String,
    pub visibility: usize,
    pub model: cosmos_agent::ModelPreferences,
    pub selected_agent: String,
    pub uninstall_version: String,
    pub confirm_install: bool,
    pub agent_path: Entity<InputState>,
    pub selected_model: String,
    pub folded: HashSet<ChannelKey>,
    pub filtered_folds: HashSet<ChannelKey>,
    pub tokens: Entity<InputState>,
    pub profile_name: Entity<InputState>,
    pub copy_name: Entity<InputState>,
    pub output_tokens: Entity<InputState>,
    pub model_search: Entity<InputState>,
    pub catalog_search: Entity<InputState>,
    pub manual_id: Entity<InputState>,
    pub catalog_ids: std::collections::BTreeSet<String>,
    pub model_notice: &'static str,
    pub delegated: HashSet<String>,
    policy_scope: Option<usize>,
    new_model: String,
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
    pub detail_scroll: [ScrollHandle; 3],
}
impl Settings {
    pub fn new(win: &mut Window, cx: &mut Context<Desk>) -> Self {
        let query = cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search all settings…")));
        cx.subscribe_in(&query, win, |desk, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                desk.settings.categories = false;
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
        let model_search =
            cx.new(|cx| InputState::new(win, cx).placeholder(tr("Search models or channels…")));
        let catalog_search = cx.new(|cx| InputState::new(win, cx));
        let output_tokens = cx.new(|cx| InputState::new(win, cx));
        for field in [&model_search, &catalog_search, &output_tokens] {
            let directory_search = field == &model_search;
            cx.subscribe(field, move |desk, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    if directory_search {
                        desk.settings.filtered_folds.clear();
                    }
                    desk.settings.message.clear();
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe(&accent, |d, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                d.accent_changed(cx)
            }
        })
        .detach();
        Self {
            recorder: Default::default(),
            modal: cx.focus_handle(),
            categories: false,
            nav_scroll: ScrollHandle::new(),
            query,
            accent,
            theme_message: String::new(),
            theme_scroll: ScrollHandle::new(),
            visibility: 0,
            connection: None,
            model_page: ModelPage::Directory,
            adding_channel: false,
            saving_key: false,
            action_route: String::new(),
            new_channel: String::new(),
            model: Default::default(),
            selected_agent: String::new(),
            uninstall_version: String::new(),
            confirm_install: false,
            agent_path: cx.new(|cx| {
                InputState::new(win, cx).placeholder(tr("Absolute executable path on host"))
            }),
            selected_model: String::new(),
            folded: HashSet::new(),
            filtered_folds: HashSet::new(),
            tokens,
            profile_name: cx.new(|cx| InputState::new(win, cx)),
            copy_name: cx.new(|cx| InputState::new(win, cx)),
            output_tokens,
            model_search,
            catalog_search,
            manual_id: cx.new(|cx| InputState::new(win, cx)),
            catalog_ids: Default::default(),
            model_notice: "",
            delegated: Default::default(),
            policy_scope: None,
            new_model: String::new(),
            channel_key: cx.new(|cx| InputState::new(win, cx).masked(true).placeholder("API Key")),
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
            detail_scroll: Default::default(),
        }
    }
    pub fn reset_directory(&mut self) {
        self.policy_scope = None;
        self.delegated.clear();
        self.model_notice = "";
        self.new_model.clear();
        self.new_channel.clear();
        self.saving_key = false;
        self.action_route.clear();
        self.adding_channel = false;
        self.connection = None;
        if self.model_page != ModelPage::Defaults {
            self.model_page = ModelPage::Directory;
        }
        self.catalog_ids.clear();
        self.selected_model.clear();
        self.selected_agent.clear();
        self.uninstall_version.clear();
        self.confirm_install = false;
        self.folded.clear();
        self.filtered_folds.clear();
        self.message.clear();
    }
    // A masked input still has undo state. Drop the entity on every exit or retarget.
    fn clear_channel_key(&mut self, w: &mut Window, cx: &mut Context<Desk>) {
        self.channel_key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder(tr("API Key"))
        });
    }
    pub fn reset_model_inputs(&mut self, w: &mut Window, cx: &mut Context<Desk>) {
        self.sheet = None;
        self.clear_channel_key(w, cx);
        for input in [
            &self.model_search,
            &self.catalog_search,
            &self.manual_id,
            &self.profile_name,
            &self.copy_name,
            &self.output_tokens,
            &self.channel_name,
            &self.base,
        ] {
            input.update(cx, |i, cx| i.set_value("", w, cx));
        }
    }
    pub fn provider_done(&mut self, n: usize, action: &str, id: &str) {
        if self.scope != n {
            return;
        }
        self.model_notice = match action {
            "test_model" => "Model call succeeded",
            "test_channel" => "Catalog reachable · no model call made",
            "refresh_channel" => "Catalog updated · no model call made",
            "save_channel" if self.adding_channel => {
                self.adding_channel = false;
                self.new_channel = id.into();
                "Provider saved. Fetch its catalog or enter a model ID."
            }
            "remove_channel" | "remove_profile" => {
                self.model_page = ModelPage::Directory;
                self.selected_model.clear();
                "Removed"
            }
            "profile" | "add_models" => {
                if !id.is_empty() {
                    self.new_model = id.to_owned();
                }
                "Saved on host"
            }
            "refresh" => "Refresh completed · check provider status",
            _ => "Saved on host",
        };
    }
    pub fn builtin_connected(&mut self, n: usize, provider: &str, cx: &App) {
        if self.scope != n
            || self.sheet.is_some()
            || self.model_page != ModelPage::Connect
            || !self.query.read(cx).value().trim().is_empty()
        {
            return;
        }
        self.connection = None;
        self.model_page = ModelPage::AddBuiltin(provider.into());
        self.top();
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
            &self.profile_name,
            &self.copy_name,
            &self.output_tokens,
            &self.model_search,
            &self.catalog_search,
            &self.manual_id,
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
        self.categories = false;
        self.query.update(cx, |i, cx| i.set_value("", w, cx));
        self.reset_model_inputs(w, cx);
        self.connection = None;
        self.model_page = ModelPage::Directory;
        self.reset_directory();
        self.visibility = 0;
        self.top();
        self.sheet = None;
        self.message.clear();
    }
}

fn delegation_models(host: &Host) -> anyhow::Result<HashSet<String>> {
    use cosmos_agent::delegation::{Mode, Policy};
    let policy = Policy::load(&home(), host)?;
    let active = match policy.mode {
        Mode::Default => &[][..],
        Mode::Fixed => std::slice::from_ref(&policy.fixed),
        Mode::Auto => &policy.tiers[..],
    };
    Ok(active.iter().map(|c| c.model.clone()).collect())
}

fn editor_selection<'a>(data: &'a Snapshot, route: &str) -> Option<&'a cosmos_agent::Capability> {
    data.catalog
        .directory
        .iter()
        .filter_map(|name| data.catalog.metadata.get(name))
        .find(|c| c.route == route)
}
impl Desk {
    pub fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.error = format!("{}: {e}", tr("Could not save preferences"));
        }
    }
    pub fn expanded(&self, i: usize) -> bool {
        self.toggled.get(&i).copied().unwrap_or_else(|| {
            self.timeline.default_open(
                i,
                self.data(),
                self.prefs.auto_expand_work && self.machines[self.host].online,
            )
        })
    }
    // A host can publish its first catalog (or replace it) while settings is open.
    // Never reuse another route's draft, or overwrite typing on ordinary redraws.
    pub fn sync_model_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let settings = &mut self.settings;
        if self.menu != Menu::Settings(Page::Models) {
            return;
        }
        let n = settings.scope;
        if settings.policy_scope != Some(n) {
            settings.policy_scope = Some(n);
            settings.delegated = delegation_models(&self.hosts[n]).unwrap_or_default();
        }
        // The reply may arrive before the new channel appears in the snapshot.
        if !settings.new_channel.is_empty()
            && settings.sheet.is_none()
            && self.machines[n]
                .data
                .catalog
                .channels
                .iter()
                .any(|ch| ch.id == settings.new_channel)
        {
            let id = std::mem::take(&mut settings.new_channel);
            settings.model_page = ModelPage::Directory;
            settings.connection = None;
            self.setting(Setting::Sheet(Sheet::Catalog(id)), w, cx);
            return;
        }
        if !settings.new_model.is_empty()
            && settings.sheet.is_none()
            && let Some(c) = self.machines[n]
                .data
                .catalog
                .metadata
                .get(&settings.new_model)
        {
            let route = c.route.clone();
            settings.new_model.clear();
            // An edit reply can precede the next catalog. Keep the live draft rather
            // than reloading stale metadata or interrupting the next keystroke.
            if settings.selected_model == route {
                return;
            }
            settings.selected_model.clear();
            settings.model_page = ModelPage::Detail;
            settings.connection = None;
            settings.visibility = 0;
            settings.folded.remove(&ChannelKey::for_model(c));
            settings
                .model_search
                .update(cx, |i, cx| i.set_value("", w, cx));
            settings.top();
            self.load_model(&route, w, cx);
            return;
        }
        if settings.model_page == ModelPage::Detail
            && !self.machines[n]
                .data
                .catalog
                .metadata
                .values()
                .any(|c| c.route == settings.selected_model)
        {
            settings.selected_model.clear();
            settings.model_page = ModelPage::Directory;
        }
    }
    fn load_model(&mut self, requested: &str, w: &mut Window, cx: &mut Context<Self>) {
        let settings = &mut self.settings;
        let data = &self.machines[settings.scope].data;
        let Some(c) = editor_selection(data, requested) else {
            return;
        };
        settings.model_page = ModelPage::Detail;
        settings.top();
        if settings.selected_model == c.route {
            return;
        }
        settings.selected_model.clone_from(&c.route);
        settings.message.clear();
        settings.model = c.preferences.clone();
        settings
            .profile_name
            .update(cx, |i, cx| i.set_value(c.display.clone(), w, cx));
        settings.output_tokens.update(cx, |i, cx| {
            i.set_value(
                c.preferences
                    .max_tokens
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                w,
                cx,
            )
        });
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
            Setting::Shortcut(edit) => return self.edit_shortcut(edit, w, cx),
            Setting::SelectAgent(id) => {
                self.pa_panel.close_picker();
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
            Setting::Subagents(n, request) => {
                if self.menu != Menu::Settings(Page::Subagents) || self.settings.scope != n {
                    return;
                }
                self.error.clear();
                if !self.machines[n].online {
                    self.error = tr("Offline · request not sent").into();
                } else if self.links[n].try_send(Intent::Call(*request)).is_err() {
                    self.error = tr("Request not sent").into();
                }
                self.focus.focus(w, cx);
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
                self.settings.model_notice = "";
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
                let folds = if self.settings.visibility == 0
                    && self
                        .settings
                        .model_search
                        .read(cx)
                        .value()
                        .trim()
                        .is_empty()
                {
                    &mut self.settings.folded
                } else {
                    &mut self.settings.filtered_folds
                };
                if !folds.remove(&provider) {
                    folds.insert(provider);
                }
                return;
            }
            Setting::Visibility(index) => {
                self.settings.visibility = index;
                self.settings.filtered_folds.clear();
                self.settings.top();
                return;
            }
            Setting::ModelPage(page) => {
                self.settings.message.clear();
                self.settings.model_notice = "";
                self.settings.selected_model.clear();
                self.settings.connection = None;
                self.settings.model_page = page;
                self.settings.top();
                self.focus.focus(w, cx);
                return;
            }
            Setting::QuickModel(n, route, change) => {
                if n != self.settings.scope || self.settings.model_page != ModelPage::Directory {
                    return;
                }
                self.settings.message.clear();
                let data = &self.machines[n].data;
                let Some(c) = editor_selection(data, &route) else {
                    return;
                };
                let mut prefs = c.preferences.clone();
                match change {
                    QuickChange::Favorite => prefs.favorite = !prefs.favorite,
                    QuickChange::Visibility => {
                        if c.visible() && protected(data, &route) {
                            self.settings.message =
                                tr("Choose another default or title model first").into();
                            self.settings.top();
                            return;
                        }
                        prefs.hidden = c.visible();
                        prefs.disabled = false;
                    }
                }
                self.setting(
                    Setting::ModelRequest(
                        n,
                        "preferences",
                        serde_json::json!([route, prefs]).to_string(),
                    ),
                    w,
                    cx,
                );
                return;
            }
            Setting::ModelState(state) => {
                self.settings.message.clear();
                let data = &self.machines[self.settings.scope].data;
                if state != 0 && protected(data, &self.settings.selected_model) {
                    self.settings.message =
                        tr("Choose another default or title model first").into();
                    return;
                }
                if state == 2
                    && data.catalog.metadata.iter().any(|(name, c)| {
                        c.route == self.settings.selected_model
                            && !self.profile_uses(data, name).is_empty()
                    })
                {
                    self.settings.message = tr("Switch these references first").into();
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
                self.settings
                    .output_tokens
                    .update(cx, |i, cx| i.set_value("", w, cx));
                self.settings.model.effort = None;
                self.settings.model.fast = false;
                self.settings
                    .tokens
                    .update(cx, |i, cx| i.set_value("", w, cx));
                self.settings.message.clear();
                return;
            }
            Setting::PickCatalog(id) => {
                if !self.settings.catalog_ids.remove(&id) {
                    self.settings.catalog_ids.insert(id);
                }
                self.settings.message.clear();
                return;
            }
            Setting::AddModels(n, channel) => {
                if n != self.settings.scope
                    || !matches!(&self.settings.sheet,Some(Sheet::Catalog(id)) if *id == channel)
                {
                    return;
                }
                let mut ids = self.settings.catalog_ids.clone();
                let manual = self.settings.manual_id.read(cx).value();
                if !manual.trim().is_empty() {
                    ids.insert(manual.trim().to_string());
                }
                if ids.is_empty() {
                    self.settings.message = tr("Select models or enter a model ID").into();
                    return;
                }
                let value = serde_json::json!({"channel":channel,"ids":ids});
                self.setting(
                    Setting::ModelRequest(n, "add_models", value.to_string()),
                    w,
                    cx,
                );
                return;
            }
            Setting::CopyProfile(n, source) => {
                if n != self.settings.scope
                    || !matches!(&self.settings.sheet,Some(Sheet::CopyProfile(id)) if *id == source)
                {
                    return;
                }
                let Some(c) = self.machines[n].data.catalog.metadata.get(&source) else {
                    return;
                };
                let display = self.settings.copy_name.read(cx).value();
                if display.trim().is_empty() {
                    self.settings.message = tr("Enter a profile name").into();
                    return;
                }
                let value = serde_json::json!({"source":source,"display":display.trim(),"preferences":c.preferences});
                self.setting(
                    Setting::ModelRequest(n, "profile", value.to_string()),
                    w,
                    cx,
                );
                return;
            }
            Setting::ModelRequest(n, action, value) => {
                if n != self.settings.scope
                    || !matches!(self.menu, Menu::Settings(_))
                    || (n != 0
                        && !self
                            .settings
                            .configured
                            .iter()
                            .any(|h| same_host(h, &self.hosts[n])))
                {
                    return;
                }
                let cat = &self.machines[n].data.catalog;
                if !cat.profiles_supported
                    && !matches!(
                        action,
                        "preferences"
                            | "channel"
                            | "remove_channel"
                            | "refresh_channel"
                            | "default"
                    )
                {
                    self.settings.message = tr("Update this Host to manage model profiles").into();
                    return;
                }
                // Delegation policy belongs to this desktop, even for an SSH target.
                // Recheck at confirmation; the Host checks its own references too.
                let changing_channel = matches!(action, "save_channel" | "channel")
                    && matches!(&self.settings.sheet,Some(Sheet::Channel(id)) if cat.channels.iter().any(|c| &c.id==id && c.url != self.settings.base.read(cx).value().trim().trim_end_matches('/')));
                if matches!(action, "remove_profile" | "remove_channel") || changing_channel {
                    let Ok(pinned) = delegation_models(&self.hosts[n]) else {
                        self.settings.message =
                            tr("Policy unreadable or Host changed. Save to replace.").into();
                        return;
                    };
                    let channel = match &self.settings.sheet {
                        Some(Sheet::Channel(id)) => id,
                        _ => &value,
                    };
                    let referenced = |name: &str| {
                        if action == "remove_profile" {
                            name == value
                        } else {
                            name.split_once('/')
                                .is_some_and(|(prefix, _)| prefix == channel)
                                || cat
                                    .metadata
                                    .get(name)
                                    .is_some_and(|c| &c.channel == channel)
                        }
                    };
                    if !cat.profiles_supported
                        && (self.machines[n]
                            .data
                            .sessions
                            .iter()
                            .any(|s| referenced(&s.model))
                            || self.machines[n]
                                .data
                                .models
                                .first()
                                .is_some_and(|name| referenced(name))
                            || cat
                                .title_models()
                                .any(|(name, c)| c.route == cat.title_route && referenced(name)))
                    {
                        self.settings.message = tr("Switch these references first").into();
                        return;
                    }
                    if self
                        .blank_projects(n)
                        .chain(
                            self.blanks
                                .find(&self.identity.main_id)
                                .filter(|d| n == 0 && d.personal_on(&self.hosts[0]))
                                .map(|d| &d.session),
                        )
                        .any(|s| referenced(&s.model))
                    {
                        self.settings.message = tr("Switch the draft model first").into();
                        return;
                    }
                    if pinned.iter().any(|name| referenced(name)) {
                        self.settings.message = tr("Choose another delegation model first").into();
                        return;
                    }
                }
                self.settings.model_notice = "";
                if matches!(action, "add_models" | "profile" | "save_channel")
                    && !self.settings.query.read(cx).value().trim().is_empty()
                {
                    self.settings
                        .query
                        .update(cx, |i, cx| i.set_value("", w, cx));
                    self.menu = Menu::Settings(Page::Models);
                }
                // Keep the catalog open, including manual input and selected IDs, while fetching.
                let catalog = match &self.settings.sheet {
                    Some(Sheet::Catalog(id)) if action == "refresh_channel" && *id == value => {
                        Some(id.clone())
                    }
                    _ => None,
                };
                if action == "save_channel" && !self.machines[n].pending {
                    self.settings.adding_channel = changing_channel
                        || matches!(&self.settings.sheet,Some(Sheet::Channel(id)) if id.is_empty());
                }
                self.act(Do::Manage(action.into(), value), w, cx);
                if let Some(id) = catalog {
                    self.settings.sheet = Some(Sheet::Catalog(id));
                }
                return;
            }
            Setting::SaveModel(n, route) => {
                if n != self.settings.scope || route != self.settings.selected_model {
                    return;
                }
                self.settings.message.clear();
                let raw = self.settings.tokens.read(cx).value();
                let Some((name, c)) = self.machines[n]
                    .data
                    .catalog
                    .metadata
                    .iter()
                    .find(|(_, c)| c.route == route)
                else {
                    self.settings.message = tr("model not found").into();
                    return;
                };
                let mut prefs = self.settings.model.clone();
                let data = &self.machines[n].data;
                if (prefs.hidden || prefs.disabled) && c.visible() && protected(data, &route) {
                    self.settings.message =
                        tr("Choose another default or title model first").into();
                    return;
                }
                if prefs.disabled
                    && !c.preferences.disabled
                    && !self.profile_uses(data, name).is_empty()
                {
                    self.settings.message = tr("Switch these references first").into();
                    return;
                }
                prefs.context = if raw.trim().is_empty() {
                    None
                } else if let Some(n) = tokens(&raw).filter(|n| c.valid_window(*n)) {
                    Some(n)
                } else {
                    self.settings.message = tr("Invalid context length").into();
                    return;
                };
                let output = self.settings.output_tokens.read(cx).value();
                prefs.max_tokens = if !c.supports_max_tokens || output.trim().is_empty() {
                    None
                } else if let Some(n) = tokens(&output)
                    .filter(|n| *n <= u32::MAX as u64 && c.output.is_none_or(|max| *n <= max))
                {
                    Some(n)
                } else {
                    self.settings.message = tr("Invalid output token limit").into();
                    return;
                };
                let (action, value) = if c.profile {
                    let display = self.settings.profile_name.read(cx).value();
                    if display.trim().is_empty() {
                        self.settings.message = tr("Enter a profile name").into();
                        return;
                    }
                    (
                        "profile",
                        serde_json::json!({"source":name,"name":name,"display":display.trim(),"preferences":prefs}),
                    )
                } else {
                    ("preferences", serde_json::json!([route, prefs]))
                };
                self.setting(Setting::ModelRequest(n, action, value.to_string()), w, cx);
                return;
            }
            Setting::SaveChannel(n, id) => {
                if n != self.settings.scope
                    || !matches!(&self.settings.sheet,Some(Sheet::Channel(current)) if current==&id)
                {
                    return;
                }
                let name = self.settings.channel_name.read(cx).value();
                let url = self.settings.base.read(cx).value();
                if name.trim().is_empty() || url.trim().is_empty() || url.contains(['?', '#', '@'])
                {
                    self.settings.message = tr("Invalid channel").into();
                    return;
                }
                let value = serde_json::json!({"id":id,"name":name.trim(),"url":url.trim(),"key":self.settings.channel_key.read(cx).value().trim()});
                self.settings.clear_channel_key(w, cx);
                let action = if self.machines[n].data.catalog.profiles_supported {
                    "save_channel"
                } else {
                    "channel"
                };
                self.setting(Setting::ModelRequest(n, action, value.to_string()), w, cx);
                return;
            }
            Setting::SendTiming(timing) => self.prefs.send_timing = timing,
            Setting::Startup(mode) => {
                self.prefs.startup = mode;
            }
            Setting::AutoUpdates => {
                self.prefs.disable_update_checks = !self.prefs.disable_update_checks;
                if !self.prefs.disable_update_checks {
                    self.check_updates(false, cx);
                }
            }
            Setting::Sidebar => self.prefs.hide_sidebar = !self.prefs.hide_sidebar,
            Setting::AutoExpandWork => {
                self.prefs.auto_expand_work = !self.prefs.auto_expand_work;
                self.list.remeasure();
            }
            Setting::FoldIntermediate => {
                self.prefs.fold_intermediate = !self.prefs.fold_intermediate;
                self.list.remeasure();
            }
            Setting::Tools => {
                self.prefs.expand_tools = !self.prefs.expand_tools;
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
            Setting::Categories => {
                self.settings.categories = !self.settings.categories;
                self.focus.focus(w, cx);
                return;
            }
            Setting::Search => {
                self.settings.categories = false;
                self.settings.query.update(cx, |i, cx| i.focus(w, cx));
                return;
            }
            Setting::Escape => {
                let Menu::Settings(page) = self.menu else {
                    return;
                };
                if (page == Page::Context && self.dismiss_work(cx))
                    || (page == Page::Usage && self.dismiss_usage(cx))
                {
                    return;
                }
                if self.settings.picker.take().is_some() {
                    self.focus.focus(w, cx);
                } else if self.settings.categories {
                    self.setting(Setting::Categories, w, cx);
                } else if self.settings.sheet.is_some() {
                    self.setting(Setting::Back, w, cx);
                } else if !self.settings.query.read(cx).value().is_empty() {
                    // Search is transient. Do not reset a covered editor's draft.
                    self.settings
                        .query
                        .update(cx, |i, cx| i.set_value("", w, cx));
                    self.focus.focus(w, cx);
                } else if page == Page::Models && self.settings.model_page != ModelPage::Directory {
                    self.setting(Setting::ModelPage(ModelPage::Directory), w, cx);
                } else if self.route_picker_open() {
                    self.back_personal_settings(w, cx);
                } else if page == Page::Agents && !self.settings.selected_agent.is_empty() {
                    if self.settings.confirm_install || !self.settings.uninstall_version.is_empty()
                    {
                        self.settings.confirm_install = false;
                        self.settings.uninstall_version.clear();
                    } else {
                        self.setting(Setting::SelectAgent(String::new()), w, cx);
                    }
                } else if !page.personal() || !self.back_personal_settings(w, cx) {
                    self.act(Do::Open(Menu::Closed), w, cx);
                }
                return;
            }
            Setting::Back => {
                self.settings.clear_channel_key(w, cx);
                self.settings.sheet = None;
                self.settings.message.clear();
                self.focus.focus(w, cx);
                return;
            }
            Setting::PresetChannel(name, url) => {
                self.setting(Setting::Sheet(Sheet::Channel(String::new())), w, cx);
                self.settings
                    .channel_name
                    .update(cx, |i, cx| i.set_value(name, w, cx));
                self.settings
                    .base
                    .update(cx, |i, cx| i.set_value(url, w, cx));
                return;
            }
            Setting::Sheet(sheet) => {
                self.settings.top();
                self.settings.message.clear();
                self.focus.focus(w, cx);
                if let Sheet::Catalog(_) = sheet {
                    self.settings.catalog_ids.clear();
                    self.settings
                        .manual_id
                        .update(cx, |i, cx| i.set_value("", w, cx));
                    self.settings
                        .catalog_search
                        .update(cx, |i, cx| i.set_value("", w, cx));
                }
                if let Sheet::CopyProfile(ref name) = sheet {
                    let Some(c) = self.machines[self.settings.scope]
                        .data
                        .catalog
                        .metadata
                        .get(name)
                    else {
                        return;
                    };
                    let display = format!("{} · {}", c.display, tr("Copy"));
                    self.settings
                        .copy_name
                        .update(cx, |i, cx| i.set_value(display, w, cx));
                }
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
                    self.settings.clear_channel_key(w, cx);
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
    // On Unix a concurrent fork can keep the file description alive until exec.
    // Explicitly unlock on every return, after the final write or conflict check.
    struct EditGuard(std::fs::File);
    impl Drop for EditGuard {
        fn drop(&mut self) {
            let _ = self.0.unlock();
        }
    }
    let _lock = EditGuard(Config::edit_lock(path)?);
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
        let selected =
            |route: &str| super::editor_selection(&data, route).map(|c| c.route.as_str());
        assert_eq!(selected("local"), Some("local"));
        assert_eq!(selected("hidden-alias"), None);
        assert_eq!(selected("absent"), None);
        assert!(super::protected(&data, "hosted"));
        assert!(!super::protected(&data, "local"));
        data.catalog.title_route = "local".into();
        assert!(super::protected(&data, "local"));
    }

    #[test]
    fn existing_preferences_keep_their_behavior() {
        let p: Prefs = serde_json::from_str(
            r#"{"dark":true,"language":"zh-CN","session":"last","seen":{"last":8}}"#,
        )
        .unwrap();
        assert!(p.theme.mode == crate::Mode::Dark && !p.hide_sidebar);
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
