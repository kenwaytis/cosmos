use super::*;
use std::{cell::Cell, rc::Rc, sync::Arc};

fn small(text: impl Into<SharedString>, p: &Ink) -> Div {
    label(text, p.foreground.secondary)
        .text_size(px(13.))
        .line_height(px(20.))
}
fn field(name: &'static str, input: impl IntoElement) -> Div {
    col()
        .flex_1()
        .min_w(px(145.))
        .gap(px(6.))
        .child(div().font_weight(FontWeight::MEDIUM).child(tr(name)))
        .child(input)
}
fn markdown(source: String) -> impl IntoElement {
    // A memory can contain model-written Markdown. Never resolve a URL, read
    // a local image or dispatch a command from a document preview.
    gpui_component::text::TextView::markdown("memo-markdown", source)
        .image_source(|_| ImageSource::Custom(Arc::new(|_, _| None)))
        .on_link_click(|_, _, _, _| {})
        .selectable(true)
        .w_full()
        .min_w_0()
}
impl Memory {
    fn links(&self, editing: bool, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let mut links = col().min_w_0().mt(px(12.)).gap(px(4.)).child(small(
            tr(if editing {
                "Index links · Managed automatically"
            } else {
                "Document links · Managed automatically"
            }),
            p,
        ));
        for file in self
            .list
            .iter()
            .flat_map(|l| &l.files)
            .filter(|f| f.path != INDEX)
        {
            let path = &file.path;
            let title = doc_title(path);
            links = if editing {
                links.child(
                    label(format!("- [{title}]({path})"), p.foreground.primary).text_size(px(13.)),
                )
            } else {
                links.child(
                    row()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            click(
                                format!("memo-link-{path}"),
                                action(Op::Read(path.clone())),
                                cx,
                            )
                            .text_color(p.accent.text)
                            .text_size(px(13.))
                            .hover(|s| s.underline())
                            .child(title.to_owned()),
                        )
                        .child(small(path.clone(), p).min_w_0().truncate()),
                )
            };
        }
        links
    }
    fn reader(&self, f: &MemoryFile, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        col()
            .min_w_0()
            .flex_shrink_0()
            .child(
                row()
                    .gap(px(8.))
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(p.border.default)
                    .child(small(f.path.clone(), p).min_w_0().flex_1().truncate())
                    .child(
                        click("memo-reader-edit", action(Op::Edit(f.path.clone())), cx)
                            .h(px(34.))
                            .px(px(11.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(p.border.default)
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|d| d.bg(p.interaction.hover))
                            .child(tr("Edit")),
                    ),
            )
            .child(
                col()
                    .id(format!("memo-preview-{}", f.path))
                    .overflow_y_scroll()
                    .mt(px(12.))
                    .min_h(px(185.))
                    .max_h(px(360.))
                    .line_height(px(25.))
                    .child(markdown(f.text.clone()))
                    .when(f.path == INDEX, |d| d.child(self.links(false, cx))),
            )
    }
    fn destination(&self, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let anchor = bounds.clone();
        div()
            .on_children_prepainted(move |b, _, _| {
                if let Some(b) = b.first() {
                    bounds.set(*b);
                }
            })
            .child(
                row()
                    .id("memo-destination")
                    .cursor_pointer()
                    .min_h(px(36.))
                    .px(px(11.))
                    .gap(px(8.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border.default)
                    .hover(|d| d.bg(p.interaction.hover))
                    .on_click(cx.listener(move |desk, _, _, cx| {
                        cx.stop_propagation();
                        let memory = &mut desk.pa_panel.memory;
                        if !memory.busy {
                            memory.picker = Some(anchor.get());
                            cx.notify();
                        }
                    }))
                    .child(
                        grow()
                            .text_size(px(13.))
                            .truncate()
                            .child(self.location(&self.folder)),
                    )
                    .child(glyph(I::ChevronDown, 14.)),
            )
    }
    fn options(&self, bounds: Bounds<Pixels>, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let mut menu = col()
            .id("memo-folders")
            .w(bounds.size.width)
            .max_h(px(248.))
            .overflow_y_scroll()
            .occlude()
            .border_1()
            .border_color(p.border.default)
            .rounded_lg()
            .shadow_lg()
            .bg(p.surface.elevated)
            .p_1();
        for path in self.folders() {
            menu = menu.child(
                click(
                    format!("memo-option-{path}"),
                    action(Op::Select(path.to_owned())),
                    cx,
                )
                .px_2()
                .h(px(32.))
                .flex_shrink_0()
                .text_size(px(13.))
                .rounded_md()
                .hover(|d| d.bg(p.interaction.hover))
                .child(grow().truncate().child(self.location(path)))
                .when(self.folder == path, |d| {
                    d.text_color(p.accent.text).child(glyph(I::Check, 15.))
                }),
            );
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(dismiss_layer(
                "memo-options-dismiss",
                action(Op::Cancel),
                cx,
            ))
            .child(
                anchored()
                    .anchor(Anchor::TopRight)
                    .attach(bounds, Anchor::BottomRight)
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(menu),
            )
    }
    fn editor(&self, root: bool, cx: &Context<Desk>) -> Div {
        let p = cx.ink();
        let mut body = col().min_w_0().flex_shrink_0();
        if root {
            body = body.child(small(
                tr("Edit core memories. Cosmos manages the document links below."),
                p,
            ));
        } else {
            body = body.child(
                row()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(field(
                        "Title",
                        Input::new(&self.title)
                            .disabled(self.busy)
                            .bg(p.surface.input)
                            .min_h(px(36.)),
                    ))
                    .child(field("Save to", self.destination(cx))),
            );
        }
        let mut tabs = row()
            .bg(p.surface.subtle)
            .rounded(px(9.))
            .p(px(3.))
            .gap(px(1.));
        for (preview, name) in [(false, "Edit"), (true, "Preview")] {
            tabs = tabs.child(
                click(
                    ("memo-tab", preview as usize),
                    action(Op::Preview(preview)),
                    cx,
                )
                .px(px(12.))
                .h(px(30.))
                .rounded(px(7.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.foreground.secondary)
                .when(self.preview == preview, |d| {
                    d.bg(p.surface.elevated)
                        .shadow_sm()
                        .text_color(p.accent.text)
                })
                .child(tr(name)),
            );
        }
        body = body.child(
            row()
                .justify_between()
                .my(px(10.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Content")))
                .child(tabs),
        );
        body = if self.preview {
            body.child(
                div()
                    .id("memo-preview")
                    .overflow_y_scroll()
                    .h(px(220.))
                    .p(px(12.))
                    .line_height(px(25.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.border.default)
                    .child(markdown(self.text.read(cx).value().to_string())),
            )
        } else {
            body.child(
                Textarea::new(&self.text)
                    .disabled(self.busy)
                    .h(px(220.))
                    .bg(p.surface.input),
            )
        };
        if root {
            body = body.child(
                div()
                    .id("memo-index-links")
                    .max_h(px(144.))
                    .overflow_y_scroll()
                    .child(self.links(true, cx)),
            );
        }
        body
    }
    fn removal(&self, path: &str) -> (String, bool) {
        let prefix = format!("{path}/");
        let count = self
            .list
            .iter()
            .flat_map(|l| &l.files)
            .filter(|f| f.path.starts_with(&prefix))
            .count();
        let children = self
            .list
            .iter()
            .flat_map(|l| &l.folders)
            .any(|p| p.starts_with(&prefix));
        let message = if count > 0 {
            tr("{folder} contains {n} documents. Move or delete them first.")
        } else if children {
            tr("{folder} contains subfolders. Remove them first.")
        } else {
            tr("{folder} is empty. Deletion cannot be undone.")
        };
        (
            message
                .replace("{n}", &count.to_string())
                .replace("{folder}", &self.folder_name(path)),
            count == 0 && !children,
        )
    }
}
impl Desk {
    // Workspace shortcuts run in the capture phase, before editor handlers.
    // Keep tab navigation and Escape inside the innermost open layer.
    pub(crate) fn memory_modal_key(
        &mut self,
        k: &Keystroke,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let memory = &self.pa_panel.memory;
        let Some(form) = memory.form.as_ref() else {
            return false;
        };
        if !memory.focus.contains_focused(win, cx) {
            return false;
        }
        let command = k.modifiers.control || k.modifiers.platform;
        match k.key.as_str() {
            "escape" => self.memory_action(Op::Cancel, win, cx),
            "tab" => {
                if memory.picker.is_some() || command {
                    return true;
                }
                match form {
                    Form::Document(file)
                        if !memory.preview
                            && (file.as_ref().is_some_and(|f| f.path == INDEX)
                                || memory.title.read(cx).focus_handle(cx).is_focused(win)) =>
                    {
                        memory.text.update(cx, |t, cx| t.focus(win, cx))
                    }
                    Form::Folder(_) | Form::Document(_) if !matches!(form,Form::Document(Some(f)) if f.path==INDEX) => {
                        memory.title.update(cx, |t, cx| t.focus(win, cx))
                    }
                    _ => memory.focus.focus(win, cx),
                }
            }
            _ if memory.picker.is_some() => return true,
            "enter"
                if memory.feedback.conflict.is_none()
                    && (matches!(form, Form::Folder(_))
                        || command && matches!(form, Form::Document(_))) =>
            {
                self.memory_action(Op::Confirm, win, cx)
            }
            "," | "f" | "b" | "n" | "k" | "m" | "t" if command => return true,
            "e" if command && k.modifiers.shift => return true,
            _ => return false,
        }
        true
    }
    pub(crate) fn memory_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let memory = &self.pa_panel.memory;
        let p = cx.ink();
        let Some(form) = &memory.form else {
            let (message, time) = memory.notice?;
            if time.elapsed().as_secs() >= 3 {
                return None;
            }
            return Some(
                row()
                    .absolute()
                    .bottom(relative(0.1))
                    .w_full()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(14.))
                            .py(px(9.))
                            .px(px(18.))
                            .rounded(px(8.))
                            .shadow_md()
                            .bg(p.foreground.primary)
                            .text_color(p.surface.canvas)
                            .child(tr(message)),
                    )
                    .into_any_element(),
            );
        };
        let wide = matches!(form, Form::Document(_) | Form::Read(_));
        let (heading, content, save) = match form {
            Form::Add => {
                let choice = |id: &'static str, name: &'static str, op: Op| {
                    self.button(id, I::Plus, name, action(op), cx)
                        .flex_1()
                        .justify_center()
                        .h(px(34.))
                        .border_1()
                        .border_color(p.border.default)
                        .text_color(p.foreground.primary)
                };
                let menu = row()
                    .gap(px(12.))
                    .flex_wrap()
                    .child(choice("memo-new", "Create memory", Op::Create))
                    .child(choice("memo-new-folder", "New folder", Op::Folder(None)));
                (tr("Add"), menu, None)
            }
            Form::Read(f) => {
                let title = if f.path == INDEX {
                    tr("Memory index")
                } else {
                    doc_title(&f.path)
                };
                (title, memory.reader(f, cx), None)
            }
            Form::Document(file) => {
                let root = file.as_ref().is_some_and(|f| f.path == INDEX);
                let title = if root {
                    "Edit memory index"
                } else if file.is_some() {
                    "Edit memory"
                } else {
                    "New memory"
                };
                (tr(title), memory.editor(root, cx), Some("Save"))
            }
            Form::Folder(path) => {
                let title = if path.is_some() {
                    "Rename folder"
                } else {
                    "New folder"
                };
                let input = Input::new(&memory.title)
                    .disabled(memory.busy)
                    .bg(p.surface.input)
                    .min_h(px(36.));
                (tr(title), field("Folder name", input), Some("Save"))
            }
            Form::Delete(file) => {
                let message = tr(
                    "This will delete “{title}” and its index link. Chat history is not affected.",
                );
                let help = col()
                    .gap(px(6.))
                    .child(small(message.replace("{title}", doc_title(&file.path)), p))
                    .when(!self.identity.main_id.is_empty(), |d| {
                        d.child(small(
                            tr("Deleting restarts main work context. Messages and backups remain."),
                            p,
                        ))
                    });
                (tr("Delete this memory?"), help, Some("Confirm deletion"))
            }
            Form::Remove(path) => {
                let (msg, empty) = memory.removal(path);
                (
                    tr("Delete folder?"),
                    small(msg, p),
                    empty.then_some("Delete"),
                )
            }
        };
        let mut panel = col()
            .id("memory-dialog")
            .overflow_y_scroll()
            .w(px(if wide { 630. } else { 436. }))
            .max_w(relative(0.95))
            .max_h(relative(0.85))
            .bg(p.surface.elevated)
            .rounded(px(16.))
            .shadow_xl()
            .p(px(24.))
            .text_color(p.foreground.primary)
            .text_size(px(14.))
            .line_height(px(22.))
            .child(
                row()
                    .mb(px(12.))
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(
                        grow()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .line_height(px(28.))
                            .child(heading.to_owned()),
                    )
                    .child(tree::icon("memo-close", I::X, "Dismiss", Op::Cancel, cx)),
            )
            .child(div().flex_shrink_0().child(content));
        if !memory.feedback.error.is_empty() {
            panel = panel.child(
                small(diagnostic(&memory.feedback.error), p)
                    .mt_2()
                    .text_color(p.status.error),
            );
        }
        if let Some(name) = save {
            let mut buttons = row()
                .mt(px(22.))
                .flex_shrink_0()
                .flex_wrap()
                .justify_end()
                .gap(px(10.))
                .child(
                    click("memo-cancel", action(Op::Cancel), cx)
                        .h(px(34.))
                        .px(px(11.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(p.border.default)
                        .text_size(px(13.))
                        .hover(|s| s.bg(p.interaction.hover))
                        .child(tr("Cancel")),
                );
            if let Some((_, diff)) = &memory.feedback.conflict {
                panel = panel.child(
                    div()
                        .id("memo-conflict")
                        .max_h(px(74.))
                        .overflow_y_scroll()
                        .mt_2()
                        .child(small(diff.clone(), p)),
                );
                buttons = buttons.child(self.button(
                    "memo-reload",
                    I::RefreshCw,
                    "Reload from disk",
                    action(Op::Reload),
                    cx,
                ));
            } else {
                let icon = if matches!(form, Form::Delete(_) | Form::Remove(_)) {
                    I::Trash
                } else {
                    I::Check
                };
                buttons = buttons.child(
                    self.primary("memo-confirm", icon, name, action(Op::Confirm), cx)
                        .h(px(34.)),
                );
            }
            panel = panel.child(buttons.when(memory.busy, |s| s.opacity(0.45)));
        }
        Some(
            row()
                .absolute()
                .inset_0()
                .justify_center()
                .occlude()
                .track_focus(&memory.focus)
                .tab_group()
                .bg(p.overlay.scrim)
                .child(panel)
                .when_some(memory.picker, |s, b| s.child(memory.options(b, cx)))
                .into_any_element(),
        )
    }
}
