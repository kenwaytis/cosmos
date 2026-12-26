<p align="center"><img src="assets/cosmos.png" width="80" height="80" alt="Cosmos"></p>

# Cosmos

**One personal agent. A conversation you can branch. Work that keeps running when you close the window.**

Cosmos is an open-source, local-first AI coding workspace built with Rust and GPUI. Talk to **Cosmos Agent** across projects. Let it delegate to **Codex, Claude Code, Pi** or **Cell**, the built-in coding agent. Follow the work from the native desktop or CLI, on your machine or over SSH.

[Download](#download) · [Quick start](#quick-start) · [Host architecture](#host-first) · [Inside Cell](#inside-cell) · [CLI](#cli) · [Build](#build) · [简体中文](README.zh.md)

> Why does Atlas pass locally but fail in CI? Have one agent trace the test command and another check the environment. Show me where they diverge. No edits yet.

![Cosmos Agent in the sidebar and three completed Cell subagents grouped inside a project review](docs/subagents/dark-group.png)

## One conversation across projects

**Cosmos Agent stays with you.** Start with a question, even before picking a repository. Cosmos can open a project session, bring the answer back and follow up in that same session. Click a delegation to see the commands behind the answer. Click the Cosmos avatar to come back.

**Memory is Markdown.** Tell Cosmos, “For CI failures, always show me the failing command first.” You can inspect and correct what it remembers in `USER.md`, `MEMORY.md` and project notes under `COSMOS_HOME/personal/`. It can also [look up the original conversation](docs/history.md). No separate model runs in the background to extract [memories](docs/recollection.md).

## Host first

**A session belongs to the machine running your code, not the window you opened it in.** Start a review on a dev box from Desktop, close the window and run `cosmos -H devbox watch SESSION_ID` from a terminal later. As long as the remote Host keeps running, you can rejoin the same live session, tool history and all.

```text
Desktop (GPUI) ─┬─ local IPC ─── Local Host  ── checkout A
CLI ────────────┤
                └─ SSH ───────── Remote Host ── checkout B
```

- **Two clients, one session.** Desktop and the CLI share the Host’s queue, tool execution and JSONL history. Independent sessions run concurrently. Each session processes its own queue in order. Reconnecting never replays commands.
- **Run beside the checkout.** Clients use local IPC or SSH. Credentials stay on their respective Hosts. No repository sync, extra TCP port for Host control or cloud coordinator required.

[Architecture](docs/architecture.md) · [Transport code](src/transport.rs) · [Connect over SSH](#ssh)

## Branch at the moment you changed your mind

Suppose the agent found a version mismatch and suggested upgrading CI. You want to see what pinning the local dependency would look like instead. Press **Ctrl/⌘ + T**, preview the tool result that revealed the mismatch and branch there. Both answers stay in the same session.

![Conversation tree with the active path in orange and the selected node open for preview on the right](docs/conversation-tree.png)

- **Edit without erasing.** Resend an earlier message with its attachments intact. The original question and everything that followed remain on the other branch.
- **Keep the evidence.** Each session is an append-only [JSONL journal](src/store.rs) at `COSMOS_HOME/sessions/v2/<id>.jsonl`. Inspect it with your own tools, search across branches or export the active path as Markdown.
- **Know what moves.** Switching branches changes the agent’s context. It never replays commands or rolls back files. Use Git worktrees for independent edits.

## Files and Git beside the conversation

When the agent suggests a fix, keep its explanation in view and open the right sidebar of a **local project**.

- **File explorer** — Browse the project tree, copy an absolute path or double-click a file to open it in your default app.
- **Git** — Check the current branch, changed files and commit graph. Stage or unstage files individually, then commit the full staged set, including anything staged outside Cosmos.

## Inside Cell

### A Pi-style core you can read

Start with the [coding prompt](src/context.rs) and [tool definitions](src/tools.rs). The everyday loop centers on `read`, `edit`, `write` and `shell`. The prompt identifies the host, shell and working directory. Project instructions come from `AGENTS.md`; [skills and extensions](docs/extensions.md) add project-specific behavior.

### Append-only context for prompt caching

Changing a timestamp at the top of a prompt can invalidate everything after it. Cell records initialization once, leaves the clock out and appends changes to instructions and skills. On a straight run, the next request can reuse the previous input as its prefix.

In the [offline replay test](src/metrics/prefix.rs), **all 25 append steps retained 100% of the previous prefix** across five request formats, including a memory update and a tool result. That measures what Cell preserves. [Cache diagnostics](docs/prefix.md) separately report what the provider actually served from cache. Switching models, branching or compacting can break the match.

### Parallel help without a sidebar full of agents

Cell groups temporary subagents under the turn that started them. Use an **explorer** to inspect code read-only, a **worker** for a scoped change or **default** for general work. Open a [tool trace](docs/subagents/tools.png), stop one task or press **Esc** to return to your draft. The group stays on its parent Host. [External agents](docs/native-subagents.md) keep their own tools and permissions.

### Native UI, small incremental updates

The desktop renders with **GPUI**. Press **Tab** in a coding session to discuss an approach for just the next message. Expand a tool call when you need the details, or collapse the timeline and keep failures and branch points visible. [Browse themes](docs/themes/gallery.png).

The Rust Host can run [without a graphical stack](#build). As a reply streams, it can send just the new text. In a [local sync benchmark](docs/sync-performance.md) with 1,000 sessions and a 100 KiB reply, incremental updates cut serialized traffic from **30.6 MB to 141 KB** compared with full snapshots. The test measures reply updates, excluding initial sync and rendering.

## Quick start

> **Use a trusted checkout and a non-privileged account.** Asking for “no edits” is not a sandbox. Agents and extensions can run commands and change files without confirmation.

1. [Download Desktop](#download). Run Windows Setup or extract the archive, keep both binaries together and launch `cosmos-desktop`.
2. Open **Settings → Model center → Channels & models → Connect provider**. Add a model on the local Host. Enter credentials in Settings, never in chat.
3. Select **Cosmos Agent** and try the CI question above with your own project name or absolute path. For a first run without a known failure, ask: *“How do I run this project’s tests exactly as CI does? Cite the workflow and scripts without running them.”*
4. Open the delegation to check the evidence. To work directly instead, click **+** next to a repository.

## Download

| Platform | Download | Contents |
| --- | --- | --- |
| Windows x64 | [Setup](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-windows-x64-setup.exe) · [ZIP](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-windows-x64.zip) | Desktop, CLI and host |
| Linux x86-64 Desktop | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-linux-x86_64-gnu.tar.gz) | Desktop, CLI and host (GNU) |
| Linux x86-64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-linux-x86_64-musl.tar.gz) | CLI and headless host (musl) |
| Linux ARM64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-linux-aarch64-musl.tar.gz) | CLI and headless host (musl) |
| macOS Apple silicon | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-macos-arm64.tar.gz) | Desktop, CLI and host (not notarized) |

