use super::*;

fn rank(path: &str) -> usize {
    let top = path.split('/').next().unwrap_or_default();
    BUILTINS
        .iter()
        .position(|p| *p == top)
        .unwrap_or(BUILTINS.len())
}
fn folder_order(a: &str, b: &str) -> std::cmp::Ordering {
    rank(a)
        .cmp(&rank(b))
        .then_with(|| a.split('/').cmp(b.split('/')))
}

// Resolve the placeholder in the current locale without replacing the state,
// losing the query or moving focus when switching language or palette.
#[derive(IntoElement)]
struct Search(Entity<InputState>);
impl RenderOnce for Search {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let placeholder = tr("Search document titles or content");
        if self.0.read(cx).presentation().placeholder().as_ref() != placeholder {
            self.0
                .update(cx, |q, cx| q.set_placeholder(placeholder, win, cx));
        }
        Input::new(&self.0)
            .prefix(glyph(I::Search, 17.))
            .cleanable(true)
            .bg(cx.ink().surface.input)
            .min_h(px(40.))
            .rounded(px(8.))
            .text_size(px(14.))
    }
}

impl Memory {
    pub(super) fn folders(&self) -> Vec<&str> {
        let mut folders: Vec<_> = self
            .list
            .iter()
            .flat_map(|l| l.folders.iter().map(String::as_str))
            .collect();
        folders.sort_unstable_by(|a, b| folder_order(a, b));
        folders
    }
    // Re-scan document bodies only when the query or disk snapshot changes, not
    // on hover, caret blinks or background status updates.
    pub(super) fn filter_documents(&mut self, cx: &App) {
        self.matches.clear();
        let query = self.query.read(cx).value().trim().to_lowercase();
        if query.is_empty() {
            return;
        }
        for file in self.list.iter().flat_map(|list| &list.files) {
            if file.path.to_lowercase().contains(&query)
                || file.text.to_lowercase().contains(&query)
            {
                self.matches.insert(file.path.clone());
            }
        }
    }
    // Search expands matches without changing the user's folded set.
    fn tree(&self, list: &MemoryList, cx: &Context<Desk>) -> Div {
        let query = self.query.read(cx).value().trim().to_lowercase();
        let all = query.is_empty();
        let matches = |text: &str| all || text.to_lowercase().contains(&query);
        let mut by_parent: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut root = false;
        for file in &list.files {
            let path = file.path.as_str();
            if path == INDEX {
                root = matches(tr("Memory index")) || self.matches.contains(path);
            } else if all || self.matches.contains(path) || matches(&self.location(parent(path))) {
                let mut folder = parent(path);
                by_parent.entry(folder).or_default().push(path);
                while !folder.is_empty() {
                    *counts.entry(folder).or_default() += 1;
                    folder = parent(folder);
                }
            }
        }
        let p = cx.ink();
        let mut tree = col()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .min_w_0()
            .flex_shrink_0()
            .text_size(px(14.))
            .line_height(px(22.));
        if root {
            tree = tree.child(document(INDEX, 0, cx));
        }
        let mut empty = !root;
        for path in by_parent.get("").into_iter().flatten() {
            tree = tree.child(document(path, 0, cx));
            empty = false;
        }
        let folders = self.folders();
        let parents: HashSet<_> = folders.iter().map(|path| parent(path)).collect();
        for path in folders {
            let count = counts.get(path).copied().unwrap_or_default();
            if count == 0 && !matches(&self.location(path)) {
                continue;
            }
            let mut ancestor = parent(path);
            while !ancestor.is_empty() && !self.folded.contains(ancestor) {
                ancestor = parent(ancestor);
            }
            if all && !ancestor.is_empty() {
                continue;
            }
            empty = false;
            let folded = all && self.folded.contains(path);
            let depth = path.matches('/').count();
            tree = tree.child(
                click(
                    format!("memo-folder-{path}"),
                    action(Op::Fold(path.to_owned())),
                    cx,
                )
                .gap(px(8.))
                .h(px(42.))
                .pl(px(6. + indent(depth)))
                .pr(px(6.))
                .rounded(px(7.))
                .hover(|d| d.bg(p.interaction.hover))
                .child(div().text_color(p.foreground.secondary).child(glyph(
                    if folded {
                        I::ChevronRight
                    } else {
                        I::ChevronDown
                    },
                    12.,
                )))
                .child(
                    div()
                        .text_color(p.foreground.secondary)
                        .child(glyph(I::Folder, 17.)),
                )
                .child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .gap(px(7.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(self.folder_name(path)),
                        )
                        .child(label(count.to_string(), p.foreground.secondary).text_size(px(13.))),
                )
                .child(icon(
                    format!("memo-rename-{path}"),
                    I::Pencil,
                    "Rename",
                    Op::Folder(Some(path.to_owned())),
                    cx,
                ))
                .when(!BUILTINS.contains(&path), |d| {
                    d.child(icon(
                        format!("memo-remove-{path}"),
                        I::Trash,
                        "Delete folder",
                        Op::Remove(path.to_owned()),
                        cx,
                    ))
                }),
            );
            if !folded {
                for file in by_parent.get(path).into_iter().flatten() {
                    tree = tree.child(document(file, depth + 1, cx));
                }
                if count == 0 && !parents.contains(path) {
                    tree = tree.child(blank("No documents yet", p));
                }
            }
        }
        if empty {
            tree = tree.child(blank("No matching memories", p));
        }
        tree
    }
}
fn indent(depth: usize) -> f32 {
    (depth.min(5) as f32) * 20.
}
fn blank(text: &'static str, p: &Ink) -> Div {
    label(tr(text), p.foreground.secondary)
        .py(px(14.))
        .text_center()
}
pub(super) fn icon(
    id: impl Into<ElementId>,
    i: I,
    tip: &'static str,
    op: Op,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    let p = cx.ink();
    click(id, action(op), cx)
        .size(px(24.))
        .flex_shrink_0()
        .justify_center()
        .rounded_md()
        .text_color(p.foreground.secondary)
        .hover(|d| {
            d.bg(p.interaction.hover)
                .text_color(if matches!(i, I::Trash) {
                    p.status.error
                } else {
                    p.accent.text
                })
        })
        .child(glyph(i, 17.))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tr(tip)).build(w, cx))
}
fn document(path: &str, depth: usize, cx: &Context<Desk>) -> Stateful<Div> {
    let index = path == INDEX;
    let p = cx.ink();
    click(
        format!("memo-read-{path}"),
        action(Op::Read(path.to_owned())),
        cx,
    )
    .h(px(if index { 49. } else { 42. }))
    .gap(px(8.))
    .pr(px(6.))
    .pl(px(if depth == 0 {
        6.
    } else {
        37. + indent(depth - 1)
    }))
    .when(index, |d| {
        d.mb(px(6.)).border_b_1().border_color(p.border.default)
    })
    .when(!index, |d| d.rounded(px(7.)))
    .hover(|d| d.bg(p.interaction.hover))
    .child(
        div()
            .text_color(p.foreground.secondary)
            .child(glyph(I::FileText, 17.)),
    )
    .child(if index {
        row()
            .flex_1()
            .min_w_0()
            .gap(px(14.))
            .child(div().flex_shrink_0().child(tr("Memory index")))
            .child(
                label(INDEX, p.foreground.secondary)
                    .text_size(px(13.))
                    .min_w_0()
                    .truncate(),
            )
    } else {
        grow().truncate().child(doc_title(path).to_owned())
    })
    .when(index, |d| {
        d.child(
            label(tr("Pinned"), p.accent.text)
                .bg(p.accent.subtle)
                .px(px(8.))
                .py(px(3.))
                .line_height(px(18.))
                .rounded(px(6.))
                .flex_shrink_0(),
        )
    })
    .child(icon(
        format!("memo-edit-{path}"),
        I::Pencil,
        if index { "Edit index" } else { "Edit or move" },
        Op::Edit(path.to_owned()),
        cx,
    ))
    .when(!index, |d| {
        d.child(icon(
            format!("memo-delete-{path}"),
            I::Trash,
            "Delete memory",
            Op::Delete(path.to_owned()),
            cx,
        ))
    })
}
impl Desk {
    pub(in crate::view::personal_panel) fn memory_view(&self, cx: &mut Context<Self>) -> Div {
        let memory = &self.pa_panel.memory;
        if memory.list.is_none() && memory.feedback.error.is_empty() && !memory.busy {
            let desk = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = desk.update(cx, |d, cx| d.refresh_memory(cx));
            });
        }
        let p = cx.ink();
        let settings = self.menu == Menu::Settings(Page::Memory);
        let mut body = col()
            .min_w_0()
            .flex_shrink_0()
            .text_color(p.foreground.primary);
        if settings {
            body = body.child(self.memory_preferences(cx));
        }
        let mut heading = row()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .min_w_0()
            .gap(px(8.))
            .flex_wrap()
            .when(settings, |s| s.mt(px(26.)))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Saved memories")),
            );
        if let Some(list) = &memory.list {
            heading = heading.child(
                label(
                    tr(if list.files.len() == 1 {
                        "1 document"
                    } else {
                        "{n} documents"
                    })
                    .replace("{n}", &list.files.len().to_string()),
                    p.foreground.secondary,
                )
                .text_size(px(13.)),
            );
        }
        heading = heading
            .child(grow())
            .when(!memory.undo.is_empty(), |d| {
                d.child(icon("memo-undo", I::Undo2, "Undo", Op::Undo, cx))
            })
            .when(!settings || !memory.feedback.error.is_empty(), |d| {
                d.child(icon(
                    "memo-refresh",
                    I::RefreshCw,
                    "Refresh",
                    Op::Refresh,
                    cx,
                ))
            })
            .child(
                self.button("memo-add", I::Plus, "Add", action(Op::Add), cx)
                    .gap(px(6.))
                    .h(px(34.))
                    .px(px(11.))
                    .border_1()
                    .border_color(p.border.default)
                    .text_color(p.foreground.primary)
                    .child(glyph(I::ChevronDown, 12.)),
            );
        let help = tr(
            "Memories are stored separately from chats. You and Cosmos edit the same documents.",
        );
        body = body
            .child(heading)
            .child(
                label(help, p.foreground.secondary)
                    .mt(px(4.))
                    .text_size(px(13.))
                    .line_height(px(20.)),
            )
            .child(div().mt(px(14.)).child(Search(memory.query.clone())));
        if !memory.editing() && !memory.feedback.error.is_empty() {
            body = body.child(label(diagnostic(&memory.feedback.error), p.status.error));
        }
        if let Some(list) = &memory.list {
            if list.truncated {
                body = body.child(hint("Some files could not be shown.", p));
            }
            body = body.child(memory.tree(list, cx));
        } else if memory.busy {
            body = body.child(hint("Loading…", p));
        }
        body
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nested_folders_stay_with_their_parent_after_sorting() {
        let mut folders = [
            "A-X",
            "notes",
            "projects/z",
            "memory",
            "projects",
            "A",
            "A/x",
        ];
        folders.sort_unstable_by(|a, b| super::folder_order(a, b));
        assert_eq!(
            folders,
            [
                "projects",
                "projects/z",
                "memory",
                "notes",
                "A",
                "A/x",
                "A-X"
            ]
        );
    }
}
