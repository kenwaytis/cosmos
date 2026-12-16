//! One clock per window, armed only by visible, running labels. Neither
//! clipping nor the moving tint participates in the list's measurement pass.
use super::*;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(crate) struct Sweep {
    epoch: Instant,
    pending: Rc<Cell<bool>>,
}
impl Default for Sweep {
    fn default() -> Self {
        Self {
            epoch: Instant::now(),
            pending: Default::default(),
        }
    }
}
impl Sweep {
    pub(super) fn phase(&self, win: &Window, cx: &mut App) -> f32 {
        self.tick(win, cx);
        self.epoch.elapsed().as_secs_f32()
    }
    fn tick(&self, win: &Window, cx: &mut App) {
        let pending = self.pending.clone();
        if pending.replace(true) {
            return;
        }
        let view = win.current_view();
        let timer = cx.background_executor().timer(Duration::from_millis(30));
        cx.spawn(async move |cx| {
            timer.await;
            pending.set(false);
            cx.update(|cx| cx.notify(view));
        })
        .detach();
    }

    pub(super) fn label(&self, text: String, running: bool) -> impl IntoElement {
        self.paint_label(text, running, false)
            .flex_1()
            .min_w_0()
            .h(px(26.))
    }

    pub(super) fn purpose(&self, text: String) -> Div {
        // Let GPUI measure the real label. Only its ink is animated, so a
        // moving highlight never causes wrapping or changes row geometry.
        div()
            .relative()
            .min_w_0()
            .overflow_hidden()
            .h(px(20.))
            .child(div().whitespace_nowrap().invisible().child(text.clone()))
            .child(self.paint_label(text, true, true).absolute().inset_0())
    }

    fn paint_label(
        &self,
        text: String,
        running: bool,
        purpose: bool,
    ) -> impl IntoElement + Styled + 'static {
        let sweep = self.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, win, cx| {
                if bounds.is_empty() || !win.content_mask().bounds.intersects(&bounds) {
                    return;
                }
                let shade = cx.ink().foreground.secondary;
                let tint_color = cx.ink().accent.text;
                let mut run = win.text_style().to_run(text.len());
                run.color = shade;
                let system = win.text_system().clone();
                let shape = |text: SharedString| {
                    let mut run = run.clone();
                    run.len = text.len();
                    system.shape_line(text, px(13.), &[run], None)
                };
                let mut line = shape(text.into());
                if line.width() > bounds.size.width {
                    let edge = bounds.size.width - shape("…".into()).width();
                    let cut = line.index_for_x(edge).unwrap_or(0);
                    line = shape(
                        format!("{}…", &line.text[..line.text.floor_char_boundary(cut)]).into(),
                    );
                }
                if purpose
                    && !cx.reduce_motion()
                    && win.is_visible()
                    && win.is_window_active()
                    && !line.text.is_empty()
                {
                    // Clip the same shaped line in device-space bands. A narrow
                    // glint travels *through* even a single wide glyph; no
                    // background rectangle, glyph-index jumps or layout ticks.
                    let width = f32::from(line.width());
                    let radius = (width * 0.29).clamp(18., 68.);
                    let t = (sweep.phase(win, cx) / 1.85).fract();
                    let center = (width + 2. * radius) * t - radius;
                    let mut left = 0.;
                    let scale = win.scale_factor();
                    for i in -6_i32..=6 {
                        let right = if i == 6 {
                            width
                        } else {
                            ((center + (i as f32 + 0.5) * radius / 6.) * scale).round() / scale
                        };
                        let right = right.clamp(0., width);
                        if right <= left {
                            continue;
                        }
                        let strength = (1. - (i as f32 / 6.).powi(2)).powi(2);
                        let mut tint = run.clone();
                        tint.len = line.len();
                        tint.color = shade.blend(tint_color.alpha(strength));
                        if i.abs() <= 1 {
                            tint.color =
                                tint.color.blend(cx.ink().accent.on_fill.alpha(if i == 0 {
                                    0.84
                                } else {
                                    0.42
                                }));
                        }
                        let part = system.shape_line(line.text.clone(), px(13.), &[tint], None);
                        let mask = Bounds::new(
                            bounds.origin + point(px(left), px(0.)),
                            size(px(right - left), bounds.size.height),
                        );
                        win.with_content_mask(Some(ContentMask { bounds: mask }), |win| {
                            let _ = part.paint(
                                bounds.origin,
                                bounds.size.height,
                                TextAlign::Left,
                                None,
                                win,
                                cx,
                            );
                        });
                        left = right;
                    }
                    return;
                }
                if running && !purpose && !cx.reduce_motion() && !line.text.is_empty() {
                    sweep.tick(win, cx);
                    // Move in shaped pixels (not byte/character offsets), so fallback
                    // fonts, CJK and ligatures share the same smooth wavefront.
                    let width = f32::from(line.width());
                    let radius = (width * 0.28).clamp(32., 148.);
                    let t = sweep.epoch.elapsed().as_secs_f32() % 1.65;
                    let center = (width + 2. * radius) * t / 1.32 - radius;
                    let mut runs = Vec::new();
                    let mut start = 0;
                    let mut tint = 0;
                    let span = |len, k| {
                        let mut r = run.clone();
                        r.len = len;
                        r.color = shade.blend(tint_color.alpha(k as f32 / 16.));
                        r
                    };
                    for g in line.runs.iter().flat_map(|r| &r.glyphs) {
                        let u = ((f32::from(g.position.x) - center) / radius).abs().min(1.);
                        let k = (15. * (1. - u * u).powi(2)).round() as u8;
                        if k != tint && g.index >= start && g.index < line.len() {
                            if g.index > start {
                                runs.push(span(g.index - start, tint));
                            }
                            start = g.index;
                            tint = k;
                        }
                    }
                    runs.push(span(line.len() - start, tint));
                    line = system.shape_line(line.text, px(13.), &runs, None);
                }
                win.with_content_mask(Some(ContentMask { bounds }), |win| {
                    let _ = line.paint(
                        bounds.origin,
                        bounds.size.height,
                        TextAlign::Left,
                        None,
                        win,
                        cx,
                    );
                });
            },
        )
    }
}
