use gpui::{App, IntoElement, ListState, RenderOnce, Window};
use gpui_base::TextViewState;
use std::{cell::Cell, rc::Rc};

type Configure = Box<dyn FnOnce(&gpui::Entity<TextViewState>) -> gpui::AnyElement>;
// A list asks for readiness immediately after laying out each row, including
// rows measured only for overdraw. Never cache an empty first parse as final.
#[derive(Clone, Default)]
pub struct MarkdownRows(Rc<Cell<Option<usize>>>);

impl MarkdownRows {
    pub fn new(list: &ListState) -> Self {
        let rows = Self::default();
        let pending = rows.0.clone();
        list.set_item_measurement_readiness(move |ix, _| pending.take() != Some(ix));
        rows
    }

    pub fn view(
        &self,
        ix: usize,
        id: String,
        text: String,
        configure: impl FnOnce(&gpui::Entity<TextViewState>) -> gpui::AnyElement + 'static,
    ) -> impl IntoElement {
        MarkdownRow {
            rows: self.clone(),
            ix,
            id,
            text,
            configure: Box::new(configure),
        }
    }
}

#[derive(IntoElement)]
struct MarkdownRow {
    rows: MarkdownRows,
    ix: usize,
    id: String,
    text: String,
    configure: Configure,
}

impl RenderOnce for MarkdownRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Keyed state notifies the owning view when the background parse lands.
        let state =
            window.use_keyed_state(self.id, cx, |_, cx| TextViewState::markdown(&self.text, cx));
        state.update(cx, |state, cx| {
            state.set_text(&self.text, cx);
            if !self.text.is_empty() && state.rendered_text().source().is_empty() {
                self.rows.0.set(Some(self.ix));
            }
        });
        (self.configure)(&state)
    }
}

#[cfg(test)]
#[test]
#[ignore = "opens a native GPUI window; run in isolation"]
fn native_scroll_into_long_answer() {
    use gpui::{prelude::*, *};
    use gpui_component::Root;
    use std::time::Duration;
    struct Probe(ListState, MarkdownRows);
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = self.1.clone();
            list(self.0.clone(), move |ix, _, _| {
                if ix == 1 {
                    // Only the header is measurable before the background parse.
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .pt(px(40.))
                        .child(rows.view(
                            ix,
                            "answer".into(),
                            "A long paragraph in the answer.\n\n".repeat(200),
                            |state| gpui_component::text::TextView::new(state).into_any_element(),
                        ))
                        .into_any_element()
                } else {
                    div().h(px(1500.)).into_any_element()
                }
            })
            .w(px(360.))
            .h(px(400.))
        }
    }
    let result = Rc::new(Cell::new(None));
    let report = result.clone();
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            // Match the workspace shutdown path: closing the native window
            // after the executor exits can schedule Win32 visibility callbacks
            // on a thread whose local storage has already been destroyed.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let list = ListState::new(3, ListAlignment::Top, px(720.));
            list.scroll_to(ListOffset {
                item_ix: 2,
                offset_in_item: px(0.),
            });
            let probe = cx.new(|_| Probe(list.clone(), MarkdownRows::new(&list)));
            let window = cx.open_window(WindowOptions::default(), move |w, cx| {
                cx.new(|cx| Root::new(probe, w, cx))
            });
            cx.spawn(async move |cx| {
                let window = window.await.unwrap();
                let executor = cx.background_executor().clone();
                // Wait for the two fixed rows plus a full screen of parsed text.
                for _ in 0..100 {
                    executor.timer(Duration::from_millis(20)).await;
                    if list.max_offset_for_scrollbar().y > px(3400.) {
                        break;
                    }
                }
                window
                    .update(cx, |_, w, cx| {
                        w.dispatch_event(
                            PlatformInput::Scroll(ScrollEvent {
                                position: list.viewport_bounds().center(),
                                delta: ScrollDelta::Pixels(point(px(0.), px(240.))),
                                ..Default::default()
                            }),
                            cx,
                        );
                    })
                    .unwrap();
                for _ in 0..100 {
                    executor.timer(Duration::from_millis(20)).await;
                    if list.bounds_for_item(1).is_some()
                        && list
                            .bounds_for_item(2)
                            .is_some_and(|b| b.top() - list.viewport_bounds().top() == px(240.))
                    {
                        break;
                    }
                }
                window
                    .update(cx, |_, w, _| {
                        report.set(Some((
                            list.logical_scroll_top(),
                            list.bounds_for_item(2)
                                .map(|b| b.top() - list.viewport_bounds().top()),
                        )));
                        w.remove_window();
                    })
                    .unwrap();
            })
            .detach();
        });
    let (top, displacement) = result.get().unwrap();
    assert_eq!(top.item_ix, 1, "skipped the long answer: {top:?}");
    assert!(top.offset_in_item > px(400.));
    assert_eq!(displacement, Some(px(240.)));
    eprintln!("Native scroll verified: top={top:?}, displacement={displacement:?}");
}
