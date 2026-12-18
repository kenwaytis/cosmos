//! A transient navigator over the same Host snapshots and drafts as the tree.
//! Never dispatch, resume a worker or submit an answer from this surface.
use super::*;
use std::cmp::Reverse;

#[derive(Default)]
pub(crate) struct Bench {
    cursor: Option<Target>,
    scroll: UniformListScrollHandle,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Target {
    Projects,
    Engineering,
    Session(usize, String),
    Project(usize, String),
    Folder,
    Hosts,
    Agents,
    Settings,
}

impl Target {
    fn action(&self) -> Do {
        match self {
            Self::Projects => Do::Open(Menu::AllProjects),
            Self::Engineering => Do::Engineering,
            Self::Session(n, id) => Do::Select(*n, id.clone()),
            Self::Project(n, path) => Do::Create(*n, path.clone()),
            Self::Folder => Do::Pick,
            Self::Hosts => Do::Open(Menu::Settings(Page::Hosts)),
            Self::Agents => Do::Open(Menu::Agents),
            Self::Settings => Do::Open(Menu::Settings(Page::Cosmos)),
        }
    }
}

struct Item {
    session: String,
    host: usize,
    path: String,
    title: String,
    count: usize,
    state: Status,
}

impl Item {
    fn target(&self) -> Target {
        if self.count == 0 {
            Target::Project(self.host, self.path.clone())
        } else {
            Target::Session(self.host, self.session.clone())
        }
    }
}
fn include_registered<'a>(
    rows: &mut Vec<Item>,
    paths: impl Iterator<Item = (usize, &'a String, bool)>,
) {
    let mut seen: HashSet<_> = rows.iter().map(|i| (i.host, i.path.clone())).collect();
    for (host, path, online) in paths {
        if seen.insert((host, path.clone())) {
            rows.push(Item {
                host,
                session: String::new(),
                title: leaf(path),
                path: path.clone(),
                count: 0,
                state: if online {
                    Status::Idle
                } else {
                    Status::Offline
                },
            });
        }
    }
}
fn items<'a>(
    sessions: impl Iterator<Item = (usize, &'a Session, Status)>,
    projects: bool,
) -> Vec<Item> {
    let mut sessions = sessions.filter(|(_, s, _)| !s.personal).collect::<Vec<_>>();
    sessions.sort_by_key(|&(n, s, _)| (Reverse(s.updated), n, &s.id));
    if !projects {
        // Union, not a quota: a long-running job must not disappear, and a
        // busy machine must not evict a recently visited idle session either.
        let mut index = 0;
        sessions.retain(|(_, _, state)| {
            index += 1;
            index <= 4 || state.active()
        });
        sessions.sort_by_key(|(_, _, state)| (*state != Status::Waiting, !state.active()));
    }
    let mut paths = HashMap::new();
    let mut rows: Vec<Item> = Vec::new();
    for (n, s, state) in sessions {
        if projects {
            // A project opens its latest session (including a local draft), not
            // a newly created session. Paths are local to their owning Host.
            let i = *paths.entry((n, &s.path)).or_insert(rows.len());
            if let Some(row) = rows.get_mut(i) {
                row.count += 1;
                continue;
            }
        }
        rows.push(Item {
            session: s.id.clone(),
            host: n,
            path: s.path.clone(),
            title: if projects {
                leaf(&s.path)
            } else {
                session_title(&s.title)
            },
            count: 1,
            state,
        });
    }
    rows
}

impl Desk {
    pub(super) fn waiting_count(&self) -> usize {
        self.machines
            .iter()
            .filter(|m| m.online)
            .flat_map(|m| &m.data.sessions)
            .filter(|s| !s.personal && Status::resolve(s, true, None) == Status::Waiting)
            .count()
    }

    fn bench_items(&self) -> Vec<Item> {
        let mut rows = items(
            self.machines.iter().enumerate().flat_map(|(n, m)| {
                m.data
                    .sessions
                    .iter()
                    .chain(self.blank_projects(n))
                    .map(move |s| (n, s, self.status(n, s)))
            }),
            self.menu == Menu::AllProjects,
        );
        if self.menu == Menu::AllProjects {
            include_registered(
                &mut rows,
                self.machines
                    .iter()
                    .enumerate()
                    .flat_map(|(n, m)| m.data.workspaces.iter().map(move |p| (n, p, m.online))),
            );
        }
        rows
    }

