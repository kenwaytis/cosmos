# Personal Agent

**Cosmos 0.8.0** adds Home, a personal assistant alongside the existing project workbench. Start with a request, not a directory. Work in a project directly whenever you prefer.

- **One workspace, many chats.** Home returns to the personal chat you last visited, even if another chat has just woken up. Use the adjacent + for a fresh context. Startup can restore your last page, return Home, open a fresh personal chat or show Overview.
- **Work across projects.** Ask about recent activity, open an existing conversation or delegate in parallel. A task card opens a real, independent session. Add instructions, answer a question or change the next model there; return to the personal chat from the header. Closing a window does not stop the Host.
- **Optional follow-up.** Personal Agent can request a wake on success, failure, completion or an entire group finishing. No wake by default. A wake starts a billable turn in the originating personal chat. The first idle boundary includes work already queued, not subsequent unrelated tasks. Git branch, HEAD and dirty state are observations, not an isolated change set or automatic file transfer.
- **Editable knowledge.** Open the personal workspace from session actions. Edit `AGENTS.md`, `MEMORY.md`, notes, project knowledge and Markdown skills. Bounded Markdown changes have an expandable diff and guarded undo when available. Editing or forgetting a memory does not erase history or backups.
- **CLI:** `cosmos run --personal "Which projects need my attention?"` uses the same Host and role as Desktop. Normal `cosmos run`, `new` and `send` still work independently.

## Important trust change

**Personal chats can coordinate all registered projects on this profile and every configured SSH Host, including existing connections.** They can query public active-branch messages and tool results, start sessions and send work. Review `[[hosts]]` before using Home. Ordinary project agents do not gain this access or a reciprocal link to personal history. These checks are not a sandbox. Agents have your OS account permissions; accessed content can be sent to the selected provider. Use only trusted accounts, profiles and projects.

## Upgrade Desktop, CLI and Hosts together

1. Finish tasks and save drafts. On each machine stop idle Hosts with the old `cosmos shutdown`. Back up the full `COSMOS_HOME` (normally `~/.cosmos`) and external CLI stores separately.
2. Install 0.8.0 on both sides. Host protocol v4 and journal v2 remain; existing v2 conversations are ordinary sessions. Older programs do not understand new task events. **Restore a backup to roll back**, never downgrade a live profile.
3. Managed SSH Hosts upgrade on reconnect; manual services must be upgraded separately. Busy Hosts are not forcibly stopped. Check executor authentication on each machine. Native approval, image input, steering and compaction support vary by adapter.

Automatic follow-up requires the originating Host. Disconnections can delay results. Interrupted jobs and paused queues require inspection; do not blindly retry side effects. The Windows installer and archives are unsigned. Verify the six downloads against `SHA256SUMS`.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.8.0/docs/guide.zh.md) · [Runtime and limitations](https://github.com/kenwaytis/cosmos/blob/v0.8.0/docs/runtime.md) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.8.0/docs/verification.md)
