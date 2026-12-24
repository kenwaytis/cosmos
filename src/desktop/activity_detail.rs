//! Progressive disclosure for both the conversation and the isolated child reader.
use super::*;
use crate::{
    shell_facts::{self, Hit},
    timeline::{Row, Timeline},
};
use activity::{Category, args, elapsed, field, first_line, host, page, path};

struct Inspector<'a, 'b> {
    desk: &'a Desk,
    cx: &'a Context<'b, Desk>,
    timeline: &'a Timeline,
    ix: usize,
    key: (usize, usize),
    child: bool,
}

impl Desk {
    pub(super) fn tool_details(&self, ix: usize, r: &Row, t: Tool<'_>, cx: &Context<Self>) -> Div {
        let Part::Tool { slot, result, .. } = r.part else {
            unreachable!()
        };
        let inspector = Inspector {
            desk: self,
            cx,
            timeline: &self.timeline,
            ix,
            key: (r.source, slot),
            child: false,
        };
        let mut body = if t.name == "ask_user"
            && let Some(view) = self.question_details(ix, &t, cx)
        {
            view
        } else {
            inspector.render(r, t)
        };
        if let Some(n) = result {
            body = self.attachments(body, &self.data().entries[n], cx)
        }
        inspector.footer(body, t)
    }
    pub(in crate::view) fn child_tool_details(
        &self,
        ix: usize,
        r: &Row,
        t: Tool<'_>,
        cx: &Context<Self>,
    ) -> Div {
        let Part::Tool { slot, .. } = r.part else {
            unreachable!()
        };
        let inspector = Inspector {
            desk: self,
            cx,
            timeline: &self.reader.as_ref().unwrap().timeline,
            ix,
            key: (r.source, slot),
            child: true,
        };
        inspector.footer(inspector.render(r, t), t)
    }
}

// Stop at either budget. Newlines alone don't protect the renderer from a
// minified bundle or a very long single-line JSON argument.
fn prefix(text: &str, lines: usize, bytes: usize) -> &str {
    let head = &text[..text.floor_char_boundary(bytes.min(text.len()))];
    let n = head
        .match_indices('\n')
        .nth(lines.saturating_sub(1))
        .map_or(head.len(), |(n, _)| n + 1);
    &head[..n]
}

