//! Composer pickers and placement for their anchored popovers.
#[path = "agent_menu.rs"]
mod agent_menu;
use super::*;
use cosmos_agent::Capability;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(crate) struct ModelMenu {
    agents: agent_menu::AgentMenu,
    pub(super) anchor: Rc<Cell<Bounds<Pixels>>>,
    rail: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<usize>,
    cursor: usize,
    scroll: ScrollHandle,
}
impl ModelMenu {
    pub(crate) fn cancel_drag(&mut self) {
        self.drag = None;
        self.agents.cursor = None;
    }
    fn index(&self, x: Pixels, count: usize) -> usize {
        let b = self.rail.get();
        let u = f32::from(x - b.left() - px(17.)) / (f32::from(b.size.width) - 34.).max(1.);
        (u.clamp(0., 1.) * count.saturating_sub(1) as f32).round() as usize
    }
}
fn placement(anchor: Bounds<Pixels>, win: &Window, height: f32) -> (Anchored, Pixels) {
    let below =
        anchor.top() < px(height) && win.viewport_size().height - anchor.bottom() > anchor.top();
    let room = (if below {
        win.viewport_size().height - anchor.bottom()
    } else {
        anchor.top()
    } - px(16.))
    .max(px(120.));
    (
        anchored()
            .anchor(if below {
                Anchor::TopRight
            } else {
                Anchor::BottomRight
            })
            .attach(
                anchor,
                if below {
                    Anchor::BottomRight
                } else {
                    Anchor::TopRight
                },
            )
            .offset(point(px(0.), px(if below { 8. } else { -8. })))
            .snap_to_window_with_margin(px(8.)),
        room,
    )
}
pub(super) fn effort_label(id: &str) -> String {
    match id {
        "none" | "off" => "Off".into(),
        "xhigh" => "XHigh".into(),
        s => {
            let mut chars = s.chars();
            chars
                .next()
                .map(|ch| format!("{}{}", ch.to_uppercase(), chars.as_str()))
                .unwrap_or_default()
        }
    }
}
pub(super) fn matches_model(q: &str, agent: &str, name: &str, c: &Capability) -> bool {
    let text = format!("{agent} {name} {} {} {}", c.provider, c.id, c.display).to_lowercase();
    q.split_whitespace().all(|w| text.contains(w))
}
fn level(c: &Capability, s: &Session) -> usize {
    let id = c.level(&s.effort);
    c.levels.iter().position(|l| l == id).unwrap_or(0)
}
fn details(data: &Snapshot, s: &Session) -> Capability {
    data.catalog
        .metadata
        .get(&s.model)
        .cloned()
        .unwrap_or_else(|| Capability {
            display: s.model.clone(),
            ..Default::default()
        })
}
fn model_row(c: &Capability, index: usize, opened: bool, inside: bool, p: &Ink) -> Div {
    // Fixed slots: even Medium → Max never moves the name or the arrow.
    let mut line = row()
        .justify_center()
        .min_w_0()
        .gap(px(2.))
        .text_size(px(if inside { 14. } else { 13. }))
        .child(
            div()
                .min_w_0()
                .max_w(px(if c.levels.is_empty() { 160. } else { 103. }))
                .when(!c.levels.is_empty(), |d| d.w(px(103.)))
                .text_right()
                .truncate()
                .child(timeline::single_line(&c.display)),
        );
    if let Some(id) = c.levels.get(index) {
        let color = p.effort.tone(id, index, c.levels.len());
        if !inside {
            // 2px row gap + 3px margin on each side, independent of text width.
            line = line.child(
                div()
                    .flex_shrink_0()
                    .size(px(3.))
                    .mx(px(3.))
                    .rounded_full()
                    .bg(color),
            );
        }
        line = line.child(
            div()
                .w(px(53.))
                .flex_shrink_0()
                .when(inside, |d| d.text_center())
                .when(!inside, |d| d.text_left())
                .truncate()
                .text_color(color)
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(effort_label(id)),
        );
    }
    line.child(div().text_color(p.foreground.secondary).child(glyph(
        if inside {
            I::ChevronRight
        } else if opened {
            I::ChevronUp
        } else {
            I::ChevronDown
        },
        13.,
    )))
}
impl Desk {
    pub(crate) fn model_results(&self, cx: &App) -> Vec<String> {
        let data = self.data();
        let q = self.field.read(cx).value().trim().to_lowercase();
        let mut names: Vec<_> = data
            .models
            .iter()
            .filter(|name| {
                self.current().is_none_or(|s| {
                    data.agent(&s.model)
                        .is_none_or(|a| a.routes.contains(*name))
                })
            })
            .filter(|name| {
                data.catalog.metadata.get(*name).map_or_else(
                    || name.to_lowercase().contains(&q),
                    |c| matches_model(&q, "", name, c),
                )
            })
            .cloned()
            .collect();
        names.sort_by_cached_key(|name| {
            data.catalog.metadata.get(name).map(|c| {
                (
                    !c.preferences.favorite,
                    if c.preferences.favorite {
                        String::new()
                    } else {
                        c.provider.clone()
                    },
                )
            })
        });
        names
    }
    pub(crate) fn model_cursor(&mut self, initial: bool, cx: &App) {
        let rows = self.model_results(cx);
        self.model_menu.cursor = if initial {
            rows.iter()
                .position(|n| self.current().is_some_and(|s| s.model == *n))
                .unwrap_or(0)
        } else {
            0
        };
        self.model_menu
            .scroll
            .scroll_to_item(self.model_menu.cursor);
    }
    pub(crate) fn model_key(&mut self, k: &str, cx: &mut Context<Self>) -> Option<Do> {
        if self.menu == Menu::Model {
            if k == "escape" {
                return Some(Do::Open(Menu::Effort));
            }
            if !matches!(k, "up" | "down" | "enter") {
                return None;
            }
            let rows = self.model_results(cx);
            let n = rows.len();
            if n == 0 {
                return None;
            }
            let m = &mut self.model_menu;
            if k == "enter" {
                return Some(Do::Parameter("model", rows[m.cursor.min(n - 1)].clone()));
            }
            m.cursor = if k == "up" {
                (m.cursor + n - 1) % n
            } else {
                (m.cursor + 1) % n
            };
            m.scroll.scroll_to_item(m.cursor);
            cx.notify();
            return Some(Do::Cursor);
        }
        let s = self.current()?;
        let c = details(self.data(), s);
        let i = level(&c, s);
        match k {
            "escape" => Some(Do::Open(Menu::Closed)),
            "enter" => Some(Do::Open(Menu::Model)),
            "space" if c.priority => Some(Do::Parameter("fast", (!s.fast).to_string())),
            "left" | "right" | "home" | "end" if c.levels.len() > 1 => {
                let last = c.levels.len() - 1;
                let next = match k {
                    "home" => 0,
                    "end" => last,
                    "left" => i.saturating_sub(1),
                    _ => (i + 1).min(last),
                };
                Some(Do::Parameter("effort", c.levels[next].clone()))
            }
            _ => None,
        }
    }
    pub(super) fn model_button(&self, s: &Session, cx: &Context<Self>) -> Div {
        let anchor = self.model_menu.anchor.clone();
        let p = cx.ink();
        let c = details(self.data(), s);
        let opened = matches!(self.menu, Menu::Model | Menu::Effort);
        let tip = format!("{} · {}", c.provider, c.display);
        div()
            .min_w_0()
            .flex_shrink(1.)
            .on_children_prepainted(move |b, _, _| {
                if let Some(bounds) = b.first() {
                    anchor.set(*bounds)
                }
            })
            .child(
                click("model", Do::Open(Menu::Effort), cx)
                    .min_w_0()
                    .h(px(30.))
                    .px_2()
                    .rounded_lg()
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    })
                    .when(opened, |d| d.bg(p.interaction.hover))
                    .hover(move |d| d.bg(p.interaction.hover))
                    .child(model_row(&c, level(&c, s), opened, false, p)),
            )
    }
    pub(super) fn model_popup(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let Some(s) = self.current() else {
            return div().into_any_element();
        };
        let p = cx.ink();
        let c = details(self.data(), s);
        let anchor = if self.personal() && (!self.prefs.right_open || self.prefs.personal_tab != 3)
        {
            Bounds::new(
                point(
                    win.viewport_size().width / 2. + px(140.),
                    win.viewport_size().height - px(80.),
                ),
                size(px(0.), px(0.)),
            )
        } else {
            self.model_menu.anchor.get()
        };
        let (popup, room) = placement(anchor, win, 200.);
        let mut card = col()
            .id("model-card")
            .w(px(284.))
            .max_h(room)
            .overflow_y_scroll()
            .rounded(px(16.))
            .occlude()
            .p_3()
            .bg(p.surface.elevated)
            .border_1()
            .border_color(p.border.default)
            .shadow_lg()
            .text_size(px(13.))
            .line_height(px(20.));
        if self.menu == Menu::Model {
            let mut list = col()
                .id("model-list")
                .min_h_0()
                .max_h((room - px(100.)).clamp(px(40.), px(360.)))
                .overflow_y_scroll()
                .track_scroll(&self.model_menu.scroll);
            let mut last = None;
            let rows = self.model_results(cx);
            if rows.is_empty() {
                list = list.child(label(tr("No models found"), p.foreground.secondary).py_2())
            }
            for (i, name) in rows.into_iter().enumerate() {
                let meta = self.data().catalog.metadata.get(&name);
                let provider = meta.map_or("config.toml", |m| m.provider.as_str());
                let fav = meta.is_some_and(|m| m.preferences.favorite);
                let group = if fav { tr("Favorites") } else { provider };
                let mut item = col().flex_shrink_0().w_full();
                if last != Some(group) {
                    item = item.child(
                        label(group.to_string(), p.foreground.secondary)
                            .text_size(px(11.))
                            .px_2()
                            .pt_1(),
                    );
                    last = Some(group)
                }
                let active = s.model == name;
                let display = timeline::single_line(meta.map_or(&name, |m| &m.display));
                item = item.child(
                    click(("model-row", i), Do::Parameter("model", name), cx)
                        .px_2()
                        .py_1()
                        .min_h(px(33.))
                        .gap_2()
                        .rounded_lg()
                        .when(i == self.model_menu.cursor, |d| d.bg(p.interaction.hover))
                        .hover(move |d| d.bg(p.interaction.hover))
                        .child(
                            div()
                                .w(px(13.))
                                .when(active, |d| d.child(glyph(I::Check, 13.))),
                        )
                        .child(
                            col()
                                .min_w_0()
                                .flex_1()
                                .child(div().truncate().child(display))
                                .when_some(meta.filter(|c| c.profile), |d, c| {
                                    d.child(
                                        label(c.id.clone(), p.foreground.secondary)
                                            .text_size(px(11.))
                                            .truncate(),
                                    )
                                })
                                .when(fav, |d| {
                                    d.child(
                                        label(provider.to_owned(), p.foreground.secondary)
                                            .text_size(px(11.))
                                            .truncate(),
                                    )
                                }),
                        ),
                );
                list = list.child(item);
            }
            card = card
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("Choose a model")),
                )
                .child(Input::new(&self.field).bg(p.surface.input).cleanable(true))
                .child(list);
        } else {
            if c.priority {
                card = card
                    .child(
                        click(
                            "model-fast",
                            Do::Parameter("fast", (!s.fast).to_string()),
                            cx,
                        )
                        .h(px(34.))
                        .px_2()
                        .rounded_md()
                        .hover(move |d| d.bg(p.interaction.hover))
                        .child(grow().child(tr("Fast mode")))
                        .child(
                            row()
                                .w(px(36.))
                                .h(px(20.))
                                .rounded_full()
                                .p(px(2.))
                                .bg(if s.fast {
                                    p.accent.fill
                                } else {
                                    p.border.strong
                                })
                                .when(s.fast, |d| d.justify_end())
                                .child(
                                    div()
                                        .size(px(16.))
                                        .rounded_full()
                                        .bg(if s.fast {
                                            p.accent.on_fill
                                        } else {
                                            p.surface.elevated
                                        })
                                        .shadow_sm(),
                                ),
                        ),
                    )
                    .child(div().my_3().h(px(1.)).bg(p.border.default));
            }
            let i = self
                .model_menu
                .drag
                .unwrap_or_else(|| level(&c, s))
                .min(c.levels.len().saturating_sub(1));
            card = card.child(
                click("model-name", Do::Open(Menu::Model), cx)
                    .justify_center()
                    .rounded_lg()
                    .py_1()
                    .hover(move |d| d.bg(p.interaction.hover))
                    .child(model_row(&c, i, true, true, p)),
            );
            if c.levels.len() > 1 {
                card = card.child(self.effort_rail(&c, i, cx));
            }
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(dismiss_layer("model-dismiss", Do::Open(Menu::Closed), cx))
            .child(popup.child(card))
            .into_any_element()
    }
    fn effort_rail(&self, c: &Capability, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let p = cx.ink();
        let count = c.levels.len();
        let id = &c.levels[index];
        let color = p.effort.tone(id, index, count);
        let u = index as f32 / (count - 1) as f32;
        let particles = if u < 0.45 || matches!(id.as_str(), "none" | "off") {
            0
        } else if u < 0.7 {
            9
        } else if u < 1. {
            15
        } else {
            22
        };
        let bounds = self.model_menu.rail.clone();
        let sweep = self.sweep.clone();
        let release =
            move |d: &mut Desk, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Desk>| {
                if d.model_menu.drag.take().is_some() {
                    let i = d.model_menu.index(e.position.x, count);
                    if let Some(s) = d.current()
                        && let Some(id) = details(d.data(), s).levels.get(i)
                    {
                        d.act(Do::Parameter("effort", id.clone()), w, cx);
                    }
                    cx.notify();
                }
            };
        div()
            .id("effort-rail")
            .mt(px(6.))
            .h(px(30.))
            .w_full()
            .flex_shrink_0()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |d, e: &MouseDownEvent, _, cx| {
                    d.model_menu.drag = Some(d.model_menu.index(e.position.x, count));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |d, e: &MouseMoveEvent, _, cx| {
                if d.model_menu.drag.is_some() && e.dragging() {
                    d.model_menu.drag = Some(d.model_menu.index(e.position.x, count));
                    cx.notify()
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
            .child(
                canvas(
                    move |b, _, _| bounds.set(b),
                    move |b, _, win, cx| {
                        if b.is_empty() || !win.content_mask().bounds.intersects(&b) {
                            return;
                        }
                        let t = if particles > 0 && !cx.reduce_motion() {
                            sweep.phase(win, cx)
                        } else {
                            0.
                        };
                        let p = cx.ink();
                        let rect = |x, y, w, h| {
                            Bounds::new(b.origin + point(px(x), px(y)), size(px(w), px(h)))
                        };
                        let width = f32::from(b.size.width);
                        let span = (width - 34.).max(0.);
                        let x = span * u;
                        win.paint_quad(
                            fill(b, p.interaction.hover)
                                .corner_radii(px(15.))
                                .border_widths(px(1.))
                                .border_color(p.border.default),
                        );
                        let white = Rgba::from(p.effort.shine);
                        for r in 1..=5 {
                            let radius = r as f32;
                            win.paint_quad(
                                fill(
                                    rect(
                                        2. - radius,
                                        2. - radius,
                                        x + 30. + 2. * radius,
                                        26. + 2. * radius,
                                    ),
                                    Rgba::from(color).alpha(0.056),
                                )
                                .corner_radii(px(13. + radius)),
                            );
                        }
                        let shine = 0.28 + 0.15 * (t * 2.2).sin();
                        let gradient = linear_gradient(
                            100.,
                            linear_color_stop(color, 0.),
                            linear_color_stop(Rgba::from(color).blend(white.alpha(shine)), 1.),
                        );
                        win.paint_quad(
                            fill(rect(2., 2., x + 29., 26.), gradient).corner_radii(px(13.)),
                        );
                        if x > 55. && particles > 0 {
                            let left = 10. + (x - 48.) * (t / 3.4).fract();
                            for k in 0..2 {
                                let alpha = if k == 0 { 0. } else { 0.22 };
                                win.paint_quad(fill(
                                    rect(left + 18. * k as f32, 3., 18., 24.),
                                    linear_gradient(
                                        90.,
                                        linear_color_stop(white.alpha(alpha), 0.),
                                        linear_color_stop(white.alpha(0.22 - alpha), 1.),
                                    ),
                                ));
                            }
                        }
                        for k in index + 1..count {
                            win.paint_quad(
                                fill(
                                    rect(15.5 + span * k as f32 / (count - 1) as f32, 13.5, 3., 3.),
                                    p.foreground.secondary,
                                )
                                .corner_radii(px(1.5)),
                            );
                        }
                        for j in 0..particles {
                            let phase =
                                (t * (0.19 + u * 0.2) * (0.87 + (j as f32 * 0.414).fract() * 0.28)
                                    + j as f32 * 0.618)
                                    .fract();
                            let size = 1.3 + (j as f32 * 0.732).fract() * 1.6;
                            let left = 8. + phase * (x - 6.).max(0.);
                            let y = 6. + ((j * 9 + 4) % 22) as f32 * 0.78;
                            if j % 7 == 2 {
                                win.paint_quad(fill(
                                    rect(left - 6., y, 7., 1.),
                                    linear_gradient(
                                        90.,
                                        linear_color_stop(white.alpha(0.), 0.),
                                        linear_color_stop(white.alpha(0.65), 1.),
                                    ),
                                ));
                            }
                            win.paint_quad(
                                fill(rect(left, y, size, size), white.alpha(0.85))
                                    .corner_radii(px(size / 2.)),
                            );
                        }
                        win.paint_quad(
                            fill(rect(2. + x, 2., 30., 26.), color)
                                .corner_radii(px(13.))
                                .border_widths(px(1.))
                                .border_color(white.alpha(0.45)),
                        );
                    },
                )
                .size_full(),
            )
    }
}
