//! Native subset of Blobatar 2.7.0 (hash, compose, shapes, expression).
//! Copyright (c) 2026 Alain, MIT, see assets/LICENSE-BLOBATAR.
//! Only the six Cosmos presets from experience-082/view.js are exposed.
use super::Desk;
use gpui::{prelude::*, *};
use std::{
    f32::consts::TAU,
    fmt::Write,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum State {
    Idle,
    Thinking,
    Working,
    Waiting,
    Completed,
    Error,
    Disconnected,
}

#[derive(Clone, Copy, PartialEq)]
struct Seed(u32);
impl Seed {
    fn feed(h: u32, b: u8) -> u32 {
        (h ^ u32::from(b)).wrapping_mul(3432918353).rotate_left(13)
    }
    fn new(id: &str) -> Self {
        // Profile IDs are ASCII; any external Unicode IDs must already be NFC.
        let id = id
            .trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
            .to_lowercase();
        Self(
            id.bytes()
                .fold(1779033703 ^ id.encode_utf16().count() as u32, Self::feed),
        )
    }
    fn num(self, key: &str, min: f32, max: f32) -> f32 {
        let h = key.bytes().fold(Self::feed(self.0, 255), Self::feed);
        let h = (h ^ (h >> 16)).wrapping_mul(2246822507);
        let h = (h ^ (h >> 13)).wrapping_mul(3266489909);
        let value = f64::from(h ^ (h >> 16)) / 4294967296.;
        min + (max - min) * value as f32
    }
    fn count(self, key: &str, min: usize) -> usize {
        min + (self.num(key, 0., 3.) as usize).min(2)
    }
}

// Frozen output of Blobatar's OKLCH palettes at tone .5, hue 55/286/159/27/232/87,
// with the prototype's saturate(1.26) baked into the body colors (brand art).
const SKINS: [(f32, &str, u32); 6] = [
    (0.70, "url(#sun)", 0x160d07),
    (0.78, "#a198ff", 0x0f0e18),
    (0.88, "#35c981", 0x08120c),
    (0.98, "#ff7e70", 0x170c0b),
    (1.02, "#17bbff", 0x061117),
    (0.78, "#d7a110", 0x130f06),
];
const SUN: &str = r##"<defs>
<radialGradient id="sun" gradientUnits="userSpaceOnUse" cx="43" cy="32" r="54"><stop stop-color="#ffdb6b"/><stop offset=".53" stop-color="#ffac32"/><stop offset="1" stop-color="#ff711e"/></radialGradient>
<radialGradient id="glow"><stop stop-color="#ff614b" stop-opacity=".6"/><stop offset="1" stop-color="#ff604e" stop-opacity="0"/></radialGradient></defs>"##;

fn curvature(n: f32) -> f32 {
    ((8. * 2f32.powf(-1. / n) - 4.) / 3.).min(1.)
}

#[derive(Clone, Copy)]
struct Eye {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    k: f32,
}

// compose.faceFit with Cosmos's explicit gaze, gap, ratio, scale and zero eye.dy.
fn eyes(seed: Seed, x: f32, y: f32, r: f32, fx: f32, fy: f32) -> [Eye; 2] {
    let er = 0.1044 * r;
    let scale = 1.0928;
    let ratio = 2.264;
    let stretch = seed.num("eye.stretch", 0.85, 1.18);
    let wide = er * scale;
    let gap = wide + r * (0.03 + 0.2022);
    let gx = 0.0054 * fx;
    let gy = -0.074 * fy;
    let reach = wide.hypot(er * ratio * (scale * stretch).max(1.));
    let need = ((gx + gap + reach) / fx).hypot((-gy + reach) / fy);
    let fit = (0.9 / need).min(1.);
    let k = curvature(seed.num("eye.n", 3.5, 6.));
    let eye = Eye {
        x: x + (gx - gap) * fit,
        y: y + gy * fit,
        rx: er * fit,
        ry: er * fit * ratio,
        k,
    };
    [
        eye,
        Eye {
            x: x + (gx + gap) * fit,
            rx: eye.rx * scale,
            ry: eye.ry * scale * stretch,
            ..eye
        },
    ]
}

fn spline(svg: &mut String, t: Seed, x: f32, y: f32, r: f32, h: f32) -> f32 {
    let n = t.count("body.pts", 6);
    let mut min = f32::MAX;
    let mut p = [(0., 0.); 8];
    for (i, pt) in p.iter_mut().enumerate().take(n) {
        let m = t.num(&format!("body.r{i}"), 0.84, 1.16);
        min = min.min(m);
        let (s, c) = (TAU * i as f32 / n as f32).sin_cos();
        *pt = (x + r * m * c, y + h * m * s);
    }
    write!(svg, r#"<path d="M{} {}"#, p[0].0, p[0].1).unwrap();
    for i in 0..n {
        let (a, b, c, d) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]);
        write!(
            svg,
            "C{} {} {} {} {} {}",
            b.0 + (c.0 - a.0) / 6.,
            b.1 + (c.1 - a.1) / 6.,
            c.0 - (d.0 - b.0) / 6.,
            c.1 - (d.1 - b.1) / 6.,
            c.0,
            c.1
        )
        .unwrap();
    }
    svg.push_str("Z\"/>");
    min * 0.95
}

