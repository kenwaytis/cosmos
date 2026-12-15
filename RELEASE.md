# Local Explorer and Git Sidebar

**Cosmos 0.7.0** adds an optional right sidebar to local projects. Open it from the top right of a session or draft. Drag the left edge to resize it. Desktop remembers its visibility, width and selected tool.

- **Explorer.** Expand directories, see Git status markers and double-click ordinary files to open them with the system default app. Select an entry to copy its absolute path or reveal it in the file manager. The existing executable-file restrictions apply.
- **Source Control.** Inspect the current branch, staged and unstaged changes, untracked files and a graph of up to 80 recent commits. Stage or unstage individual files, then enter a message to commit the entire repository index, including changes staged outside Cosmos.
- **Refresh.** The sidebar refreshes about every five seconds while visible. Use the refresh button for an immediate update. The Git badge counts changed files, not individual edits.

Source control requires Git on PATH. The sidebar is local only; SSH projects, diff previews and remote Git operations are not supported in this release. Host protocol v4 and journal v2 are unchanged from 0.6.9.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.7.0/docs/guide.zh.md)

## Upgrade Desktop and Hosts together

1. Finish active tasks, save drafts and close all clients. On **each machine**, stop idle Hosts with the **old** `cosmos shutdown`. Back up the entire `COSMOS_HOME` (default `~/.cosmos`), including configuration, credentials and sessions. Protect these backups. Back up external agents' native stores separately.
2. Install **0.7.0** on both sides. Host Protocol **v4** is incompatible with v3. The session journal stays at v2; older readers cannot replay the new queue timing events. To roll back, restore the backup rather than pointing old binaries at a profile written by the new version.
3. For managed Windows and Linux SSH Hosts, leave `hosts.binary` unset. Desktop checks the installed Host and, if needed, downloads the matching archive and `SHA256SUMS` from **this tag**, not Latest. It installs only the executable. Busy Hosts are not forcibly stopped. If you use a manual binary or service, upgrade and restart it yourself. Reconnect and check Agent Center on the target machine.
4. `cosmos updates` checks for newer stable builds and never installs an update.

## Downloads and validation

- **Windows x64:** run the per-user setup or extract the ZIP and keep both executables together.
- **Linux x86_64 Desktop (GNU):** extract both executables into the same directory and run `./cosmos-desktop`.
- **Linux x86_64 / ARM64:** the musl archives contain the headless `cosmos` CLI and Host.
- **macOS Apple silicon:** extract the archive, keep the binaries together and run `./cosmos-desktop`. This is a command-line distribution, not a notarized app bundle.

Verify your download against `SHA256SUMS` with `Get-FileHash`, `sha256sum` or `shasum -a 256`. The packages have no publisher signature. Windows x64 Desktop and Linux x86_64 Host have been exercised on real systems. CI builds and tests do not establish interactive macOS Desktop or physical Linux ARM64 deployment compatibility; those remain unverified.

## Known limitations

External CLIs start per turn, not as permanent workers. Native agents control batching. Pi respects its own steering mode. Codex before 0.147.0 and Claude Code before 2.1.119 use follow-ups. External input is text-only; complex approval forms, metrics and interruption behavior vary by tool. Native resume is not guaranteed after a failure, and long handoffs can omit older text. Authenticate external agents yourself on the execution Host; discovery is not proof of account access. Cross-Host grants require editing `peer-hosts.json` on both sides; there is no grant editor yet. Only use trusted accounts and projects: agent tools can change files and execute commands.
