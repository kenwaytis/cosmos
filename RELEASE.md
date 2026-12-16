# Choose how Cosmos delegates work on each Host

**Cosmos 0.8.4** lets you choose which agent and model handle new tasks on each local or SSH Host. For example, send small edits to one model and reserve another for deep debugging.

## Delegation policy

- Open **Settings → Delegation policy** in the personal chat inspector. Choose **Default** to keep the executor’s defaults, **Fixed** for one agent and model, or **Auto** to set a route for each task tier: Lightweight, Regular and Complex. Inherit reasoning effort or select a supported level.
- Cosmos is instructed to start fresh for new work and send corrections to the original session while the task is in progress. Changing a policy does not reroute follow-ups or manual coding sessions. An explicit user choice of agent and model takes precedence.
- Hover over a task to compare its tier and route with the reported model and reasoning parameter. Missing evidence is shown as unknown. A completed task still needs review.

## Chat and navigation

- The pinned Cosmos contact previews the latest message and takes you to unread replies. Time separators and a message count on **Jump to latest** help you catch up. Right-click a bubble to copy or quote it. Search older paths in read-only **Chat history**.
- Expand grouped task reports to check individual outcomes. The task list fits beside the conversation; when space is tight, select the compact summary to open **Activity**.
- Personal and coding workspaces share a sidebar width. **Overview** sits beside search. Each project on each Host shows five sessions at a time; **Show more** expands that list, and selecting a deeper session reveals it automatically.
- On Linux, local personal replies can preview images from private Cosmos scratch directories. These previews do not grant remote file access or attach the image to model requests.

## Upgrade and SSH compatibility

Finish active work and back up `COSMOS_HOME` before upgrading. Protocol v4 and journal v2 remain unchanged. Update Desktop, CLI and both the originating and destination Hosts for routing. A local update does not replace remote daemons. Older Hosts that already support personal delegation can still accept ordinary starts. A pinned route or explicit reasoning level requires routed-start support; unsupported requests fail instead of silently falling back. Recheck the Host, model and credentials if a saved route stops working. Restore a backup rather than running an older writer on updated data.

Check `SHA256SUMS` before installing. Packages are unsigned; macOS is not notarized.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.8.4/docs/guide.zh.md) · [Verification and limits](https://github.com/kenwaytis/cosmos/blob/v0.8.4/docs/verification.md) · [Runtime](https://github.com/kenwaytis/cosmos/blob/v0.8.4/docs/runtime.md)
