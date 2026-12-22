//! Local desktop shortcuts. Only deviations from the platform defaults are persisted.
use super::{Context, Desk, Keystroke, Modifiers, Window, tr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shortcut {
    New,
    Find,
    Model,
    Personal,
    Sidebar,
    Home,
    Tree,
    Settings,
    Search,
    Next,
    Previous,
    Send,
    Newline,
    Alternate,
    Recall,
}
use Shortcut::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Workspace,
    Preferences,
    Composer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Chord {
    key: String,
    modifiers: Modifiers,
}
impl Chord {
    fn matches(&self, k: &Keystroke) -> bool {
        self.modifiers == k.modifiers && self.key == k.key
    }
    fn display(&self) -> String {
        let m = self.modifiers;
        let mut parts = vec![];
        if m.control {
            parts.push("Ctrl");
        }
        if m.platform {
            parts.push(if cfg!(target_os = "macos") {
                "⌘"
            } else if cfg!(windows) {
                "Win"
            } else {
                "Super"
            });
        }
        if m.alt {
            parts.push(if cfg!(target_os = "macos") {
                "Option"
            } else {
                "Alt"
            });
        }
        if m.shift {
            parts.push("Shift");
        }
        if m.function {
            parts.push("Fn");
        }
        let name = self.key.to_uppercase();
        parts.push(match self.key.as_str() {
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            "enter" => "Enter",
            "tab" => "Tab",
            "space" => "Space",
            _ => &name,
        });
        parts.join(" + ")
    }
}

impl Shortcut {
    pub const ALL: &[Self] = &[
        New, Find, Model, Personal, Sidebar, Home, Tree, Settings, Search, Next, Previous, Send,
        Newline, Alternate, Recall,
    ];
    pub fn scope(self) -> Scope {
        match self {
            Search | Next | Previous => Scope::Preferences,
            Send | Newline | Alternate | Recall => Scope::Composer,
            _ => Scope::Workspace,
        }
    }
    // Stable preference id, translation key, default GPUI keystroke.
    fn spec(self) -> (&'static str, &'static str, &'static str) {
        match self {
            New => ("new", "New session", "ctrl-n"),
            Find => ("find", "Find session", "ctrl-k"),
            Model => ("model", "Choose a model", "ctrl-m"),
            Personal => ("personal", "New personal chat", "ctrl-shift-n"),
            Sidebar => ("sidebar", "Toggle sidebar", "ctrl-b"),
            Home => ("home", "Global chat", "ctrl-shift-e"),
            Tree => ("tree", "Conversation Tree", "ctrl-t"),
            Settings => ("settings", "Settings", "ctrl-,"),
            Search => ("search_settings", "Search all settings…", "ctrl-f"),
            Next => ("next_category", "Next settings category", "ctrl-tab"),
            Previous => (
                "previous_category",
                "Previous settings category",
                "ctrl-shift-tab",
            ),
            Send => ("send", "Send", "enter"),
            Newline => ("newline", "New line", "shift-enter"),
            Alternate => (
                "alternate",
                "Use alternate send timing while running",
                "ctrl-enter",
            ),
            Recall => ("recall", "Recall latest queued message", "up"),
        }
    }
    pub fn title(self) -> &'static str {
        self.spec().1
    }
    fn default_chord(self) -> &'static Chord {
        static DEFAULTS: std::sync::LazyLock<Vec<Chord>> = std::sync::LazyLock::new(|| {
            Shortcut::ALL
                .iter()
                .map(|s| {
                    let mut k = Keystroke::parse(s.spec().2).unwrap();
                    if cfg!(target_os = "macos")
                        && k.modifiers.control
                        && !matches!(s, Next | Previous)
                    {
                        k.modifiers.control = false;
                        k.modifiers.platform = true;
                    }
                    Chord {
                        key: k.key,
                        modifiers: k.modifiers,
                    }
                })
                .collect()
        });
        &DEFAULTS[self as usize]
    }
    fn accepts(self, key: &str, m: Modifiers) -> bool {
        // Never steal ordinary typing, modal dismissal, or focus traversal.
        if matches!(
            key,
            "" | "escape" | "control" | "shift" | "alt" | "platform" | "function"
        ) {
            return false;
        }
        if key == "tab" {
            return m.control && self.scope() == Scope::Preferences;
        }
        if key == "enter" && self.scope() == Scope::Composer {
            return true;
        }
        if self == Recall && key == "up" {
            return true;
        }
        m.control
            || m.platform
            || m.alt
            || key
                .strip_prefix('f')
                .is_some_and(|n| matches!(n.parse::<u8>(), Ok(1..=24)))
    }
}

