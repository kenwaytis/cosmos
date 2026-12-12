<img src="assets/cosmos.png" width="72" alt="Cosmos mark">

# Cosmos

**Native workspaces for coding agents.** Start a task on the machine that owns the checkout. Close the window, switch networks, or follow the same session from a terminal. No web server, embedded browser or cloud coordinator.

[中文使用指南](docs/guide.zh.md) · [Architecture & protocol](docs/architecture.md) · [Extensions](docs/extensions.md) · [Verification & limits](docs/verification.md)

![Cosmos on Windows with a real local model and a second host connected over loopback SSH](docs/session.png)

The session above shows a local Qwen model fixing a real failing Rust test. [Dark theme](docs/night.png) · [Verification notes](docs/verification.md)

Cosmos is a Rust/GPUI desktop client and a separately installable headless host. It is an early release for trusted machines, not a hosted service. Local projects use exactly the same host and session engine as SSH projects.

- **See the whole room.** Projects are grouped by host. Active sessions float to the top of Overview. Dispatch a prompt to several projects, inspect their progress, or switch without losing your draft.
- **Change direction.** Enter queues a follow-up; Ctrl/Cmd + Enter steers at a tool boundary. Stop leaves pending work intact. Fork at a message, change models, summarize context, or search the original transcript.
- **Four built-in tools.** `read`, `write`, `edit`, `shell`. Add capabilities with executable extensions, Markdown skills, host and project instructions. GUI actions can fill the composer or open a native output panel.
- **Bring the endpoint.** OpenAI Chat Completions-compatible streaming servers, Anthropic Messages and local servers. Configure full URLs, environment keys, additional headers and provider-specific JSON.

## Start here

Keep `cosmos` and `cosmos-desktop` next to each other. On Windows, double-click `cosmos-desktop.exe`. Or add the directory to PATH:

```sh
cosmos init                 # prints the configuration path; does not overwrite it
cosmos desktop              # or just cosmos
```

Settings → **Edit local configuration** opens the TOML editor. The first model is the default. Use a model ID available on your account or change the Local URL and ID to match your server. Set API keys in the environment of **the host process**, before it starts. If it is already running, close clients, finish or stop active sessions, run `cosmos shutdown`, and relaunch from the updated environment. `cosmos reload` rereads TOML, not environment variables. A model is not needed for `!` commands.

```sh
cosmos run --model Local 'Inspect this checkout and explain the test entry points.'
cosmos run --detach 'Investigate the failing tests. Do not edit yet.'
cosmos ls
cosmos watch SESSION_ID
cosmos send SESSION_ID --steer 'Focus on the parser first.'
cosmos export SESSION_ID > transcript.md
```

**Trust model:** the agent and extensions can do anything your OS account can do. No application sandbox, command allowlist, or tool confirmations. Use trusted projects, models, skills and extensions. Prompts, tool arguments, outputs and file content may be sent to the configured provider and persisted in plain text on the host. Never expose `cosmos connect` as an unauthenticated network service.

## SSH

Install only the `cosmos` binary on the remote machine, configure its own models, and verify that `ssh devbox cosmos --version` works non-interactively. Set up the host key and agent/key authentication normally. Add to the **local** config, then reopen the desktop:

```toml
[[hosts]]
name = "build"
ssh = "devbox"                 # ~/.ssh/config alias, including ProxyJump etc.
# binary = ".cargo/bin/cosmos" # simple path, no shell quoting or spaces
# ssh_config = "/absolute/path/to/config"
```

```sh
cosmos -H build browse '~'
cosmos -H build run -p /srv/work/app --detach 'Run the tests and summarize failures.'
cosmos -H build ls
```

Cosmos starts a host on demand, not a login service. For logout survival on hosts with process cleanup policies, run `cosmos serve` under a user service manager. See [deployment notes](docs/architecture.md#deployment). SSH does not copy files, credentials or configuration between machines.

![One task, two independent hosts](docs/dispatch.png)

## Build

Use a current Rust stable toolchain (edition 2024; development used Rust 1.100.1). The GPUI snapshot is pinned to the same version as GPUI Component. SQLite is bundled. Use the lockfile.

```sh
cargo build --locked --release                      # both binaries
cargo build --locked --release --no-default-features --bin cosmos  # host only
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

- Windows: C/C++ build tools and a Windows SDK including `fxc.exe`. If SDK autodetection fails set `GPUI_FXC_PATH` to its full path. The tested Windows toolchain was x86_64 GNU/MinGW with SDK 10.0.26100.0. PowerShell 7 is preferred; Windows PowerShell is the fallback.
- Linux desktop: install the development packages listed in [CI](.github/workflows/ci.yml); provide a Vulkan-capable driver and X11 or Wayland. A headless host needs no graphical stack.
- macOS: Xcode command line tools and the macOS SDK. CI is provided but not evidence of a passing native build.

## Repository

`src/engine.rs` owns admission, queues and cancellation. `src/model.rs` translates providers. `src/tools.rs` implements file/process effects. `src/store.rs` owns SQLite projections. `src/transport.rs` is the only local/SSH split. `src/desktop/` is the GPUI client; `src/main.rs` is the CLI. Black-box tests launch real hosts with temporary state and a deterministic local HTTP fixture.

Apache-2.0. See [LICENSE](LICENSE) and the [Lucide/Feather icon notice](docs/LICENSE-LUCIDE). Cosmos is independent of Pi, herdr, DeepSeek Harness and Zed. No release has been published from this checkout.
