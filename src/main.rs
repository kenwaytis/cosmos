use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use cosmos_agent::{transport::*, *};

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
#[derive(Clone, Subcommand)]
enum Cmd {
    /// Run the host in the foreground. Normally started on demand.
    Serve,
    /// Relay NDJSON on standard I/O (used by SSH).
    Connect,
    Init,
    Hosts,
    Models,
    Reload,
    Shutdown,
    /// Launch the native desktop client.
    Desktop,
    Ls {
        #[arg(long)]
        all: bool,
    },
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
        prompt: String,
        #[arg(short, long, default_value = ".")]
        path: String,
        #[arg(long, default_value = "")]
        model: String,
        #[arg(short, long)]
        detach: bool,
    },
    Send {
        id: String,
        prompt: String,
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
    Stop {
        id: String,
    },
    Show {
        id: String,
    },
    Watch {
        id: String,
    },
    Fork {
        id: String,
        #[arg(long, default_value_t = 0)]
        through: i64,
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
    let name = e.data["name"].as_str().unwrap_or("");
    println!(
        "\n{:>5}  {} {name}\n{}",
        e.seq,
        e.kind.to_uppercase(),
        e.text
    );
}
async fn watch(client: &mut Client, id: String, json: bool) -> Result<()> {
    let mut after = 0;
    let mut revision = 0;
    loop {
        let r = client
            .call(Request::Sync {
                id: id.clone(),
                after,
                revision,
            })
            .await?;
        if let Some(s) = r.snapshot {
            revision = s.revision;
            if json {
                println!("{}", serde_json::to_string(&s)?);
            }
            for e in &s.entries {
                if !json {
                    print_entry(e);
                }
                after = e.seq;
            }
            let session = s
                .sessions
                .iter()
                .find(|i| i.id == id)
                .context("missing session")?;
            if session.state != "running" {
                ensure!(session.state == "idle", "session {}", session.state);
                return Ok(());
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(240)).await;
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args = Args::parse();
    let cmd = args.command.unwrap_or(Cmd::Desktop);
    match cmd {
        Cmd::Serve => return daemon().await,
        Cmd::Connect => return bridge().await,
        Cmd::Desktop => {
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
    let remote = !h.ssh.is_empty();
    let mut client = Client::connect(h).await?;
    let req = match cmd.clone() {
        Cmd::Run {
            prompt,
            path: p,
            model,
            detach,
        } => {
            let id = client
                .call(Request::New {
                    path: path(p, remote)?,
                    model,
                    title: String::new(),
                })
                .await?
                .id;
            if !args.json {
                eprintln!("{} / {id}", h.name);
            }
            client
                .call(Request::Submit {
                    id: id.clone(),
                    text: prompt,
                    mode: "follow".into(),
                })
                .await?;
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
        Cmd::Send { id, prompt, steer } => Request::Submit {
            id,
            text: prompt,
            mode: if steer { "steer" } else { "follow" }.into(),
        },
        Cmd::Shell { id, command } => Request::Submit {
            id,
            text: command,
            mode: "shell".into(),
        },
        Cmd::Compact { id } => Request::Submit {
            id,
            text: "Compact context".into(),
            mode: "compact".into(),
        },
        Cmd::Watch { id } => return watch(&mut client, id, args.json).await,
        Cmd::Stop { id } => Request::Stop { id },
        Cmd::Resume { id } => Request::Resume { id },
        Cmd::Browse { path: p } => Request::Browse {
            path: path(p, remote)?,
        },
        Cmd::Export { id } => Request::sync(&id),
        Cmd::Drop { id, key } => Request::Dequeue { id, key },
        Cmd::Set { id, field, value } => Request::Change { id, field, value },
        Cmd::Search { query } => Request::Search { query },
        Cmd::Fork { id, through } => Request::Fork { id, through },
        Cmd::Reload => Request::Reload,
        Cmd::Shutdown => Request::Shutdown,
        Cmd::Action { id, name, input } => Request::Extension { id, name, input },
        Cmd::Show { ref id } | Cmd::Queue { ref id } => Request::sync(id),
        Cmd::Models | Cmd::Ls { .. } => Request::sync(""),
        _ => unreachable!(),
    };
    let reply = client.call(req).await?;
    if args.json {
        println!("{}", serde_json::to_string(&reply)?);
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
                for e in s.entries {
                    if !e.text.is_empty() {
                        println!(
                            "\n## {} · {}\n",
                            e.kind,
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
                    println!("{}  {}  {}", p.id, p.mode, p.text);
                }
            }
            Cmd::Ls { all } => {
                for i in s.sessions.into_iter().filter(|i| all || !i.archived) {
                    println!(
                        "{}  {:<12} {:<15} {}  {}",
                        i.id, i.state, i.model, i.title, i.path
                    );
                }
            }
            _ => {
                for e in s.entries {
                    print_entry(&e);
                }
                if !s.live.action.is_empty() {
                    println!("{}\n{}", s.live.action, s.live.text);
                }
            }
        }
    } else if !reply.text.is_empty() {
        println!("{}", reply.text)
    } else if !reply.id.is_empty() {
        println!("{}", reply.id)
    }
    for (id, e) in reply.hits {
        println!("{id}  #{}  {}", e.seq, e.text.replace('\n', " "));
    }
    Ok(())
}
