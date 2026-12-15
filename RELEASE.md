# Unified Workspace and Interactive Agent Runtime

**Cosmos 0.6.9** lets you adjust work in progress without stopping a tool or waiting for the whole task to finish.

- **[Unified workspace](https://github.com/kenwaytis/cosmos/blob/v0.6.9/docs/workspace-lab/native.png).** The sidebar and custom title bar share one surface around a rounded workspace. Pick a project at the top of a new session. Explore codebase, Debug an issue and Review changes insert editable prompts without sending them.
- **Conversation view.** Preview images, zoom in on details and follow links in Markdown messages.
- **Desktop.** Enter sends at the next step. Ctrl/Cmd + Enter queues a follow-up. Reverse the preference in Settings → General → Conversations.
- **Pending messages.** Recall, reschedule or remove queued inputs. ↑ in an empty editor recalls the latest one. Recalled text and attachments are prepended to the current draft.
- **Runtime.** Cell consumes all steering inputs in Host order. Connected peers can steer by default or request `mode: "follow"`. The CLI keeps `cosmos send` compatible with existing scripts; add `--steer` to opt in.
- **Native agents.** Pi RPC, Codex App Server and Claude Code support in-flight input on compatible versions. See the [delivery details](https://github.com/kenwaytis/cosmos/blob/v0.6.9/docs/runtime.md).

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.6.9/docs/guide.zh.md)

## Upgrade Desktop and Hosts together

1. Finish active tasks, save drafts and close all clients. On **each machine**, stop idle Hosts with the **old** `cosmos shutdown`. Back up the entire `COSMOS_HOME` (default `~/.cosmos`), including configuration, credentials and sessions. Protect these backups. Back up external agents' native stores separately.
2. Install **0.6.9** on both sides. Host Protocol **v4** is incompatible with v3. The session journal stays at v2; older readers cannot replay the new queue timing events. To roll back, restore the backup rather than pointing old binaries at a profile written by the new version.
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
