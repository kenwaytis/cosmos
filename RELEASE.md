# Task activity and NixOS support

**Cosmos 0.9.1** makes it easier to follow parallel tasks and adds a path for running Cosmos on NixOS.

## Follow each task

- The activity panel and chat cards share a timer for each receipt. When one task waits for a reply, its timer pauses independently of other tasks.
- **Current** keeps alerts visible until you acknowledge them. Acknowledgement survives a restart but does not hide a new failure. It does not resolve the underlying problem. Open **Activity history** to page through past work.
- Topic lists no longer refresh on unrelated history updates, reducing flicker while work continues.

## Active memory

When a write is in progress, active memory waits for the lock and rechecks consent before reusing an extraction result. Active memory remains optional and off by default.

## NixOS

Use the static musl CLI/Host for SSH. Bootstrap now finds NixOS system tools even with a minimal login PATH. For a native Desktop, build from source with Nix instead of using the generic GNU archive. Older nixpkgs can use a Rust 1.100 toolchain for Desktop. See [setup and requirements](https://github.com/kenwaytis/cosmos/blob/v0.9.1/docs/nixos.md).

SSH and native CLI and Desktop builds were exercised on x86-64 NixOS, with Desktop under Xvfb. This does not establish Wayland or physical ARM64 compatibility.

## Upgrade and recovery

Finish work, close clients, shut down idle Hosts and back up the complete `COSMOS_HOME` on each machine. Update Desktop, CLI and Hosts together. Protocol v4 and journal v2 remain, but older writers do not enforce the new context boundaries or preserve all settings. Back up before changing the main conversation. A local update does not upgrade SSH daemons. For rollback restore matched binaries and the pre-upgrade backup, not an older writer on new data.

Verify `SHA256SUMS` before installing. Packages are unsigned; macOS is not notarized.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.9.1/docs/guide.zh.md) · [Memory and privacy](https://github.com/kenwaytis/cosmos/blob/v0.9.1/docs/recollection.md) · [Verification and limits](https://github.com/kenwaytis/cosmos/blob/v0.9.1/docs/verification.md) · [Runtime](https://github.com/kenwaytis/cosmos/blob/v0.9.1/docs/runtime.md)
