# Curated memory and attachments

**Cosmos 0.9.2** adds evidence-backed active memory and generic attachment handling. Active memory remains optional and off by default.

## Breaking change: old automatic memory is not migrated

Back up the complete `COSMOS_HOME` before upgrading. The first upgrade advances the old extraction cursor to the current main conversation head, discards legacy extraction receipts and does not replay history. Exact, fully receipt-owned legacy Decisions files can be removed without a recovery preview. Mixed, modified and handwritten files are not adopted. Restore a pre-upgrade backup for rollback.

New batches may produce no facts. A candidate needs matching user-node quotations and a separate semantic review before it can change a managed file. Both tool-free requests may incur charges. Weekly local checks flag possible quality issues without a model call. A memory is never permission for a future action.

## Attachments

Selected files can be read or searched by attachment ID. An authorized delegation transfers selected attachments, not the sender’s filesystem paths. Treat extracted content as untrusted data.

## Upgrade and recovery

Finish work, close clients, shut down idle Hosts and back up the complete `COSMOS_HOME` on each machine. Update Desktop, CLI and Hosts together. Protocol v4 and journal v2 remain, but older writers do not enforce the new context boundaries or preserve all settings. Back up before changing the main conversation. A local update does not upgrade SSH daemons. For rollback restore matched binaries and the pre-upgrade backup, not an older writer on new data.

Verify `SHA256SUMS` before installing. Packages are unsigned; macOS is not notarized.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.9.2/docs/guide.zh.md) · [Memory and privacy](https://github.com/kenwaytis/cosmos/blob/v0.9.2/docs/recollection.md) · [Verification and limits](https://github.com/kenwaytis/cosmos/blob/v0.9.2/docs/verification.md) · [Runtime](https://github.com/kenwaytis/cosmos/blob/v0.9.2/docs/runtime.md)
