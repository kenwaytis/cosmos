# Meet Cosmos

**Cosmos 0.9.5** starts with your personal agent. Ask a question without opening a repository, or delegate project work to Cell, Codex, Claude Code or Pi and review the result in the same conversation.

- **Connect your chat model.** The local welcome opens DeepSeek key settings, experimental ChatGPT sign-in or other providers. Use Settings for credentials, never chat. API usage is billed separately from subscriptions. Each Host and external CLI needs its own authentication.
- **Try a draft.** Choose a dinner plan or a project walkthrough, edit it and send when ready. A read-only prompt is not a sandbox. Use trusted projects and restrict OS permissions.
- **Set up later.** Open Project setup for agents, directory access and SSH, or Memory for preferences. Skip and reopen via **+ → Getting started** in the main chat. [Quick start](https://github.com/kenwaytis/cosmos/blob/v0.9.5/README.md#quick-start) · [中文快速开始](https://github.com/kenwaytis/cosmos/blob/v0.9.5/README.zh.md#快速开始)

## Upgrade and recovery

1. Finish tasks, save drafts and back up the complete `COSMOS_HOME` on each machine. **Upgrading from before 0.9.2?** Read the [automatic memory migration warning](https://github.com/kenwaytis/cosmos/releases/tag/v0.9.2) first. Old automatic Decisions are not migrated.
2. Verify `SHA256SUMS` and install the matching Desktop and CLI together. Packages are unsigned; macOS is not notarized. Protocol v4 and journal v2 remain. Older clients may lack features or write incompatible data.
3. If an old SSH bridge started the local daemon first (including v0.9.1), use **Update local Host** or run the **new** `cosmos update-host` on that machine with the same profile. It refuses busy or unverifiable shutdowns. Reconnect and check the running version and build. On Linux and Windows a verified copy under `hosts/<arch>` becomes the restart choice for managed bridges. Do not edit `active` or force-kill a writer.
4. Manage actual SSH targets separately under their own policies. For custom binaries or same-version builds that cannot be ordered safely, install a matched pair on the target and run the local procedure there. If a legacy Host lacks idle-only upgrade support, finish work and stop it manually with the matching old client first.

After a new writer is admitted, do not roll back the binary alone. Restore matched binaries and the pre-upgrade profile backup. [中文升级指南](https://github.com/kenwaytis/cosmos/blob/v0.9.5/docs/guide.zh.md#版本与更新) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.9.5/docs/verification.md)
