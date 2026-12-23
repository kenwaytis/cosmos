use super::*;

use gpui_component::scroll::Scrollbar;

const RAIL_WIDTH: Pixels = px(28.);
const TURN_HEIGHT: Pixels = px(15.);
const CLEARANCE: Pixels = px(12.);

// Share a tight gutter equally, but keep the rail near the text on wide screens.
fn rail_inset(width: Pixels) -> Option<Pixels> {
    let space = conversation::chat::gutter(width) - RAIL_WIDTH - Scrollbar::width();
    if space < CLEARANCE * 2. {
        return None;
    }
    let text_gap = (space / 2.).min(px(80.)).floor();
    Some(Scrollbar::width() + space - text_gap)
}

impl Desk {
    pub(super) fn navigation(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let Some(inset) = rail_inset(width) else {
            return div();
        };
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
            .right(inset)
            .w(RAIL_WIDTH)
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
                                        .group("turn-mark")
                                        .h(TURN_HEIGHT)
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
                                                .relative()
                                                .w(px(if active { 20. } else { 12. }))
                                                .h(px(2.))
                                                .bg(if active {
                                                    p.accent.text
                                                } else {
                                                    p.foreground.muted.opacity(0.55)
                                                })
                                                .when(!active, |d| {
                                                    // Paint a longer tick without reflowing the list.
                                                    d.child(
                                                        div()
                                                            .absolute()
                                                            .right_0()
                                                            .top_0()
                                                            .w(px(18.))
                                                            .h_full()
                                                            .rounded_full()
                                                            .bg(p.foreground.primary)
                                                            .invisible()
                                                            .group_hover("turn-mark", |d| {
                                                                d.visible()
                                                            }),
                                                    )
                                                }),
                                        ),
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.rail)
                .w_full()
                .h((TURN_HEIGHT * count as f32).min(px(420.)))
                .max_h_full()
                .min_h_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{CLEARANCE, RAIL_WIDTH, Scrollbar, conversation, px, rail_inset};

    #[test]
    fn rail_clears_both_targets_and_stops_drifting_on_wide_screens() {
        assert_eq!(rail_inset(px(811.)), None);
        for w in 812..=3200 {
            let width = px(w as f32);
            let inset = rail_inset(width).unwrap();
            let gap = conversation::chat::gutter(width) - inset - RAIL_WIDTH;
            assert!(inset >= Scrollbar::width() + CLEARANCE);
            assert!((CLEARANCE..=px(80.)).contains(&gap));
            if w >= 1084 {
                assert_eq!(gap, px(80.));
            }
        }
    }
}
