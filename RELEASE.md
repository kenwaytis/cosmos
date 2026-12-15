# Image Input and ChatGPT Usage Limits

**Cosmos 0.7.1** makes it easier to share screenshots and check ChatGPT subscription limits without leaving a conversation.

- **Image input.** Paste a screenshot or drag image files into the conversation. Click a thumbnail to preview it or × to remove it. With an image-capable model, you can send images without adding text. External CLI agents remain text-only.
- **Subscription limits.** In Cosmos Cell or Codex sessions, click the stacked icon below the composer. Authorize separately with the same ChatGPT account and workspace you use for chat. Cosmos does not read your CLI login. Credentials are stored on the session Host, so only authorize Hosts you trust. Disconnecting does not sign you out of chat.
- **Desktop navigation.** Drag the inner edge of either sidebar to resize it. Session rows and collapsed project badges now show agent status consistently. Copy and fork actions sit below each user message on the right.

Host protocol v4 and journal v2 are unchanged from 0.7.0.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.7.1/docs/guide.zh.md)

## Upgrade Desktop and Hosts together

1. Finish active tasks, save drafts and close all clients. On **each machine**, stop idle Hosts with the **old** `cosmos shutdown`. Back up the entire `COSMOS_HOME` (default `~/.cosmos`), including configuration, credentials and sessions. Protect these backups. Back up external agents' native stores separately.
2. Install **0.7.1** on both sides. Host Protocol **v4** is incompatible with v3. The session journal stays at v2; older readers cannot replay the new queue timing events. To roll back, restore the backup rather than pointing old binaries at a profile written by the new version.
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
