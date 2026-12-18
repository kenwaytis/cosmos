# Host updates and project directories

**Cosmos 0.9.3** makes the running Host visible, not just the version of the app or SSH relay. **Settings → Updates** separates Desktop downloads and release notes from each Host's version, source build, protocol, missing capabilities and update controls. Desktop release checks now run hourly by default. Host restarts disconnect clients; wait for work to finish. This is not a hot upgrade.

## Project directories

Personal chat can browse and search project directories and add a workspace (`browse_directories`, `search_directories`, `add_workspace`). Review requests in chat. Access is per Host; grant full access only on trusted machines. Directory permissions do not grant shell or Git privileges. See [scope and limits](https://github.com/kenwaytis/cosmos/blob/v0.9.3/docs/runtime.md).

## Upgrade and recovery

1. Finish tasks, save drafts and back up the complete `COSMOS_HOME` on each machine. **Upgrading from before 0.9.2?** Read the [automatic memory migration warning](https://github.com/kenwaytis/cosmos/releases/tag/v0.9.2) first. Old automatic Decisions are not migrated.
2. Verify `SHA256SUMS` and install the matching Desktop and CLI together. Packages are unsigned; macOS is not notarized. Protocol v4 and journal v2 remain. Older clients may lack features or write incompatible data.
3. If an old SSH bridge started the local daemon first (including v0.9.1), use **Update local Host** or run the **new** `cosmos update-host` on that machine with the same profile. It refuses busy or unverifiable shutdowns. Reconnect and check the running version and build. On Linux and Windows a verified copy under `hosts/<arch>` becomes the restart choice for managed bridges. Do not edit `active` or force-kill a writer.
4. Manage actual SSH targets separately under their own policies. For custom binaries or same-version builds that cannot be ordered safely, install a matched pair on the target and run the local procedure there. If a legacy Host lacks idle-only upgrade support, finish work and stop it manually with the matching old client first.

After a new writer is admitted, do not roll back the binary alone. Restore matched binaries and the pre-upgrade profile backup. [中文升级指南](https://github.com/kenwaytis/cosmos/blob/v0.9.3/docs/guide.zh.md#版本与更新) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.9.3/docs/verification.md)
