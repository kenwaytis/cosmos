use anyhow::{Context, Result, ensure};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use cosmos_agent::i18n::{self, diagnostic, tr};
use cosmos_agent::{transport::*, *};

#[cfg(windows)]
mod maintenance;

#[derive(Parser)]
#[command(
    name = "cosmos",
    version,
    about = "Persistent coding agents, here and over SSH"
)]
struct Args {
    #[arg(short = 'H', long, default_value = "local", global = true)]
    host: String,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}
#[derive(Clone, clap::Args)]
struct FileArgs {
    /// Reference an absolute local file by ID (repeatable). No upload or inline content.
    /// Over SSH, run/send wait for completion: access expires when this CLI exits
    /// or the relay times out. Remote --detach and onward delegation are unsupported.
    #[arg(long, visible_alias = "attach", value_name = "ABSOLUTE_PATH")]
    file: Vec<std::path::PathBuf>,
    /// Personal sessions: allow delegating ALL --file references to local, HOST or HOST/SESSION (repeatable).
    /// By default only this session can read them.
    #[arg(long, requires = "file", value_name = "TARGET")]
    file_target: Vec<String>,
}
impl FileArgs {
    fn select(&self, remote: bool, detach: bool) -> Result<Vec<attachments::Attachment>> {
        ensure!(
            !remote || !detach || self.file.is_empty(),
            "Remote --file requires the source CLI to stay connected; remove --detach"
        );
        ensure!(
            !remote || self.file_target.is_empty(),
            "Remote file references cannot be delegated again; remove --file-target"
        );
        ensure!(self.file.len() <= 64, "Too many attachments (maximum 64)");
        self.file
            .iter()
            .map(|path| {
                let mut file = attachments::select(path)
                    .with_context(|| format!("Cannot attach {}", path.display()))?;
                file.targets.clone_from(&self.file_target);
                Ok(file)
            })
            .collect()
    }
}

