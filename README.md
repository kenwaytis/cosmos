<img src="assets/cosmos.png" width="72" alt="Cosmos mark">

# Cosmos

**v0.9.3 · Host updates and project directories** — Check the actual Host behind every connection and authorize project directories in personal chat. [Stable downloads](https://github.com/kenwaytis/cosmos/releases/latest) · [Upgrade and limitations](RELEASE.md) · [Agent runtime](docs/runtime.md)

**Cosmos is a personal agent with a coding agent harness for local and SSH projects.** Talk to Cosmos without selecting a project, or run coding sessions directly from the native desktop or CLI. Start a task in the desktop app, close the window, and follow the same session from a terminal. The host runs alongside your checkout and keeps the conversation, tool results and queued work in one append-only JSONL file per session. No cloud coordinator is required.

[Download v0.9.3](https://github.com/kenwaytis/cosmos/releases/tag/v0.9.3) · [中文使用指南](docs/guide.zh.md) · [Architecture](docs/architecture.md) · [Extensions](docs/extensions.md) · [Verification & limits](docs/verification.md)

| Platform | Download | Contents |
| --- | --- | --- |
| Windows x64 | [Setup](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/cosmos-windows-x64-setup.exe) · [ZIP](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/cosmos-windows-x64.zip) | Desktop, CLI and host |
| Linux x86-64 Desktop | [tar.gz](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/cosmos-linux-x86_64-gnu.tar.gz) | Desktop, CLI and host (GNU) |
| Linux x86-64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/cosmos-linux-x86_64-musl.tar.gz) | CLI and headless host (musl) |
| Linux ARM64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/cosmos-linux-aarch64-musl.tar.gz) | CLI and headless host (musl) |
| macOS Apple silicon | [tar.gz](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/cosmos-macos-arm64.tar.gz) | Desktop, CLI and host (not notarized) |