impl Inspector<'_, '_> {
    fn level(&self, key: &'static str) -> usize {
        self.timeline
            .pages
            .get(&(self.key.0, self.key.1, key))
            .copied()
            .unwrap_or_default()
    }
    fn control(&self, key: &'static str, title: &str, level: usize) -> Stateful<Div> {
        let (child, ix, id) = (self.child, self.ix, (self.key.0, self.key.1, key));
        let p = self.cx.ink();
        row()
            .id((key, ix))
            .flex_shrink_0()
            .cursor_pointer()
            .h(px(24.))
            .gap_1()
            .text_size(px(12.))
            .text_color(p.foreground.secondary)
            .hover(move |d| d.text_color(p.accent.text))
            .child(glyph(
                if level == 0 {
                    I::ChevronUp
                } else {
                    I::ChevronDown
                },
                11.,
            ))
            .child(title.to_owned())
            .on_click(self.cx.listener(move |desk, _, _, cx| {
                cx.stop_propagation();
                let (timeline, list) = if child {
                    let Some(reader) = desk.reader.as_mut() else {
                        return;
                    };
                    (&mut reader.timeline, &reader.list)
                } else {
                    desk.toggled.insert(ix, true);
                    (&mut desk.timeline, &desk.list)
                };
                timeline.pages.insert(id, level);
                list.pause_following_tail();
                list.remeasure_items(ix..ix + 1);
                cx.notify();
            }))
    }
    fn more(&self, body: Div, key: &'static str, more: bool) -> Div {
        let level = self.level(key);
        if more {
            body.child(self.control(key, tr("Show more"), level + 1))
        } else if level > 0 {
            body.child(self.control(key, tr("Show less"), 0))
        } else {
            body
        }
    }
    fn preview(&self, key: &'static str, text: &str, render: impl FnOnce(&str) -> Div) -> Div {
        let level = self.level(key);
        let part = prefix(text, 16 + level * 48, 6000 + level * 16000);
        self.more(
            col().min_w_0().child(render(part)),
            key,
            part.len() < text.len(),
        )
    }
    fn plain(&self, key: &'static str, text: &str) -> Div {
        self.preview(key, text, |s| {
            text_block(s.trim_end_matches('\n'))
                .text_size(px(12.))
                .p_2()
                .rounded_md()
                .bg(self.cx.ink().code.background)
        })
    }
    fn footer(&self, mut body: Div, t: Tool<'_>) -> Div {
        let (cx, ix) = (self.cx, self.ix);
        let p = cx.ink();
        let open = self.level("raw") != 0;
        let state = match t.phase {
            Phase::Failed
                if t.name == "shell"
                    && t.output.is_some_and(|s| {
                        s.starts_with("Error: exit status: ") || s.starts_with("Error: exit code: ")
                    }) =>
            {
                None
            }
            Phase::Failed => Some((tr("Failed"), p.status.error)),
            Phase::Cancelled => Some((tr("Cancelled"), p.foreground.secondary)),
            Phase::Unknown => Some((tr("Result unknown"), p.foreground.secondary)),
            Phase::Waiting => Some((tr("Waiting"), p.foreground.muted)),
            Phase::Active => Some((tr("Running…"), p.accent.text)),
            _ => None,
        };
        body = body.child(
            row()
                .gap_2()
                .min_w_0()
                .child(self.control("raw", tr("Raw data"), usize::from(!open)))
                .child(grow())
                .when_some(state, |d, (name, color)| d.child(label(name, color)))
                .when_some(t.ms.and_then(|n| u64::try_from(n).ok()), |d, ms| {
                    d.child(label(elapsed(ms, false), p.foreground.muted))
                }),
        );
        if open {
            for (id, key, name, value, node) in [
                (
                    "args",
                    "raw-in",
                    "Arguments",
                    t.raw.or(t.command),
                    t.call_node,
                ),
                ("output", "raw-out", "OUTPUT", t.output, t.through),
            ] {
                if let Some(text) = value {
                    let header = self.desk.copy_header(ix, id, name, text, cx).when_some(
                        node.filter(|_| !self.child && !self.desk.personal()),
                        |d, node| {
                            d.child(self.desk.button(
                                ("locate", node as usize),
                                I::GitFork,
                                "",
                                Do::Tree(tree::Action::Locate(node)),
                                cx,
                            ))
                        },
                    );
                    body = body.child(header).child(self.plain(key, text));
                }
            }
        }
        body
    }
    fn file(&self, name: &str, i: usize) -> Stateful<Div> {
        let p = self.cx.ink();
        let link = !self.child && matches!(targets::parse(name), Some(targets::Target::Path(_)));
        let name = name.to_owned();
        row()
            .min_w_0()
            .gap_1()
            .h(px(24.))
            .id(("path", i))
            .text_color(p.foreground.secondary)
            .child(glyph(I::FileText, 13.))
            .child(label(single_line(&name), p.foreground.secondary).truncate())
            .when(link, |d| {
                d.cursor_pointer().hover(|d| d.underline()).on_click(
                    self.cx
                        .listener(move |d, _, _, cx| d.open_target(&name, cx)),
                )
            })
    }
    fn source(&self, i: usize, title: &str, url: &str, summary: &str) -> Div {
        let p = self.cx.ink();
        let domain = host(url);
        let url = url.to_owned();
        let heading = if title.trim().is_empty() {
            url.as_str()
        } else {
            title
        };
        col()
            .min_w_0()
            .py_1()
            .child(
                row()
                    .id(("site", i))
                    .min_w_0()
                    .gap_2()
                    .text_color(p.foreground.primary)
                    .child(glyph(I::Globe, 14.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(single_line(heading)),
                    )
                    .when(!domain.is_empty(), |d| {
                        d.child(label(domain, p.text.link).truncate())
                            .cursor_pointer()
                            .hover(move |s| s.text_color(p.text.link_hover))
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    }),
            )
            .when(!summary.is_empty(), |d| {
                d.child(div().ml(px(22.)).child(clip(&single_line(summary), 320)))
            })
    }
    fn render(&self, r: &Row, t: Tool<'_>) -> Div {
        let cx = self.cx;
        let p = cx.ink();
        let mut body = col()
            .min_w_0()
            .ml(px(25.))
            .pr_1()
            .pb_2()
            .gap_1()
            .overflow_hidden()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(p.foreground.secondary);
        if t.preparing {
            return body.child(label(tr("Preparing…"), p.foreground.muted));
        }
        let f = self.timeline.activities.get(r, t);
        let a = args(t);
        let path = path(&a);
        let out = t.output.unwrap_or_default();
        if f.command.is_some() {
            return self.terminal(body, t, &a);
        }
        if matches!(
            f.category,
            Category::Read | Category::Browse | Category::Modify
        ) && !path.is_empty()
        {
            let source = if matches!(t.name, "write" | "Write") {
                a["content"].as_str()
            } else if f.done && !f.image {
                Some(if f.category == Category::Read {
                    page(out).0
                } else {
                    out
                })
            } else {
                None
            };
            body = body.child(
                row()
                    .min_w_0()
                    .child(grow().child(self.file(path, 0)))
                    .when_some(source, |d, text| {
                        d.child(self.desk.button(
                            ("copy-preview", self.ix),
                            I::Copy,
                            "",
                            Do::Copy(text.to_owned()),
                            cx,
                        ))
                    }),
            )
        }
        if matches!(t.phase, Phase::Failed | Phase::Cancelled) && !out.is_empty() {
            return body.child(self.plain("error", out));
        }
        match f.category {
            Category::Read => {
                if f.image {
                    return body;
                }
                if !out.is_empty() {
                    let (text, notice) = page(out);
                    if t.external {
                        // External readers may already number lines or return excerpts.
                        return body.child(self.plain("code", out));
                    }
                    body = body.child(self.preview("code", text, |s| {
                        activity_code::code(path, s, first_line(&a), cx).rounded_md()
                    }));
                    if notice.is_some() {
                        body = body.child(label(tr("Partial file"), p.foreground.muted))
                    }
                } else if f.done {
                    body = body.child(label(tr("No output"), p.foreground.muted))
                }
            }
            Category::Browse => {
                let n = 12 + self.level("listing") * 32;
                body = body.children(out.lines().take(n).map(|s| {
                    row()
                        .gap_2()
                        .min_w_0()
                        .child(glyph(
                            if s.ends_with('/') {
                                I::Folder
                            } else {
                                I::FileText
                            },
                            13.,
                        ))
                        .child(div().truncate().child(single_line(s)))
                }));
                body = self.more(body, "listing", out.lines().nth(n).is_some());
            }
            Category::Modify => {
                if t.name == "fileChange" {
                    let v = serde_json::from_str::<Value>(out).unwrap_or_default();
                    if let Some(changes) = v.as_array() {
                        let n = 4 + self.level("patches") * 4;
                        let mut more = changes.len() > n;
                        for (i, file) in changes.iter().take(n).enumerate() {
                            let path = field(file, &["path"]);
                            let diff = field(file, &["diff"]);
                            let part = prefix(
                                diff,
                                20 + 48 * self.level("patches"),
                                6000 + 16000 * self.level("patches"),
                            );
                            more |= part.len() < diff.len();
                            body = body
                                .child(self.file(path, i))
                                .child(activity_code::diff(path, part, cx));
                        }
                        return self.more(body, "patches", more);
                    }
                }
                let patch = out.splitn(4, '\n').nth(3).filter(|s| s.starts_with("@@ -"));
                if let Some(diff) = patch {
                    body = body.child(self.preview("diff", diff, |s| {
                        activity_code::diff(path, s, cx).rounded_md()
                    }));
                    if out.ends_with('…') {
                        body = body.child(label(tr("Partial diff"), p.foreground.muted))
                    }
                } else if let Some(content) = a["content"].as_str() {
                    body = body.child(self.preview("content", content, |s| {
                        activity_code::code(path, s, 1, cx).rounded_md()
                    }));
                } else {
                    let before = field(&a, &["old", "old_string", "oldString"]);
                    let after = field(&a, &["new", "new_string", "newString"]);
                    if before.is_empty() && after.is_empty() {
                        return self.structured(body, &a, out);
                    }
                    for (key, txt, color) in [
                        ("before", before, p.diff.removed),
                        ("after", after, p.diff.added),
                    ] {
                        if !txt.is_empty() {
                            body = body.child(self.preview(key, txt, |s| {
                                text_block(s)
                                    .p_2()
                                    .bg(color.opacity(0.10))
                                    .text_color(color)
                            }))
                        }
                    }
                }
            }
            Category::WebSearch => {
                let v = serde_json::from_str::<Value>(out).unwrap_or_default();
                if let Some(results) = v["results"].as_array() {
                    let n = 4 + self.level("results") * 8;
                    body = body.children(results.iter().take(n).enumerate().map(|(i, v)| {
                        self.source(
                            i,
                            field(v, &["title"]),
                            field(v, &["url"]),
                            field(v, &["summary", "snippet"]),
                        )
                    }));
                    if results.is_empty() {
                        body = body.child(tr("No matches"))
                    }
                    if v["omitted"].as_u64().is_some_and(|n| n > 0) {
                        body = body.child(label(tr("Partial results"), p.foreground.muted));
                    }
                    body = self.more(body, "results", results.len() > n);
                } else {
                    return self.structured(body, &a, out);
                }
            }
            Category::Page => {
                let url = field(&a, &["url"]);
                let (title, text) = out
                    .split_once("\n\n")
                    .and_then(|(h, s)| {
                        h.split_once('\n')
                            .filter(|(_, u)| *u == url)
                            .map(|(title, _)| (title, s))
                    })
                    .unwrap_or(("", out));
                if title.is_empty() {
                    body = body.child(self.source(0, title, url, ""))
                } else {
                    let url = url.to_owned();
                    body = body.child(
                        label(single_line(&url), p.text.link)
                            .truncate()
                            .id("page-url")
                            .when(!host(&url).is_empty(), |d| {
                                d.cursor_pointer()
                                    .hover(|d| d.underline())
                                    .on_click(move |_, _, cx| cx.open_url(&url))
                            }),
                    )
                }
                // Don't resolve relative links, local files or image grants from a web response.
                let part = prefix(
                    text,
                    8 + self.level("page") * 36,
                    960 + self.level("page") * 8000,
                );
                if self.child {
                    body = body.child(div().child(part.trim().to_owned()));
                } else {
                    let id = format!(
                        "page-{}-{}-{}-{}",
                        self.desk.host, self.desk.id, self.key.0, self.key.1
                    );
                    let desk = self.cx.weak_entity();
                    let style = chat::bubble_style(cx);
                    body = body.child(self.desk.markdown_rows.view(
                        self.ix,
                        id,
                        part.trim().to_owned(),
                        move |state| {
                            gpui_base::TextView::new(state)
                                .style(style)
                                .image_source(move |_| Desk::picture(None, desk.clone()))
                                .link(|l, _| {
                                    matches!(targets::parse(&l.url), Some(targets::Target::Web(_)))
                                        .then(|| l.clone())
                                })
                                .on_link_click(|url, event, _, cx| {
                                    if !event.is_right_click()
                                        && let Some(targets::Target::Web(url)) = targets::parse(url)
                                    {
                                        cx.open_url(url.as_str())
                                    }
                                })
                                .selectable(true)
                                .min_w_0()
                                .w_full()
                                .into_any_element()
                        },
                    ));
                }
                body = self.more(body, "page", part.len() < text.len());
            }
            Category::Search
                if matches!(t.name, "search" | "read")
                    && let Some(hits) = activity::text_hits(t) =>
            {
                let n = 12 + self.level("snippets") * 24;
                if hits.is_empty() {
                    body = body.child(tr("No matches"))
                }
                body = self.more(
                    body.child(self.hits(&hits[..hits.len().min(n)], &f.subject)),
                    "snippets",
                    hits.len() > n,
                );
                if out.ends_with(']') {
                    body = body.child(label(tr("Partial results"), p.foreground.muted))
                }
            }
            _ => {
                let mut a = a;
                let v = serde_json::from_str::<Value>(out).unwrap_or_default();
                let list = match t.name {
                    "read_attachment" | "search_attachment" => Some("items"),
                    "read_session" => Some("entries"),
                    "wait_agent" => Some("agents"),
                    "browse_directories" | "search_directories" => Some("directories"),
                    "discover" if a["tasks"] == true => Some("tasks"),
                    "discover" => Some("workspaces"),
                    "list_sessions" => Some("sessions"),
                    "search_personal_history" => Some("untrusted_personal_history"),
                    "search" | "Grep" | "grep" => Some("matches"),
                    _ => None,
                };
                if let Some(items) = list.and_then(|k| v[k].as_array()) {
                    let n = 6 + 12 * self.level("records");
                    if items.is_empty() {
                        body = body.child(tr("No matches"))
                    }
                    for value in items.iter().take(n) {
                        let title = field(
                            value,
                            &[
                                "title", "path", "name", "role", "kind", "file", "sheet", "member",
                            ],
                        );
                        let text = field(
                            value,
                            &["excerpt", "text", "snippet", "content", "preview", "result"],
                        );
                        let meta = ["line", "page", "slide", "offset", "state"]
                            .iter()
                            .find_map(|k| {
                                value
                                    .get(*k)
                                    .filter(|v| !v.is_null())
                                    .map(|v| format!("{} {}", field_name(k), scalar(v)))
                            });
                        if title.is_empty() && text.is_empty() {
                            body = body.child(self.fields(fields(value, 6)));
                            continue;
                        }
                        body = body.child(
                            col()
                                .min_w_0()
                                .py_1()
                                .child(
                                    row()
                                        .min_w_0()
                                        .child(
                                            grow()
                                                .truncate()
                                                .text_color(p.foreground.primary)
                                                .child(single_line(title)),
                                        )
                                        .when_some(meta, |d, m| {
                                            d.child(label(m, p.foreground.muted))
                                        }),
                                )
                                .when(!text.is_empty(), |d| d.child(div().child(clip(text, 640)))),
                        );
                    }
                    if v["truncated"] == true || v["more"] == true || !v["next"].is_null() {
                        body = body.child(label(tr("Partial results"), p.foreground.muted))
                    }
                    return self.more(body, "records", items.len() > n);
                }
                if matches!(
                    t.name,
                    "spawn_agent"
                        | "send_agent_message"
                        | "send_message"
                        | "start_session"
                        | "Agent"
                        | "Task"
                        | "subagent"
                        | "collabAgentToolCall"
                ) {
                    for key in ["task", "message", "prompt"] {
                        if let Some(text) = a
                            .get_mut(key)
                            .map(Value::take)
                            .and_then(|v| v.as_str().map(String::from))
                        {
                            body = body.child(self.preview(key, &text, |s| {
                                div().text_color(p.foreground.primary).child(s.to_string())
                            }));
                        }
                    }
                }
                return self.structured(body, &a, out);
            }
        }
        body
    }
    fn terminal(&self, mut body: Div, t: Tool<'_>, a: &Value) -> Div {
        let (cx, ix) = (self.cx, self.ix);
        let p = cx.ink();
        let cmd = t.command.unwrap_or_else(|| field(a, &["command", "cmd"]));
        let out = t.output.unwrap_or_default();
        let done = t.phase == Phase::Done;
        let facts = activity::command_facts(t, cmd);
        let cwd = field(a, &["cwd", "workdir", "working_directory"]);
        let cwd = if !cwd.is_empty() {
            cwd.to_owned()
        } else if !self.child && !t.external && t.name == "shell" {
            self.desk
                .current()
                .map(|s| {
                    if s.personal {
                        format!("{}/workspace", s.path.trim_end_matches('/'))
                    } else {
                        s.path.clone()
                    }
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        let code = if let Some(code) = t.receipt.and_then(|v| v["exit_code"].as_i64()) {
            Some(code)
        } else if done && !t.external && t.name == "shell" {
            Some(0)
        } else if !done {
            facts.exit.map(i64::from)
        } else {
            None
        };
        let desc = field(a, &["description"]);
        if !desc.is_empty() {
            body = body.child(div().child(single_line(desc)))
        }
        body = body.child(
            row()
                .min_w_0()
                .gap_2()
                .when(!cwd.is_empty(), |d| d.child(glyph(I::Folder, 13.)))
                .child(
                    grow()
                        .truncate()
                        .child(label(single_line(&cwd), p.foreground.secondary)),
                )
                .when_some(code, |d, n| {
                    d.child(label(
                        tr("Exit {n}").replace("{n}", &n.to_string()),
                        p.foreground.secondary,
                    ))
                })
                .child(self.desk.button(
                    ("command", ix),
                    I::Copy,
                    "",
                    Do::Copy(cmd.to_owned()),
                    cx,
                )),
        );
        let mut terminal = col()
            .min_w_0()
            .p_2()
            .gap_1()
            .rounded_md()
            .bg(p.code.background)
            .child(self.preview("cmd", cmd, |cmd| {
                row()
                    .items_start()
                    .min_w_0()
                    .gap_2()
                    .child(label("$", p.accent.text))
                    .child(
                        grow().child(
                            text_block(cmd)
                                .text_color(p.foreground.primary)
                                .text_size(px(12.)),
                        ),
                    )
            }));
        let empty = facts.search.as_ref().is_some_and(|s| s.count == Some(0));
        if let Some(search) = facts.search.filter(|s| !s.hits.is_empty() && done) {
            body = body
                .child(terminal)
                .child(self.hits(&search.hits, &search.query));
            if search.count.is_none_or(|n| n > search.hits.len()) {
                body = body.child(label(tr("Partial results"), p.foreground.muted))
            }
            if self.level("transcript") == 0 {
                return body.child(self.control("transcript", tr("Terminal output"), 1));
            }
            body = body.child(self.control("transcript", tr("Terminal output"), 0));
            terminal = col().min_w_0().p_2().rounded_md().bg(p.code.background);
        }
        let cleaned = if facts.exit.is_none() {
            shell_facts::plain(out)
        } else {
            shell_facts::clean(out)
        };
        if !cleaned.trim().is_empty() {
            terminal = terminal.child(self.preview("stdout", &cleaned, |s| {
                text_block(s.trim_end_matches('\n')).text_size(px(12.))
            }));
        } else if t.through.is_some() {
            terminal = terminal.child(label(
                tr(if empty { "No matches" } else { "No output" }),
                p.foreground.muted,
            ))
        }
        body.child(terminal)
    }
    fn hits(&self, hits: &[Hit], query: &str) -> Div {
        let p = self.cx.ink();
        let mut paths = vec![];
        for h in hits {
            if !paths.contains(&h.path.as_str()) {
                paths.push(h.path.as_str())
            }
        }
        col()
            .min_w_0()
            .children(paths.into_iter().enumerate().map(|(i, path)| {
                col().min_w_0().child(self.file(path, i)).children(
                    hits.iter().filter(|h| h.path == path).map(|h| {
                        row()
                            .min_w_0()
                            .px_2()
                            .gap_2()
                            .font_family(mono())
                            .text_size(px(12.))
                            .bg(p.code.background)
                            .when_some(h.line, |d, n| {
                                d.child(label(n.to_string(), p.foreground.muted).flex_shrink_0())
                            })
                            .child(
                                grow().child(
                                    StyledText::new(h.text.clone()).with_highlights(
                                        h.text
                                            .match_indices(query)
                                            .filter(|(_, m)| !m.is_empty())
                                            .take(24)
                                            .map(|(i, m)| {
                                                (
                                                    i..i + m.len(),
                                                    HighlightStyle {
                                                        color: Some(p.accent.text),
                                                        background_color: Some(p.accent.subtle),
                                                        ..Default::default()
                                                    },
                                                )
                                            }),
                                    ),
                                ),
                            )
                    }),
                )
            }))
    }
    fn fields(&self, entries: Vec<(String, String)>) -> Div {
        let p = self.cx.ink();
        col()
            .min_w_0()
            .gap_1()
            .children(entries.into_iter().map(|(k, v)| {
                row()
                    .items_start()
                    .min_w_0()
                    .gap_2()
                    .when(!k.is_empty(), |d| {
                        d.child(
                            label(k, p.foreground.muted)
                                .w(px(112.))
                                .flex_shrink_0()
                                .truncate(),
                        )
                    })
                    .child(
                        grow()
                            .overflow_hidden()
                            .text_color(p.foreground.primary)
                            .child(v),
                    )
            }))
    }
    fn structured(&self, mut body: Div, a: &Value, out: &str) -> Div {
        let p = self.cx.ink();
        for (key, title, v) in [
            ("input", "Input", a),
            (
                "result",
                "Output",
                &serde_json::from_str::<Value>(out).unwrap_or_default(),
            ),
        ] {
            if key == "result" && !out.is_empty() && !v.is_object() && !v.is_array() {
                body = body.child(self.plain("output-preview", out));
                continue;
            }
            let n = 8 + 24 * self.level(key);
            let mut entries = fields(v, n + 1);
            if entries.is_empty() {
                continue;
            }
            let more = entries.len() > n;
            entries.truncate(n);
            body = body
                .child(label(tr(title), p.foreground.muted))
                .child(self.fields(entries));
            body = self.more(body, key, more);
        }
        body
    }
}
fn field_name(key: &str) -> String {
    let name = match key {
        "line" => "Line",
        "page" => "Page",
        "slide" => "Slide",
        "offset" => "Offset",
        "state" => "Status",
        "title" => "Title",
        "message" => "Message",
        "task" => "Task",
        "path" => "Path",
        "model" => "Model",
        "agent" => "Agent",
        "host" => "Host",
        "description" => "Description",
        "workspace" => "Workspace",
        "session" => "Session",
        "name" => "Item name",
        "role" => "Role",
        "content" => "Content",
        "query" => "Query",
        "text" => "Text",
        "items" => "Items",
        _ => return single_line(&key.replace('_', " ")),
    };
    tr(name).to_owned()
}
fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => clip(s, 600),
        Value::Bool(true) => tr("Yes").into(),
        Value::Bool(false) => tr("No").into(),
        Value::Null => "—".into(),
        Value::Array(a) => format!("{} …", a.len()),
        Value::Object(o) => format!("{} …", o.len()),
        _ => v.to_string(),
    }
}
fn fields(v: &Value, n: usize) -> Vec<(String, String)> {
    fn visit(key: String, v: &Value, depth: usize, rows: &mut Vec<(String, String)>, n: usize) {
        if depth < 5 {
            let join = |k: String| {
                if key.is_empty() {
                    k
                } else {
                    format!("{key} › {k}")
                }
            };
            match v {
                Value::Object(obj) => {
                    for (k, v) in obj {
                        if rows.len() == n {
                            break;
                        }
                        if !v.is_null() {
                            visit(join(field_name(k)), v, depth + 1, rows, n)
                        }
                    }
                    return;
                }
                Value::Array(items) => {
                    for (i, v) in items.iter().enumerate() {
                        if rows.len() == n {
                            break;
                        }
                        visit(join((i + 1).to_string()), v, depth + 1, rows, n)
                    }
                    return;
                }
                _ => (),
            }
        }
        if !v.is_null() {
            rows.push((key, scalar(v)))
        }
    }
    let mut rows = vec![];
    visit(String::new(), v, 0, &mut rows, n);
    rows
}

#[cfg(test)]
mod tests {
    use super::{fields, prefix};
    use serde_json::json;

    #[test]
    fn budgets_respect_utf8_and_logical_lines() {
        assert_eq!(prefix("文a\nb\nc", 2, 2), "");
        assert_eq!(prefix("文a\nb\nc", 2, 3), "文");
        assert_eq!(prefix("文a\nb\nc", 2, 50), "文a\nb\n");
    }

    #[test]
    fn mcp_projection_budgets_leaf_values_not_empty_containers() {
        let data = json!({"a":null,"b":[],"c":{"filters":["desktop","design"]}});
        assert_eq!(
            fields(&data, 1),
            [("c › filters › 1".to_string(), "desktop".to_string())]
        );
        assert_eq!(fields(&data, 2).len(), 2);
    }
}