#[derive(Clone, Subcommand)]
enum Cmd {
    #[command(hide = true)]
    PeerMcp,
    #[command(hide = true)]
    PeerTool,
    /// Check GitHub for a newer compatible release without installing it.
    Updates,
    /// Restart an idle local Host using the installed CLI build.
    UpdateHost,
    #[command(hide = true)]
    BuildInfo,
    Agents,
    /// Manage one Host's CLI. Use `agents` to inspect all discovered sources.
    Agent {
        #[arg(value_parser=["pi","codex","claude"])]
        id: String,
        #[arg(value_parser=["select","check","install","rollback","uninstall","auto-update"])]
        action: String,
        #[arg(default_value = "")]
        value: String,
    },
    Link {
        id: String,
        peer: String,
        #[arg(long)]
        remove: bool,
    },
    #[cfg(windows)]
    #[command(name = "__maintenance", hide = true)]
    Maintenance {
        action: maintenance::Action,
        directory: std::path::PathBuf,
    },
    /// Run the host in the foreground. Normally started on demand.
    Serve,
    /// Relay NDJSON on standard I/O (used by SSH).
    Connect,
    #[command(name = "__host-info", hide = true)]
    HostInfo,
    #[command(name = "__managed-connect", hide = true)]
    ManagedConnect,
    #[command(name = "__host-manager", hide = true)]
    HostManager {
        #[arg(long)]
        update: bool,
    },
    /// Inspect a remote Host; --update attempts a safe idle-only switch.
    Remote {
        #[arg(long)]
        update: bool,
    },
    Init,
    Hosts,
    Models,
    Refresh,
    Reload,
    Shutdown,
    /// Launch the native desktop client.
    Desktop,
    Ls,
    New {
        #[arg(default_value = ".")]
        path: String,
        #[arg(long, default_value = "")]
        model: String,
        #[arg(long, default_value = "")]
        title: String,
    },
    /// Create a session and start an agent. Use --detach to return immediately.
    Run {
        #[arg(required_unless_present = "file")]
        prompt: Option<String>,
        #[command(flatten)]
        files: FileArgs,
        /// Message this profile's local Personal Agent.
        #[arg(long, conflicts_with = "path")]
        personal: bool,
        #[arg(long)]
        image: Vec<std::path::PathBuf>,
        #[arg(short, long, default_value = ".")]
        path: String,
        #[arg(long, default_value = "")]
        model: String,
        #[arg(short, long)]
        detach: bool,
    },
    Send {
        id: String,
        #[arg(required_unless_present = "file")]
        prompt: Option<String>,
        #[command(flatten)]
        files: FileArgs,
        #[arg(long)]
        image: Vec<std::path::PathBuf>,
        #[arg(long)]
        steer: bool,
    },
    Shell {
        id: String,
        command: String,
    },
    Compact {
        id: String,
    },
    Queue {
        id: String,
    },
    /// Resume a paused queue after a failure or cancellation.
    Resume {
        id: String,
    },
    /// Browse directories on this machine.
    Browse {
        #[arg(default_value = ".")]
        path: String,
    },
    /// Export a readable transcript to standard output.
    Export {
        id: String,
    },
    Drop {
        id: String,
        key: i64,
    },
    /// Answer a pending ask_user call with a JSON array in question order.
    Answer {
        id: String,
        node: i64,
        answers: String,
    },
    Stop {
        id: String,
    },
    Show {
        id: String,
    },
    Watch {
        id: String,
    },
    /// Show the complete conversation tree (* active path, > Head).
    Tree {
        id: String,
    },
    /// Name a node without changing the active path. Omit the name to clear it.
    Label {
        id: String,
        node: i64,
        #[arg(default_value = "")]
        label: String,
    },
    /// Send a new message from this node without a separate jump.
    Branch {
        id: String,
        node: i64,
        text: String,
        #[arg(long)]
        expected: Option<i64>,
    },
    /// Read a single node without moving Head.
    Preview {
        id: String,
        node: i64,
    },
    /// Move Head (0 = root). Missing tool results become unknown; no replay or file rollback.
    Jump {
        id: String,
        node: i64,
        #[arg(long)]
        expected: Option<i64>,
    },
    /// Resend edited user text from its parent, preserving attachments and history.
    Edit {
        id: String,
        node: i64,
        text: String,
        #[arg(long)]
        expected: Option<i64>,
    },
    Set {
        id: String,
        field: String,
        value: String,
    },
    Search {
        query: String,
    },
    Action {
        id: String,
        name: String,
        #[arg(default_value = "")]
        input: String,
    },
}
fn path(p: String, remote: bool) -> Result<String> {
    if remote {
        return Ok(if p == "." { "~".into() } else { p });
    }
    Ok(std::path::absolute(p)?.display().to_string())
}
fn print_entry(e: &Entry) {
    if let Some(messages) = chat_messages(e) {
        for message in messages {
            println!(
                "\n{:>5}  {}\n{message}",
                e.id,
                tr("assistant").to_uppercase()
            );
        }
        return;
    }
    let name = e.data["name"].as_str().unwrap_or("");
    println!(
        "\n{:>5}  {} {name}\n{}",
        e.id,
        tr(&e.kind).to_uppercase(),
        if matches!(e.kind.as_str(), "error" | "notice") || e.data["failed"] == true {
            diagnostic(&e.text)
        } else {
            e.text.clone()
        }
    );
}
async fn show_question(client: &mut Client, s: &Snapshot) -> Result<()> {
    if let Some(node) = s.live.question {
        // A delta need not contain the assistant (e.g. the second wait in a batch).
        if let Some(call) = client
            .call(Request::Preview {
                id: s.id.clone(),
                node,
            })
            .await?
            .preview
        {
            println!("{}", call.text);
        }
        println!("cosmos answer {} {node} '<JSON>'", s.id);
    }
    Ok(())
}
async fn watch(client: &mut Client, id: String, json: bool) -> Result<()> {
    let mut after = 0;
    let mut revision = 0;
    let mut shown = None;
    // Plain watch prints commits and questions, not the transient draft.
    // --json promises the original stream of Snapshot objects.
    let mut cursor = (!json).then(Box::<StreamCursor>::default);
    loop {
        let r = client
            .call(Request::Sync {
                stream: cursor.clone(),
                contact: false,
                id: id.clone(),
                after,
                revision,
            })
            .await?;
        if let Some(next) = r.cursor {
            revision = next.revision;
            cursor = Some(next);
        } else if r.snapshot.is_some() {
            cursor = None;
        }
        if let Some(s) = r.snapshot {
            revision = s.revision;
            if json {
                println!("{}", serde_json::to_string(&s)?);
            }
            if s.reset && after != 0 && !json {
                println!("—— Head changed · active path ——");
            }
            for e in &s.entries {
                if !json {
                    print_entry(e);
                }
            }
            if !json && shown != s.live.question {
                shown = s.live.question;
                show_question(client, &s).await?;
            }
            let session = s
                .sessions
                .iter()
                .find(|i| i.id == id)
                .context("missing session")?;
            after = session.last;
            if session.state != "running" {
                ensure!(session.state == "idle", "{}", tr(&session.state));
                return Ok(());
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(240)).await;
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let prefs = std::fs::read(home().join("desktop.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .unwrap_or_default();
    let language = std::env::var("COSMOS_LANG")
        .unwrap_or_else(|_| prefs["language"].as_str().unwrap_or("auto").into());
    i18n::set(&language);
    let mut command = Args::command().about(tr("Persistent coding agents, here and over SSH"));
    for (name, key) in [
        ("serve", "Run host"),
        ("desktop", "Launch desktop"),
        ("connect", "Relay NDJSON over SSH"),
        ("init", "Create configuration"),
        ("ls", "List sessions"),
        ("hosts", "List hosts"),
        ("models", "List models"),
        ("new", "New session"),
        ("run", "Start a new task"),
        ("send", "Send"),
        ("shell", "Run command"),
        ("compact", "Summarize context"),
        ("watch", "Follow session"),
        ("resume", "Resume paused queue"),
        ("stop", "Stop"),
        ("queue", "Queue"),
        ("set", "Change session settings"),
        ("browse", "Browse"),
        ("search", "Find a session"),
        ("export", "Export transcript"),
        ("refresh", "Refresh models"),
        ("show", "Show session"),
        ("shutdown", "Shut down host"),
        ("drop", "Remove from queue"),
        ("reload", "Reload host configuration"),
        ("tree", "Conversation Tree"),
        ("action", "Run extension"),
    ] {
        command = command.mut_subcommand(name, |c| c.about(tr(key)));
    }
    let matches = match command.try_get_matches() {
        Ok(matches) => matches,
        Err(err) => {
            let rendered = i18n::command_help(&err.to_string());
            if err.use_stderr() {
                eprint!("{rendered}");
            } else {
                print!("{rendered}");
            }
            std::process::exit(err.exit_code());
        }
    };
    let args = Args::from_arg_matches(&matches)?;
    let machine = args.json
        || matches!(
            args.command,
            Some(Cmd::Connect | Cmd::Serve | Cmd::ManagedConnect | Cmd::HostManager { .. })
        );
    if let Err(e) = execute(args).await {
        if machine {
            return Err(e);
        }
        eprintln!("{}: {}", tr("Error"), diagnostic(&format!("{e:#}")));
        std::process::exit(1)
    }
    Ok(())
}
async fn execute(args: Args) -> Result<()> {
    let cmd = args.command.unwrap_or(Cmd::Desktop);
    match cmd {
        #[cfg(windows)]
        Cmd::Maintenance { action, directory } => {
            let status = maintenance::prepare(action, &directory).await?;
            std::process::exit(status as i32);
        }
        Cmd::PeerMcp => return peer::serve(false).await,
        Cmd::PeerTool => return peer::serve(true).await,
        Cmd::Serve => return daemon().await,
        Cmd::Connect => return bridge(false).await,
        Cmd::ManagedConnect => return bridge(true).await,
        #[cfg(any(target_os = "linux", windows))]
        Cmd::HostManager { update } => return run_manager(update).await,
        Cmd::BuildInfo => {
            println!("{}", BUILD_INFO);
            return Ok(());
        }
        Cmd::UpdateHost => {
            ensure!(
                args.host == "local",
                "update-host is local only; use remote --update for SSH"
            );
            update_local().await?;
            println!("Local Host: {BUILD_INFO}");
            return Ok(());
        }
        Cmd::Updates => {
            let update = available_update().await?;
            if args.json {
                println!(
                    "{}",
                    serde_json::json!({"current":env!("CARGO_PKG_VERSION"), "update":update})
                );
            } else if let Some(v) = update {
                println!("Cosmos v{v}: https://github.com/kenwaytis/cosmos/releases/tag/v{v}");
            } else {
                println!("No newer release on this channel.");
            }
            return Ok(());
        }
        Cmd::HostInfo => {
            println!("cosmos {} {VERSION}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Cmd::Desktop => {
            #[cfg(windows)]
            isolate_stdio();
            let bin = std::env::current_exe()?.with_file_name(if cfg!(windows) {
                "cosmos-desktop.exe"
            } else {
                "cosmos-desktop"
            });
            std::process::Command::new(bin)
                .spawn()
                .context("build both executables with cargo build")?;
            return Ok(());
        }
        _ => {}
    }
    init()?;
    if matches!(cmd, Cmd::Init) {
        println!("{}", home().join("config.toml").display());
        return Ok(());
    }
    let config = Config::load()?;
    if matches!(cmd, Cmd::Hosts) {
        for h in config.hosts {
            println!("{:<14} {}", h.name, h.ssh);
        }
        return Ok(());
    }
    let h = config
        .hosts
        .iter()
        .find(|h| h.name == args.host)
        .context("unknown host")?;
    if let Cmd::Remote { update } = cmd {
        let status = manage_remote(h, UpdatePolicy::Manual, update).await?;
        if args.json {
            println!("{}", serde_json::to_string(&status)?);
        } else {
            println!(
                "{}: {} → {} · {}",
                h.name, status.version, status.target, status.detail
            );
        }
        return Ok(());
    }
    let remote = !h.ssh.is_empty();
    // Resolve only on the CLI machine. Client::call owns the SSH grant protocol.
    let files = match &cmd {
        Cmd::Run { files, detach, .. } => files.select(remote, *detach)?,
        Cmd::Send { files, .. } => files.select(remote, false)?,
        _ => vec![],
    };
    let mut client = Client::connect_with(h, |stage| {
        use std::io::IsTerminal;
        if !args.json && std::io::stderr().is_terminal() {
            eprintln!("{}", tr(stage));
        }
    })
    .await?;
    let attach = |files: Vec<std::path::PathBuf>| -> Result<Vec<String>> {
        ensure!(files.len() <= 8, "Invalid or oversized image");
        files
            .iter()
            .map(|file| image_url(file)?.context("Invalid or oversized image"))
            .collect()
    };
    let req = match cmd.clone() {
        Cmd::Agent { id, action, value } => {
            ensure!(
                matches!(action.as_str(), "select" | "auto-update") == !value.is_empty(),
                "Only select and auto-update require a value"
            );
            client
                .agent_operation(
                    Request::Agent {
                        id: id.clone(),
                        action: action.replace('-', "_"),
                        value,
                    },
                    remote,
                )
                .await?;
            loop {
                let snap = client
                    .call(Request::sync(""))
                    .await?
                    .snapshot
                    .context("missing catalog")?;
                let agent = snap
                    .agents
                    .into_iter()
                    .find(|a| a.id == id)
                    .context("Unknown agent")?;
                ensure!(!agent.progress.starts_with("Error:"), "{}", agent.progress);
                if agent.progress.is_empty() {
                    println!("{}", serde_json::to_string_pretty(&agent)?);
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
        }
        Cmd::Agents => {
            client.call(Request::Discover).await?;
            let snap = client
                .call(Request::sync(""))
                .await?
                .snapshot
                .context("missing catalog")?;
            println!("{}", serde_json::to_string_pretty(&snap.agents)?);
            return Ok(());
        }
        Cmd::Link { id, peer, remove } => Request::Link {
            id,
            peer,
            connected: !remove,
        },
        Cmd::Run {
            personal,
            prompt,
            path: p,
            model,
            detach,
            image,
            ..
        } => {
            ensure!(
                !personal || !remote,
                "Personal conversations belong to the local profile"
            );
            let images = attach(image)?;
            let existing = if personal {
                client
                    .call(Request::sync(""))
                    .await?
                    .snapshot
                    .context("missing local sessions")?
                    .sessions
                    .into_iter()
                    .find(|s| s.personal)
            } else {
                None
            };
            let text = prompt.unwrap_or_default();
            let mode = "follow".to_owned();
            let id = if let Some(session) = existing {
                ensure!(
                    model.is_empty() || session.model == model,
                    "Change the Personal Agent model before sending"
                );
                client
                    .call(
                        Request::Submit {
                            branch: None,
                            images,
                            id: session.id.clone(),
                            text,
                            mode,
                        }
                        .with_attachments(files),
                    )
                    .await?;
                session.id
            } else {
                client
                    .call(
                        Request::Start {
                            personal,
                            id: personal
                                .then(continuity::main_id)
                                .flatten()
                                .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()),
                            path: if personal {
                                String::new()
                            } else {
                                path(p, remote)?
                            },
                            model,
                            effort: None,
                            fast: None,
                            images,
                            text,
                            mode,
                        }
                        .with_attachments(files),
                    )
                    .await?
                    .id
            };
            if !args.json {
                eprintln!("{} / {id}", h.name);
            }
            if !detach {
                return watch(&mut client, id, args.json).await;
            }
            if args.json {
                println!("{}", serde_json::json!({"id":id}));
            } else {
                println!("{id}");
            }
            return Ok(());
        }
        Cmd::New {
            path: p,
            model,
            title,
        } => Request::New {
            path: path(p, remote)?,
            model,
            title,
        },
        Cmd::Send {
            id,
            prompt,
            steer,
            image,
            ..
        } => Request::Submit {
            branch: None,
            images: attach(image)?,
            id,
            text: prompt.unwrap_or_default(),
            mode: if steer { "steer" } else { "follow" }.into(),
        }
        .with_attachments(files),
        Cmd::Shell { id, command } => Request::Submit {
            branch: None,
            images: vec![],
            id,
            text: command,
            mode: "shell".into(),
        },
        Cmd::Compact { id } => Request::Submit {
            branch: None,
            images: vec![],
            id,
            text: "Compact context".into(),
            mode: "compact".into(),
        },
        Cmd::Watch { id } => return watch(&mut client, id, args.json).await,
        Cmd::Answer { id, node, answers } => Request::Answer {
            id,
            node,
            answers: serde_json::from_str(&answers)?,
        },
        Cmd::Stop { id } => Request::Stop { id },
        Cmd::Resume { id } => Request::Resume { id },
        Cmd::Browse { path: p } => Request::Browse {
            path: path(p, remote)?,
        },
        Cmd::Export { id } => Request::sync(&id),
        Cmd::Drop { id, key } => Request::Dequeue { id, key },
        Cmd::Set { id, field, value } => Request::Change { id, field, value },
        Cmd::Search { query } => Request::Search { query },
        Cmd::Tree { id } => Request::Tree { id },
        Cmd::Branch {
            id,
            node,
            text,
            expected,
        } => Request::Branch {
            id,
            node,
            text,
            expected,
        },
        Cmd::Label { id, node, label } => Request::Label { id, node, label },
        Cmd::Preview { id, node } => Request::Preview { id, node },
        Cmd::Jump { id, node, expected } => Request::Jump { id, node, expected },
        Cmd::Edit {
            id,
            node,
            text,
            expected,
        } => Request::Edit {
            id,
            node,
            text,
            expected,
        },
        Cmd::Refresh => Request::Provider {
            action: "refresh".into(),
            value: String::new(),
        },
        Cmd::Reload => Request::Reload,
        Cmd::Shutdown => Request::Shutdown,
        Cmd::Action { id, name, input } => Request::Extension {
            project: None,
            id,
            name,
            input,
        },
        Cmd::Show { ref id } | Cmd::Queue { ref id } => Request::sync(id),
        Cmd::Models | Cmd::Ls => Request::sync(""),
        _ => unreachable!(),
    };
    let reply = client.call(req).await?;
    // The reverse reader lives on this Tokio runtime, not on the remote Host.
    if remote
        && let Cmd::Send { id, files, .. } = &cmd
        && !files.file.is_empty()
    {
        return watch(&mut client, id.clone(), args.json).await;
    }
    if args.json {
        println!("{}", serde_json::to_string(&reply)?);
        return Ok(());
    }
    if matches!(cmd, Cmd::Tree { .. }) {
        println!("{} #0  root", if reply.head == 0 { ">" } else { "*" });
        for n in reply.tree {
            let marker = if n.id == reply.head {
                ">"
            } else if n.active {
                "*"
            } else {
                " "
            };
            println!(
                "{marker} {}#{} ← #{}  {}{}  {}{}",
                "  ".repeat(n.depth.min(8)),
                n.id,
                n.parent,
                n.kind,
                if n.failed { " !" } else { "" },
                if n.label.is_empty() {
                    String::new()
                } else {
                    format!("[{}] ", n.label)
                },
                n.preview.replace(['\r', '\n'], " ")
            );
        }
        println!(
            "Missing tool results are marked unknown. Partial responses are display-only. No replay or workspace rollback."
        );
        return Ok(());
    }
    if let Some(entry) = reply.preview {
        print_entry(&entry);
        println!(
            "parent #{} · Head #{}\n{}",
            entry.parent, reply.head, entry.data
        );
        return Ok(());
    }
    if let Some(dir) = reply.directory {
        println!("{}", dir.path);
        for (name, _) in dir.children {
            println!("  {name}/");
        }
        return Ok(());
    }
    if let Some(s) = reply.snapshot {
        match cmd {
            Cmd::Export { id } => {
                let session = s
                    .sessions
                    .iter()
                    .find(|s| s.id == id)
                    .context("unknown session")?;
                println!(
                    "# {}\n\n`{}` · {}",
                    session.title, session.path, session.model
                );
                for mut e in s.entries {
                    if let Some(messages) = chat_messages(&e) {
                        e.kind = "assistant".into();
                        e.text = messages.join("\n\n");
                    }
                    if !e.text.is_empty() {
                        println!(
                            "\n## {} · {}\n",
                            tr(&e.kind),
                            chrono::DateTime::from_timestamp_millis(e.at).unwrap_or_default()
                        );
                        if matches!(e.kind.as_str(), "tool" | "command" | "output") {
                            for line in e.text.lines() {
                                println!("    {line}");
                            }
                        } else {
                            println!("{}", e.text);
                        }
                    }
                }
            }
            Cmd::Models => println!("{}", s.models.join("\n")),
            Cmd::Queue { .. } => {
                for p in s.queue {
                    println!("{}  {}  {}", p.id, tr(&p.mode), p.text);
                }
            }
            Cmd::Ls => {
                for i in s.sessions {
                    println!(
                        "{}  {:<12} {:<15} {}  {}",
                        i.id,
                        tr(&i.state),
                        i.model,
                        if i.title == "New session" {
                            tr(&i.title)
                        } else {
                            &i.title
                        },
                        i.path
                    );
                }
            }
            _ => {
                for e in &s.entries {
                    print_entry(e);
                }
                show_question(&mut client, &s).await?;
                if !s.live.action.is_empty() {
                    println!("{}", tr(&s.live.action));
                    if let Some(draft) = &s.live.draft {
                        println!("{}", draft.text);
                    } else if !s.live.text.is_empty() {
                        println!("{}", s.live.text);
                    }
                    for output in s.live.tools.values() {
                        println!("{output}");
                    }
                }
            }
        }
    } else if !reply.text.is_empty() {
        println!("{}", reply.text)
    } else if !reply.id.is_empty() {
        println!("{}", reply.id)
    }
    for (id, e) in reply.hits {
        println!("{id}  #{}  {}", e.id, e.text.replace('\n', " "));
    }
    Ok(())
}

#[cfg(test)]
mod attachment_cli {
    use super::*;

    #[test]
    fn image_and_text_keep_the_legacy_request() -> Result<()> {
        let Some(Cmd::Run {
            files,
            image,
            prompt,
            ..
        }) = Args::try_parse_from(["cosmos", "run", "describe", "--image", "shot.png"])?.command
        else {
            unreachable!()
        };
        assert_eq!(prompt.as_deref(), Some("describe"));
        assert_eq!(image, [std::path::PathBuf::from("shot.png")]);
        assert!(files.select(false, false)?.is_empty());
        assert!(Args::try_parse_from(["cosmos", "run"]).is_err());
        assert!(
            Args::try_parse_from(["cosmos", "send", "id", "hello", "--file-target", "local"])
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn files_are_local_references_and_targets_are_opt_in() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = dir.path().join("sample file.txt");
        std::fs::write(&p, "never-inline-this")?;
        let path = p.to_str().unwrap();
        let Some(Cmd::Send {
            files,
            steer,
            prompt,
            ..
        }) = Args::try_parse_from(["cosmos", "send", "id", "--steer", "--file", path])?.command
        else {
            unreachable!()
        };
        assert!(steer && prompt.is_none());
        let refs = files.select(false, false)?;
        assert!(refs[0].targets.is_empty());
        assert!(files.select(true, true).is_err());
        assert!(files.select(true, false).is_ok());
        assert_eq!(refs[0].path, path);
        assert!(!serde_json::to_string(&refs)?.contains("never-inline-this"));
        let Some(Cmd::Run { files, prompt, .. }) = Args::try_parse_from([
            "cosmos",
            "run",
            "inspect",
            "--file",
            path,
            "--attach",
            path,
            "--file-target",
            "local",
            "--file-target",
            "host/session",
        ])?
        .command
        else {
            unreachable!()
        };
        assert_eq!(prompt.as_deref(), Some("inspect"));
        let refs = files.select(false, false)?;
        assert_eq!(refs.len(), 2);
        assert!(files.select(true, false).is_err());
        assert!(refs.iter().all(|a| a.targets == ["local", "host/session"]));
        std::fs::remove_file(p)?;
        assert!(files.select(false, false).is_err());
        let Some(Cmd::Run { files, .. }) =
            Args::try_parse_from(["cosmos", "run", "--file", "relative.txt"])?.command
        else {
            unreachable!()
        };
        assert!(files.select(false, false).is_err());
        Ok(())
    }
}
