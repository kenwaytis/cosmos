# Two workspaces, shared memory and transparent usage

**Cosmos 0.9.0** separates personal chat from engineering work. It also separates long-term Markdown memory from the short-term context used to answer your next message. Open **Settings** (`Ctrl/⌘ + ,`) from either workspace, even without a project.

## Move between conversations and projects

- New profiles start in Cosmos. Click your avatar or press `Ctrl/⌘ + B` for the workbench: live tasks, sessions waiting for input, recent work by Host, projects, agents and settings. In Engineering the shortcut toggles the project tree. Use `Ctrl/⌘ + Shift + E` to switch spaces. The last engineering page and unread personal conversations have separate destinations.
- Follow task receipts in chat and open their actual sessions without losing your draft. Search the main timeline by topic, text, date, task or message number. Jumping to history does not rewind the working context; quoting inserts a draft.
- **Temporary chat** sends only its temporary text to the chosen model, with no tools, memory, title or saved conversation. Usage metadata is counted. The provider may charge for or retain requests.

## Choose how models are used

- Search settings, browse a provider catalog and create independent profiles for the same model. Profiles share a transport, not context limits, output limits or reasoning settings. Testing a catalog does not run inference; **Test model** can incur charges.
- Set separate defaults for Cosmos, the Host and individual coding agents. A manual selection pins the conversation; restore inheritance to follow the default again. Existing saved conversations are not silently rerouted. Review delegation routes separately. Changing providers may send existing context to another destination.

## Manage memory and context

- **Memory** searches, previews, edits and moves the Markdown documents shared with Cosmos. Keep the pinned `MEMORY.md` concise. Cosmos maintains links separately from handwritten content. The main Cell conversation starts with a bounded index and can search and read documents when needed. No automatic keyword injection. Documents do not grant permissions.
- **Active memory is off by default.** Confirm the model, destination, reasoning level where supported and minimum interval (default 30 minutes). Only new main-chat excerpts are eligible. This sends data to the selected provider and may cost money. There is no daily quota. Switching it off preserves existing files. Older experimental opt-ins do not carry over. Check the temporary update receipt above the composer.
- **Context** shows the effective window when known, the last handoff and an estimated breakdown. Local idle organization defaults to 75% and five minutes, once per new conversation activity. Keep recent turns automatically or choose a count. Organize now without another model call, or confirm a reset to start fresh. History, long-term files and delegated tasks remain. Window protection stays on even if idle organization is off. External runtimes manage their own context.

## Inspect usage, not prices

**Usage** filters local Cosmos, memory and coding requests by time, model and provider. Explore hourly or daily stacks, compare models and configurations and expand request diagnostics. Weighted cache hits use reported counters, not local prefix similarity. Unknown counters are not zeros. External runtimes may expose only turn-level information. The local usage log starts with this version and contains metadata, not request bodies.

## Upgrade and recovery

Finish work, close clients, shut down idle Hosts and back up the complete `COSMOS_HOME` on each machine. Update Desktop, CLI and Hosts together. Protocol v4 and journal v2 remain, but older writers do not enforce the new context boundaries or preserve all settings. Back up before changing the main conversation. A local update does not upgrade SSH daemons. For rollback restore matched binaries and the pre-upgrade backup, not an older writer on new data.

Verify `SHA256SUMS` before installing. Packages are unsigned; macOS is not notarized.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.9.0/docs/guide.zh.md) · [Memory and privacy](https://github.com/kenwaytis/cosmos/blob/v0.9.0/docs/recollection.md) · [Verification and limits](https://github.com/kenwaytis/cosmos/blob/v0.9.0/docs/verification.md) · [Runtime](https://github.com/kenwaytis/cosmos/blob/v0.9.0/docs/runtime.md)
