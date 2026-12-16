use super::*;
use crate::temporary::{Action, Chat};
impl Desk {
    pub(crate) fn temporary_view(&self, t: &Chat, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let mut head=col().gap_3().child(row().justify_between().child(label(tr("Temporary chat"),p.foreground.primary).font_weight(FontWeight::SEMIBOLD)).child(self.button("temp-end",I::X,"End and discard",Do::Temporary(Action::End),cx))).child(label(tr("Memory only until you end or quit. No history, memory files, tools or indexing. The selected provider may retain and charge for requests."),p.foreground.secondary).text_size(px(13.)));
        let route = t
            .index
            .map(|i| t.routes[i].label.clone())
            .unwrap_or_else(|| {
                tr(if t.routes.is_empty() {
                    "No compatible model"
                } else {
                    "Choose a model"
                })
                .into()
            });
        if t.messages.is_empty() {
            head = head.child(
                self.button(
                    "temp-model",
                    I::SlidersHorizontal,
                    &route,
                    Do::Temporary(Action::Cycle),
                    cx,
                )
                .justify_start(),
            );
        } else {
            head = head.child(label(route, p.foreground.muted));
        }
        let mut messages = col()
            .id("temp-scroll")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&t.scroll)
            .gap_3();
        for (i, text) in t.messages.iter().enumerate() {
            messages = messages.child(
                col()
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .bg(if i % 2 == 0 {
                        p.surface.subtle
                    } else {
                        p.surface.canvas
                    })
                    .child(label(
                        tr(if i % 2 == 0 { "You" } else { "Cosmos" }),
                        p.foreground.muted,
                    ))
                    .child(label(text.clone(), p.foreground.primary)),
            );
        }
        col()
            .flex_1()
            .min_h_0()
            .w_full()
            .p_6()
            .gap_3()
            .child(head)
            .child(messages)
            .when(t.failed, |d| {
                d.child(label(tr("Temporary response unavailable"), p.status.error))
            })
            .when(t.busy, |d| {
                d.child(label(tr("Loading…"), p.foreground.muted))
            })
            .when(t.index.is_some() && !t.busy, |d| {
                d.child(Textarea::new(&t.input).bg(p.surface.input)).child(
                    row().justify_end().child(self.primary(
                        "temp-send",
                        I::ArrowUp,
                        "Send",
                        Do::Temporary(Action::Send),
                        cx,
                    )),
                )
            })
    }
}
