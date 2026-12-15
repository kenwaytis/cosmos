# Model center and new sessions

**Cosmos 0.6.5** keeps Model center inside Settings. The top card shows the default for new sessions. Expand a channel on the left and edit the selected model on the right, without opening a second dialog. Save favorites, visibility, context length, reasoning and supported fast mode per model. Changing the default does not rewrite existing conversations.

- **Cleaner model picker.** New profiles no longer enable OpenAI and Local configuration examples. Unused entries from the old template are hidden without rewriting your configuration. To restore one, filter by **Hidden**, select **Enabled** and save. The stock DeepSeek Flash route and its discovered counterpart share one picker entry; saved conversations can still resolve either name.
- **New session workspace.** Start in the centered composer, choose a project from the Host-grouped menu and move into the conversation on first send. The draft stays with its project.

[Model center](https://github.com/kenwaytis/cosmos/blob/v0.6.5/docs/model-lab/settings-native.png) · [Project picker](https://github.com/kenwaytis/cosmos/blob/v0.6.5/docs/new-session/projects.png) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.6.5/docs/guide.zh.md)

## Upgrade Desktop and Hosts together

1. Finish active tasks, save drafts and close all clients. On **each machine**, stop idle Hosts with the **old** `cosmos shutdown`. Back up the entire `COSMOS_HOME` (default `~/.cosmos`), including configuration, credentials and sessions. Protect these backups. Back up external agents' native stores separately.
2. Install **0.6.5** on both sides. Host Protocol **v4** is incompatible with v3. The session journal stays at v2; older turns are treated as Cell history. To roll back, restore the backup rather than pointing old binaries at a profile written by the new version.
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
