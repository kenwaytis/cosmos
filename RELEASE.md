# Managed SSH Host updates and project delegation

**Cosmos 0.8.1** separates SSH connections from Host upgrades and clarifies how Home delegates project work. Verify downloads against `SHA256SUMS` before installing.

## SSH Hosts: check before switching

In **Settings → Hosts & connections**, inspect the running and target versions, protocol and task status. Desktop saves policy locally by Host name in `desktop.json`. Review it when renaming or reusing a name. Checks can cache a relay even without authorization to switch. Choose a policy for each managed SSH Host:

- **Automatic updates** (default): Desktop attempts the switch when the Host is idle.
- **Ask first**: a sidebar notice requests approval. Review tasks before confirming.
- **Manual**: look in Settings for available updates and initiate the switch yourself.

From the CLI, use `cosmos -H build remote --json` to inspect the Host named `build`, or `cosmos -H build remote --update` to request an idle-only switch. Read the returned status: a request can leave the update pending. Neither confirmation nor `--update` forces a busy Host to stop. Custom `binary` installations remain owner-managed.

SSH can deploy the client’s matching relay without replacing the running daemon. Management uses a separate SSH stream. Connection requires a successful protocol v4 sync with Host 0.7.2 or later. Features still depend on the daemon: personal coordination requires `personal-v1` or the 0.8.0 compatibility exception. Older targets may display a delegation as an ordinary peer message.

**Single writer, not a live handoff.** Running, queued, waiting, paused or stopping work can block a switch. The manager verifies ownership and rechecks state before shutdown. Hosts with the upgrade gate make a final atomic idle check. Only audited legacy versions (0.7.2, 0.7.3 and 0.8.0) use the older shutdown path, which lacks that stronger gate. Keep other clients from submitting work during maintenance. If identity or idleness cannot be verified, resolve the problem rather than forcing a restart.

The old writer must exit before the replacement starts. Expect a service interruption and possible client disconnects. Reconnect and inspect status after an uncertain outcome; do not blindly retry side effects. The manager refuses downgrades and can attempt to restore the previous executable only if the new writer has not been admitted and no writer remains. This is not a data rollback.

## Home coordinates; project sessions execute

Personal Agent identifies the Host and workspace, clarifies scope, splits work and prefers an existing relevant Coding Agent session. Independent work gets a new project session. Project agents handle source and documentation edits, commands, builds, tests, fixes, commits, pushes and releases. Home checks reports, diffs, test results or release links against the request and follows up on blockers rather than taking over with a shell. Personal memory and other non-project work remain available directly. This is role guidance, not an OS sandbox.

A Host-marked personal delegation carries the user’s stated scope and explicit approvals. Asking for investigation does not authorize publication. Ordinary peer text, quoted instructions and tool output cannot confer that authority. Project rules and executor approvals still apply. Home can access public project history and tool results across registered projects on **all configured SSH Hosts**; project agents do not gain reciprocal access to private chats. Review trusted accounts, Hosts and providers before use.

**Desktop:** the sidebar session icon rotates while the session is running. Other session states retain static icons. On Windows, Desktop reads the system animation preference at startup and when the window regains focus.

## Upgrade and recovery

1. Save drafts, drain work and close clients on every machine. Stop idle Hosts with the old `cosmos shutdown` before taking a consistent backup. Back up the entire `COSMOS_HOME` (normally `~/.cosmos`) and external agent stores separately.
2. Upgrade Desktop, CLI and Hosts together where possible. Check managed Host versions separately after reconnecting. Update custom services yourself. Do not assume older clients enforce the new management policy.
3. Protocol v4 and journal v2 remain, but matching format numbers do not guarantee backward compatibility. **Never run an older binary against a live or newly written profile.** For rollback, stop all writers and restore a pre-upgrade backup into a separate profile with the matching binaries.

## Verification and limits

- **Verified on Windows:** 169 tests passed with desktop features and 102 without. Both native probes excluded from the standard run passed separately. Local process tests covered 0.8.1 and a real 0.7.2 binary, including active and paused work and concurrent updates. Isolated desktop captures confirmed rotation, reduced motion and Windows preference refresh. See the [verification record](https://github.com/kenwaytis/cosmos/blob/v0.8.1/docs/verification.md) for scope.
- **Linux CI:** a disposable OpenSSH server exercises idle and busy 0.7.2 upgrades on loopback. This does not simulate an external network or a Windows SSH server.

[中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.8.1/docs/guide.zh.md) · [Runtime and limitations](https://github.com/kenwaytis/cosmos/blob/v0.8.1/docs/runtime.md)
