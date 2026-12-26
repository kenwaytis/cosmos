//! Desktop color themes. Only `publish` may change the visible theme. Background
//! work updates the catalog, never a captured choice or an old active snapshot.
mod colors;
mod component;
#[cfg(all(test, windows))]
mod native_tests;
mod registry;
#[cfg(test)]
mod tests;
use crate::home;
pub use colors::{Ink, hex};
use gpui::{App, Global, Hsla, Window, WindowAppearance};
pub use registry::{Registry, Source, Spec};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
}
impl Appearance {
    pub fn fallback(self) -> &'static str {
        match self {
            Self::Light => "cosmos-light",
            Self::Dark => "cosmos-dark",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light theme",
            Self::Dark => "Dark theme",
        }
    }
}
impl From<WindowAppearance> for Appearance {
    fn from(a: WindowAppearance) -> Self {
        match a {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Follow system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    #[serde(default)]
    pub accent: Option<String>,
}
impl Choice {
    pub fn seed(&self) -> Option<Hsla> {
        self.accent.as_deref().and_then(hex).filter(|c| c.a == 1.)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub mode: Mode,
    pub light: Choice,
    pub dark: Choice,
}
impl Default for Preferences {
    fn default() -> Self {
        let choice = |side: Appearance| Choice {
            id: side.fallback().into(),
            accent: None,
        };
        Self {
            mode: Mode::System,
            light: choice(Appearance::Light),
            dark: choice(Appearance::Dark),
        }
    }
}
impl Preferences {
    pub fn choice(&self, side: Appearance) -> &Choice {
        match side {
            Appearance::Light => &self.light,
            Appearance::Dark => &self.dark,
        }
    }
    pub fn commit(&mut self, preview: Preview) {
        match preview.side {
            Appearance::Light => self.light = preview.choice,
            Appearance::Dark => self.dark = preview.choice,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub side: Appearance,
    pub choice: Choice,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTheme {
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    pub ink: Ink,
    pub diagnostics: Vec<String>,
}
struct Active(Arc<ResolvedTheme>);
impl Global for Active {}
pub trait Palette {
    fn ink(&self) -> &Ink;
}
impl Palette for App {
    fn ink(&self) -> &Ink {
        &self.global::<Active>().0.ink
    }
}
pub fn active(cx: &App) -> &ResolvedTheme {
    &cx.global::<Active>().0
}
struct State {
    prefs: Preferences,
    system: Appearance,
    preview: Option<Preview>,
}
impl Global for State {}
impl State {
    fn decide(&self, reg: &Registry) -> ResolvedTheme {
        let side = match self.prefs.mode {
            Mode::System => self.system,
            Mode::Light => Appearance::Light,
            Mode::Dark => Appearance::Dark,
        };
        let (side, requested) = match &self.preview {
            Some(p) => (p.side, &p.choice),
            None => (side, self.prefs.choice(side)),
        };
        let entry = reg
            .find(&requested.id)
            .filter(|e| e.spec.appearance == side)
            .unwrap_or_else(|| reg.find(side.fallback()).expect("bundled foundation"));
        let ink = if let Some(seed) = requested.seed() {
            colors::resolve(&entry.spec, Some(seed))
        } else {
            entry.original.clone()
        };
        ResolvedTheme {
            id: entry.spec.id.clone(),
            name: entry.spec.name.clone(),
            appearance: side,
            diagnostics: ink.diagnostics(),
            ink,
        }
    }
}
fn publish(cx: &mut App) {
    let next = cx.global::<State>().decide(cx.global::<Registry>());
    if cx.try_global::<Active>().is_some_and(|a| *a.0 == next) {
        return;
    }
    let next = Arc::new(next);
    // No await, observer round-trip or drawing between these writes. Component
    // update also installs Base, Markdown defaults and refreshes all windows.
    cx.set_global(Active(next.clone()));
    component::install(&next, cx);
}
pub fn commit(prefs: &Preferences, cx: &mut App) {
    let state = cx.global_mut::<State>();
    state.prefs = prefs.clone();
    state.preview = None;
    publish(cx);
}
pub fn preview(value: Option<Preview>, cx: &mut App) {
    cx.global_mut::<State>().preview = value;
    publish(cx);
}
pub fn current_preview(cx: &App) -> Option<&Preview> {
    cx.global::<State>().preview.as_ref()
}
pub fn observe(win: &Window, cx: &mut App) {
    fn sync(w: &Window, cx: &mut App) {
        let next = w.appearance().into();
        if cx.global::<State>().system != next {
            cx.global_mut::<State>().system = next;
            publish(cx);
        }
    }
    sync(win, cx);
    win.observe_window_appearance(|w, cx| sync(w, cx)).detach();
}
pub fn folder() -> PathBuf {
    home().join("themes")
}
pub fn init(prefs: &Preferences, cx: &mut App) {
    let dir = folder();
    cx.set_global(Registry::bundled().reload(&dir));
    cx.set_global(State {
        prefs: prefs.clone(),
        system: cx.window_appearance().into(),
        preview: None,
    });
    publish(cx);
    watch(dir, cx);
}

// Watch the directory (editors often replace the inode). Serial scans, a
// bounded wakeup and a generation check cover writes during parse and rename.
fn watch(dir: PathBuf, cx: &mut App) {
    use notify::{EventKind, Watcher};
    let (tx, rx) = async_channel::bounded(1);
    let generation = Arc::new(AtomicU64::new(0));
    let count = generation.clone();
    let wake = tx.clone();
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if !matches!(event, Ok(ref e) if matches!(e.kind, EventKind::Access(_))) {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = wake.try_send(());
        }
    })
    .and_then(|mut w| {
        w.watch(&dir, notify::RecursiveMode::NonRecursive)?;
        Ok(w)
    });
    // Close the gap between the startup scan and registering the watcher.
    let _ = tx.try_send(());
    cx.spawn(async move |cx| {
        let executor = cx.background_executor().clone();
        loop {
            if watcher.is_ok() {
                if rx.recv().await.is_err() {
                    break;
                }
                loop {
                    executor.timer(Duration::from_millis(160)).await;
                    if rx.try_recv().is_err() {
                        break;
                    }
                }
            } else {
                executor.timer(Duration::from_secs(2)).await;
            }
            let ticket = generation.load(Ordering::SeqCst);
            let old = cx.update(|cx| cx.global::<Registry>().clone());
            let dir = dir.clone();
            let next = executor.spawn(async move { old.reload(&dir) }).await;
            cx.update(|cx| {
                if ticket != generation.load(Ordering::SeqCst) || cx.global::<Registry>() == &next {
                    return;
                }
                cx.set_global(next);
                publish(cx);
            });
        }
    })
    .detach();
}
// A broken appearance section must never discard session, host or read markers.
pub fn preferences<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Preferences, D::Error> {
    let data = serde_json::Value::deserialize(d)?;
    Ok(if let Some(dark) = data.as_bool() {
        Preferences {
            mode: if dark { Mode::Dark } else { Mode::Light },
            ..Default::default()
        }
    } else {
        serde_json::from_value(data).unwrap_or_default()
    })
}
pub fn presets(side: Appearance) -> [&'static str; 8] {
    let neutral = match side {
        Appearance::Light => "#373737",
        Appearance::Dark => "#DEDEDE",
    };
    [
        neutral, "#4578CC", "#36A6B4", "#58AD70", "#EDBF52", "#EA8749", "#E779A6", "#8658D8",
    ]
}