[Latest stable](https://github.com/kenwaytis/cosmos/releases/latest) · [NixOS](docs/nixos.md) · [Upgrade and recovery](RELEASE.md) · [Verification limits](docs/verification.md)

Packages are unsigned. Compare `sha256sum` (Linux), `shasum -a 256` (macOS) or `Get-FileHash` (PowerShell) output with [SHA256SUMS](https://github.com/kenwaytis/cosmos/releases/latest/download/SHA256SUMS) before installing. On Linux, Desktop needs Vulkan and X11 or Wayland.

<details>
<summary>Linux desktop installation and removal</summary>

Extract the **x86-64 GNU** archive and run `bash install.sh` inside it. Launch **Cosmos** from the applications menu. The installer puts both binaries in `~/.local/lib/io.github.kenwaytis.Cosmos/` and installs the launcher and hicolor icons under `$XDG_DATA_HOME` (default `~/.local/share`). It leaves your CLI on `PATH` alone. You can still run `./cosmos-desktop` directly from the archive directory.

Finish work and close Desktop before reinstalling. Run the same command from a newer archive to refresh binaries and icons, or `bash install.sh uninstall` to remove the installation without deleting your data. In-app updates replace the binary pair, not the launcher. For a shared installation use `sudo bash install.sh --system` under `/usr/local` (remove with `sudo bash install.sh --system uninstall`); upgrade it with the installer. Use one scope only. Check old custom launchers and re-pin Cosmos if needed.

</details>

## Models and accounts

The chat model and the coding agent can differ. Each Host has its own credentials and delegation policy under **Settings → Agent management**.

| Runtime | Connection |
| --- | --- |
| Cell | DeepSeek, OpenAI Responses, Anthropic Messages or compatible Chat Completions servers, including local endpoints. See [example configuration](config.example.toml). |
| Codex, Claude Code, Pi | Use the installed CLI’s credentials, permissions and quotas. `cosmos agents` checks executables, not sign-in. [Adapter guide](docs/runtime.md) |
| ChatGPT subscription | **Continue with OpenAI** is experimental and separate from API billing. [Verification limits](docs/verification.md) |

## CLI

**Try the Host without an API key.** Put `cosmos` on `PATH` and run these commands from a trusted checkout. Replace `SESSION_ID` with the ID printed by `new`. Look for `hello` in the history.

```sh
cosmos new .
cosmos shell SESSION_ID 'echo hello'
cosmos watch SESSION_ID
```

**With a model configured**, delegate from the terminal. Replace Atlas with your project, then use `ls` to find its session ID.

```sh
cosmos models --json
cosmos run --personal 'Ask a coding agent how Atlas runs tests in CI. Cite files. No edits or test runs.'
cosmos ls
cosmos show SESSION_ID --json
cosmos tree SESSION_ID
cosmos export SESSION_ID > transcript.md
```

**Explore a different answer.** Pick a node number from `tree` in an idle Cell session. `preview` leaves the active path alone; `branch` switches paths and sends a new message.

```sh
cosmos preview SESSION_ID 7
cosmos branch SESSION_ID 7 'What if we pin the local dependency instead?'
```

## SSH

Verify a trusted OpenSSH alias with `ssh -T -oBatchMode=yes devbox echo ok`. Add it in **Settings → Hosts & connections**. For Linux x86-64/ARM64 or Windows x64 (PowerShell 5.1), leave `binary` unset for automatic deployment. Only the executable is deployed, not checkouts or credentials. Never expose `cosmos connect` as an unauthenticated network service.

```sh
cosmos -H devbox ls
cosmos -H devbox remote --json
```

Use the configured Host name in place of `devbox`. The Host starts on demand; logout policies can stop it. [Deployment](docs/architecture.md#deployment) · [SSH session](docs/ssh-session.png)

## Privacy and limits

- **Trust every Host.** Cosmos Agent can inspect public project histories and tool results and delegate across configured SSH Hosts. Project sessions do not automatically inherit personal memory. Directory approvals do not restrict shell or Git access.
- **Local storage is not offline execution.** Plaintext journals may contain prompts, files and tool output. Providers can receive earlier context when you switch models. Start a fresh session to avoid sharing it. Desktop loads public images directly, revealing your IP to the image server.
- **Check costs and data flows.** Titles and delegated follow-ups can incur charges even with Desktop closed. With a DeepSeek key, Cell sends searches and fetch URLs to DeepSeek for separate billing regardless of model. If the key is missing, rejected, out of credit or rate-limited, searches use Exa’s free, rate-limited MCP service and the Host fetches public pages directly.

<details>
<summary>Updates, remote Hosts and compatibility</summary>

**Upgrades:** Desktop checks GitHub at startup and hourly by default. **Settings → Updates** shows the actual running Host. Updating Desktop does not replace SSH daemons. Remote updates default to automatic when idle; ask-first and manual policies are available. Drain tasks, save drafts and back up each profile and external agent store before upgrading. **Pre-0.4.0 data is incompatible** with protocol v4 / log v2 and is not migrated. Follow [recovery instructions](RELEASE.md) before replacing binaries.

</details>

## Build

Use stable Rust (edition 2024) and the checked-in lockfile. See [CI](.github/workflows/ci.yml) for native dependencies.

```sh
cargo build --locked --bins                                     # Desktop + matching Host
cargo build --locked --release --no-default-features --bin cosmos # headless CLI + Host
cargo test --locked
```

<details>
<summary>Development workflow and platform requirements</summary>

For development, start with `cargo build --locked --bins` so Desktop has a matching `cosmos` Host next to it. After edits confined to `src/desktop/`, run `cargo run --locked --bin cosmos-desktop`. Rebuild both binaries after shared source, dependency or configuration template changes. Local dev builds use incremental compilation; CI does not.

Run `python3 scripts/bench-build.py` to time a clean dev build, a no-op, window title edits and shared source edits. The benchmark checks Host identity and library reuse in a disposable checkout. It requires Git, Python 3 and several GB of temporary space and leaves the working tree's `target` intact.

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

</details>

<details>
<summary>Maintainers: packaging and release checks</summary>

To keep local paths out of published binaries, set `RUSTFLAGS` before building. For example, in PowerShell, when using the default Cargo home:

```powershell
$env:RUSTFLAGS += " --remap-path-prefix=$HOME\.cargo=/cargo --remap-path-prefix=$PWD=/cosmos --remap-path-prefix=$HOME=/build"
```

### Packaging

**Before publication:** cross-build with `cargo zigbuild --locked --release --no-default-features --bin cosmos --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl`. Debug clients use `<target>/<arch>-unknown-linux-musl/release/cosmos` or `<target>/x86_64-pc-windows-msvc/release/cosmos.exe` next to `target/debug`. Set `COSMOS_HOST_DIR` to the absolute `target` directory to opt a release client into the same local development flow. Only point it at trusted builds. Unset it to exercise GitHub delivery. Dev and published binaries use distinct remote paths, not distinct user profiles.

With PowerShell 7.4+ and Inno Setup 6, run `./scripts/package.ps1 -Iscc 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe'` after the Windows release build. Use `-TargetDir` for an alternate Cargo target. Add `-BuildLinux` to rebuild and include both musl Hosts with cargo-zigbuild. Packages and `SHA256SUMS` go in `<target>/dist/v<version>/`.

### Releasing

1. Set the Cargo package version (`X.Y.Z`, `X.Y.Z-alpha.N`, `X.Y.Z-beta.N` or `X.Y.Z-rc.N`), refresh `Cargo.lock`, verify stable asset names and replace `RELEASE.md` with user notes. Its first `# Heading` supplies the release subtitle. Windows string resources keep SemVer; numeric PE revisions are N, 20000+N, 40000+N and 65535 for alpha, beta, RC and stable respectively (0 ≤ N < 20000).
2. Push main and verify the native and static Host CI matrix. Branch and PR checks do not package releases. Preview metadata with `bash scripts/release.sh <version> --check`. Push the **matching** `v<version>` tag only after acceptance. Tag CI validates the builds and installers, assembles six packages plus a common checksum manifest and creates a single release. Prereleases publish automatically with Latest disabled; stable builds retain the draft review step unless the exact approved tag is explicitly marked for publication in `scripts/release.sh`.
3. Verify the public downloads, checksums, Latest and SSH bootstrap. Never replace a published asset or move its tag; increment the version for corrections.

</details>

## Code map

| Follow a request | Source |
| --- | --- |
| Desktop or CLI → local or SSH Host | [GPUI](src/desktop/) · [CLI](src/main.rs) · [Transport](src/transport.rs) · [Live sync](src/live_sync.rs) |
| Personal agent → project session → temporary tasks | [Delegation](src/delegation.rs) · [Engine](src/engine.rs) · [Subagents](src/engine/subagents.rs) |
| Journal → model input → provider | [Store](src/store.rs) · [Context](src/context.rs) · [Request formats](src/model.rs) · [Providers](src/providers.rs) |

[Architecture](docs/architecture.md) · [Context checkpoints](docs/epochs.md) · [Runtime](docs/runtime.md) · [Themes](docs/themes.md) · [中文使用指南](docs/guide.zh.md)

## License

Apache-2.0. See [LICENSE](LICENSE) and the [Lucide/Feather icon notice](docs/LICENSE-LUCIDE). Cosmos is independent of Pi, herdr, DeepSeek Harness and Zed.