fn layout(t: Seed, preset: usize) -> (String, [Eye; 2]) {
    let (core, fill, _) = SKINS[preset];
    let x = t.num("body.x", 48.5, 51.5);
    let mut y = t.num("body.y", 48.5, 51.5);
    let r = 37.37 * core;
    let mut h = r * t.num("body.ratio", 0.92, 1.08);
    let mut k = curvature(t.num("body.n", 1.9, 2.5));
    let mut face = 1.;
    let mut dy = 0.;
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">"#,
    );
    if preset == 0 {
        svg.push_str(SUN);
    }
    write!(svg, "<g fill=\"{fill}\">").unwrap();
    let mut circle = |x: f32, y: f32, r: f32| {
        write!(svg, r#"<circle cx="{x:.2}" cy="{y:.2}" r="{r:.2}"/>"#).unwrap()
    };
    match preset {
        0 => {
            let off = t.num("sun.rot", 0., TAU);
            for i in 0..9 {
                let (s, c) = (off + TAU * i as f32 / 9.).sin_cos();
                circle(x + c * r * 1.0064, y + s * r * 1.0064, r * 0.2564);
            }
        }
        1 => {
            let n = t.count("cloud.n", 4);
            for i in 0..n {
                let (s, c) = ((1. + (i as f32 + 0.5) / n as f32) * TAU / 2.).sin_cos();
                circle(
                    x + c * r * 0.8,
                    y + s * r * 0.5,
                    r * t.num(&format!("cloud.r{i}"), 0.44, 0.62),
                );
            }
        }
        2 => {
            for (i, a) in [0.65, 0.85].into_iter().enumerate() {
                let (s, c) = (a * TAU).sin_cos();
                circle(
                    x + c * r * 0.88,
                    y + s * r * 0.88,
                    r * t.num(&format!("nub.r{i}"), 0.24, 0.4),
                );
            }
        }
        4 => {
            h *= t.num("capsule.squat", 0.55, 0.68);
            face = 0.94;
            for sign in [-1., 1.] {
                circle(x + sign * (r - h), y, h);
            }
            write!(
                svg,
                r#"<rect x="{}" y="{}" width="{}" height="{}"/>"#,
                x - r + h,
                y - h,
                2. * (r - h),
                2. * h
            )
            .unwrap();
        }
        5 => {
            y += 0.22 * h;
            dy = 0.05 * h;
            face = 0.88;
            k = curvature(2.);
            let tip = t.num("droplet.tip", 1.4, 1.65);
            let tx = r * (1. - 1. / (tip * tip)).sqrt();
            let ty = y - h / tip;
            let apex = y - tip * h;
            let py = ty + 0.86 * (apex - ty);
            write!(
                svg,
                r#"<path d="M{} {ty}L{} {py}Q{x} {apex} {} {py}L{} {ty}Z"/>"#,
                x - tx,
                x - tx * 0.14,
                x + tx * 0.14,
                x + tx
            )
            .unwrap();
        }
        _ => {}
    }
    if matches!(preset, 1 | 3) {
        face = spline(&mut svg, t, x, y, r, h);
    } else if preset != 4 {
        write!(
            svg,
            r#"<path d="M{} {y}C{} {} {} {} {x} {}S{} {} {} {y}S{} {} {x} {}S{} {} {} {y}Z"/>"#,
            x + r,
            x + r,
            y + h * k,
            x + r * k,
            y + h,
            y + h,
            x - r,
            y + h * k,
            x - r,
            x - r * k,
            y - h,
            y - h,
            x + r,
            y - h * k,
            x + r
        )
        .unwrap();
    }
    if preset == 0 {
        for cx in [32, 67] {
            write!(
                svg,
                r#"<ellipse cx="{cx}" cy="56" rx="7" ry="4.5" fill="url(#glow)"/>"#
            )
            .unwrap();
        }
    }
    svg.push_str("</g></svg>");
    (svg, eyes(t, x, y + dy, r, r * face, h * face))
}

