# Simpler session controls

**Cosmos 0.6.3** removes session archiving, the sidebar archive button and the archive visibility setting. Previously archived sessions return to the regular list with their history intact. `cosmos ls` now lists every session without `--all`.

The sidebar footer now has a single left-aligned **Settings** button. Switch between light, dark and system modes in **Settings → Appearance**.

Session actions no longer include **Working tree changes** or **Draft a review request** by default. Cosmos ignores the two unchanged entries in older profiles without rewriting `config.toml`. Custom extensions still work.

## Themed window controls on Windows and Linux

Cosmos draws its own title bar on Windows and Linux. Minimize, maximize/restore and close are always at the top right, including on GNOME Wayland. Drag the title bar to move the window or double-click to toggle maximization. The controls follow the active theme.

## Windows and Linux SSH Hosts

Cosmos can deploy a Host to Windows x64 over OpenSSH as well as Linux x86_64 and ARM64. Add an SSH alias in **Settings → Hosts & connections** and leave `binary` unset. Windows needs Windows PowerShell 5.1 and a private profile, not WSL, Rust or a desktop installation.

The client verifies the matching ZIP or tarball, transfers only the Host, and checks its digest, version and protocol before use. Reconnects reuse valid builds. Only idle, older managed Hosts are asked to shut down. Windows SSH servers may end background processes at logout; use a persistent service if work must survive a disconnect.

Cosmos has grown from a single coding agent into a multi-agent development environment. Start a task with one agent, ask another to review it, then return to the first without copying a transcript between tools. Cosmos owns the conversation; each agent keeps its own execution environment.

## Working with agents

- **Four native executors.** Use the built-in Cosmos Cell, Pi over RPC, Codex via its app-server, or Claude Code over bidirectional Stream JSON. Open **Agent Center** on the selected Host to check installed tools and discover models. Choose the executor and model for the next turn in the composer. The current turn continues unchanged.
- **One conversation, independent branches.** Switch agents within a session. When possible, Cosmos resumes the agent's native session and hands over only the new visible context. Editing, jumping or forking clears resume points so a sibling branch's conversation doesn't follow you. This does **not** roll back files: use separate worktrees for independent edits.
- **Direct communication.** Use **@** to link sessions. Agents can read a linked session's active branch, send messages, wait for replies or start a separate session without a central coordinator. A link grants two-way access to visible history, including tool output. Only link trusted sessions.
- **Cross-Host collaboration.** Configure explicit session-pair grants to let agents on different Hosts collaborate over SSH. Adding an SSH destination by itself grants no agent access. The Host keeps working when you close Desktop.
- **One workspace.** Follow streaming replies, tool activity, supported approvals, questions, queued inputs and stops in the same timeline. Session metrics and the conversation tree remain available across switches. Settings → Appearance includes the 12 built-in themes introduced in 0.5, separate light/dark preferences, accent colors and live reloading of local JSON themes.

[Agent Center](https://github.com/kenwaytis/cosmos/blob/v0.6.3/docs/runtime/agent-center.png) · [Conversation](https://github.com/kenwaytis/cosmos/blob/v0.6.3/docs/runtime/conversation.png) · [Runtime and SSH grants (中文)](https://github.com/kenwaytis/cosmos/blob/v0.6.3/docs/runtime.md) · [Theme guide](https://github.com/kenwaytis/cosmos/blob/v0.6.3/docs/themes.md)

## Upgrade Desktop and Hosts together

1. Finish active tasks, save drafts and close all clients. On **each machine**, stop idle Hosts with the **old** `cosmos shutdown`. Back up the entire `COSMOS_HOME` (default `~/.cosmos`), including configuration, credentials and sessions. Protect these backups. Back up external agents' native stores separately.
2. Install **0.6.3** on both sides. Host Protocol **v4** is incompatible with v3. The session journal stays at v2; older turns are treated as Cell history. To roll back, restore the backup rather than pointing old binaries at a profile written by the new version.
3. For managed Windows and Linux SSH Hosts, leave `hosts.binary` unset. Desktop checks the installed Host and, if needed, downloads the matching archive and `SHA256SUMS` from **this tag**, not Latest. It installs only the executable. Busy Hosts are not forcibly stopped. If you use a manual binary or service, upgrade and restart it yourself. Reconnect and check Agent Center on the target machine.
4. `cosmos updates` checks for newer stable builds and never installs an update.

## Downloads and validation

- **Windows x64:** run the per-user setup or extract the ZIP and keep both executables together.
- **Linux x86_64 Desktop (local GNU build):** extract both executables into the same directory and run `./cosmos-desktop`.
- **Linux x86_64 / ARM64:** the musl archives contain the headless `cosmos` CLI and Host.
- **macOS Apple silicon:** extract the archive, keep the binaries together and run `./cosmos-desktop`. This is a command-line distribution, not a notarized app bundle.

Verify your download against `SHA256SUMS` with `Get-FileHash`, `sha256sum` or `shasum -a 256`. The packages have no publisher signature. Windows x64 Desktop and Linux x86_64 Host have been exercised on real systems. CI builds and tests do not establish interactive macOS Desktop or physical Linux ARM64 deployment compatibility; those remain unverified.

## Known limitations

External CLIs start per turn, not as permanent workers. Native Steer is incomplete: mid-turn input for external agents is queued for the next turn. External input is text-only; complex approval forms, metrics and interruption behavior vary by tool. Native resume is not guaranteed after a failure, and long handoffs can omit older text. Install, update and authenticate external agents yourself on the execution Host; discovery is not proof of account access. Cross-Host grants require editing `peer-hosts.json` on both sides; there is no grant editor yet. Only use trusted accounts and projects: agent tools can change files and execute commands.
