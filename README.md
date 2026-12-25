<img src="assets/cosmos.png" width="80" height="80" alt="Cosmos">

# Cosmos

**Cosmos is a personal agent that can take on engineering work.** Tell Cosmos what you want before picking a repository or opening a coding session. It can delegate to your existing **Codex, Claude Code or Pi** installation, or use **Cell**, the built-in coding agent, and bring the result back to the same chat.

[Download stable](#download) · [Quick start](#quick-start) · [CLI](#cli) · [中文](README.zh.md)

> I’m new to the Atlas project. Ask a coding agent to inspect it read-only. How do I start it locally? Show me the files that explain each step. Don’t install anything, start services or edit files.

**One Personal Agent, multiple project sessions.** Follow a delegation to inspect commands and files, then return to your Personal Agent. The Host runs alongside the checkout, locally or over SSH. Close the desktop window and follow the same session from the CLI. No cloud coordinator or repository sync required.

![Cosmos conversation tree](docs/conversation-tree.png)

**Parallel work in Cell.** Ask Cosmos or a coding session to split a review between read-only explorers. Open the group in the conversation to inspect tools or stop one task; Esc returns to your draft. These tasks stay on the parent Host and never become sidebar sessions. Only the personal agent can delegate lasting sessions through model tools. [Settings and roles](docs/runtime.md#子智能体设置sub-agents) · [Group](docs/subagents/dark-group.png) · [Trace](docs/subagents/tools.png)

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

### Linux desktop installation

Extract the **x86-64 GNU** archive and run `bash install.sh` inside it. Launch **Cosmos** from the applications menu. The installer puts both binaries in `~/.local/lib/io.github.kenwaytis.Cosmos/` and installs the launcher and hicolor icons under `$XDG_DATA_HOME` (default `~/.local/share`). It leaves your CLI on `PATH` alone. You can still run `./cosmos-desktop` directly from the archive directory.

Finish work and close Desktop before reinstalling. Run the same command from a newer archive to refresh binaries and icons, or `bash install.sh uninstall` to remove the installation without deleting your data. In-app updates replace the binary pair, not the launcher. For a shared installation use `sudo bash install.sh --system` under `/usr/local` (remove with `sudo bash install.sh --system uninstall`); upgrade it with the installer. Use one scope only. Check old custom launchers and re-pin Cosmos if needed.

## Quick start

> **Use a trusted project and a non-privileged account.** “Read-only” is an instruction, not a sandbox. Agents and extensions can read and write files and run commands without confirmation. Use OS-level restrictions if you need enforced isolation.

1. **Open Cosmos.** Run Windows Setup or extract a desktop archive. Keep both executables together and launch `cosmos-desktop` (`cosmos-desktop.exe` on Windows). New profiles open your conversation with **Cosmos**. Subsequent launches resume the last session by default.
2. **Connect a chat model.** Set up a local Host provider in **Settings → Model center → Channels & models → Connect provider**. Enter credentials there, never in chat. Check the model before sending. API usage is billed separately from subscriptions. [Account options](#models-and-accounts)
3. **Send the request above.** Replace Atlas with your project name. If it’s unknown or ambiguous, give the Host and absolute path. Review any directory search or registration request in chat. You don’t need to grant full directory access.
4. **Check the answer.** Look for prerequisites, a startup command and evidence such as a README section or package script. If they disagree, ask *“Which command does CI actually use? Cite the workflow file, without running it.”* Open the delegation event to inspect the project session, or track tasks under **Cosmos → Activity** on the right.

**Return to Cosmos or work directly?** Select the avatar card in the sidebar to resume your one conversation with the Personal Agent. Use **+** on a repository to start a project session.

## Models and accounts

Each Host authenticates independently. The model answering your chat and the agent doing project work can differ. Check **Settings → Agent management** on the destination Host and set its delegation policy separately.

- **Cell:** use DeepSeek, OpenAI Responses, Anthropic Messages or a compatible Chat Completions endpoint, including local servers. Enter a base URL and fetch the catalog or add an exact model ID. See [config.example.toml](config.example.toml) for protocols and environment variables. `cosmos init` shows the config path; `cosmos reload` rereads it.
- **ChatGPT subscription:** **Continue with OpenAI** is experimental and separate from OpenAI API billing. Availability depends on your account. Live renewal, revocation and plan limits are [not fully verified](docs/verification.md#native-conversation-timeline).
- **External coding agents:** Codex, Claude Code and Pi use their own CLI credentials, permissions and quotas. `cosmos agents` probes executables, not account access. Only configure trusted binaries. [Installation and adapter limits](docs/runtime.md)

## CLI

**No API key required for this check.** Put the directory containing `cosmos` on `PATH` and run in a trusted checkout. Replace `SESSION_ID` with the ID from `new`. Expect `hello` in the session history. This tests the Host and shell, not model access.

```sh
cosmos --version
cosmos new .
cosmos shell SESSION_ID 'echo hello'
cosmos watch SESSION_ID
```

**With a configured model**, start the same personal workflow from a terminal. For scripts, `models --json` lists routes and `show SESSION_ID --json` exposes session state and metrics. Use `ls` to find the project session ID.

```sh
cosmos models --json
cosmos run --personal 'Delegate a read-only review of Atlas. Cite files for each startup step. No installs, services or edits.'
cosmos ls
cosmos show SESSION_ID --json
cosmos tree SESSION_ID
cosmos export SESSION_ID > transcript.md
```

Each session has an append-only JSONL journal. Branching or moving Head changes conversation context, **not** the working directory. [Conversation tree](docs/conversation-tree.png) · [Session metrics](docs/architecture.md#session-metrics) · [Runtime and peer authorization](docs/runtime.md#通信与授权)

## Privacy and limits

Cosmos fits trusted local and SSH development. It does not isolate untrusted code or provide a multi-tenant execution service.

- **Trust every configured Host.** Personal chat can read public project histories and tool results and delegate across all configured SSH Hosts, including existing entries. Directory approvals are separate from shell and Git permissions. Ordinary project sessions do not gain reverse access to personal chat through delegation.
- **Local storage does not mean offline.** Prompts, files and tool results can be stored in plain text on the Host and sent to providers. Switching providers may share earlier context. Start a fresh session to avoid carrying it over. Desktop loads public images directly, exposing your IP and the URL to the image server.
- **Check costs.** Automatic titles can send the first message separately. Delegated follow-ups can incur charges even with Desktop closed. With a DeepSeek key, Cell sends search queries and fetch URLs to DeepSeek for separate billing, regardless of model. If the key is missing, rejected, out of credit or rate-limited, searches go to Exa’s free, rate-limited MCP service; the project host fetches public pages directly and converts HTML to Markdown.
- **The personal workspace is local.** Cosmos uses [memory and personality files](docs/recollection.md) and a `workspace/` directory under `COSMOS_HOME/personal/`. The agent can consult earlier messages and maintain notes during a conversation. There is no background model extracting memories. Shell commands run as your local user.

## SSH

Verify a trusted OpenSSH alias with `ssh -T -oBatchMode=yes devbox echo ok`. Add it in **Settings → Hosts & connections**. For Linux x86-64/ARM64 or Windows x64 (PowerShell 5.1), leave `binary` unset for automatic deployment. Only the executable is deployed, not checkouts or credentials. Never expose `cosmos connect` as an unauthenticated network service.

```sh
cosmos -H devbox ls
cosmos -H devbox remote --json
```

Use the configured Host name in place of `devbox`. The Host starts on demand; logout policies can stop it. [Deployment](docs/architecture.md#deployment) · [SSH session](docs/ssh-session.png)

**Upgrades:** Desktop checks GitHub at startup and hourly by default. **Settings → Updates** shows the actual running Host. Updating Desktop does not replace SSH daemons. Remote updates default to automatic when idle; ask-first and manual policies are available. Drain tasks, save drafts and back up each profile and external agent store before upgrading. **Pre-0.4.0 data is incompatible** with protocol v4 / log v2 and is not migrated. Follow [recovery instructions](RELEASE.md) before replacing binaries.

## Documentation

[中文使用指南](docs/guide.zh.md) · [Architecture](docs/architecture.md) · [Extensions and skills](docs/extensions.md) · [Context checkpoints](docs/epochs.md) · [Usage and caching](docs/prefix.md) · [Themes](docs/themes.md) · [Gallery](docs/themes/gallery.png)

## Build

Use current stable Rust (edition 2024) and the lockfile. For contributions, include reproduction steps, OS, Host version and relevant tests. Redact credentials and private transcripts. See [CI dependencies](.github/workflows/ci.yml).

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

## Repository

`src/engine.rs` owns admission, queues and cancellation. `src/model.rs` translates provider formats. `src/providers.rs` manages the model catalog and `src/auth.rs` handles credentials. `src/tools.rs` implements file/process effects. `src/store.rs` owns JSONL journals and tree projections. `src/transport.rs` is the only local/SSH split. `src/desktop/` is the GPUI client; `src/main.rs` is the CLI. Black-box tests launch real hosts with temporary state and a deterministic local HTTP fixture.

## License

Apache-2.0. See [LICENSE](LICENSE) and the [Lucide/Feather icon notice](docs/LICENSE-LUCIDE). Cosmos is independent of Pi, herdr, DeepSeek Harness and Zed.
