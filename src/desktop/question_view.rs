use super::*;
use crate::questions::Action;
use cosmos_agent::ask::{Answer, Question, Questions};
use gpui_base::{SelectableText, TextSelection};

fn question_text(q: &Question) -> String {
    let mut text = q.question.clone();
    for option in &q.options {
        text.push_str("\n- ");
        text.push_str(&option.label);
        if let Some(desc) = option.description.as_deref().filter(|s| !s.is_empty()) {
            text.push_str(" — ");
            text.push_str(desc);
        }
    }
    text
}

fn option_text(title: String, description: Option<String>, cx: &App) -> Div {
    grow()
        .child(SelectableText::new("label", title))
        .when_some(description, |v, text| {
            v.child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.ink().foreground.muted)
                    .child(SelectableText::new("description", text)),
            )
        })
}

impl Desk {
    pub(super) fn question_details(
        &self,
        ix: usize,
        tool: &Tool<'_>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let p = cx.ink();
        let mut body = self.details(cx).gap_1();
        let node = tool.call_node?;
        let heading = |n: usize, q: &Question| {
            row()
                .items_start()
                .gap_1()
                .child(
                    grow()
                        .text_color(p.foreground.primary)
                        .child(SelectableText::new("prompt", q.question.clone())),
                )
                .child(self.button(
                    ("copy-question", n),
                    I::Copy,
                    "",
                    Do::Copy(question_text(q)),
                    cx,
                ))
        };
        let key = |n: usize| format!("question-{}-{}-{node}-{n}", self.host, self.id);
        if tool.phase != Phase::Asking {
            let input = Questions::parse(tool.raw?).ok()?;
            let answers = if tool.phase == Phase::Done {
                let mut value: Value = serde_json::from_str(tool.output?).ok()?;
                let answers: Vec<Answer> = serde_json::from_value(value["answers"].take()).ok()?;
                input.validate(&answers).ok()?;
                answers
            } else {
                vec![]
            };
            for (n, q) in input.questions.into_iter().enumerate() {
                let mut card = col().id(key(n)).gap_1().mt_1().child(heading(n, &q));
                let answer = answers.get(n);
                for (i, o) in q.options.into_iter().enumerate() {
                    let chosen = answer.is_some_and(|a| a.selected.contains(&o.label));
                    card = card.child(
                        row()
                            .id(("option", i))
                            .items_start()
                            .gap_2()
                            .text_color(if chosen {
                                p.accent.text
                            } else {
                                p.foreground.secondary
                            })
                            .child(if chosen { "✓" } else { "·" })
                            .child(option_text(o.label, o.description, cx)),
                    );
                }
                if let Some(a) = answer
                    && !a.custom.is_empty()
                {
                    card = card.child(
                        div()
                            .text_color(p.accent.text)
                            .child(SelectableText::new("answer", a.custom.clone())),
                    );
                }
                body = body.child(card);
            }
            if self.personal() {
                return Some(body);
            }
            return Some(body.child(row().child(grow()).child(self.button(
                ("ask-tree", ix),
                I::GitFork,
                "",
                Do::Tree(tree::Action::Locate(tool.through.unwrap_or(node))),
                cx,
            ))));
        }
        let editor = self.question().filter(|e| e.node == node)?;
        let n = editor.index;
        let q = &editor.input.questions[n];
        let d = &editor.drafts[n];
        let total = editor.drafts.len();
        let answered = editor.drafts.iter().filter(|d| d.ready(cx)).count();
        let act = |action| Do::Question(node, action);
        if total > 1 {
            body = body.child(
                row()
                    .gap_1()
                    .child(self.button(
                        "ask-prev",
                        I::ChevronUp,
                        "",
                        act(Action::Page((n + total - 1) % total)),
                        cx,
                    ))
                    .child(label(format!("{} / {total}", n + 1), p.foreground.primary))
                    .child(self.button(
                        "ask-next",
                        I::ChevronDown,
                        "",
                        act(Action::Page((n + 1) % total)),
                        cx,
                    ))
                    .child(grow())
                    .child(label(
                        format!("{} {answered}/{total}", tr("Answered")),
                        p.foreground.muted,
                    )),
            );
        }
        let mut card = col()
            .id(key(n))
            .gap_1()
            .child(heading(n, q).font_weight(FontWeight::MEDIUM))
            .when(q.multi_select && !q.options.is_empty(), |v| {
                v.child(label(tr("Choose one or more"), p.foreground.muted))
            });
        if !q.options.is_empty() {
            for (i, opt) in q.options.iter().map(Some).chain([None]).enumerate() {
                let selected = opt.map_or(d.custom, |o| d.selected.contains(&o.label));
                let mut mark = row()
                    .mt_1()
                    .size(px(14.))
                    .justify_center()
                    .flex_shrink_0()
                    .border_1()
                    .border_color(if selected {
                        p.interaction.selected_foreground
                    } else {
                        p.foreground.muted
                    })
                    .when(q.multi_select, |v| v.rounded_sm())
                    .when(!q.multi_select, |v| v.rounded_full());
                if selected {
                    mark = if q.multi_select {
                        mark.child(glyph(I::Check, 12.))
                    } else {
                        mark.child(dot(p.accent.text))
                    };
                }
                let title = opt.map_or_else(|| tr("Other").to_owned(), |o| o.label.clone());
                let pick = act(Action::Pick(n, opt.map(|_| i)));
                card = card.child(
                    row()
                        .id(("choice", i))
                        .cursor_pointer()
                        .on_click(cx.listener(move |desk, event: &ClickEvent, win, cx| {
                            cx.stop_propagation();
                            // A drag ending inside the option can also dispatch a click.
                            if event.standard_click() && !TextSelection::has_selection(win, cx) {
                                desk.act(pick.clone(), win, cx);
                            }
                        }))
                        .items_start()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_color(if selected {
                            p.interaction.selected_foreground
                        } else {
                            p.foreground.primary
                        })
                        .when(selected, |v| v.bg(p.interaction.selected))
                        .when(!selected, |v| v.hover(|v| v.bg(p.interaction.hover)))
                        .child(mark)
                        .child(option_text(
                            title,
                            opt.and_then(|o| o.description.clone()),
                            cx,
                        )),
                );
            }
        }
        body = body.child(card);
        if d.custom {
            body = body.child(
                Textarea::new(&d.text)
                    .bg(p.surface.input)
                    .disabled(editor.sending),
            );
        }
        let enabled = self.machines[self.host].online && !editor.sending;
        let mut controls = row()
            .mt_1()
            .gap_1()
            .child(
                self.button("ask-cancel", I::X, "Cancel turn", act(Action::Cancel), cx)
                    .when(!enabled, |v| v.text_color(p.foreground.disabled)),
            )
            .child(grow());
        if total != answered && total > 1 {
            let next = (1..=total)
                .map(|step| (n + step) % total)
                .find(|&i| !editor.drafts[i].ready(cx))
                .unwrap();
            if next != n {
                controls = controls.child(self.button(
                    "ask-forward",
                    I::ChevronRight,
                    "Next question",
                    act(Action::Page(next)),
                    cx,
                ));
            }
        }
        Some(
            body.child(
                controls.child(
                    self.primary("ask-submit", I::Check, "Submit", act(Action::Submit), cx)
                        .when(!enabled || answered != total, |v| v.opacity(0.45)),
                ),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Questions, question_text};

    #[test]
    fn copies_each_question_with_only_its_explicit_choices() {
        let input = Questions::parse(
            r#"{"questions":[
            {"question":"你怎么看？"},
            {"question":"选哪种？","multi_select":true,"options":[
                {"label":"甲","description":"第一行\n第二行"},
                {"label":"乙"},{"label":"丙","description":""}
            ]}
        ]}"#,
        )
        .unwrap();
        assert_eq!(question_text(&input.questions[0]), "你怎么看？");
        assert_eq!(
            question_text(&input.questions[1]),
            "选哪种？\n- 甲 — 第一行\n第二行\n- 乙\n- 丙"
        );
    }
}
