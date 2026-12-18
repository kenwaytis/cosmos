use super::*;

fn options(field: Field, v: &View) -> Vec<(String, bool)> {
    let s = &v.book.policy;
    match field {
        Field::Idle | Field::Recent => {
            let current = if field == Field::Idle {
                s.idle_minutes
            } else {
                s.recent_turns
            };
            context_values(field, s)
                .into_iter()
                .map(|n| (option_text(field, n), n == current))
                .chain([(tr("Custom…").into(), false)])
                .collect()
        }
    }
}
fn menu(field: Field, bounds: Bounds<Pixels>, v: &View, cx: &Context<Desk>) -> Div {
    let p = cx.ink();
    let mut list = col()
        .id(("work-options", field as usize))
        .overflow_y_scroll()
        .max_h(px(268.))
        .w(bounds.size.width.max(px(162.)))
        .occlude()
        .rounded_lg()
        .border_1()
        .border_color(p.border.default)
        .shadow_lg()
        .bg(p.surface.elevated)
        .p_1();
    for (i, (value, on)) in options(field, v).into_iter().enumerate() {
        list = list.child(
            click(("work-option", i), op(Edit::Select(field, i)), cx)
                .px_2()
                .py_2()
                .gap_2()
                .rounded_md()
                .flex_shrink_0()
                .hover(move |s| s.bg(p.interaction.hover))
                .child(div().text_size(px(13.)).flex_1().min_w_0().child(value))
                .when(on, |s| {
                    s.text_color(p.accent.text).child(glyph(I::Check, 15.))
                }),
        );
    }
    div()
        .absolute()
        .inset_0()
        .occlude()
        .child(dismiss_layer("work-menu-dismiss", op(Edit::Cancel), cx))
        .child(
            anchored()
                .anchor(Anchor::TopRight)
                .attach(bounds, Anchor::BottomRight)
                .offset(point(px(0.), px(4.)))
                .snap_to_window_with_margin(px(8.))
                .child(list),
        )
}
fn input(w: &Work, p: &Ink) -> Div {
    col()
        .gap_1()
        .flex_shrink_0()
        .when_some(w.number.as_ref(), |s, n| {
            s.child(Input::new(n).bg(p.surface.input))
        })
        .when(w.invalid, |s| {
            s.child(small(tr("Enter a positive whole number."), p).text_color(p.status.error))
        })
}
fn note(text: &'static str, p: &Ink) -> Div {
    small(text.lines().map(tr).collect::<Vec<_>>().join("\n"), p)
        .text_color(p.foreground.primary)
        .px(px(14.))
        .py(px(12.))
        .line_height(px(22.))
        .rounded(px(9.))
        .bg(p.accent.subtle)
        .mt(px(16.))
}
impl Desk {
    pub(crate) fn work_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let w = &self.pa_panel.memory.work;
        let v = w
            .view
            .as_ref()
            .filter(|_| w.owner == self.identity.main_id)?;
        if w.menu.is_none() && w.form.is_none() {
            return None;
        }
        let p = cx.ink();
        let mut layer = row()
            .absolute()
            .inset_0()
            .occlude()
            .justify_center()
            .text_color(p.foreground.primary);
        if let Some(form) = w.form {
            let (name, submit, content) = match form {
                FormKind::Reset => {
                    let prompt =
                        "Cosmos will no longer directly reference the previous conversation.";
                    let terms = "Chat history and long-term memory will not be deleted.\nRunning tasks will continue.\nCleared short-term context will not be reintroduced automatically.";
                    let content = col().child(small(tr(prompt), p)).child(note(terms, p));
                    ("Reset context?", "Confirm reset", content)
                }
                FormKind::Custom(field) => {
                    let name = if field == Field::Idle {
                        "Idle time (minutes)"
                    } else {
                        "Keep recent turns (count)"
                    };
                    (name, "Confirm", input(w, p))
                }
            };
            let buttons = row()
                .justify_end()
                .gap(px(10.))
                .mt(px(22.))
                .child(command("work-cancel", "Cancel", Edit::Cancel, cx))
                .child(
                    self.primary("work-submit", I::Check, submit, op(Edit::Confirm), cx)
                        .h(px(34.)),
                );
            let dialog = col()
                .id("work-dialog")
                .when_some(w.focus.as_ref(), |s, (_, focus, _)| s.track_focus(focus))
                .overflow_y_scroll()
                .occlude()
                .w(px(436.))
                .max_w(relative(0.94))
                .max_h(relative(0.85))
                .shadow_xl()
                .bg(p.surface.elevated)
                .rounded(px(16.))
                .p(px(24.))
                .child(
                    col()
                        .flex_shrink_0()
                        .min_w_0()
                        .child(
                            title(name, p)
                                .text_size(px(18.))
                                .line_height(px(28.))
                                .mb(px(12.)),
                        )
                        .child(content)
                        .child(buttons),
                );
            layer = layer
                .bg(p.overlay.scrim)
                .child(dismiss_layer("work-backdrop", op(Edit::Cancel), cx))
                .child(dialog);
        }
        if let Some((field, bounds)) = w.menu {
            layer = layer.child(menu(field, bounds, v, cx));
        }
        Some(layer.into_any_element())
    }
}
