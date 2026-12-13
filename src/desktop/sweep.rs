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
                if running && !cx.reduce_motion() && !line.text.is_empty() {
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
        .flex_1()
        .min_w_0()
        .h(px(26.))
    }
}