    pub(super) fn workbench_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> Option<Do> {
        let projects = self.menu == Menu::AllProjects;
        match k.key.as_str() {
            "escape" => return Some(Do::Open(Menu::Closed)),
            "," if k.modifiers.platform || k.modifiers.control => {
                return Some(Target::Settings.action());
            }
            "b" if k.modifiers.platform || k.modifiers.control => {
                return Some(Do::Open(Menu::Closed));
            }
            "backspace" if projects => return Some(Do::Open(Menu::Workbench)),
            "up" | "down" | "left" | "right" | "home" | "end" | "tab" | "enter" | "space" => (),
            _ => return None,
        }
        let mut choices = Vec::new();
        if !projects {
            choices.extend([Target::Projects, Target::Engineering]);
        }
        let start = choices.len();
        choices.extend(self.bench_items().into_iter().map(|i| i.target()));
        let end = choices.len();
        choices.extend(if projects {
            [Target::Folder, Target::Hosts]
        } else {
            [Target::Agents, Target::Settings]
        });
        // Preserve identity through reordering while a worker is reporting.
        let cursor = choices
            .iter()
            .position(|c| Some(c) == self.bench.cursor.as_ref());
        let len = choices.len();
        let next = match k.key.as_str() {
            "enter" | "space" => return cursor.map(|i| choices[i].action()).or(Some(Do::Cursor)),
            "home" => 0,
            "end" => len - 1,
            "up" | "left" => (cursor.unwrap_or(0) + len - 1) % len,
            "tab" if k.modifiers.shift => (cursor.unwrap_or(0) + len - 1) % len,
            _ => cursor.map_or(0, |i| (i + 1) % len),
        };
        if (start..end).contains(&next) {
            self.bench
                .scroll
                .scroll_to_item(next - start, ScrollStrategy::Center);
        }
        self.bench.cursor = Some(choices.swap_remove(next));
        cx.notify();
        Some(Do::Cursor)
    }

