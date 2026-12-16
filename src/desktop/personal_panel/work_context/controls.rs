use super::*;

pub(super) const INTERVALS: [u32; 5] = [10, 30, 60, 180, 360];
pub(super) fn context_values(field: Field, s: &Policy) -> Vec<u32> {
    let (mut values, n) = if field == Field::Idle {
        (vec![1, 5, 10, 15, 30], s.idle_minutes)
    } else {
        (vec![0, 2, 4, 8, 16], s.recent_turns)
    };
    if !values.contains(&n) {
        values.push(n);
    }
    values
}
pub(super) fn option_text(field: Field, n: u32) -> String {
    let (key, value) = match field {
        Field::Recent if n == 0 => return tr("Auto (recommended)").into(),
        Field::Recent => ("Last {n} turns", n),
        Field::Frequency if n == 60 => return tr("1 hour").into(),
        Field::Frequency if n == 180 || n == 360 => ("{n} hours", n / 60),
        Field::Idle if n == 1 => return tr("1 minute").into(),
        _ => ("{n} minutes", n),
    };
    tr(key).replace("{n}", &value.to_string())
}
pub(super) fn num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.char_indices() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
pub(super) fn percent(n: u64, total: u64) -> String {
    if total == 0 {
        return "—".into();
    }
    format!("{:.1}%", 100. * n as f64 / total as f64)
}
pub(super) fn release_text(released: Option<u64>, before: Option<u64>) -> String {
    match released {
        Some(0) if before.is_none() => tr("Nothing needs organizing yet.").into(),
        Some(0) => tr("Organized · no net reduction in tokens.").into(),
        Some(n) => tr("Released {n} Tokens, a {p} reduction.")
            .replace("{n}", &num(n))
            .replace("{p}", &percent(n, before.unwrap_or_default())),
        None => tr("Organized").into(),
    }
}
pub(super) fn small(text: impl Into<SharedString>, p: &Ink) -> Div {
    label(text, p.foreground.secondary)
        .text_size(px(13.))
        .line_height(px(20.))
}
pub(super) fn title(text: &'static str, p: &Ink) -> Div {
    label(tr(text), p.foreground.primary)
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(25.))
}
pub(super) fn subtitle(text: &'static str, p: &Ink) -> Div {
    title(text, p)
        .text_size(px(15.))
        .font_weight(FontWeight::MEDIUM)
        .line_height(px(23.))
}
pub(super) fn card(p: &Ink) -> Div {
    col()
        .min_w_0()
        .flex_shrink_0()
        .rounded(px(12.))
        .border_1()
        .border_color(p.border.default)
        .px(px(18.))
        .mt(px(12.))
}
pub(super) fn line(first: bool, p: &Ink) -> Div {
    row()
        .justify_between()
        .gap(px(14.))
        .flex_shrink_0()
        .min_w_0()
        .py(px(15.))
        .when(!first, |s| s.border_t_1().border_color(p.border.default))
}
pub(super) fn description(name: &'static str, help: &'static str, p: &Ink) -> Div {
    col()
        .min_w_0()
        .flex_1()
        .gap(px(4.))
        .child(subtitle(name, p))
        .child(small(tr(help), p))
}
pub(super) fn switch(id: &'static str, on: bool, event: Edit, cx: &Context<Desk>) -> Stateful<Div> {
    let p = cx.ink();
    click(id, op(event), cx)
        .w(px(37.))
        .h(px(22.))
        .flex_shrink_0()
        .rounded_full()
        .p(px(3.))
        .bg(if on {
            p.accent.fill
        } else {
            p.foreground.muted.opacity(0.62)
        })
        .when(on, |s| s.justify_end())
        .hover(|s| s.opacity(0.87))
        .child(div().size(px(16.)).rounded_full().shadow_sm().bg(if on {
            p.accent.on_fill
        } else {
            p.surface.elevated
        }))
}
pub(super) fn command(
    id: &'static str,
    name: &'static str,
    event: Edit,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    let p = cx.ink();
    click(id, op(event), cx)
        .h(px(34.))
        .px(px(11.))
        .rounded(px(7.))
        .border_1()
        .border_color(p.border.default)
        .flex_shrink_0()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .hover(move |s| s.bg(p.interaction.hover))
        .child(tr(name))
}
pub(super) fn link(
    id: &'static str,
    name: &'static str,
    event: Edit,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    click(id, op(event), cx)
        .flex_shrink_0()
        .text_color(cx.ink().accent.text)
        .text_size(px(13.))
        .hover(|s| s.underline())
        .child(tr(name))
}
pub(super) fn picker(field: Field, value: String, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let anchor = bounds.clone();
    let wide = matches!(field, Field::Model | Field::Effort | Field::Frequency);
    let control = row()
        .id(("work-select", field as usize))
        .cursor_pointer()
        .px(px(11.))
        .gap(px(10.))
        .h(px(34.))
        .justify_between()
        .rounded(px(7.))
        .border_1()
        .border_color(p.border.default)
        .hover(move |s| s.bg(p.interaction.hover))
        .on_click(cx.listener(move |d, _, _, cx| {
            let w = &mut d.pa_panel.memory.work;
            if !w.locked() {
                w.menu = Some((field, anchor.get()));
                cx.notify();
            }
            cx.stop_propagation();
        }))
        .child(div().min_w_0().text_size(px(13.)).truncate().child(value))
        .child(glyph(I::ChevronDown, 14.));
    div()
        .min_w_0()
        .flex_shrink_0()
        .when(wide, |s| s.w_full())
        .when(!wide, |s| s.max_w(relative(0.55)))
        .on_children_prepainted(move |b, _, _| {
            if let Some(b) = b.first() {
                bounds.set(*b);
            }
        })
        .child(control)
}
fn threshold(bounds: Bounds<Pixels>, x: Pixels) -> u32 {
    let u = f32::from(x - bounds.left() - px(7.)) / (f32::from(bounds.size.width) - 14.).max(1.);
    50 + 5 * (u.clamp(0., 1.) * 8.).round() as u32
}
pub(super) fn slider(value: u32, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let start = bounds.clone();
    let drag = bounds.clone();
    let end = bounds.clone();
    let release =
        move |d: &mut Desk, e: &MouseUpEvent, win: &mut Window, cx: &mut Context<Desk>| {
            let w = &mut d.pa_panel.memory.work;
            if w.drag.take().is_some()
                && let Some(v) = w.view.as_ref()
            {
                let mut policy = v.book.policy.clone();
                policy.soft_percent = threshold(end.get(), e.position.x);
                d.edit_work(Edit::Change(policy), win, cx);
            }
        };
    let progress = (value.clamp(50, 90) - 50) as f32 / 40.;
    let rail = div()
        .id("context-threshold")
        .flex_1()
        .h(px(24.))
        .px(px(7.))
        .py(px(9.))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |d, e: &MouseDownEvent, _, cx| {
                let w = &mut d.pa_panel.memory.work;
                if !w.locked() {
                    w.drag = Some(threshold(start.get(), e.position.x));
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |d, e: &MouseMoveEvent, _, cx| {
            let w = &mut d.pa_panel.memory.work;
            if w.drag.is_some() && e.dragging() {
                w.drag = Some(threshold(drag.get(), e.position.x));
                cx.notify();
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(release.clone()))
        .on_mouse_up_out(MouseButton::Left, cx.listener(release))
        .child(
            div()
                .relative()
                .size_full()
                .rounded_full()
                .bg(p.border.default)
                .child(
                    div()
                        .w(relative(progress))
                        .h_full()
                        .rounded_full()
                        .bg(p.accent.fill),
                )
                .child(
                    div()
                        .absolute()
                        .left(relative(progress))
                        .top(px(-4.))
                        .ml(px(-7.))
                        .size(px(14.))
                        .rounded_full()
                        .bg(p.accent.fill),
                ),
        );
    row()
        .gap(px(8.))
        .child(small("50%", p))
        .child(
            div()
                .flex()
                .flex_1()
                .on_children_prepainted(move |b, _, _| {
                    if let Some(b) = b.first() {
                        bounds.set(*b);
                    }
                })
                .child(rail),
        )
        .child(small("90%", p))
}

#[cfg(test)]
mod tests {
    use super::{num, percent, threshold};
    use gpui::{Bounds, point, px, size};
    #[test]
    fn steps_and_bounds() {
        let bounds = Bounds::new(point(px(10.), px(0.)), size(px(94.), px(24.)));
        for (x, value) in [(0., 50), (17., 50), (54., 70), (67., 75), (110., 90)] {
            assert_eq!(threshold(bounds, px(x)), value);
        }
    }
    #[test]
    fn display_unknown_is_not_zero() {
        assert_eq!(percent(0, 0), "—");
        assert_eq!(num(1234567), "1,234,567");
        assert_eq!(percent(10, 100), "10.0%");
    }
}
