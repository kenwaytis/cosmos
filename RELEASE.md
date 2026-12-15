# Manage Sessions from the Sidebar

**Cosmos 0.7.2** adds two actions to saved sessions in the left sidebar. Hover over a row to reveal them in place of the timestamp.

- **Rename** with the pencil, then press Enter or click Save. Editing another session leaves your current conversation open.
- **Delete** with the trash icon. Check the session title, Host and project before confirming. This permanently removes the session history, including its branches, but does not delete project files. Deleting the active session returns you to the workspace overview.
- **Deletion safeguards.** Stop active work, clear queued messages and disconnect linked sessions first. If new messages arrive while the confirmation is open, review the session and try again.

Host protocol v4 and journal v2 are unchanged. Deletion requires a 0.7.2 Host.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.7.2/docs/guide.zh.md)

## Upgrade Desktop and Hosts together

1. Finish active tasks, save drafts and close all clients. On **each machine**, stop idle Hosts with the **old** `cosmos shutdown`. Back up the entire `COSMOS_HOME` (default `~/.cosmos`), including configuration, credentials and sessions. Protect these backups. Back up external agents' native stores separately.
2. Install **0.7.2** on both sides. Host Protocol **v4** is incompatible with v3. The session journal stays at v2; older readers cannot replay the new queue timing events. To roll back, restore the backup rather than pointing old binaries at a profile written by the new version.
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
