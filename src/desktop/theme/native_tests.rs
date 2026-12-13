use super::*;

// Opt-in because this exercises the actual Win32 renderer and message pump.
// Inject GPUI's IME preedit operation, not a committed string or WM_CHAR.
#[test]
#[ignore = "requires an interactive Windows desktop"]
fn native_windows_keep_composition_and_receive_whole_snapshots() {
    use gpui::{
        AppContext, Context, Entity, EntityInputHandler, IntoElement, ParentElement, Render,
        Styled, WindowOptions, div, px,
    };
    use gpui_component::{
        Root, Theme,
        input::{Textarea, TextareaState},
    };
    use std::{cell::RefCell, rc::Rc};
    struct Probe {
        field: Entity<TextareaState>,
        frames: Rc<RefCell<Vec<ResolvedTheme>>>,
    }
    struct Cached(Entity<Probe>);
    impl Render for Cached {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0
                .clone()
                .cached(gpui::StyleRefinement::default().size_full())
        }
    }
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = cx.ink();
            let t = Theme::global(cx);
            let base = &cx.global::<gpui_base::Theme>().tokens.colors;
            if t.selection == p.text.selection
                && t.tokens.background.color == p.surface.canvas
                && t.link == p.text.link
                && t.primary == p.accent.fill
                && base.primary == p.accent.fill
                && base.foreground == p.foreground.primary
                && base.selection == p.text.selection
                && t.font_family == "Segoe UI"
                && cx
                    .global::<gpui_base::TextViewDefaults>()
                    .inherit_text_color()
            {
                self.frames.borrow_mut().push(active(cx).clone());
            } else {
                panic!("mixed theme in a visible frame");
            }
            div()
                .size_full()
                .bg(p.surface.canvas)
                .child(Textarea::new(&self.field).bg(p.surface.input))
        }
    }
    let done = Rc::new(RefCell::new(Vec::new()));
    let report = done.clone();
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            gpui_component::init(cx);
            cx.set_global(Registry::bundled());
            cx.set_global(State {
                prefs: Default::default(),
                system: Appearance::Dark,
                preview: None,
            });
            publish(cx);
            Theme::update(cx, |t| t.font_family = "Segoe UI".into());
            let mut pending = vec![];
            for i in 0..2 {
                let frames = Rc::new(RefCell::new(vec![]));
                let (tx, rx) = async_channel::bounded(1);
                let options = WindowOptions {
                    window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                        gpui::point(px(90. + i as f32 * 410.), px(100.)),
                        gpui::size(px(390.), px(200.)),
                    ))),
                    ..Default::default()
                };
                let handle = cx.open_window(options, move |w, cx| {
                    let field = cx.new(|cx| TextareaState::new(w, cx));
                    tx.try_send((field.clone(), frames.clone())).unwrap();
                    let probe = cx.new(|_| Probe {
                        field,
                        frames: frames.clone(),
                    });
                    let cached = cx.new(|_| Cached(probe));
                    cx.new(|cx| Root::new(cached, w, cx))
                });
                pending.push((handle, rx));
            }
            cx.spawn(async move |cx| {
                let mut probes = vec![];
                for (handle, rx) in pending {
                    let handle = handle.await.unwrap();
                    let (field, frames) = rx.recv().await.unwrap();
                    probes.push((handle, field, frames));
                }
                let executor = cx.background_executor().clone();
                executor.timer(Duration::from_millis(400)).await;
                let mut before = vec![];
                for (window, field, _) in &probes {
                    before.push(
                        window
                            .update(cx, |_, w, cx| {
                                field.update(cx, |field, cx| {
                                    field.set_value("draft ", w, cx);
                                    field.replace_and_mark_text_in_range(
                                        None,
                                        "你好",
                                        Some(1..1),
                                        w,
                                        cx,
                                    );
                                    (
                                        field.value(),
                                        field.selected_range(),
                                        field.marked_text_range(w, cx),
                                    )
                                })
                            })
                            .unwrap(),
                    );
                }
                for (id, seed) in [
                    ("frost", None),
                    ("dawn", None),
                    ("graphite", None),
                    ("plum", Some("#FFFF00")),
                    ("plum", Some("#1980F0")),
                    ("cosmos-dark", None),
                ] {
                    let expected = cx.update(|cx| {
                        let side = cx.global::<Registry>().find(id).unwrap().spec.appearance;
                        preview(
                            Some(Preview {
                                side,
                                choice: Choice {
                                    id: id.into(),
                                    accent: seed.map(str::to_owned),
                                },
                            }),
                            cx,
                        );
                        // A system change while previewing must not replace the preview.
                        cx.global_mut::<State>().system = if side == Appearance::Dark {
                            Appearance::Light
                        } else {
                            Appearance::Dark
                        };
                        publish(cx);
                        active(cx).clone()
                    });
                    executor.timer(Duration::from_millis(280)).await;
                    for ((window, field, frames), initial) in probes.iter().zip(&before) {
                        let ok = window
                            .update(cx, |_, w, cx| {
                                field.update(cx, |field, cx| {
                                    field.is_composing()
                                        && initial.2.is_some()
                                        && &(
                                            field.value(),
                                            field.selected_range(),
                                            field.marked_text_range(w, cx),
                                        ) == initial
                                })
                            })
                            .unwrap();
                        report.borrow_mut().push((
                            id,
                            ok,
                            frames.borrow().last() == Some(&expected),
                        ));
                    }
                }
                // Use the production watcher, including its startup rescan,
                // bounded wakeups and invalid-file recovery. Never touch a profile.
                let tmp = tempfile::tempdir().unwrap();
                let dir = tmp.path().to_owned();
                let file = dir.join("hot.json");
                cx.update(|cx| watch(dir, cx));
                for (id, valid) in [("frost", true), ("frost", false), ("kiln", true)] {
                    if valid {
                        let text = std::fs::read_to_string(
                            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                                .join(format!("assets/themes/{id}.json")),
                        )
                        .unwrap();
                        for _ in 0..4 {
                            std::fs::write(&file, "{").unwrap();
                        }
                        std::fs::write(&file, text.replace(&format!("\"{id}\""), "\"local.test\""))
                            .unwrap();
                    } else {
                        std::fs::write(&file, "{").unwrap();
                    }
                    let mut observed = false;
                    for _ in 0..50 {
                        executor.timer(Duration::from_millis(100)).await;
                        observed = cx.update(|cx| {
                            let reg = cx.global::<Registry>();
                            reg.errors.is_empty() == valid
                                && reg
                                    .find("local.test")
                                    .is_some_and(|t| t.original == reg.find(id).unwrap().original)
                                && active(cx).id == "cosmos-dark"
                        });
                        if observed {
                            break;
                        }
                    }
                    report.borrow_mut().push((id, observed, true));
                }
                eprintln!("Native snapshots and reloads: {:?}", report.borrow());
                for (window, _, _) in probes {
                    window.update(cx, |_, w, _| w.remove_window()).unwrap();
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    assert_eq!(done.borrow().len(), 15);
    assert!(
        done.borrow().iter().all(|(_, ime, frame)| *ime && *frame),
        "{done:?}"
    );
}