    pub(super) fn workbench(&self, win: &Window, cx: &Context<Self>) -> AnyElement {
        let projects = self.menu == Menu::AllProjects;
        let rows = self.bench_items();
        let count = rows.len();
        let size = win.viewport_size();
        let width = (size.width - px(32.)).min(px(if projects { 430. } else { 374. }));
        let height = (size.height - px(if projects { 230. } else { 390. })).max(px(56.));
        let face = (!projects).then(|| self.cosmos_avatar(44., cx));
        let p = cx.ink();
        let close = self.button("bench-close", I::X, "", Do::Open(Menu::Closed), cx);
        let button = |id, icon, title, target: Target| {
            let selected = self.bench.cursor.as_ref() == Some(&target);
            let primary = target == Target::Engineering;
            let b = if primary {
                self.primary(id, icon, title, target.action(), cx)
            } else {
                self.button(id, icon, title, target.action(), cx)
            };
            b.flex_1()
                .min_w_0()
                .justify_center()
                .h(px(40.))
                .rounded_lg()
                .when(target == Target::Projects, |d| {
                    d.border_1().border_color(p.border.default)
                })
                .when(selected, |d| d.border_2().border_color(p.border.focus))
        };
        let mut card = col()
            .occlude()
            .w(width)
            .p_3()
            .gap_2()
            .rounded(px(20.))
            .shadow_lg()
            .border_1()
            .border_color(p.border.default)
            .bg(p.surface.elevated);
        if projects {
            card = card.child(
                row()
                    .px_2()
                    .h(px(42.))
                    .child(
                        grow()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("All projects")),
                    )
                    .child(close),
            );
        } else {
            let waiting = self.waiting_count();
            let status = if waiting > 0 {
                format!("{} {waiting}", tr("Pending review"))
            } else {
                tr(if self.machines[0].online {
                    "online"
                } else {
                    "Offline"
                })
                .to_owned()
            };
            card = card
                .child(
                    row()
                        .h(px(68.))
                        .px_2()
                        .gap_2()
                        .bg(p.surface.subtle)
                        .rounded_xl()
                        .children(face)
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(self.identity.name.clone()),
                                )
                                .child(
                                    label(
                                        format!("{} · {status}", tr("Personal Agent")),
                                        p.foreground.secondary,
                                    )
                                    .truncate(),
                                ),
                        )
                        .child(close),
                )
                .child(
                    row()
                        .gap_2()
                        .child(button(
                            "bench-projects",
                            I::Folder,
                            "All projects",
                            Target::Projects,
                        ))
                        .child(button(
                            "bench-engineering",
                            I::CodeXml,
                            "Engineering",
                            Target::Engineering,
                        )),
                )
                .child(label(tr("Recent sessions"), p.foreground.muted).px_2());
        }
        card = if rows.is_empty() {
            card.child(label(tr("No projects yet"), p.foreground.secondary).p_3())
        } else {
            card.child(
                uniform_list(
                    "bench-items",
                    rows.len(),
                    cx.processor(move |desk, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| desk.bench_item(&rows[i], projects, cx))
                            .collect()
                    }),
                )
                .track_scroll(&self.bench.scroll)
                .w_full()
                .h(height.min(px(56. * count as f32))),
            )
        };
        let footer = row()
            .pt_2()
            .gap_1()
            .border_t_1()
            .border_color(p.border.default);
        card = card.child(if projects {
            footer
                .child(button(
                    "bench-folder",
                    I::FolderOpen,
                    "Open folder",
                    Target::Folder,
                ))
                .child(button(
                    "bench-hosts",
                    I::Server,
                    "Connect over SSH",
                    Target::Hosts,
                ))
        } else {
            footer
                .child(button(
                    "bench-agents",
                    I::Orbit,
                    "Agent center",
                    Target::Agents,
                ))
                .child(button(
                    "bench-settings",
                    I::Settings,
                    "Global settings",
                    Target::Settings,
                ))
        });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .when(projects, |d| d.items_center().justify_center())
            .when(!projects, |d| d.pt(px(72.)).pl(px(16.)).items_start())
            .child(
                dismiss_layer("bench-dismiss", Do::Open(Menu::Closed), cx).bg(if projects {
                    p.overlay.scrim
                } else {
                    p.overlay.scrim.opacity(0.2)
                }),
            )
            .child(card)
            .into_any_element()
    }

    fn bench_item(&self, item: &Item, projects: bool, cx: &Context<Self>) -> Stateful<Div> {
        let p = cx.ink();
        let host = if item.host == 0 {
            tr("This computer")
        } else {
            &self.hosts[item.host].name
        };
        let detail = if projects {
            format!("{host} · {} {}", item.count, tr("sessions"))
        } else {
            format!("{host} / {}", leaf(&item.path))
        };
        let tip = format!("{}\n{} / {}", item.title, host, item.path);
        let state = item.state;
        let color = state.color(p);
        let target = item.target();
        let selected = Some(&target) == self.bench.cursor.as_ref();
        let id = format!("bench-{}-{}-{}", item.host, item.session, item.path);
        click(id, target.action(), cx)
            .w_full()
            .h(px(56.))
            .rounded_lg()
            .px_2()
            .gap_2()
            .when(selected, |d| d.border_1().border_color(p.border.focus))
            .hover(|d| d.bg(p.interaction.hover))
            .child(
                row()
                    .size(px(32.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded_lg()
                    .bg(p.surface.subtle)
                    .text_color(color)
                    .child(glyph(
                        if projects {
                            I::FolderOpen
                        } else {
                            state.icon()
                        },
                        16.,
                    )),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(item.title.clone()),
                    )
                    .child(label(detail, p.foreground.secondary).truncate()),
            )
            .when(
                state == Status::Offline || (!projects && state != Status::Idle),
                |d| {
                    d.child(
                        label(tr(state.title()), color)
                            .max_w(relative(0.35))
                            .truncate()
                            .px_2()
                            .rounded_full()
                            .bg(color.alpha(0.1)),
                    )
                },
            )
            .when(projects, |d| d.child(glyph(I::ChevronRight, 14.)))
            .tooltip(move |win, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(win, cx)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Do, Session, Status, Target, include_registered, items};

    fn session(id: &str, updated: i64) -> Session {
        Session {
            id: id.into(),
            path: "same".into(),
            updated,
            ..Default::default()
        }
    }

    #[test]
    fn registered_paths_merge_without_inventing_sessions() {
        let mut rows = items(
            [(0, &session("real", 1), Status::Running)].into_iter(),
            true,
        );
        let path = "same".to_string();
        include_registered(
            &mut rows,
            [(0, &path, true), (1, &path, true), (1, &path, true)].into_iter(),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].target(), Target::Session(0, "real".into()));
        assert_eq!(rows[1].count, 0);
        assert!(matches!(rows[1].target().action(),Do::Create(1,p) if p==path));
    }

    #[test]
    fn projects_are_host_scoped_and_ignore_personal_history() {
        let mut personal = session("chat", 99);
        personal.personal = true;
        let rows = items(
            [
                (0, &personal, Status::Running),
                (0, &session("earlier", 2), Status::Waiting),
                (0, &session("latest", 3), Status::Idle),
                (1, &session("latest", 1), Status::Offline),
            ]
            .into_iter(),
            true,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].host, rows[0].session.as_str(), rows[0].count),
            (0, "latest", 2)
        );
        assert_eq!(
            (rows[1].host, rows[1].count, rows[1].state),
            (1, 1, Status::Offline)
        );
    }

    #[test]
    fn all_live_targets_survive_the_recent_cutoff_and_only_select() {
        let sessions: Vec<_> = (0..500).map(|i| session(&i.to_string(), i)).collect();
        let rows = items(
            sessions.iter().map(|s| {
                (
                    1,
                    s,
                    match s.updated {
                        0 => Status::Waiting,
                        1..=30 => Status::Running,
                        _ => Status::Idle,
                    },
                )
            }),
            false,
        );
        assert_eq!(rows.len(), 35);
        assert_eq!(rows[31].session, "499");
        assert_eq!(rows[0].session, "0");
        for row in rows {
            let action = Target::Session(row.host, row.session.clone()).action();
            assert!(matches!(action, Do::Select(1, id) if id == row.session));
        }
        let rows = items(sessions.iter().map(|s| (0, s, Status::Idle)), false);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].session, "499");
        assert!(items(std::iter::empty(), true).is_empty());
    }
}