#[derive(IntoElement, Clone, Copy, PartialEq)]
struct Avatar {
    seed: Seed,
    preset: usize,
    side: f32,
    state: State,
    motion: bool,
}

pub(super) fn avatar(
    seed: &str,
    preset: u8,
    size: f32,
    state: State,
    motion: bool,
    _cx: &mut Context<Desk>,
) -> impl IntoElement {
    Avatar {
        seed: Seed::new(seed),
        preset: if usize::from(preset) < SKINS.len() {
            usize::from(preset)
        } else {
            0
        },
        side: size,
        state,
        motion,
    }
}

// The keyed slot holds a child view, not the animation state itself. GPUI
// observes keyed state on behalf of the parent: animating that would invalidate
// the entire conversation. Each mounted portrait owns exactly one texture.
impl RenderOnce for Avatar {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = (
            "cosmos-face",
            (self.side.to_bits() as usize).wrapping_mul(8) + self.preset,
        );
        let slot = win.use_keyed_state(id, cx, |win, cx| {
            cx.new(|cx| {
                cx.observe_window_activation(win, |_, _, cx| cx.notify())
                    .detach();
                cx.observe_window_visibility(win, |_, _, _, cx| cx.notify())
                    .detach();
                Portrait::new(self)
            })
        });
        let view = slot.read(cx).clone();
        if view.read(cx).avatar != self {
            view.update(cx, |v, cx| {
                if v.avatar.seed != self.seed {
                    *v = Portrait::new(self);
                }
                if v.avatar.state != self.state {
                    v.changed = Instant::now();
                }
                v.avatar = self;
                cx.notify();
            });
        }
        view.cached(
            StyleRefinement::default()
                .size(px(self.side))
                .flex_shrink_0(),
        )
    }
}

struct Raster {
    scale: f32,
    image: Arc<RenderImage>,
    eyes: [Eye; 2],
}

struct Frame {
    width: f32,
    dy: f32,
    blink: f32,
    next_ms: Option<u64>,
}

struct Portrait {
    avatar: Avatar,
    raster: Option<Raster>,
    started: Instant,
    changed: Instant,
    pending: bool,
    hover: bool,
    lift: f32,
    look: (f32, f32),
}

