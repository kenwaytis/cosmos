use super::*;
impl Desk {
    pub(super) fn composer(&self, s: &Session, compact: bool, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let busy = s.state == "running";
        let mut area = conversation::column().pt_2().gap_2();
        if s.archived {
            return row()
                .justify_center()
                .p_4()
                .child(self.primary(
                    "restore",
                    I::Archive,
                    "Restore session",
                    Do::Change("archived".into(), "false".into()),
                    cx,
                ))
                .into_any_element();
        }
        let mut queued = col()
            .id("pending-queue")
            .max_h(px(112.))
            .overflow_y_scroll()
            .gap_1();
        if !busy && !self.data().queue.is_empty() {
            queued = queued.child(self.button(
                "resume",
                I::Play,
                "Resume paused queue",
                Do::Call(Request::Resume { id: s.id.clone() }),
                cx,
            ));
        }
        for q in &self.data().queue {
            queued = queued.child(
                row()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .bg(rgb(p.sidebar))
                    .rounded_md()
                    .child(label(tr(&q.mode).to_owned(), p.accent))
                    .child(
                        grow()
                            .truncate()
                            .text_size(px(13.))
                            .child(timeline::single_line(&q.text)),
                    )
                    .child(self.button(
                        format!("remove-{}", q.id),
                        I::X,
                        "",
                        Do::Call(Request::Dequeue {
                            id: s.id.clone(),
                            key: q.id,
                        }),
                        cx,
                    )),
            );
        }
        if !self.data().queue.is_empty() {
            area = area.child(queued);
        }
        let meta = self.data().catalog.metadata.get(&s.model);
        let count = self
            .images
            .get(&(self.host, self.id.clone()))
            .map_or(0, Vec::len);
        if count > 0 {
            area = area.child(
                row()
                    .gap_2()
                    .child(label(format!("{} × {count}", tr("Image")), p.accent))
                    .child(self.button("clear-images", I::X, "Remove", Do::ClearImages, cx)),
            );
        }
        let input = col()
            .w_full()
            .rounded_xl()
            .border_1()
            .border_color(rgb(if busy { p.green } else { p.line }))
            .bg(rgb(p.card))
            .shadow_sm()
            .p_2()
            .gap_2()
            .child(
                Textarea::new(&self.editor)
                    .appearance(false)
                    .bordered(false),
            )
            .child(
                row()
                    .gap_1()
                    .min_w_0()
                    .child(
                        self.button(
                            "model",
                            I::Boxes,
                            &timeline::single_line(meta.map_or(&s.model, |c| &c.display)),
                            Do::Open(Menu::Model),
                            cx,
                        )
                        .flex_shrink(1.)
                        .min_w(px(32.))
                        .max_w(relative(0.32))
                        .overflow_hidden(),
                    )
                    .when(
                        meta.is_some_and(|c| !c.levels.is_empty() || c.priority),
                        |d| {
                            d.child(self.button(
                                "effort",
                                I::SlidersHorizontal,
                                if compact {
                                    ""
                                } else if s.effort.is_empty() {
                                    "Reasoning"
                                } else {
                                    &s.effort
                                },
                                Do::Open(Menu::Effort),
                                cx,
                            ))
                        },
                    )
                    .child(self.button("attach", I::Plus, "", Do::Attach, cx))
                    .child(self.button("action", I::Command, "", Do::Open(Menu::Actions), cx))
                    .child(grow())
                    .when(busy, |d| {
                        d.child(
                            self.button(
                                "stop",
                                I::Square,
                                if compact { "" } else { "Stop" },
                                Do::Call(Request::Stop { id: s.id.clone() }),
                                cx,
                            )
                            .text_color(rgb(p.red)),
                        )
                        .child(self.button(
                            "steer",
                            I::Zap,
                            if compact { "" } else { "Steer" },
                            Do::Send(true),
                            cx,
                        ))
                    })
                    .child(self.primary(
                        "send",
                        I::ArrowUp,
                        if busy { "Queue" } else { "Send" },
                        Do::Send(false),
                        cx,
                    )),
            );
        area = area.child(input).child(
            row()
                .pb_3()
                .px_1()
                .gap_2()
                .child(dot(p.status(&s.state)))
                .child(label(tr(&s.state).to_owned(), p.dim))
                .child(label(format!("·  {} {}", s.tokens, tr("tokens")), p.soft))
                .when(s.usage.is_object(), |d| {
                    d.child(
                        label(
                            format!(
                                "{} {}{} · {} {}",
                                tr("Context"),
                                s.usage["total"],
                                meta.and_then(|c| c.context)
                                    .map_or(String::new(), |n| format!("/{n}")),
                                tr("Cached"),
                                s.usage["cached"]
                                    .as_u64()
                                    .map_or("—".into(), |n| n.to_string())
                            ),
                            p.dim,
                        )
                        .truncate(),
                    )
                })
                .child(grow())
                .child(
                    label(
                        if s.usage.is_object() {
                            ""
                        } else if busy {
                            tr("Ctrl + Enter to steer")
                        } else {
                            tr("Shift + Enter for a new line")
                        },
                        p.soft,
                    )
                    .min_w_0()
                    .truncate(),
                ),
        );
        row()
            .w_full()
            .min_w_0()
            .justify_center()
            .flex_shrink_0()
            .child(area)
            .into_any_element()
    }
    fn popup(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.ink();
        let title = match &self.menu {
            Menu::New => "New session",
            Menu::Dispatch => "Run across projects",
            Menu::Rename => "Rename session",
            Menu::Find => "Find a session",
            Menu::Actions => "Session actions",
            Menu::Settings => "Workspace settings",
            Menu::EditConfig => "Local configuration · TOML",
            Menu::Model => "Choose a model",
            Menu::Effort => "Reasoning",
            Menu::Providers => "Providers & models",
            Menu::DefaultModel => "Default model",
            Menu::Panel(name) => name.as_str(),
            Menu::Closed => "",
        };
        let mut content = col()
            .id("menu-scroll")
            .overflow_y_scroll()
            .min_h_0()
            .gap_2()
            .p_4();
        let mut choices = Vec::new();
        match self.menu {
            Menu::New | Menu::Rename | Menu::Find => {
                let value = self.field.read(cx).value().to_string();
                if self.menu == Menu::New {
                    content = content.child(label(tr("HOST"), p.soft));
                    let mut hosts = row().gap_2().flex_wrap();
                    for (n, h) in self.hosts.iter().enumerate() {
                        hosts = hosts.child(
                            self.button(
                                ("host", n),
                                if n == 0 { I::Monitor } else { I::Server },
                                if n == 0 { tr("This computer") } else { &h.name },
                                Do::HostNew(n),
                                cx,
                            )
                            .when(n == self.host, |d| {
                                d.bg(rgb(p.selected)).text_color(rgb(p.accent))
                            }),
                        );
                    }
                    content = content
                        .child(hosts)
                        .child(label(tr("PROJECT DIRECTORY"), p.soft).mt_3());
                }
                content = content.child(Input::new(&self.field));
                if self.menu == Menu::Find {
                    content = content.child(label(
                        tr("Filter titles and paths, or press Enter to search messages on this host."),
                        p.dim,
                    ));
                    for (id, e) in &self.hits {
                        choices.push((
                            I::Search,
                            e.text.replace('\n', " "),
                            Do::Jump(id.clone(), e.seq),
                        ));
                    }
                    for (n, m) in self.machines.iter().enumerate() {
                        for s in m
                            .data
                            .sessions
                            .iter()
                            .filter(|s| {
                                format!("{} {}", s.path, s.title)
                                    .to_lowercase()
                                    .contains(&value.to_lowercase())
                            })
                            .take(30)
                        {
                            choices.push((
                                I::MessageSquare,
                                format!("{}   /   {}", leaf(&s.path), session_title(&s.title)),
                                Do::Select(n, s.id.clone()),
                            ));
                        }
                    }
                } else {
                    content = content.child(
                        row()
                            .mt_3()
                            .when(self.menu == Menu::New && self.host == 0, |d| {
                                d.child(self.button(
                                    "browse",
                                    I::FolderOpen,
                                    "Choose folder…",
                                    Do::Pick,
                                    cx,
                                ))
                            })
                            .when(self.menu == Menu::New && self.host != 0, |d| {
                                d.child(self.button(
                                    "remote-browse",
                                    I::FolderOpen,
                                    "Browse",
                                    Do::Browse(value),
                                    cx,
                                ))
                            })
                            .child(grow())
                            .child(self.primary(
                                "confirm",
                                I::Check,
                                if self.menu == Menu::Rename {
                                    "Save"
                                } else {
                                    "Create"
                                },
                                Do::Confirm,
                                cx,
                            )),
                    );
                }
            }
            Menu::Dispatch => {
                content = content
                    .child(label(
                        tr("A separate session per project. Each uses the model shown below."),
                        p.dim,
                    ))
                    .child(Textarea::new(&self.task));
                let mut seen = HashSet::new();
                for (n, m) in self.machines.iter().enumerate() {
                    for s in m.data.sessions.iter().filter(|s| !s.archived) {
                        let key = (n, s.path.clone());
                        if !seen.insert(key.clone()) {
                            continue;
                        }
                        let checked = self.marked.contains(&key);
                        content = content.child(
                            click(("target", seen.len()), Do::Mark(n, s.path.clone()), cx)
                                .px_3()
                                .h(px(46.))
                                .flex_shrink_0()
                                .gap_2()
                                .rounded_md()
                                .when(checked, |d| d.bg(rgb(p.selected)).text_color(rgb(p.accent)))
                                .child(glyph(if checked { I::Check } else { I::Square }, 16.))
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().truncate().child(format!(
                                            "{}   /   {}",
                                            self.hosts[n].name,
                                            leaf(&s.path)
                                        )))
                                        .child(label(s.path.clone(), p.dim).truncate()),
                                )
                                .child(label(s.model.clone(), p.dim)),
                        );
                    }
                }
                if !self.error.is_empty() {
                    content = content.child(label(clip(&self.error, 170), p.red));
                }
                content = content.child(row().child(grow()).child(self.primary(
                    "dispatch",
                    I::Play,
                    &format!("{} {}", tr("Start"), self.marked.len()),
                    Do::Dispatch,
                    cx,
                )));
            }
            Menu::EditConfig => {
                content=content.child(label(tr("Models and extensions reload on save. Reopen Cosmos to apply SSH host changes."),p.dim))
                    .child(div().font_family(mono()).child(Textarea::new(&self.settings)))
                    .when(!self.error.is_empty(),|d|d.child(label(clip(&self.error,350),p.red)))
                    .child(row().child(grow()).child(self.primary("save",I::Check,"Validate & save",Do::SaveConfig,cx)));
            }
            Menu::Providers => {
                let state = &self.machines[self.host];
                let cat = &state.data.catalog;
                let mut hosts = row().gap_1().flex_wrap();
                for (n, h) in self.hosts.iter().enumerate() {
                    hosts = hosts.child(
                        self.button(
                            ("provider-host", n),
                            if n == 0 { I::Monitor } else { I::Server },
                            if n == 0 { tr("This computer") } else { &h.name },
                            Do::ProviderHost(n),
                            cx,
                        )
                        .when(n == self.host, |d| {
                            d.bg(rgb(p.selected)).text_color(rgb(p.accent))
                        }),
                    )
                }
                content = content.child(hosts).child(label(
                    tr("Credentials and requests stay on this host."),
                    p.dim,
                ));
                if state.online {
                    let mut auth =
                        col().rounded_lg().bg(rgb(p.sidebar)).p_3().gap_2().child(
                            row().child(label("ChatGPT", p.accent)).child(grow()).child(
                                self.button("usage", I::ArrowUp, "Usage & limits", Do::Usage, cx),
                            ),
                        );
                    for (i, g) in cat.accounts.iter().enumerate() {
                        auth = auth.child(
                            row()
                                .gap_1()
                                .child(dot(if g.active { p.green } else { p.soft }))
                                .child(grow().truncate().child(g.label.clone()))
                                .when(!g.active, |d| {
                                    d.child(self.button(
                                        ("switch", i),
                                        I::UserRound,
                                        if g.needs_consent {
                                            "Enable plan usage"
                                        } else if g.connected {
                                            "Switch"
                                        } else {
                                            "Continue with ChatGPT"
                                        },
                                        if g.connected && !g.needs_consent {
                                            Do::Manage("switch".into(), g.client.clone())
                                        } else {
                                            Do::Login(g.client.clone())
                                        },
                                        cx,
                                    ))
                                })
                                .when(g.connected, |d| {
                                    d.child(self.button(
                                        ("logout", i),
                                        I::X,
                                        "Sign out",
                                        Do::Manage("logout".into(), g.client.clone()),
                                        cx,
                                    ))
                                }),
                        );
                    }
                    auth = auth.child(row().child(self.primary(
                        "login",
                        I::UserRound,
                        if state.logging_in {
                            "Waiting for browser…"
                        } else {
                            "Continue with ChatGPT"
                        },
                        Do::Login(String::new()),
                        cx,
                    )));
                    content=content.child(auth).child(col().rounded_lg().bg(rgb(p.sidebar)).p_3().gap_2()
                        .child(row().child(label("DeepSeek",p.accent)).child(grow()).child(label(tr(if cat.from_env{"Environment"}else if cat.deepseek{"Saved on host"}else{"Not configured"}),p.dim)))
                        .child(label(tr("DeepSeek key for models and Web Search & Fetch. Web calls are billed separately."),p.dim))
                        .child(Input::new(&self.key))
                        .child(row().gap_1().child(self.primary("save-key",I::Check,"Save key",Do::Manage("save".into(),String::new()),cx)).when(cat.deepseek&&!cat.from_env,|d|d.child(self.button("remove-key",I::X,"Remove key",Do::Manage("key".into(),String::new()),cx)))))
                        .child(row().gap_1().flex_wrap().child(self.button("refresh-model",I::RefreshCw,if state.pending{"Refreshing…"}else{"Refresh models"},Do::Manage("refresh".into(),String::new()),cx)).child(self.button("defaults",I::Boxes,"Default model",Do::Open(Menu::DefaultModel),cx)))
                        .child(label(format!("{} · {}",tr("Default model"),self.data().models.first().cloned().unwrap_or_default()),p.dim));
                    if let Some(s) = self.current().filter(|s| s.usage.is_object()) {
                        let u = &s.usage;
                        content = content.child(label(
                            format!(
                                "{}   ·   {} {}   /   {} {}   /   {} {}",
                                tr("Last request"),
                                tr("Input"),
                                u["input"],
                                tr("Output"),
                                u["output"],
                                tr("Cached"),
                                u["cached"].as_u64().map_or("—".into(), |v| v.to_string())
                            ),
                            p.dim,
                        ));
                        for (k, v) in u["limits"].as_object().into_iter().flatten() {
                            content = content.child(label(
                                format!("{k}: {}", v.as_str().unwrap_or_default()),
                                p.dim,
                            ));
                        }
                    }
                    if !cat.status.is_empty() {
                        content = content.child(label(diagnostic(&cat.status), p.red));
                    }
                } else {
                    content = content.child(label(
                        tr("Connection lost · reconnecting automatically"),
                        p.red,
                    ));
                }
                if !self.error.is_empty() {
                    content = content.child(label(clip(&self.error, 400), p.red));
                }
            }
            Menu::Effort => {
                if let Some(s) = self.current()
                    && let Some(meta) = self.data().catalog.metadata.get(&s.model)
                {
                    content = content.child(label(meta.display.clone(), p.accent));
                    for level in std::iter::once("").chain(meta.levels.iter().map(String::as_str)) {
                        choices.push((
                            if level == s.effort {
                                I::Check
                            } else {
                                I::SlidersHorizontal
                            },
                            if level.is_empty() {
                                format!("{} · {}", tr("Default"), tr(&meta.default_level))
                            } else {
                                tr(level).to_string()
                            },
                            Do::Change("effort".into(), level.into()),
                        ));
                    }
                    if meta.priority {
                        choices.push((
                            if s.fast { I::Check } else { I::Zap },
                            tr("Priority").into(),
                            Do::Change("fast".into(), (!s.fast).to_string()),
                        ));
                    }
                }
            }
            Menu::Model | Menu::DefaultModel => {
                let default = self.menu == Menu::DefaultModel;
                content = content.child(self.button(
                    "providers",
                    I::Settings,
                    "Providers & models",
                    Do::Open(Menu::Providers),
                    cx,
                ));
                for (i, name) in self.data().models.iter().enumerate() {
                    let active = if default {
                        i == 0
                    } else {
                        self.current().is_some_and(|s| s.model == *name)
                    };
                    let action = if default {
                        Do::Manage("default".into(), name.clone())
                    } else {
                        Do::Change("model".into(), name.clone())
                    };
                    let mut lines = col().min_w_0().flex_1();
                    if let Some(c) = self.data().catalog.metadata.get(name) {
                        let n = |v: Option<u64>| v.map_or("—".into(), |n| n.to_string());
                        lines = lines
                            .child(
                                div()
                                    .truncate()
                                    .child(format!("{}  ·  {}", name, c.display)),
                            )
                            .child(
                                label(
                                    format!(
                                        "{} {}{}   ·   {} {}   {}",
                                        tr("Context"),
                                        n(c.context),
                                        c.maximum.map_or(String::new(), |v| format!(
                                            " ({} {v})",
                                            tr("max")
                                        )),
                                        tr("Output"),
                                        n(c.output),
                                        if c.vision { tr("Image") } else { "" }
                                    ),
                                    p.dim,
                                )
                                .truncate(),
                            );
                    } else {
                        lines = lines.child(name.clone());
                    }
                    content = content.child(
                        click(("model-row", i), action, cx)
                            .py_2()
                            .px_3()
                            .flex_shrink_0()
                            .gap_2()
                            .rounded_md()
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .when(active, |d| d.bg(rgb(p.selected)))
                            .child(glyph(if active { I::Check } else { I::Boxes }, 16.))
                            .child(lines),
                    );
                }
            }
            Menu::Actions => {
                if let Some(s) = self.current() {
                    choices.extend([
                        (I::Pencil, "Rename".into(), Do::Open(Menu::Rename)),
                        (
                            I::Pin,
                            if s.pinned { "Unpin" } else { "Pin" }.into(),
                            Do::Change("pinned".into(), (!s.pinned).to_string()),
                        ),
                        (
                            I::GitFork,
                            "Fork entire session".into(),
                            Do::Call(Request::Fork {
                                id: s.id.clone(),
                                through: 0,
                            }),
                        ),
                        (
                            I::Layers,
                            "Summarize context".into(),
                            Do::Call(Request::Submit {
                                images: vec![],
                                id: s.id.clone(),
                                mode: "compact".into(),
                                text: "Compact context".into(),
                            }),
                        ),
                        (
                            I::Copy,
                            "Copy project path".into(),
                            Do::Copy(s.path.clone()),
                        ),
                        (
                            I::Archive,
                            if s.archived { "Restore" } else { "Archive" }.into(),
                            Do::Change("archived".into(), (!s.archived).to_string()),
                        ),
                    ]);
                    for e in &self.data().extensions {
                        if matches!(e.slot.as_str(), "panel" | "prompt") {
                            choices.push((
                                I::Zap,
                                e.description.clone(),
                                Do::Extension(e.name.clone()),
                            ));
                        }
                    }
                }
            }
            Menu::Settings => {
                let mut langs = row().gap_1().flex_wrap();
                for (i, (code, name)) in i18n::LANGUAGES.iter().enumerate() {
                    langs = langs.child(self.button(
                        ("lang", i),
                        if self.prefs.language == *code
                            || (i == 0 && self.prefs.language.is_empty())
                        {
                            I::Check
                        } else {
                            I::MessageSquare
                        },
                        name,
                        Do::Language(code.to_string()),
                        cx,
                    ));
                }
                content=content.child(self.primary("provider-config",I::Boxes,"Providers & models",Do::Open(Menu::Providers),cx))
                    .child(label(tr("Language"),p.accent).mt_2()).child(langs)
                    .child(self.button("edit-config",I::Pencil,"Edit local configuration",Do::Open(Menu::EditConfig),cx))
                    .child(label(home().join("config.toml").display().to_string(),p.dim)).child(row().gap_2().child(self.button("file",I::FolderOpen,"Reveal local config",Do::Config,cx)).child(self.button("reload",I::RefreshCw,"Reload host",Do::Reload,cx)))
                    .child(label(tr("SSH HOSTS"),p.accent).mt_4()).child(div().child(tr("Install cosmos on the remote PATH and verify key-based SSH. Add a host to the local configuration, then reopen Cosmos.")))
                    .child(div().bg(rgb(p.sidebar)).rounded_md().p_3().font_family(mono()).child("[[hosts]]\nname = \"build\"\nssh = \"my-server\""))
                    .child(label(tr("KEYBOARD"),p.accent).mt_4()).child(div().child(format!("Ctrl / ⌘   N · K · B   {}\n{}    {}",tr("New session · Search · Sidebar"),tr("Shift + Enter for a new line"),tr("Ctrl + Enter to steer"))));
            }
            Menu::Panel(_) => {
                content = content
                    .child(div().font_family(mono()).child(self.panel.clone()))
                    .child(self.button(
                        "copy-panel",
                        I::Copy,
                        "Copy",
                        Do::Copy(self.panel.clone()),
                        cx,
                    ))
            }
            Menu::Closed => {}
        }
        if self.menu == Menu::New
            && let Some(dir) = &self.directory
        {
            if let Some(parent) = &dir.parent {
                choices.push((
                    I::ArrowUp,
                    tr("Parent directory").into(),
                    Do::Browse(parent.clone()),
                ));
            }
            for (name, path) in &dir.children {
                choices.push((I::Folder, name.clone(), Do::Browse(path.clone())));
            }
        }
        for (i, (icon, text, action)) in choices.into_iter().enumerate() {
            content = content.child(
                click(("option", i), action, cx)
                    .px_3()
                    .gap_3()
                    .rounded_md()
                    .h(px(36.))
                    .flex_shrink_0()
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(glyph(icon, 15.))
                    .child(grow().truncate().child(if self.menu == Menu::Actions {
                        tr(&text).to_string()
                    } else {
                        text
                    })),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgba(0x080b124d))
            .occlude()
            .child(
                col()
                    .w(px(
                        if matches!(
                            self.menu,
                            Menu::EditConfig | Menu::Providers | Menu::Settings
                        ) {
                            640.
                        } else {
                            500.
                        },
                    ))
                    .max_w(relative(0.95))
                    .max_h(relative(0.84))
                    .rounded_xl()
                    .bg(rgb(p.card))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(p.line))
                    .child(
                        row()
                            .pl_5()
                            .pr_3()
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .child(
                                grow()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr(title).to_string()),
                            )
                            .child(self.button("close", I::X, "", Do::Open(Menu::Closed), cx)),
                    )
                    .child(content),
            )
            .into_any_element()
    }
}
impl Render for Desk {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.ink();
        let narrow = win.viewport_size().width < px(900.);
        let mut header = row()
            .h(px(57.))
            .px_4()
            .flex_shrink_0()
            .gap_2()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(self.button("bar", I::PanelLeft, "", Do::ToggleBar, cx));
        let mut main = col().flex_1().h_full().min_w_0();
        if !self.bar {
            header = header
                .child(self.button("new-mini", I::Plus, "", Do::Open(Menu::New), cx))
                .child(self.button("home-mini", I::LayoutGrid, "", Do::Home, cx));
        }
        if let Some(s) = self.current() {
            header = header
                .when(!narrow, |d| {
                    d.child(
                        label(leaf(&s.path), p.dim)
                            .text_size(px(14.))
                            .max_w(relative(0.25))
                            .truncate(),
                    )
                    .child(
                        div()
                            .text_color(rgb(p.soft))
                            .child(glyph(I::ChevronRight, 14.)),
                    )
                })
                .child(
                    grow()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(session_title(&s.title)),
                )
                .when(!self.machines[self.host].online, |d| {
                    d.child(
                        label(tr("Connection lost · reconnecting automatically"), p.red)
                            .max_w(relative(0.5))
                            .truncate(),
                    )
                })
                .child(self.button("tail", I::ArrowDown, "", Do::Bottom, cx))
                .child(self.button("more", I::Ellipsis, "", Do::Open(Menu::Actions), cx));
            main = main.child(header);
            if self.data().id == self.id {
                main = main.child(
                    list(
                        self.list.clone(),
                        cx.processor(|desk, i, _, cx| desk.timeline_item(i, cx)),
                    )
                    .flex_1()
                    .w_full()
                    .min_h_0(),
                );
            } else {
                main = main.child(grow());
            }
            let width = win.viewport_size().width - px(if self.bar { 254. } else { 0. });
            main = main.child(self.composer(s, width < px(690.), cx));
        } else {
            header = header
                .child(grow().child(tr("Overview")))
                .child(self.button(
                    "header-providers",
                    I::Boxes,
                    "Providers & models",
                    Do::Open(Menu::Providers),
                    cx,
                ))
                .child(self.button("refresh", I::RefreshCw, "", Do::Reload, cx));
            main = main.child(header).child(self.overview(cx));
        }
        if !self.error.is_empty() {
            main = main.child(
                row()
                    .px_4()
                    .py_2()
                    .bg(rgb(p.selected))
                    .child(grow().text_color(rgb(p.red)).child(clip(&self.error, 450)))
                    .child(self.button("dismiss", I::X, "", Do::CloseError, cx)),
            );
        }
        let mut root = row()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(rgb(p.paper))
            .text_color(rgb(p.fg))
            .text_size(px(14.))
            .line_height(px(22.))
            .font_family(cx.global::<Theme>().font_family.clone())
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.editor.read(cx).is_composing()
                    || s.field.read(cx).is_composing()
                    || s.key.read(cx).is_composing()
                    || s.task.read(cx).is_composing()
                    || s.settings.read(cx).is_composing()
                {
                    return;
                }
                let k = &e.keystroke;
                let action = if k.key == "escape" && s.menu != Menu::Closed {
                    Some(Do::Open(Menu::Closed))
                } else if k.modifiers.control || k.modifiers.platform {
                    match k.key.as_str() {
                        "n" => Some(Do::Open(Menu::New)),
                        "b" => Some(Do::ToggleBar),
                        "k" => Some(Do::Open(Menu::Find)),
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(a) = action {
                    cx.stop_propagation();
                    w.prevent_default();
                    s.act(a, w, cx);
                }
            }));
        if self.bar {
            root = root.child(self.sidebar(cx));
        }
        root = root.child(main);
        if self.menu != Menu::Closed {
            root = root.child(self.popup(cx));
        }
        root
    }
}