#[derive(Default, Serialize)]
#[serde(transparent)]
pub(crate) struct Bindings(BTreeMap<String, Option<Chord>>);

// A bad override must not disable typing or prevent desktop.json from loading.
// Check conflicts after loading all entries so that swapped shortcuts survive.
impl<'de> Deserialize<'de> for Bindings {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut value = serde_json::Value::deserialize(d)?;
        let mut bindings = Self::default();
        for &s in Shortcut::ALL {
            let id = s.spec().0;
            if let Some(raw) = value.get_mut(id)
                && let Ok(chord) = serde_json::from_value::<Option<Chord>>(raw.take())
                && chord
                    .as_ref()
                    .is_none_or(|c| s.accepts(&c.key, c.modifiers))
                && chord.as_ref() != Some(s.default_chord())
            {
                bindings.0.insert(id.into(), chord);
            }
        }
        if Shortcut::ALL
            .iter()
            .any(|&s| bindings.conflict(s, bindings.chord(s)).is_some())
        {
            return Ok(Self::default());
        }
        Ok(bindings)
    }
}
impl Bindings {
    fn chord(&self, s: Shortcut) -> Option<&Chord> {
        match self.0.get(s.spec().0) {
            Some(chord) => chord.as_ref(),
            None => Some(s.default_chord()),
        }
    }
    pub fn changed(&self, s: Shortcut) -> bool {
        self.0.contains_key(s.spec().0)
    }
    pub fn label(&self, s: Shortcut) -> Option<String> {
        self.chord(s).map(Chord::display)
    }
    pub fn resolve(&self, k: &Keystroke, scope: Scope) -> Option<Shortcut> {
        Shortcut::ALL
            .iter()
            .copied()
            .find(|&s| s.scope() == scope && self.chord(s).is_some_and(|c| c.matches(k)))
    }
    fn conflict(&self, s: Shortcut, chord: Option<&Chord>) -> Option<Shortcut> {
        let c = chord?;
        // Settings is modal. Workspace shortcuts are also live in the composer.
        Shortcut::ALL.iter().copied().find(|&other| {
            other != s
                && (other.scope() == Scope::Preferences) == (s.scope() == Scope::Preferences)
                && self.chord(other) == Some(c)
        })
    }
    fn set(&mut self, s: Shortcut, chord: Option<Chord>) -> Result<(), Shortcut> {
        if let Some(other) = self.conflict(s, chord.as_ref()) {
            return Err(other);
        }
        if chord.as_ref() == Some(s.default_chord()) {
            self.0.remove(s.spec().0);
        } else {
            self.0.insert(s.spec().0.into(), chord);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Edit {
    Record(Shortcut),
    Clear(Shortcut),
    Reset(Shortcut),
    ResetAll,
    Cancel,
}

#[derive(Default)]
pub(crate) struct Recorder {
    pub active: Option<Shortcut>,
    pub error: Option<(Shortcut, String)>,
}
impl Desk {
    pub fn edit_shortcut(&mut self, edit: Edit, w: &mut Window, cx: &mut Context<Self>) {
        self.settings.recorder = Recorder::default();
        match edit {
            Edit::Record(s) => {
                self.settings.recorder.active = Some(s);
                self.settings.modal.focus(w, cx);
            }
            Edit::Cancel => (),
            Edit::Clear(s) => self.bind_shortcut(s, None),
            Edit::Reset(s) => self.bind_shortcut(s, Some(s.default_chord().clone())),
            Edit::ResetAll => {
                self.prefs.shortcuts = Bindings::default();
                self.save_prefs();
            }
        }
    }
    fn bind_shortcut(&mut self, s: Shortcut, chord: Option<Chord>) {
        match self.prefs.shortcuts.set(s, chord) {
            Ok(()) => {
                self.settings.recorder = Recorder::default();
                self.save_prefs();
            }
            Err(other) => {
                self.settings.recorder.error = Some((
                    s,
                    format!("{}: {}", tr("Shortcut already in use"), tr(other.title())),
                ))
            }
        }
    }
    pub fn record_shortcut(&mut self, s: Shortcut, k: &Keystroke, cx: &mut Context<Self>) {
        if k.key == "escape" {
            self.settings.recorder = Recorder::default();
        } else if s.accepts(&k.key, k.modifiers) {
            self.bind_shortcut(
                s,
                Some(Chord {
                    key: k.key.clone(),
                    modifiers: k.modifiers,
                }),
            );
        } else {
            self.settings.recorder.error = Some((s, tr("Use a modifier or a function key").into()));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Prefs;
    fn event(c: &Chord) -> Keystroke {
        Keystroke {
            key: c.key.clone(),
            modifiers: c.modifiers,
            key_char: None,
        }
    }
    #[test]
    fn legacy_preferences_resolve_every_default_exactly() {
        let prefs: Prefs = serde_json::from_str("{}").unwrap();
        for &s in Shortcut::ALL {
            let chord = s.default_chord();
            assert!(s.accepts(&chord.key, chord.modifiers));
            assert_eq!(chord.key, Keystroke::parse(s.spec().2).unwrap().key);
            assert_eq!(prefs.shortcuts.resolve(&event(chord), s.scope()), Some(s));
            assert!(!prefs.shortcuts.changed(s));
        }
        let mut k = event(Find.default_chord());
        k.modifiers.shift = true;
        assert_eq!(prefs.shortcuts.resolve(&k, Scope::Workspace), None);
    }
    #[test]
    fn conflict_checks_only_overlapping_scopes_and_never_overwrites() {
        let mut keys = Bindings::default();
        let chord = Some(Find.default_chord().clone());
        assert_eq!(keys.set(New, chord.clone()), Err(Find));
        assert_eq!(keys.set(Send, chord.clone()), Err(Find));
        assert!(keys.0.is_empty());
        keys.set(Search, chord).unwrap();
        let k = event(Find.default_chord());
        assert_eq!(keys.resolve(&k, Scope::Workspace), Some(Find));
        assert_eq!(keys.resolve(&k, Scope::Preferences), Some(Search));
    }
    #[test]
    fn cleared_and_swapped_keys_survive_restart_and_reset() {
        let mut keys = Bindings::default();
        keys.set(Find, None).unwrap();
        keys.set(Send, None).unwrap();
        keys.set(Newline, Some(Send.default_chord().clone()))
            .unwrap();
        keys.set(Send, Some(Newline.default_chord().clone()))
            .unwrap();
        let mut loaded: Bindings =
            serde_json::from_value(serde_json::to_value(keys).unwrap()).unwrap();
        assert_eq!(
            loaded.resolve(&event(Send.default_chord()), Scope::Composer),
            Some(Newline)
        );
        assert_eq!(
            loaded.resolve(&event(Newline.default_chord()), Scope::Composer),
            Some(Send)
        );
        assert_eq!(loaded.label(Find), None);
        assert_eq!(
            loaded.resolve(&event(Find.default_chord()), Scope::Workspace),
            None
        );
        assert_eq!(
            loaded.set(Send, Some(Send.default_chord().clone())),
            Err(Newline)
        );
        loaded
            .set(Find, Some(Find.default_chord().clone()))
            .unwrap();
        assert!(!loaded.changed(Find));
    }
    #[test]
    fn invalid_overrides_cannot_capture_text_or_break_preferences() {
        let prefs: Prefs = serde_json::from_str(
            r#"{"language":"ja","shortcuts":{"new":{"key":"a","modifiers":{}},"find":42}}"#,
        )
        .unwrap();
        assert_eq!(prefs.language, "ja");
        assert!(prefs.shortcuts.0.is_empty());
        for key in ["escape", "tab", "a", "space", "enter", "shift"] {
            assert!(!New.accepts(key, Modifiers::default()));
        }
        assert!(New.accepts("f12", Modifiers::default()));
        assert!(!New.accepts("escape", Modifiers::control()));
    }
}