**NixOS:** use the static musl CLI/SSH Host or build the native Desktop with Nix. See [NixOS setup and limits](https://github.com/kenwaytis/cosmos/blob/v0.9.3/docs/nixos.md).

Compare the archive hash with [SHA256SUMS](https://github.com/kenwaytis/cosmos/releases/download/v0.9.3/SHA256SUMS) using PowerShell `Get-FileHash` or Linux `sha256sum`. The packages are unsigned. Desktop checks GitHub Releases at startup and every hour by default. Turn this off or check manually under **Settings → Updates**. A green dot beside Settings links directly there. **Update now** downloads and verifies the package against `SHA256SUMS`; **Restart and update** upgrades the local Desktop and CLI/Host. Save drafts before restarting. Finish local tasks first; the update does not cancel them. A local update does not replace remote daemons. See [SSH](#ssh) for per-Host update policies. Use the manual download link if the install directory is not writable.

## What changes in v0.9.3

- **Settings → Updates** shows the actual Host, build, protocol and capabilities. If an old SSH relay started the local Host first, use **Update local Host** or the new `cosmos update-host` after tasks finish. See [safe recovery](RELEASE.md).
- Personal chat can browse, search and register project directories. Review requests in chat or explicitly enable full directory access per trusted Host. [Scope and limitations](docs/runtime.md)

## Core features

- Switch between Cosmos and Engineering without losing your place. Open the workbench to check live sessions and follow task receipts. Search the main timeline or start a temporary chat.
- Use the searchable **Model center** to configure profiles, including multiple profiles for a single provider model. Set independent Cosmos and executor defaults, or pin a choice for one conversation.
- **Memory** manages the Markdown files shared with Cosmos. Active memory is optional, off by default, and sends new main-chat excerpts plus bounded, relevant auto-managed entries to the model you confirm. It may save nothing; a one-off request is not a preference or standing permission. The curated format does not import old Decisions or replay old history. A nonempty candidate batch can incur a second review request. [Memory and privacy](docs/recollection.md)
- **Context** shows current utilization and handoffs. Local idle organization is on by default at 75% after five idle minutes. [How checkpoints work](docs/epochs.md)
- **Usage** shows local request counts, tokens, weighted cache hit rates, model comparisons and per-request diagnostics, not prices. [Prefix stability and reported usage](docs/prefix.md)

See [release notes and recovery instructions](RELEASE.md) and [verification scope](docs/verification.md).

## Cosmos and project work

New profiles open in personal chat. Click the avatar and name at top left or press `Ctrl/⌘ + B` to open the workbench. It lists live and recent project sessions across Hosts. **All projects** opens a project’s most recent session or draft. **Engineering** returns to the last engineering page, or Overview. Agent center and global settings are available without a project. Use arrows or Tab, Enter to select, and Esc to dismiss.

`Ctrl/⌘ + Shift + E` switches spaces. In Engineering, `Ctrl/⌘ + B` toggles the project tree. **Back to Cosmos** returns to the chat you left; the separate unread count opens the latest unread conversation. The workbench badge counts online engineering sessions waiting for input, including questions. Opening a session does not approve anything or start a run.

![Delegated work in the 0.8.3 Linux desktop](docs/pa-083/tasks.png)

Ask *“Which sessions need my answer?”* or *“Continue the dashboard redesign and ask a different agent to review it when the current work finishes.”* For a separate topic, use **Chats → New chat**. The regular project **+** or `Ctrl/⌘ + N` opens a coding session directly. Use the grid button for Overview.

Personal conversations share `COSMOS_HOME/personal/`, not a transcript. Open it from session actions to edit `AGENTS.md`, `MEMORY.md`, `memory/`, `projects/`, `notes/` and `.agents/skills/`. File changes can be inspected and, where available, undone from chat. The CLI uses the same engine:

```sh
cosmos run --personal "Summarize what changed yesterday and what still needs me."
```

**Trust boundary:** Cosmos can read public project history and tool results and delegate on **all** configured SSH Hosts, including those added before 0.8.0. Check your Host list and provider before use. This does not grant project agents access back into Home. The OS account remains trusted, not sandboxed. Agent-selected follow-ups may start additional paid turns while Desktop is closed. No Git checkout is copied between machines.

**Session titles.** Settings → Model center → My models lets you choose a title model, set its reasoning effort or disable automatic titles. By default, a separate request sends the first message text to the session’s Cell model with reasoning off or at the lowest supported level. This can incur additional charges. External agents require an explicit Cell title model.

`cosmos updates` checks GitHub on demand without installing anything. Stable clients see only stable releases. Candidates also see newer prereleases of the same major.minor.patch. Managed SSH selects the exact client tag for the relay, not necessarily for the running daemon.

![Native Conversation Tree showing a different branch without moving Head](docs/conversation-tree.png)

*Windows, sample session. The orange line ends at Head #15. Node #20 is only being previewed.* [Chat timeline](docs/timeline.png) · [Image input](docs/image-session.png) · [Earlier English UI](docs/session.png) · [Diff view](docs/night.png)

## v0.5.0 · Color themes

Open **Settings → Appearance** to choose separate light and dark themes or follow the system. Click a theme to preview it on the current workspace, use ↑/↓ to browse, Enter to save just that slot, or Esc to cancel. **Save & use now** also switches to the corresponding manual mode. Each slot has an optional personal accent.

[All twelve native previews](docs/themes/gallery.png) · [Theme authoring & token reference](docs/themes.md) · [JSON Schema](docs/theme-v1.schema.json) · [Windows verification](docs/verification.md#color-themes)

Import a UTF-8 JSON file or copy a theme from Settings. Edit the copy in `~/.cosmos/themes/` (`COSMOS_HOME/themes/` when overridden). Desktop reloads valid changes and keeps the last good palette during invalid edits. No theme is sent to your Host.

## v0.4.6 · Session Metrics

Click a group below the composer to inspect **[active context](docs/metrics-context.png)**, **[execution time and generation](docs/metrics-performance.png)**, or **[tokens and cache](docs/metrics-usage.png)**. Press Esc, click again or click outside to dismiss. `≈` is an estimate; `—` means unavailable. The Host owns cumulative totals across turns, branches, retries and compaction. The ring follows only the active branch. `cosmos show ID --json` returns the same `metrics` snapshot. See [collection and limits](docs/architecture.md#session-metrics).

![Session metrics](docs/metrics.png)

## v0.4.5 · Automatic SSH Hosts

Add an SSH alias in **Settings → Hosts & connections**. Cosmos connects immediately, checks the Linux target, deploys a verified user-level Host when needed and reconnects to the same sessions. No remote compiler, GitHub access, PATH edit or sudo required. [Setup and limits](#ssh) · [Native deployment](docs/ssh-deploy.png) · [Remote agent session](docs/ssh-session.png)

## v0.4.4 · Windows upgrades and uninstall

Run Setup over an existing v0.4.x installation. It checks the local Host before closing Desktop, so you can still answer pending questions. Save unsent text before accepting **Close and continue**. An idle Host exits automatically. Closing Desktop outside Setup still leaves the Host running.

If tasks are running, retry when ready or cancel. **Force upgrade** / **Force uninstall** requires confirmation. It closes Desktop, requests cancellation and gives the verified local Host 10 seconds to exit before terminating it. File writes can be incomplete and child processes may survive. Silent maintenance never consents to closing Desktop or interrupting tasks; it fails instead. If another CLI or profile holds a file, close it and retry. Only the current profile's Host in the target folder is managed. The installer does not manage SSH Hosts or portable copies.

## v0.4.2 · Ask User and conversation navigation

- `ask_user` pauses a turn for one or more questions. Pick an option, add a custom answer, or type free text. **Submit** sends one tool result, not a new chat message. Collapse the card without losing your work, or return via the prompt above the composer. Completed cards are read-only. Stop cancels the turn.
- The right-edge marks in chat jump to user messages on the current branch. Hover for previews; scroll the rail independently for longer histories.
- **New session** (Ctrl/⌘ + N) opens the current or last project’s existing draft; no Host session until the first send. Use the **+** next to a Host to choose another directory.

Update Desktop, CLI and Hosts together. Cosmos v0.9.3 retains protocol v4 and log v2; older programs may not understand new journal events. Rename extensions called `ask_user` before upgrading. [Release notes](RELEASE.md)

## v0.4.1 · OpenAI subscription prompt caching

The ChatGPT subscription Host now uses the same stable session identifier for HTTP affinity and prompt caching. Compatible with v0.4.0. [Release notes](RELEASE.md)

> **Breaking upgrade from versions before v0.4.0:** quit old clients, wait for jobs, stop each idle Host with its old `cosmos shutdown` and back up the entire profile on every machine. Upgrade Desktop, CLI and SSH Hosts together. Protocol v4 and session format v2 are incompatible. Old JSONL and SQLite data are left in place, not opened, converted or deleted. Use separate profiles to consult older versions.

## v0.4.0 · Context Architecture & Experience Refinement

**Everything is history. Append, don't rewrite.** The hidden first user message captures the agent instructions and project environment once. No clock or Cosmos system/developer prompt. Branches and summaries reuse that message. Changed instructions, skills and extension results append to history. Settings still shows the last request; the composer now shows the cumulative session hit rate.

Project **+** opens one local draft per Host and project. Switch away to hide its row; click **+** to restore its text and images, even after restarting Desktop. Only the first valid send publishes a session. Copy and Conversation Tree actions sit beneath the message. [Light](docs/messages-light.png) · [Dark](docs/messages-dark.png) · [Release notes](RELEASE.md)

The per-user Windows installer creates a Start menu shortcut. Choose a folder, desktop icon and user PATH as needed. Reopen terminals to pick up PATH changes. Uninstall removes the software, not your project or profile. The ZIP remains portable.

## First session

> **Use a trusted checkout and a non-privileged account.** Agents and extensions can read files, write changes and run commands without confirmation or a sandbox. Prompts, file contents and tool results may be sent to your provider and saved in plain text on the host.

**Windows desktop**

1. Extract the ZIP. Keep both executables together and open `cosmos-desktop.exe`.
2. In **Settings → Model center**, select the Host and open **Providers**. Add a compatible or local Chat Completions server by base URL. Fetch its catalog and select models, or enter an exact model ID under **Add models** if the service lacks `/models`. Other supported protocols can be configured in [config.toml](config.example.toml).
3. Choose **Open folder**, select a trusted repository and ask: *Where are the tests, and how do I run them? Do not edit files.* To try the terminal without a model, enter `!git status --short` instead.
4. Add the extracted directory to `PATH`. Run `cosmos ls` to find the session ID, then `cosmos watch SESSION_ID` to follow it after closing the window.

**Try the CLI without an API key**

Extract the archive for your platform and add the directory containing `cosmos` to `PATH`. From a trusted working directory, run the following in PowerShell or a Linux shell. Replace `SESSION_ID` with the ID printed by `cosmos new .`.

```sh
cosmos --version
cosmos new .
cosmos shell SESSION_ID 'echo hello'
cosmos watch SESSION_ID
```

You should see `hello` in the session history. For a remote Windows or Linux host, see [SSH setup](#ssh).

## Working with sessions

- **Monitor projects.** Projects are grouped by host. Active sessions float to the top of Overview. Dispatch a prompt to several projects, inspect their progress, or switch without losing your draft.
- **Control a running session.** The bottom-right button stops the run when the composer is empty and switches to Send with text or images. Enter sends at the next step; Ctrl/Cmd + Enter queues work for after completion. Swap them in Settings → General → Conversations. Hover to recall, change timing or remove a pending message. ↑ in an empty editor recalls your latest queued message. Esc stops the run and preserves pending work. Unsupported adapters show only **After completion**. Fork at a message, change models, summarize context, or search the original transcript.
- **Seven built-in tools.** `ask_user`, `read`, `write`, `edit`, `shell`, `web_search`, `web_fetch`. The last two use DeepSeek standalone APIs, regardless of the selected model. Add capabilities with executable extensions, Markdown skills, host and project instructions. GUI actions can fill the composer or open a native output panel.
- **Choose a provider.** Experimental OpenAI sign-in, DeepSeek API, OpenAI Responses or Chat Completions-compatible streaming servers, Anthropic Messages and local servers. Configure full URLs, environment keys, additional headers and provider-specific JSON.

**Conversation Tree** — press Ctrl/⌘ + T or click the fork icon in the session header. Follow the orange path to Head, click a node to preview it, or use Show process to reveal calls and results. Filter forks, failures or named nodes. Search the visible index by preview text, label or `#ID`. Use `cosmos search` for full message text. `Set as Head` changes the shared path without contacting a model. `Branch from here` sends a new message from the selected node. Neither operation rolls back the working directory. Stop the worker and resolve any paused queue first.

```sh
cosmos tree SESSION_ID
cosmos preview SESSION_ID 7           # read only
cosmos label SESSION_ID 7 'First test' # metadata only; omit the name to clear
cosmos branch SESSION_ID 7 'Try a different fix' # atomically select and enqueue
cosmos jump SESSION_ID 7 --expected 12 # only if Head is still 12; 0 is the root
cosmos send SESSION_ID 'Continue here'
cosmos edit SESSION_ID 1 'Revised question' # resend as a sibling, keeping images
```

## Provider setup

Each host authenticates independently. Use **Model center** for the selected machine, or run `cosmos init` on the host to print its configuration path without overwriting an existing file.

1. **OpenAI (experimental):** choose **Continue with OpenAI** in the desktop app and approve access in your browser. Only models returned for your account are offered under `OpenAI/`. This is separate from OpenAI API billing. A [live Windows session](docs/verification.md#native-conversation-timeline) exercised inference and tool calls. Token renewal, revocation and plan limits were not tested against a live account.
2. For DeepSeek models or web tools, enter a DeepSeek API key and choose **Save key**. This takes precedence over `DEEPSEEK_API_KEY` on the host. Web requests are separately billed, including when a different model invokes them. Search sends the query and Fetch sends the URL to DeepSeek. Web content is untrusted.
3. Open a folder. Use the composer to select a model, supported reasoning level and images. Model changes take effect on the next turn. Switching providers can send the conversation and previous tool results to the new provider; start a new session if that history must stay private. Branches share immutable ancestors in the same session. **Settings → General → Language** overrides system detection (English, 简体中文, 繁體中文, 日本語); `COSMOS_LANG` overrides CLI display. Identifiers, JSON and conversation language are independent of UI language.

### Images and links in chat

Attachments, expanded `read` image results and Markdown images such as `![chart](reports/chart.png)` fit the conversation column. Click an image to enlarge it; click again or press Esc to close. Workspace images must resolve inside the session project. **Public HTTP(S) images load automatically from Desktop**, so the image server can see your IP and the requested URL even in an SSH session. Previews support PNG, JPEG, GIF and WebP (first frame, up to 8 MiB and 24 megapixels).

HTTP(S) links open in your default browser. Click a Markdown file link, a path such as `src/main.rs:42` or a filename in inline code to open it in the local default application. Relative paths start at the session project. Directories open in the file manager. Line suffixes are removed, not passed to an editor. In SSH sessions clicking a path copies it instead of opening a matching local file.

### Configuration and CLI

Open **Settings** from the workbench, the personal inspector, the gear or Ctrl/⌘ + comma. Ctrl/⌘ + F searches the categories, Ctrl + Tab cycles through them and Esc backs out of the current editor or closes Settings. On narrow screens use the category button beside Search. Desktop preferences are saved immediately. **Hosts & connections** manages SSH destinations; new destinations connect on save; reopen Cosmos after edits or removals. **General → Configuration file → Open folder location** opens the local configuration directory in the system file manager. Use an external editor for additional models and extensions. Use `api = "responses"` for an API-key Responses endpoint or `vision = true` for image-capable Chat Completions. The first configured model normally supplies the initial default; the host preference takes precedence. Set `key_env` to an environment variable **name**, never its value. `cosmos reload` rereads TOML; use `cosmos refresh` to rediscover providers. Changing the daemon environment requires an idle `cosmos shutdown` and relaunch. A model is not needed for `!` commands. For manual upgrades (including ZIP and SSH), close old clients and shut down the idle Host before replacing binaries. See [protocol v4](docs/architecture.md#wire-contract-v4).

Settings opens on **Cosmos**. The name, avatar, motion and reply controls share the personal inspector’s saved identity. **Memory** edits the same local files. **Delegation policy** is scoped to the destination Host and is separate from the model answering your own chat.

- **Cosmos → Default model** applies to new personal conversations and conversations that follow Cosmos. In the inspector, **This conversation** changes only the current chat. Choosing a model or setting an effort pins the chat. **Restore inheritance** opts back in. Earlier saved chats and drafts are treated as pinned, not silently redirected. Switching models can send existing context to the new provider.
- **Model center → My models** shows the Host fallback and grouped profiles. Choose **Save** before switching editors. The same provider and model ID can have multiple profiles. Use **Copy as new profile** or add that ID again under **Providers**. A rename preserves session, title and policy references. Profiles share credentials, not settings. Move active references before removal. A desktop can check its own drafts and delegation policies, not those on other computers.
- **Test connection** and **Fetch catalog** check `/models`, not inference. **Test model** sends a real, potentially billable probe with saved settings but no conversation or tools. A custom context window changes compression and the usage percentage; it cannot increase a provider’s capacity. An output token limit is a separate request parameter. Generic Chat Completions does not imply support for reasoning levels or priority service.
- **Agent management → [agent]** overrides the Host fallback for that executor when selected or started without a model. Without an override, external agents keep their native defaults. Explicit session or delegation parameters take precedence over profile settings, then the provider default. **Session actions → Reset model parameters** clears the current route’s overrides. Click the composer’s model or use Ctrl/⌘ + M to search. Hidden models remain usable in existing manual sessions; disabled models do not.

Use matching binaries on both ends for new controls. Older Hosts advertise neither profile nor default-routing support. Back up the whole profile before changing binaries; older writers do not preserve new fields. For rollback restore a matching backup.

Use the model names returned by your own host. The examples below assume the corresponding providers are configured.

```sh
cosmos models --json
cosmos run --model DeepSeek --image ./assets/cosmos.png 'Describe this icon.'
cosmos set SESSION_ID effort high
cosmos run --model Local 'Inspect this checkout and explain the test entry points.'
cosmos run --detach 'Investigate the failing tests. Do not edit yet.'
cosmos ls
cosmos watch SESSION_ID
# CLI scripts still default to follow-up; opt in to next-step delivery.
cosmos send SESSION_ID --steer 'Focus on the parser first.'
cosmos export SESSION_ID > transcript.md
```

## SSH

**v0.8.1:** Under **Settings → Hosts & connections**, choose **Automatic updates** (default, when idle), **Ask first** (sidebar notice and approval) or **Manual** (initiate from Settings). For an SSH Host named `build`, inspect with `cosmos -H build remote --json` or request an idle-only switch with `cosmos -H build remote --update`. Check the result for pending work. Custom `binary` paths are managed externally.

A matching relay can talk to an older daemon after a protocol v4 sync (minimum Host 0.7.2). That does not grant newer capabilities. The manager refuses downgrades and skips switches when it cannot verify ownership or idleness. Legacy shutdown checks are weaker: keep other clients from submitting work during maintenance. Only one Host may write the profile; the old writer must exit first. Switching restarts the service and may disconnect clients.

**Before upgrading**, drain work, close clients, stop each idle Host and back up the entire `COSMOS_HOME` plus external agent stores on each machine. Never downgrade a live profile. Restore a pre-upgrade backup separately with its matching binaries if you need to revert.

Never expose `cosmos connect` as an unauthenticated network service. Use a trusted host. Verify `ssh -T -oBatchMode=yes devbox echo ok` with your normal OpenSSH host keys and agent/key authentication. For Windows x64 (Windows PowerShell 5.1) or Linux x86-64/ARM64, leave `binary` unset. Windows needs a private profile, not a junction, and does not need WSL. The client downloads its **own release** from GitHub only on demand, checks SHA256SUMS and streams the Host over SSH to `~/.cosmos/hosts/` (or the remote `COSMOS_HOME/hosts/`). Keep model credentials on the remote computer. Configure in Settings, or append to the **local** config and reopen Desktop:

```toml
[[hosts]]
name = "build"
ssh = "devbox"                 # ~/.ssh/config alias, including ProxyJump etc.
# binary = ".cargo/bin/cosmos" # optional manual override; disables automatic deployment
# ssh_config = "/absolute/path/to/config"
```

```sh
cosmos -H build browse '~'
cosmos -H build run -p /srv/work/app --detach 'Run the tests and summarize failures.'
cosmos -H build ls
```

Cosmos starts a host on demand, not a login service. For logout survival on hosts with process cleanup policies, run `cosmos serve` under a user service manager. See [deployment notes](docs/architecture.md#deployment). Deployment transfers only the executable, not projects, credentials or configuration. Busy Hosts are never forced to stop. Use Retry after fixing SSH, permission or connectivity problems.

[Screenshot: dispatching a task to a local project and a loopback SSH host (v0.1)](docs/dispatch.png)

## Build

Use a current Rust stable toolchain (edition 2024; development used Rust 1.100.1). To keep local paths out of published binaries, set `RUSTFLAGS` before building. For example, in PowerShell, when using the default Cargo home:

```powershell
$env:RUSTFLAGS += " --remap-path-prefix=$HOME\.cargo=/cargo --remap-path-prefix=$PWD=/cosmos --remap-path-prefix=$HOME=/build"
```

The GPUI snapshot is pinned to the same version as GPUI Component. Use the lockfile.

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

### Packaging

**Before publication:** cross-build with `cargo zigbuild --locked --release --no-default-features --bin cosmos --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl`. Debug clients use `<target>/<arch>-unknown-linux-musl/release/cosmos` or `<target>/x86_64-pc-windows-msvc/release/cosmos.exe` next to `target/debug`. Set `COSMOS_HOST_DIR` to the absolute `target` directory to opt a release client into the same local development flow. Only point it at trusted builds. Unset it to exercise GitHub delivery. Dev and published binaries use distinct remote paths, not distinct user profiles.

With PowerShell 7.4+ and Inno Setup 6, run `./scripts/package.ps1 -Iscc 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe'` after the Windows release build. Use `-TargetDir` for an alternate Cargo target. Add `-BuildLinux` to rebuild and include both musl Hosts with cargo-zigbuild. Packages and `SHA256SUMS` go in `<target>/dist/v<version>/`.

### Releasing

1. Set the Cargo package version (`X.Y.Z`, `X.Y.Z-alpha.N`, `X.Y.Z-beta.N` or `X.Y.Z-rc.N`), refresh `Cargo.lock`, update download links and replace `RELEASE.md` with user notes. Its first `# Heading` supplies the release subtitle. Windows string resources keep SemVer; numeric PE revisions are N, 20000+N, 40000+N and 65535 for alpha, beta, RC and stable respectively (0 ≤ N < 20000).
2. Push main and verify the CI matrix and package checks. Preview metadata with `bash scripts/release.sh <version> --check`. Push the **matching** `v<version>` tag only after acceptance. CI validates the builds, assembles six packages plus a common checksum manifest and creates a single release. Prereleases publish automatically with Latest disabled; stable builds retain the draft review step unless the exact approved tag is explicitly marked for publication in `scripts/release.sh`.
3. Verify the public downloads, checksums, Latest and SSH bootstrap. Never replace a published asset or move its tag; increment the version for corrections.

## Repository

`src/engine.rs` owns admission, queues and cancellation. `src/model.rs` translates provider formats. `src/providers.rs` manages the model catalog and `src/auth.rs` handles credentials. `src/tools.rs` implements file/process effects. `src/store.rs` owns JSONL journals and tree projections. `src/transport.rs` is the only local/SSH split. `src/desktop/` is the GPUI client; `src/main.rs` is the CLI. Black-box tests launch real hosts with temporary state and a deterministic local HTTP fixture.

Apache-2.0. See [LICENSE](LICENSE) and the [Lucide/Feather icon notice](docs/LICENSE-LUCIDE). Cosmos is independent of Pi, herdr, DeepSeek Harness and Zed.
