use super::*;

const MIN_WIDTH: f32 = 220.;
const MAX_WIDTH: f32 = 620.;
const INSPECTOR_MIN: f32 = 288.;
const BOTH_PANELS: f32 = 900.;
const MIN_PAGE: f32 = 390.;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy)]
pub(crate) struct SidebarResize {
    side: Side,
    start_x: Pixels,
    start_width: Pixels,
}

impl SidebarResize {
    fn width(self, x: Pixels, limit: Pixels) -> Pixels {
        let delta = match self.side {
            Side::Left => x - self.start_x,
            Side::Right => self.start_x - x,
        };
        // A constrained opposite panel may reclaim space as we shrink. Always let
        // the pointer return to where this drag started without getting stuck.
        let max = limit.max(self.start_width).min(px(MAX_WIDTH));
        (self.start_width + delta).round().clamp(px(MIN_WIDTH), max)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub left: Option<Pixels>,
    pub right: Option<Pixels>,
    pub page: Pixels,
    left_limit: Pixels,
}

impl Layout {
    pub fn new(viewport: Pixels, prefs: &Prefs, tools: bool) -> Self {
        // Fit the panels without overwriting the user's preferred widths on window resize.
        if prefs.showing_cosmos && viewport < px(740.) {
            return Self {
                left: None,
                right: tools.then_some(viewport),
                page: viewport,
                left_limit: px(0.),
            };
        }
        let budget = viewport - px(PAGE_INSET + MIN_PAGE);
        let fit = |width: f32, available: Pixels| {
            px(width.clamp(MIN_WIDTH, MAX_WIDTH)).min(available.max(px(MIN_WIDTH)))
        };
        // At dual-panel sizes the navigation must fit either workspace, even
        // while the active right panel is temporarily absent (e.g. loading tools).
        let active = tools || prefs.right_open;
        let other = prefs.other_layout.right_open;
        let inspector = if prefs.showing_cosmos { active } else { other };
        let reserve = if viewport < px(BOTH_PANELS) {
            0.
        } else if inspector {
            INSPECTOR_MIN
        } else if active || other {
            MIN_WIDTH
        } else {
            0.
        };
        let left_limit = (budget - px(reserve)).max(px(MIN_WIDTH));
        let left = (!prefs.hide_sidebar && (!tools || viewport >= px(BOTH_PANELS)))
            .then(|| fit(prefs.left_width.unwrap_or(DEFAULT_LEFT_WIDTH), left_limit));
        let inset = left.unwrap_or(px(PAGE_INSET));
        let right = tools.then(|| {
            fit(
                prefs
                    .right_width
                    .unwrap_or(if prefs.showing_cosmos { 344. } else { 300. })
                    .max(if prefs.showing_cosmos {
                        INSPECTOR_MIN
                    } else {
                        MIN_WIDTH
                    }),
                budget - inset,
            )
        });
        let page = viewport - inset - px(PAGE_INSET) - right.unwrap_or_default();
        Self {
            left,
            right,
            page,
            left_limit,
        }
    }
}

impl Desk {
    pub(super) fn resize_handle(
        &self,
        side: Side,
        width: Pixels,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = cx.ink();
        let active = self.sidebar_resize.is_some_and(|drag| drag.side == side);
        let id = match side {
            Side::Left => "sidebar-resize",
            Side::Right => "tools-resize",
        };
        // Keep the whole gutter draggable; only the short grip is painted.
        let handle = row().absolute().top_0().h_full().justify_center();
        let handle = match side {
            Side::Left => handle.left(width - px(10.)).w(px(12.)),
            Side::Right => handle
                .right(width - px(TOOLS_INSET))
                .w(px(PAGE_INSET + TOOLS_INSET)),
        };
        handle
            .id(id)
            .group(id)
            .occlude()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.sidebar_resize = Some(SidebarResize {
                        side,
                        start_x: e.position.x,
                        start_width: width,
                    });
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(3.))
                    .h(px(40.))
                    .rounded_full()
                    .when(active, |d| d.bg(p.accent.fill))
                    .when(!active, |d| {
                        d.group_hover(id, |d| d.bg(p.foreground.muted.opacity(0.65)))
                    }),
            )
    }

    // Capture fast drags over other controls, even after the pointer leaves the gutter.
    pub(super) fn resize_overlay(&self, layout: Layout, cx: &Context<Self>) -> Div {
        let release = |s: &mut Desk, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Desk>| {
            s.finish_resize(cx);
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .cursor_col_resize()
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let Some(drag) = s.sidebar_resize else { return };
                let (width, pref) = match drag.side {
                    Side::Left => (layout.left, &mut s.prefs.left_width),
                    Side::Right => (layout.right, &mut s.prefs.right_width),
                };
                if let Some(width) = width
                    && e.dragging()
                {
                    let limit = width + (layout.page - px(MIN_PAGE)).max(px(0.));
                    let limit = match drag.side {
                        Side::Left => limit.min(layout.left_limit),
                        Side::Right => limit,
                    };
                    let next = drag.width(e.position.x, limit);
                    if next != width {
                        *pref = Some(next.into());
                        cx.notify();
                    }
                } else {
                    s.finish_resize(cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
    }

    fn finish_resize(&mut self, cx: &mut Context<Self>) {
        self.sidebar_resize = None;
        self.save_prefs();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, Prefs, Side, SidebarResize, px};

    #[test]
    fn old_profiles_keep_default_left_and_saved_right() {
        let prefs: Prefs = serde_json::from_str(r#"{"right_width":340}"#).unwrap();
        let layout = Layout::new(px(1190.), &prefs, true);
        assert_eq!(layout.left, Some(px(254.)));
        assert_eq!(layout.right, Some(px(340.)));
        assert_eq!(layout.page, px(584.));
    }

    #[test]
    fn fitting_and_hiding_panels_preserves_both_preferences() {
        let prefs = Prefs {
            left_width: Some(420.),
            right_width: Some(370.),
            ..Default::default()
        };
        let both = Layout::new(px(900.), &prefs, true);
        assert_eq!(both.left, Some(px(278.)));
        assert_eq!(both.right, Some(px(220.)));
        assert_eq!(both.page, px(390.));
        let narrow = Layout::new(px(680.), &prefs, true);
        assert_eq!(narrow.left, None);
        assert_eq!(narrow.page, px(390.));
        let tree = Layout::new(px(680.), &prefs, false);
        assert_eq!(tree.right, None);
        assert_eq!(tree.page, px(390.));
        let wide = Layout::new(px(1400.), &prefs, true);
        assert_eq!(wide.left, Some(px(420.)));
        assert_eq!(wide.right, Some(px(370.)));
    }

    #[test]
    fn navigation_fits_both_workspaces_without_saving_temporary_constraints() {
        for (engineering, personal, fitted) in [
            (false, false, 420.),
            (true, false, 378.),
            (false, true, 310.),
            (true, true, 310.),
        ] {
            let mut prefs = Prefs {
                left_width: Some(420.),
                right_open: engineering,
                ..Default::default()
            };
            prefs.other_layout.right_open = personal;
            for page in [false, true, false] {
                prefs.activate(page);
                let layout = Layout::new(px(1000.), &prefs, prefs.right_open);
                assert_eq!(layout.left, Some(px(fitted)));
                assert!(layout.page >= px(390.));
                assert_eq!(Layout::new(px(1000.), &prefs, false).left, layout.left);
                assert_eq!(
                    Layout::new(px(1450.), &prefs, prefs.right_open).left,
                    Some(px(420.))
                );
            }
        }
    }

    #[test]
    fn personal_inspector_owns_the_narrow_view_without_erasing_panel_sizes() {
        let prefs = Prefs {
            showing_cosmos: true,
            right_width: Some(350.),
            ..Default::default()
        };
        for w in [320., 390., 680.] {
            let narrow = Layout::new(px(w), &prefs, true);
            assert_eq!(narrow.right, Some(px(w)));
            assert_eq!(narrow.left, None);
            assert_eq!(Layout::new(px(w), &prefs, false).page, px(w));
        }
        let wide = Layout::new(px(1350.), &prefs, true);
        assert_eq!(wide.right, Some(px(350.)));
        assert_eq!(wide.left, Some(px(254.)));
    }

    #[test]
    fn drag_uses_pointer_delta_and_respects_limits() {
        let left = SidebarResize {
            side: Side::Left,
            start_x: px(296.),
            start_width: px(300.),
        };
        let right = SidebarResize {
            side: Side::Right,
            ..left
        };
        assert_eq!(left.width(px(296.), px(400.)), px(300.));
        assert_eq!(left.width(px(326.), px(400.)), px(330.));
        assert_eq!(right.width(px(326.), px(400.)), px(270.));
        assert_eq!(left.width(px(296.), px(260.)), px(300.));
        assert_eq!(right.width(px(100.), px(400.)), px(400.));
        assert_eq!(right.width(px(500.), px(400.)), px(220.));
        assert_eq!(left.width(px(900.), px(1000.)), px(620.));
    }
}
