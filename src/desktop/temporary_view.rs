use super::*;
use crate::temporary::{Action, Chat};
impl Desk {
    pub(crate) fn temporary_view(&self, t: &Chat, cx: &Context<Self>) -> Div {
        let p = cx.ink();
        let mut head=col().gap_3().child(row().justify_between().child(label(tr("Temporary chat"),p.foreground.primary).font_weight(FontWeight::SEMIBOLD)).child(self.button("temp-end",I::X,"End and discard",Do::Temporary(Action::End),cx))).child(label(tr("Memory only until you end or quit. No history or indexing. Tools can only read selected attachments. The provider may retain and charge for requests."),p.foreground.secondary).text_size(px(13.)));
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
            .when(!t.failure.is_empty(), |d| {
                d.child(label(t.failure.clone(), p.status.error))
            })
            .when(t.busy, |d| {
                d.child(
                    row()
                        .gap_2()
                        .child(label(tr("Loading…"), p.foreground.muted))
                        .when(t.index.is_some(), |r| {
                            r.child(self.button(
                                "temp-cancel",
                                I::Square,
                                "Cancel",
                                Do::Temporary(Action::Cancel),
                                cx,
                            ))
                        }),
                )
            })
            .when(t.index.is_some() && !t.busy, |d| {
                self.file_strip(d, cx)
                    .capture_action(cx.listener(Self::paste_image))
                    .on_drop(cx.listener(|desk, paths: &ExternalPaths, win, cx| {
                        desk.temporary_files(paths.0.to_vec(), win, cx)
                    }))
                    .child(Textarea::new(&t.input).bg(p.surface.input))
                    .child(
                        row()
                            .justify_between()
                            .child(self.button(
                                "temp-attach",
                                I::Plus,
                                "Attach files by reference",
                                Do::Temporary(Action::Attach),
                                cx,
                            ))
                            .child(self.primary(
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