impl Portrait {
    fn new(avatar: Avatar) -> Self {
        let now = Instant::now();
        Self {
            avatar,
            raster: None,
            started: now,
            changed: now,
            pending: false,
            hover: false,
            lift: 0.,
            look: (0., 0.),
        }
    }
    fn tick(&mut self, ms: u64, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        let timer = cx.background_executor().timer(Duration::from_millis(ms));
        cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |v, cx| {
                v.pending = false;
                cx.notify();
            });
        })
        .detach();
    }
    fn sample(&mut self, t: f32, age: f32, active: bool, delta: Point<Pixels>) -> Frame {
        let Avatar {
            side, state, seed, ..
        } = self.avatar;
        let brand = side <= 42.;
        let active = active && self.avatar.motion && state != State::Disconnected;
        let mut next_ms = None;
        let hover = active && self.hover;
        if active {
            self.lift += (f32::from(hover) - self.lift) * 0.35;
        } else {
            self.lift = 0.;
        }
        let running = active
            && (hover
                || self.lift > 0.01
                || (!brand && matches!(state, State::Idle | State::Thinking | State::Working))
                || (state == State::Completed && age < 0.5));
        let mut blinking = false;
        let mut zoom = 1. + self.lift * 0.06;
        let mut dy = -2. * self.lift;
        let mut blink = 1.;
        let mut look = (0., 0.);
        if running {
            if !matches!(state, State::Waiting | State::Completed | State::Error) {
                zoom += 0.014 * ((t + seed.num("motion.phase", 0., 2.8)) * TAU / 2.8).sin();
                dy += side * 0.014 * ((t + seed.num("motion.bob", 0., 3.4)) * TAU / 3.4).sin();
                let cycle = seed.num("motion.blink", 3.5, 6.5);
                let phase = (t + seed.num("motion.blinkPhase", 0., cycle)) % cycle;
                let until_blink = phase.min(cycle - phase);
                blinking = until_blink < 0.28;
                blink = (until_blink / 0.1).clamp(0.09, 1.);
            }
            match state {
                State::Idle => {
                    let cycle = seed.num("motion.saccade", 4.2, 7.6);
                    let phase = (t + seed.num("motion.saccadePhase", 0., cycle)) % cycle;
                    if phase < 1.2 {
                        look = (
                            seed.num("motion.lookX", 1., 2.2),
                            -seed.num("motion.lookY", 0.8, 1.7),
                        );
                    }
                }
                State::Working => dy += side * 0.018 * (TAU * t / 1.6).sin(),
                State::Completed if age < 0.48 => dy -= side * 0.074 * (TAU * age / 0.96).sin(),
                _ => {}
            }
            if hover && state != State::Waiting {
                look = (
                    (f32::from(delta.x) * 6. / side).clamp(-3., 3.),
                    (f32::from(delta.y) * 5. / side).clamp(-2.5, 2.5),
                );
            }
            self.look.0 += (look.0 - self.look.0) * 0.38;
            self.look.1 += (look.1 - self.look.1) * 0.38;
            // A GPUI redraw still visits uncached ancestors. Sample breathing
            // sparsely. Only transient gestures need the faster cadence.
            let moving = (self.look.0 - look.0).abs() + (self.look.1 - look.1).abs() > 0.04
                || (self.lift - f32::from(hover)).abs() > 0.01;
            if moving || blinking || (state == State::Completed && age < 0.5) {
                next_ms = Some(33);
            } else if state == State::Working {
                next_ms = Some(75);
            } else if matches!(state, State::Idle | State::Thinking) {
                next_ms = Some(160);
            }
        } else {
            self.look = look;
        }
        let width = side * zoom * if brand { 1.12 } else { 1.23 };
        Frame {
            width,
            dy,
            blink,
            next_ms,
        }
    }
    fn paint(&mut self, bounds: Bounds<Pixels>, win: &mut Window, cx: &mut Context<Self>) {
        if bounds.is_empty() || !win.content_mask().bounds.intersects(&bounds) {
            return;
        }
        let Avatar {
            state,
            side,
            seed,
            preset,
            ..
        } = self.avatar;
        let scale = win.scale_factor();
        if self.raster.as_ref().is_none_or(|r| r.scale != scale) {
            let (svg, eyes) = layout(seed, preset);
            // render_single_frame preserves gradients and returns a 2x BGRA
            // raster. paint_svg would discard all but the alpha channel.
            let Ok(img) = cx
                .svg_renderer()
                .render_single_frame(svg.as_bytes(), side * scale * 1.23 / 100.)
            else {
                return;
            };
            self.raster = Some(Raster {
                scale,
                image: img,
                eyes,
            });
        }
        let Frame {
            width,
            dy,
            blink,
            next_ms,
        } = self.sample(
            self.started.elapsed().as_secs_f32(),
            self.changed.elapsed().as_secs_f32(),
            !cx.reduce_motion() && win.is_window_active() && win.is_visible(),
            win.mouse_position() - bounds.center(),
        );
        if let Some(ms) = next_ms {
            self.tick(ms, cx);
        }
        let center = bounds.center() + point(px(0.), px(dy));
        let rect = Bounds::centered_at(center, size(px(width), px(width)));
        let raster = self.raster.as_ref().unwrap();
        let _ = win.paint_image(
            rect,
            rect,
            Default::default(),
            raster.image.clone(),
            0,
            state == State::Disconnected,
        );
        for (i, eye) in raster.eyes.iter().enumerate() {
            let second = i as f32;
            let (sx, sy, tilt, dx, dy) = match state {
                State::Thinking => (1.15, 0.62 + second * 0.06, -6., 0.4, -3.5 - second),
                State::Working => (1.15, 0.62 + second * 0.06, 0., 0.4, 4.2),
                State::Completed => (
                    1.72 + second * 0.08,
                    0.3 + second * 0.05,
                    8. - second * 16.,
                    1.5,
                    -1.5,
                ),
                State::Error => (
                    0.95 + second * 0.24,
                    1.02 - second * 0.44,
                    4. - second * 18.,
                    0.3,
                    -0.2,
                ),
                State::Disconnected => (
                    1.14 - second * 0.04,
                    0.22 + second * 0.03,
                    second * 4.,
                    0.3,
                    2.4,
                ),
                State::Waiting => (1.04, 1.06, 0., 0., 1.5),
                State::Idle => (1., 1., 0., 0., 0.),
            };
            let unit = width / 100.;
            let pos = center
                + point(
                    px((eye.x - 50. + self.look.0 + dx) * unit),
                    px((eye.y - 50. + self.look.1 + dy) * unit),
                );
            let rx = eye.rx * sx * unit;
            let ry = (eye.ry * sy * blink * unit).max(0.55);
            let (s, c) = (tilt + 0.24).to_radians().sin_cos();
            let at = |x: f32, y: f32| {
                pos + point(px(rx * x * c - ry * y * s), px(rx * x * s + ry * y * c))
            };
            let mut path = PathBuilder::fill();
            let k = eye.k;
            path.move_to(at(1., 0.));
            path.cubic_bezier_to(at(0., 1.), at(1., k), at(k, 1.));
            path.cubic_bezier_to(at(-1., 0.), at(-k, 1.), at(-1., k));
            path.cubic_bezier_to(at(0., -1.), at(-1., -k), at(-k, -1.));
            path.cubic_bezier_to(at(1., 0.), at(k, -1.), at(1., -k));
            path.close();
            if let Ok(path) = path.build() {
                win.paint_path(path, rgb(SKINS[preset].2));
            }
            if preset == 0 && blink * sy > 0.55 {
                let d = px(2.3 * unit * blink);
                win.paint_quad(
                    fill(
                        Bounds::centered_at(at(-0.23, -0.48), size(d, d)),
                        rgba(0xffffffdc),
                    )
                    .corner_radii(d / 2.),
                );
            }
        }
    }
}
impl Render for Portrait {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        div()
            .id("portrait")
            .size_full()
            .on_mouse_move(cx.listener(|v, _, _, cx| {
                if v.hover
                    && v.avatar.motion
                    && !cx.reduce_motion()
                    && !matches!(v.avatar.state, State::Waiting | State::Disconnected)
                {
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|v, hover: &bool, _, cx| {
                v.hover = *hover;
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, win, cx| {
                        view.update(cx, |v, cx| v.paint(bounds, win, cx));
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, SKINS, Seed, SvgRenderer, layout};
    #[test]
    fn motion_sleeps_without_demand() {
        use super::{Avatar, Portrait, State, point, px};
        let mut v = Portrait::new(Avatar {
            seed: Seed::new("csm-0219"),
            preset: 0,
            side: 36.,
            state: State::Idle,
            motion: true,
        });
        let pointer = point(px(12.), px(-15.));
        assert_eq!(v.sample(2., 2., true, pointer).next_ms, None); // sidebar
        v.hover = true;
        assert!(v.sample(2., 2., true, pointer).next_ms.is_some());
        assert!(v.look.0 > 0. && v.look.1 < 0.);
        assert_eq!(v.sample(2., 2., false, pointer).next_ms, None); // hidden
        v.avatar.side = 120.;
        v.hover = false;
        assert!(v.sample(2., 2., true, pointer).next_ms.is_some());
        v.avatar.state = State::Completed;
        assert!(v.sample(2., 0.24, true, pointer).dy < 0.);
        assert_eq!(v.sample(3., 1.24, true, pointer).next_ms, None);
        for state in [State::Waiting, State::Error, State::Disconnected] {
            v.avatar.state = state;
            assert_eq!(v.sample(3., 1., true, pointer).next_ms, None);
            assert_eq!(v.look, (0., 0.));
        }
        v.avatar.motion = false;
        v.avatar.state = State::Working;
        v.hover = true;
        assert_eq!(v.sample(2., 2., true, pointer).next_ms, None);
    }
    #[test]
    fn seed_vectors() {
        for (id, state) in [
            ("csm-0219", -354617783),
            ("中文", 1627398714),
            ("Café", -856785098),
            ("🥰", 1368603289),
            ("  ABC ", 50696745),
        ] {
            assert_eq!(Seed::new(id).0 as i32, state);
        }
        let t = Seed::new("\u{feff}CSM-0219 ");
        assert!((t.num("body.x", 0., 1.) - 0.24220436).abs() < 1e-7);
    }
    #[test]
    fn golden_cosmos_sun() {
        // _parts('csm-0219', opts) from the locked prototype.
        let (svg, [left, right]) = layout(Seed::new("csm-0219"), 0);
        assert_eq!(svg.matches("<circle").count(), 9);
        assert!(svg.contains(r#"cx="54.87" cy="76.93" r="6.71""#));
        for (actual, expected) in [
            (left.x, 40.31),
            (left.y, 49.22),
            (left.rx, 2.73),
            (left.ry, 6.18),
            (right.x, 58.43),
            (right.ry, 6.88),
        ] {
            assert!((actual - expected).abs() < 0.01, "{actual} vs {expected}");
        }
    }
    #[test]
    fn multicolor_raster_at_device_scales() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for preset in 0..SKINS.len() {
            let (svg, eyes) = layout(Seed::new("csm-0219"), preset);
            assert!(eyes[0].x + eyes[0].rx < eyes[1].x - eyes[1].rx);
            let svg = renderer.parse_svg(svg.as_bytes()).unwrap();
            for side in [36., 52., 120.] {
                for scale in [1., 1.25, 1.5, 2.] {
                    let image = renderer
                        .render_parsed(&svg, side * scale * 1.23 / 100.)
                        .unwrap();
                    let n = image.size(0).width.0 as usize;
                    let bytes = image.as_bytes(0).unwrap();
                    assert_eq!(bytes[3], 0);
                    let pixel = |row: usize| &bytes[(row * n + n / 2) * 4..][..4];
                    assert_eq!(pixel(n / 2)[3], 255);
                    if preset == 0 {
                        assert!(pixel(n / 2)[2] > pixel(n / 2)[0]); // orange in BGRA
                        assert!(pixel(n / 3)[1] > pixel(n * 2 / 3)[1]);
                    }
                }
            }
        }
    }
}
