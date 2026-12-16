# A lasting conversation with Cosmos

**Cosmos 0.8.2** gives the personal agent its own conversation view. The sidebar is for coding projects. Click **Cosmos** in the top left, even with the sidebar collapsed, to pick up the chat you last visited. Project work and background replies do not switch you to a different conversation.

## What to try

- Open the floating avatar. **Chats** keeps a main conversation and independent threads. Search, rename or choose a different main chat before deleting the old one. Drafts, reading positions and panel layouts stay separate from project work.
- Ask Cosmos to coordinate a project and report back. **Activity** links to real project sessions. Cell can deliver distinct messages in one turn and report progress alongside tool calls. Long answers, code, tables, pictures and questions stay together. Other executors can continue using ordinary replies.
- Review shared Markdown in **Memory**. Files can be edited, created, deleted and undone with conflict checks. Wait for personal turns to finish before making changes. Deleting a file does not erase prior messages, summaries or backups.
- In **Settings**, change the display name, avatar, motion, model and reply preference. The avatar is rendered locally in Rust and GPUI. The desktop uses the existing twelve palettes and four interface languages.

## Upgrade and recovery

1. Save work, drain queues, close clients and stop idle Hosts with the old `cosmos shutdown`. Back up the complete `COSMOS_HOME` and any external agent stores. Verify downloaded packages against `SHA256SUMS`. Packages are unsigned; the macOS build is not notarized.
2. Update Desktop, CLI and Hosts together. Local installation does not replace SSH daemons. Review their update policies and trust settings: personal coordination can access public project history and tools on configured Hosts. Automatic follow-ups may incur additional model charges.
3. The first local connection binds an existing personal session, preferring the last one visited. Other conversations stay separate. An empty profile reserves a single draft; opening the welcome does not call a model. The previous new-chat startup option now opens the main conversation. Missing published references require review rather than silent recreation.
4. Protocol v4 and journal v2 remain. Older clients may not understand new tool receipts. Do not downgrade a live profile; restore a pre-upgrade backup separately with matching binaries.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.8.2/docs/guide.zh.md) · [Runtime](https://github.com/kenwaytis/cosmos/blob/v0.8.2/docs/runtime.md) · [Verification and limits](https://github.com/kenwaytis/cosmos/blob/v0.8.2/docs/verification.md) · [Blobatar license](https://github.com/kenwaytis/cosmos/blob/v0.8.2/assets/LICENSE-BLOBATAR)
