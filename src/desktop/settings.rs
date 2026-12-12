//! Desktop-only preferences and transient state for the settings window.
use super::*;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    General,
    Appearance,
    Models,
    Hosts,
    Keys,
}
impl Page {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Appearance,
        Self::Models,
        Self::Hosts,
        Self::Keys,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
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
    Theme,
    Host,
    Model,
}
#[derive(Clone)]
pub(crate) enum Sheet {
    EditHost(Option<usize>),
    RemoveHost(usize),
    SignOut(String, String),
    RemoveKey,
}
#[derive(Clone)]
pub(crate) enum Setting {
    Sidebar,
    Archive,
    Tools,
    Follow,
    Startup(bool),
    Theme(bool),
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
        Self {
            query,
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
    pub fn top(&mut self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.picker = None;
    }
    pub fn composing(&self, cx: &App) -> bool {
        [&self.query, &self.name, &self.address]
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
        self.top();
        self.sheet = None;
        self.message.clear();
    }
}

impl Desk {
    pub fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.error = format!("{}: {e}", tr("Could not save preferences"));
        }
    }
    pub fn tool_default(&self, i: usize) -> bool {
        self.prefs.expand_tools
            && matches!(
                self.timeline.rows.get(i).map(|r| &r.part),
                Some(timeline::Part::Tool { .. })
            )
    }
    pub fn expanded(&self, i: usize) -> bool {
        self.tool_default(i) ^ self.toggled.contains(&i)
    }
    pub fn setting(&mut self, action: Setting, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            Setting::Startup(overview) => self.prefs.start_overview = overview,
            Setting::Sidebar => {
                self.prefs.hide_sidebar = !self.prefs.hide_sidebar;
            }
            Setting::Archive => {
                self.prefs.include_archived = !self.prefs.include_archived;
                self.archive = false;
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
            Setting::Theme(dark) => {
                if self.prefs.dark != dark {
                    self.act(Do::ToggleTheme, w, cx);
                }
                return;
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
                self.settings.sheet = None;
                self.settings.message.clear();
                self.focus.focus(w, cx);
                return;
            }
            Setting::Sheet(sheet) => {
                self.settings.message.clear();
                self.focus.focus(w, cx);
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

#[cfg(test)]
mod tests {
    use super::{Config, FollowMode, Path, Prefs, update_hosts, valid_host};
    use std::fs;

    #[test]
    fn existing_preferences_keep_their_behavior() {
        let p: Prefs = serde_json::from_str(
            r#"{"dark":true,"language":"zh-CN","session":"last","seen":{"last":8}}"#,
        )
        .unwrap();
        assert!(p.dark && !p.hide_sidebar && !p.start_overview);
        assert!(!p.include_archived && !p.expand_tools);
        assert_eq!(p.follow_mode(), FollowMode::Tail);
        assert_eq!(p.seen[&p.session], 8);
        assert_eq!(p.language, "zh-CN");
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
}
