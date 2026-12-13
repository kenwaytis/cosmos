//! User commands only. System and filesystem events never go through Desk::act.
use super::*;
use theme::{Preview, Registry, Source};
#[derive(Clone)]
pub enum ColorAction {
    Edit(Appearance),
    Select(String),
    Accent(Option<String>),
    Cancel,
    Save { use_now: bool },
    Import,
    Copy(String),
    Folder,
    Reset,
}
impl Desk {
    fn reveal_theme(&self, side: Appearance, id: &str, cx: &App) {
        let index = cx
            .global::<Registry>()
            .entries
            .iter()
            .filter(|e| e.spec.appearance == side)
            .position(|e| e.spec.id == id)
            .unwrap_or_default();
        self.settings.theme_scroll.scroll_to_item(index);
    }
    pub fn accent_changed(&mut self, cx: &mut Context<Self>) {
        let Some(mut preview) = theme::current_preview(cx).cloned() else {
            return;
        };
        let value = self.settings.accent.read(cx).value();
        let value = value.trim();
        preview.choice.accent = (!value.is_empty()).then(|| value.to_owned());
        if preview.choice.accent.is_none() || preview.choice.seed().is_some() {
            theme::preview(Some(preview), cx);
        }
        cx.notify();
    }
    pub fn color_action(&mut self, action: ColorAction, win: &mut Window, cx: &mut Context<Self>) {
        use ColorAction::*;
        let preview = theme::current_preview(cx).cloned();
        match action {
            Edit(side) => {
                let choice = self.prefs.theme.choice(side).clone();
                self.settings.accent.update(cx, |v, cx| {
                    v.set_value(choice.accent.clone().unwrap_or_default(), win, cx)
                });
                self.focus.focus(win, cx);
                self.reveal_theme(side, &choice.id, cx);
                theme::preview(Some(Preview { side, choice }), cx);
            }
            Cancel => {
                theme::preview(None, cx);
                self.focus.focus(win, cx);
            }
            Select(id) => {
                if let Some(mut p) = preview {
                    self.reveal_theme(p.side, &id, cx);
                    p.choice.id = id;
                    theme::preview(Some(p), cx);
                }
            }
            Accent(value) => {
                if let Some(mut p) = preview {
                    self.settings.accent.update(cx, |v, cx| {
                        v.set_value(value.clone().unwrap_or_default(), win, cx)
                    });
                    p.choice.accent = value;
                    theme::preview(Some(p), cx);
                }
            }
            Save { use_now } => {
                if let Some(p) = preview {
                    if !self.valid_preview(&p, cx) {
                        return;
                    }
                    if use_now {
                        self.prefs.theme.mode = match p.side {
                            Appearance::Light => Mode::Light,
                            Appearance::Dark => Mode::Dark,
                        };
                    }
                    self.prefs.theme.commit(p);
                    theme::commit(&self.prefs.theme, cx);
                    self.save_prefs();
                    self.focus.focus(win, cx);
                }
            }
            Reset => {
                self.prefs.theme = Default::default();
                theme::commit(&self.prefs.theme, cx);
                self.save_prefs();
            }
            Folder => {
                let dir = theme::folder();
                match std::fs::create_dir_all(&dir) {
                    Ok(()) => cx.open_with_system(&dir),
                    Err(e) => self.settings.theme_message = e.to_string(),
                }
            }
            Import => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(tr("Import theme").into()),
                });
                cx.spawn(async move |this, cx| match paths.await {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            let _ = this.update(cx, |desk, cx| {
                                desk.install_theme(Source::Import(path), cx)
                            });
                        }
                    }
                    Ok(Err(e)) => {
                        let _ = this.update(cx, |desk, cx| {
                            desk.settings.theme_message = e.to_string();
                            cx.notify();
                        });
                    }
                    _ => {}
                })
                .detach();
            }
            Copy(id) => self.install_theme(Source::Copy(id), cx),
        }
    }
    pub fn valid_preview(&self, p: &Preview, cx: &App) -> bool {
        let raw = self.settings.accent.read(cx).value();
        raw.trim() == p.choice.accent.as_deref().unwrap_or_default()
            && (raw.trim().is_empty() || p.choice.seed().is_some())
            && theme::active(cx).id == p.choice.id
    }
    fn install_theme(&mut self, source: Source, cx: &mut Context<Self>) {
        let reg = cx.global::<Registry>().clone();
        let work = cx
            .background_executor()
            .spawn(async move { reg.install(&theme::folder(), source) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |desk, cx| {
                desk.settings.theme_message = match result {
                    Ok(name) => format!("{} · {name}", tr("Installed")),
                    Err(e) => format!("{}: {e}", tr("Theme file error")),
                };
                cx.notify();
            });
        })
        .detach();
    }
}
