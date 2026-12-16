# Follow delegated work from your chat

**Cosmos 0.8.3** makes it easier to follow a personal agent’s tools and respond to the coding sessions it coordinates.

## One label for consecutive actions

- Cosmos can briefly describe the purpose of a tool call in your language. The highlight moves through the letters while work is active. There is no call counter.
- Expand the label to inspect the individual steps, arguments and outputs. Messages, questions and approvals separate groups. When work ends, the highlight stops and the recorded outcome remains.

## A floating panel for delegated sessions

- The panel stays in place while chat scrolls. Its number counts unfinished project sessions. Sending more instructions to one session does not create another row.
- Sessions awaiting a reply come first. Select one to respond directly. A dot remains when the panel is collapsed. Opening the inspector folds the panel; narrow windows give the inspector the full chat area.
- Finished work stays visible briefly, then only the sidebar switch remains. **Activity → Delivery details** retains the individual receipts. Check project results before treating completion as verification.
- Use **+** for session actions and attachments, `Ctrl/⌘ + K` for search and `Ctrl/⌘ + T` for the conversation tree in coding sessions only. The coding workspace keeps its existing controls.

## Upgrade

Back up `COSMOS_HOME`, finish running work and update Desktop, CLI and Hosts together. No journal rewrite is needed (protocol v4, journal v2). Older calls without a description fall back to tool names. Local updates do not replace SSH daemons. Check `SHA256SUMS` before installing. Packages are unsigned; macOS is not notarized.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.8.3/docs/guide.zh.md) · [Native screenshots and verification](https://github.com/kenwaytis/cosmos/blob/v0.8.3/docs/verification.md) · [Runtime](https://github.com/kenwaytis/cosmos/blob/v0.8.3/docs/runtime.md)
