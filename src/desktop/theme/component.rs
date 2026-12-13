//! One-way projection. Component `accent` is *not* the main action color:
//! TextView uses it behind inline code, and uses `muted` behind fenced code.
use super::{Appearance, ResolvedTheme};
use gpui::App;
use gpui_component::{Theme, ThemeConfig, ThemeMode, highlighter::HighlightTheme};
use std::rc::Rc;

pub fn install(next: &ResolvedTheme, cx: &mut App) {
    Theme::update(cx, |t| project(next, t));
    debug_assert_eq!(
        Theme::global(cx).tokens.background.color,
        next.ink.surface.canvas
    );
    debug_assert_eq!(Theme::global(cx).selection, next.ink.text.selection);
    debug_assert_eq!(
        cx.global::<gpui_base::Theme>().tokens.colors.background,
        next.ink.surface.canvas
    );
}

pub(super) fn project(next: &ResolvedTheme, t: &mut Theme) {
    let mut config = ThemeConfig::default();
    config.name = next.name.clone().into();
    config.mode = match next.appearance {
        Appearance::Dark => ThemeMode::Dark,
        Appearance::Light => ThemeMode::Light,
    };
    let p = &next.ink;
    // Install a fresh mode config first, so `Theme::edit` won't reload a
    // previous theme over this palette. Never import geometry or fonts.
    t.apply_config(&Rc::new(config));
    t.highlight_theme = if t.is_dark() {
        HighlightTheme::default_dark()
    } else {
        HighlightTheme::default_light()
    };
    let highlight = std::sync::Arc::make_mut(&mut t.highlight_theme);
    highlight.style.editor_background = Some(p.surface.input);
    highlight.style.editor_foreground = Some(p.foreground.primary);
    let c = &mut t.colors;
    c.background = p.surface.canvas;
    c.foreground = p.foreground.primary;
    c.secondary = p.surface.subtle;
    c.secondary_foreground = p.foreground.secondary;
    c.muted = p.code.background;
    c.muted_foreground = p.foreground.muted;
    c.accent = p.code.inline_background;
    c.accent_foreground = p.foreground.primary;
    c.primary = p.accent.fill;
    c.primary_foreground = p.accent.on_fill;
    c.primary_hover = p.accent.fill_hover;
    c.primary_active = p.accent.fill_pressed;
    c.button_primary = c.primary;
    c.button_primary_foreground = c.primary_foreground;
    c.button_primary_hover = c.primary_hover;
    c.button_primary_active = c.primary_active;
    c.button = p.surface.input;
    c.button_foreground = c.foreground;
    c.button_hover = p.interaction.hover;
    c.button_active = p.interaction.pressed;
    c.border = p.border.default;
    c.input = p.border.default;
    c.ring = p.border.focus;
    c.selection = p.text.selection;
    c.caret = p.text.caret;
    c.link = p.text.link;
    c.link_hover = p.text.link_hover;
    c.link_active = c.link_hover;
    c.popover = p.surface.elevated;
    c.popover_foreground = c.foreground;
    c.overlay = p.overlay.scrim;
    c.list = p.surface.elevated;
    c.list_active = p.interaction.selected;
    c.list_hover = p.interaction.hover;
    c.list_active_border = p.border.focus;
    c.list_highlight_foreground = p.accent.text;
    c.table_head = p.surface.subtle;
    c.table_head_foreground = c.foreground;
    c.table_hover = p.interaction.hover;
    c.table_row_border = c.border;
    c.scrollbar = gpui::transparent_black();
    c.scrollbar_thumb = p.border.strong;
    c.scrollbar_thumb_hover = p.foreground.muted;
    c.success = p.status.success;
    c.warning = p.status.warning;
    c.danger = p.status.error;
    c.info = p.status.info;
    t.tokens = (*c).into();
}
