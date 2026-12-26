//! The v1 dependency graph. No app state, history, file access or component defaults.
use super::{Appearance, Spec};
use gpui::{Hsla, Rgba, black, hsla, rgb, white};
use gpui_component::Colorize;

// Keep the public vocabulary next to the corresponding strongly typed fields.
macro_rules! ink {
    ($($group:ident: $kind:ident { $($field:ident),+ }),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Ink {
            $(pub $group: $kind,)+
            pub data: Data,
            pub effort: Effort,
        }
        $(#[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $kind { $(pub $field: Hsla,)+ })+
        pub const TOKENS: &[&str] = &[$($(concat!(stringify!($group), ".", stringify!($field)),)+)+];
    };
}
ink! {
    surface: Surface { base, canvas, subtle, input, elevated },
    foreground: Foreground { primary, secondary, muted, disabled },
    border: Border { default, strong, focus },
    accent: Accent { fill, fill_hover, fill_pressed, on_fill, text, subtle, message, on_message, jump, jump_hover, on_jump },
    interaction: Interaction { hover, pressed, selected, selected_foreground },
    text: Text { link, link_hover, selection, caret },
    status: Status { success, warning, error, info, running, waiting, error_background },
    overlay: Overlay { scrim },
    code: Code { background, inline_background },
    diff: Diff { added, removed, hunk },
    graph: Graph { line, active },
}
pub const TRANSLUCENT: &[&str] = &[
    "overlay.scrim",
    "accent.subtle",
    "interaction.hover",
    "interaction.pressed",
    "interaction.selected",
    "text.selection",
    "status.error_background",
    "code.inline_background",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Data {
    pub system: Hsla,
    pub tools: Hsla,
    pub messages: Hsla,
    pub other: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effort {
    tones: [Hsla; 8],
    pub shine: Hsla,
}
impl Effort {
    pub fn tone(self, id: &str, index: usize, count: usize) -> Hsla {
        self.tones[match id {
            "none" | "off" => 0,
            "minimal" => 1,
            "low" => 2,
            "medium" => 3,
            "high" => 4,
            "xhigh" => 5,
            "max" => 6,
            "ultra" => 7,
            _ => 1 + 6 * index / count.saturating_sub(1).max(1),
        }]
    }
}
impl Ink {
    pub fn message_link(&self, color: Hsla) -> Hsla {
        legible(color, &[self.accent.message], 4.55)
    }

    pub fn on_error(&self) -> Hsla {
        if contrast(white(), self.status.error) >= 3.0 {
            white()
        } else {
            black()
        }
    }
}

pub fn hex(value: &str) -> Option<Hsla> {
    let s = value.strip_prefix('#')?;
    if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(match s.len() {
        6 => rgb(n).into(),
        8 => gpui::rgba(n).into(),
        _ => return None,
    })
}

fn over(layer: Hsla, opaque: Hsla) -> Hsla {
    Rgba::from(opaque).blend(layer.into()).into()
}
fn mix(base: Hsla, tint: Hsla, amount: f32) -> Hsla {
    tint.mix_oklab(base, amount)
}
fn luminance(c: Hsla) -> f32 {
    let c = Rgba::from(c);
    let linear = |x: f32| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(c.r) * 0.2126 + linear(c.g) * 0.7152 + linear(c.b) * 0.0722
}
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn minimum(fg: Hsla, surfaces: &[Hsla]) -> f32 {
    surfaces
        .iter()
        .map(|&bg| contrast(fg, bg))
        .fold(21., f32::min)
}

// Preserve hue & saturation. Search in both directions, even on mixed surfaces;
// if the requested ratio is impossible, keep the best worst-case contrast.
fn legible(c: Hsla, surfaces: &[Hsla], target: f32) -> Hsla {
    let mut best = c;
    let mut score = minimum(c, surfaces);
    if score >= target {
        return c;
    }
    for i in 1..=128 {
        let d = i as f32 / 128.;
        for l in [c.l - d, c.l + d] {
            let candidate = Hsla {
                l: l.clamp(0., 1.),
                ..c
            };
            let ratio = minimum(candidate, surfaces);
            if ratio >= target {
                return candidate;
            }
            if ratio > score {
                best = candidate;
                score = ratio;
            }
        }
    }
    best
}

pub fn resolve(spec: &Spec, seed: Option<Hsla>) -> Ink {
    let dark = spec.appearance == Appearance::Dark;
    // Stable v1 anchors. Never inherit from another file, even Cosmos Light/Dark.
    let foundation = |light, night| Hsla::from(rgb(if dark { night } else { light }));
    let get = |key: &str, default: Hsla| spec.colors.get(key).copied().unwrap_or(default);
    let canvas = get("surface.canvas", foundation(0xfdfcf9, 0x191b20));
    let primary = get(
        "foreground.primary",
        legible(foundation(0x292c2c, 0xe4e5e9), &[canvas], 7.),
    );
    let tint = |amount| mix(canvas, primary, amount);
    let surface = Surface {
        base: get(
            "surface.base",
            if dark {
                mix(canvas, black(), 0.09)
            } else {
                tint(0.04)
            },
        ),
        canvas,
        subtle: get("surface.subtle", tint(0.055)),
        input: get(
            "surface.input",
            if dark {
                tint(0.055)
            } else {
                mix(canvas, white(), 0.65)
            },
        ),
        elevated: get(
            "surface.elevated",
            if dark {
                tint(0.075)
            } else {
                mix(canvas, white(), 0.85)
            },
        ),
    };
    let backgrounds = surface.all();
    let readable = |c| legible(c, &backgrounds, 4.55);
    let foreground = Foreground {
        primary: spec
            .colors
            .get("foreground.primary")
            .copied()
            .unwrap_or_else(|| readable(primary)),
        secondary: get("foreground.secondary", readable(tint(0.74))),
        muted: get("foreground.muted", readable(tint(0.6))),
        disabled: get("foreground.disabled", tint(0.42)),
    };
    // A personal seed replaces the entire accent family, never independent author roles.
    let authored = |key, fallback| {
        if seed.is_some() {
            fallback
        } else {
            get(key, fallback)
        }
    };
    // A user may pick white on paper or black on black. Keep the seed in
    // preferences, but make a generated button distinguishable from its surface.
    let fill = seed
        .map(|s| legible(s, &backgrounds, 3.05))
        .unwrap_or_else(|| get("accent.fill", foundation(0xba512d, 0xba5834)));
    let on_fill = authored(
        "accent.on_fill",
        if contrast(white(), fill) >= contrast(black(), fill) {
            white()
        } else {
            black()
        },
    );
    let away = if luminance(on_fill) > luminance(fill) {
        black()
    } else {
        white()
    };
    let button_state = |amount| {
        let toward = if contrast(fill, away) < 1.8 {
            on_fill
        } else {
            away
        };
        legible(mix(fill, toward, amount), &[on_fill], 4.52)
    };
    // Opaque tints keep the floating control legible even over scrolling code.
    // Preserve bright seed hues independently of the solid button's contrast correction.
    let source = seed.filter(|&s| contrast(s, canvas) >= 1.5).unwrap_or(fill);
    // Charcoal on a light canvas needs less pigment than a chromatic seed.
    let tint_weight = if dark {
        0.16
    } else {
        0.08 + 0.055 * (source.s * 2.).min(1.)
    };
    let soft = |amount| over(source.alpha(amount), canvas);
    let message = authored("accent.message", soft(tint_weight));
    let jump = authored("accent.jump", soft(tint_weight + 0.09));
    let jump_hover = authored("accent.jump_hover", mix(jump, source, 0.09));
    let ink = |weight| mix(foreground.primary, fill, weight);
    let accent = Accent {
        message,
        on_message: authored("accent.on_message", legible(ink(0.24), &[message], 7.)),
        jump,
        jump_hover,
        on_jump: authored(
            "accent.on_jump",
            legible(ink(0.52), &[jump, jump_hover], 4.55),
        ),
        fill,
        on_fill,
        fill_hover: authored("accent.fill_hover", button_state(0.09)),
        fill_pressed: authored("accent.fill_pressed", button_state(0.17)),
        text: authored("accent.text", readable(fill)),
        subtle: authored("accent.subtle", fill.alpha(if dark { 0.20 } else { 0.11 })),
    };
    let border = Border {
        default: get("border.default", tint(0.15)),
        strong: get("border.strong", tint(0.37)),
        focus: get("border.focus", legible(accent.text, &backgrounds, 3.05)),
    };
    let selected = get("interaction.selected", accent.subtle);
    let interaction = Interaction {
        hover: get(
            "interaction.hover",
            primary.alpha(if dark { 0.08 } else { 0.055 }),
        ),
        pressed: get(
            "interaction.pressed",
            primary.alpha(if dark { 0.14 } else { 0.10 }),
        ),
        selected,
        selected_foreground: get(
            "interaction.selected_foreground",
            legible(accent.text, &backgrounds.map(|bg| over(selected, bg)), 4.55),
        ),
    };
    let link = get("text.link", readable(accent.text));
    let selection = (5..=30)
        .rev()
        .map(|n| accent.text.alpha(n as f32 / 100.))
        .find(|&layer| minimum(foreground.primary, &backgrounds.map(|bg| over(layer, bg))) >= 4.55)
        .unwrap_or(accent.text.alpha(0.05));
    let text = Text {
        link,
        link_hover: get("text.link_hover", readable(mix(link, primary, 0.18))),
        selection: get("text.selection", selection),
        caret: get("text.caret", legible(accent.text, &backgrounds, 3.05)),
    };
    let success = get("status.success", readable(foundation(0x258262, 0x66c7a4)));
    let error = get("status.error", readable(foundation(0xbb3735, 0xff827c)));
    let error_tint = (1..=8)
        .rev()
        .map(|v| error.alpha(v as f32 / 100.))
        .find(|&t| contrast(error, over(t, canvas)) >= 4.5)
        .unwrap_or(error.alpha(0.));
    let status = Status {
        success,
        error,
        info: get("status.info", readable(foundation(0x3969a5, 0x8ebaff))),
        warning: get("status.warning", readable(foundation(0x93600e, 0xeac067))),
        running: get("status.running", readable(success)),
        waiting: get("status.waiting", readable(accent.text)),
        error_background: get("status.error_background", error_tint),
    };
    let code = Code {
        background: get("code.background", surface.subtle),
        inline_background: get("code.inline_background", primary.alpha(0.075)),
    };
    let diff = Diff {
        added: get("diff.added", readable(success)),
        removed: get("diff.removed", readable(error)),
        hunk: get("diff.hunk", readable(accent.text)),
    };
    let graph = Graph {
        line: get("graph.line", foreground.muted),
        active: get("graph.active", accent.text),
    };
    let overlay = Overlay {
        scrim: get(
            "overlay.scrim",
            Hsla::from(rgb(0x080b12)).alpha(if dark { 0.5 } else { 0.3 }),
        ),
    };
    let [system, tools, messages, other] =
        spec.palette
            .unwrap_or([accent.text, success, status.info, foreground.muted]);
    let data = Data {
        system,
        tools,
        messages,
        other,
    };
    // Ordinal effort is deliberately independent of the categorical chart palette.
    let effort = Effort {
        tones: [210., 177., 154., 215., 264., 326., 12., 37.].map(|h| {
            readable(hsla(
                h / 360.,
                if h == 210. { 0.1 } else { 0.66 },
                if dark { 0.74 } else { 0.41 },
                1.,
            ))
        }),
        shine: white(),
    };
    Ink {
        surface,
        foreground,
        border,
        accent,
        interaction,
        text,
        status,
        code,
        diff,
        graph,
        overlay,
        data,
        effort,
    }
}
impl Surface {
    fn all(self) -> [Hsla; 5] {
        [
            self.canvas,
            self.base,
            self.subtle,
            self.input,
            self.elevated,
        ]
    }
}
impl Ink {
    pub fn diagnostics(&self) -> Vec<String> {
        let mut warnings = vec![];
        let mut check = |key: &str, color, backgrounds: &[Hsla], target| {
            let ratio = minimum(color, backgrounds);
            if ratio < target {
                warnings.push(format!("{key}: {ratio:.2}:1 < {target}:1"));
            }
        };
        let bg = self.surface.all();
        for (key, c) in [
            ("foreground.primary", self.foreground.primary),
            ("foreground.secondary", self.foreground.secondary),
            ("foreground.muted", self.foreground.muted),
            ("accent.text", self.accent.text),
            ("text.link", self.text.link),
            ("text.link_hover", self.text.link_hover),
            ("status.success", self.status.success),
            ("status.error", self.status.error),
            ("status.running", self.status.running),
            ("status.warning", self.status.warning),
            ("status.info", self.status.info),
            ("status.waiting", self.status.waiting),
        ] {
            check(key, c, &bg, 4.5);
        }
        check("border.focus", self.border.focus, &bg, 3.);
        check("text.caret", self.text.caret, &bg, 3.);
        check(
            "accent.on_message",
            self.accent.on_message,
            &[self.accent.message],
            4.5,
        );
        check(
            "accent.on_jump",
            self.accent.on_jump,
            &[self.accent.jump, self.accent.jump_hover],
            4.5,
        );
        check(
            "accent.on_fill",
            self.accent.on_fill,
            &[
                self.accent.fill,
                self.accent.fill_hover,
                self.accent.fill_pressed,
            ],
            4.5,
        );
        check(
            "interaction.selected_foreground",
            self.interaction.selected_foreground,
            &bg.map(|b| over(self.interaction.selected, b)),
            4.5,
        );
        check(
            "text.selection",
            self.foreground.primary,
            &bg.map(|b| over(self.text.selection, b)),
            4.5,
        );
        check(
            "code.background",
            self.foreground.primary,
            &[self.code.background],
            4.5,
        );
        check(
            "code.inline_background",
            self.foreground.primary,
            &bg.map(|b| over(self.code.inline_background, b)),
            4.5,
        );
        check(
            "status.error_background",
            self.status.error,
            &[over(self.status.error_background, self.surface.canvas)],
            4.5,
        );
        for (key, c) in [
            ("diff.added", self.diff.added),
            ("diff.removed", self.diff.removed),
            ("diff.hunk", self.diff.hunk),
        ] {
            check(key, c, &[self.surface.canvas], 4.5);
        }
        warnings
    }
}
