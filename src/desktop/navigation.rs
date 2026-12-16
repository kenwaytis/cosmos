use super::*;

pub(super) const RAIL_INSET: Pixels = px(18.);

impl Desk {
    pub(super) fn navigation(&self, cx: &Context<Self>) -> Div {
        let users = &self.timeline.users;
        let count = users.len();
        if self.personal() || count == 0 {
            return div();
        }
        let top = self.list.logical_scroll_top().item_ix;
        let current =
            if self.list.is_following_tail() || self.list.is_scrolled_to_end() == Some(true) {
                count - 1
            } else {
                users.partition_point(|&ix| ix <= top).saturating_sub(1)
            };
        let current = self.rail_jump.unwrap_or(current);
        if self.rail_active.replace(Some(current)) != Some(current) {
            self.rail.scroll_to_item(current, ScrollStrategy::Center);
        }
        col()
            .absolute()
            .top(px(16.))
            .bottom(px(16.))
            .right(RAIL_INSET)
            .w(px(26.))
            .justify_center()
            .child(
                uniform_list(
                    "turn-rail",
                    count,
                    cx.processor(move |desk, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter_map(|i| {
                                let p = cx.ink();
                                let ix = *desk.timeline.users.get(i)?;
                                let entry = desk.timeline.rows[ix].entry(desk.data())?;
                                let text = timeline::single_line(&entry.text);
                                let preview = format!(
                                    "#{}  {}",
                                    i + 1,
                                    if text.is_empty() {
                                        tr("Image").to_owned()
                                    } else {
                                        clip(&text, 100)
                                    }
                                );
                                let active = i == current;
                                Some(
                                    click(("turn", i), Do::Navigate(ix), cx)
                                        .w_full()
                                        .h(px(13.))
                                        .justify_end()
                                        .pr_1()
                                        .tooltip(move |w, cx| {
                                            gpui_component::tooltip::Tooltip::new(preview.clone())
                                                .build(w, cx)
                                        })
                                        .hover(move |v| v.bg(p.interaction.hover))
                                        .rounded_sm()
                                        .child(
                                            div()
                                                .rounded_full()
                                                .w(px(if active { 18. } else { 11. }))
                                                .h(px(2.))
                                                .bg(if active {
                                                    p.accent.text
                                                } else {
                                                    p.foreground.muted
                                                })
                                                .when(!active, |d| d.opacity(0.45)),
                                        ),
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.rail)
                .w_full()
                .h(px(13. * count as f32))
                .max_h_full()
                .min_h_0(),
            )
    }
}
