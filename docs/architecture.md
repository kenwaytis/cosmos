# Host first

A Cosmos workspace is a directory on one host. A session belongs to one workspace. There is no coordinating cloud account and no replication of model keys. Projects are grouped by their path string, not by Git remote. Two checkouts of one repo are two projects.

```text
GPUI  ──┬─ per-host connection ───── local IPC ───────── cosmos serve ─ SQLite / model / tools
CLI   ──┘                      └─── ssh -T ─ cosmos connect ─ IPC ─ cosmos serve
```

## Decisions and references

- Pi 1.5.0: studied the installed `pi-agent-core/dist/agent-loop.js` (steering vs follow-ups) and `pi-coding-agent/dist/core/session-manager.js` (active branch and compaction). Cosmos consumes priority messages at a complete tool batch boundary. Unlike a branch pointer, a fork materializes its own snapshot. More disk, but no branch invalidation or shared cursor.
- herdr Core: inspected `hc --help`, `hc schema` (SubscribeResult, MachineView, AttachResult) and `hc machine add --help`. In particular, an attachable machine endpoint is distinct from the program it owns. No claim to have reviewed private herdr source. Cosmos reconnects to typed agent history, not terminal screens, and uses an ordered stdio relay instead of a multiplexed PTY protocol.
- DeepSeek Harness desktop 0.2.2-rc.5: installed `@deepseek-ai/dsh-client-ui-session/README.md` and `@deepseek-ai/dsh-session-projection/README.md` distinguish per-view interaction state from committed-log projections. Here, drafts and follow state live in the view; durable history, usage and queue live on the host. No DSH runtime dependency.
- Zed's [conversation view](https://github.com/zed-industries/zed/blob/main/crates/agent_ui/src/conversation_view.rs) and GPUI list source informed variable-height virtualization and tail following. GPUI is provided by the `gpui-pre` snapshot paired with GPUI Component. Cosmos renders its own shell and timeline, with native multiline editing, Markdown and Lucide icons from GPUI Kit.

## Invariants

A process lock serializes host startup. Unix uses a filesystem socket in a private directory. Windows uses an OS named pipe with a random name stored under the current profile. No TCP listener exists in the product. Protect the profile and system login as you would a shell account. No additional application login or tool policy exists.

A short-lived state mutex protects a single SQLite connection and the map of active turns. Each session has at most one worker. Queue insert plus transition to running are transactional. Dequeuing and appending the input are one transaction. Empty-queue detection and removal of the worker share an admission lock. Network requests, shell I/O and file tool work are not awaited while holding the state lock. Independent sessions progress concurrently, while the default tool executor preserves call order. Cosmos serializes file mutations and checks for external changes before replacing a file; this does not lock out other editors or shells.

Every completed message and tool result gets a monotonic sequence number. Transient deltas are coalesced in memory. Partial output on a handled failure is display-only. A hard process failure may lose incomplete output. On next host startup, previously running sessions are marked interrupted and the remaining queue stays paused. A tool invocation without a committed result becomes a synthetic interruption result **only in model context**. Reconnect does not replay mutations. A summary starts a new context projection; the original transcript is still searchable. `context_chars` is a soft serialized-byte budget dropping older whole user turns, not a tokenizer or guarantee that the latest turn fits.

## Wire contract v1

`cosmos connect` reads one UTF-8 JSON value per line and emits one reply in order. No terminal escapes. A request is `[1, request]`; all operations are defined in `src/lib.rs`. For example:

```json
[1,{"op":"sync","id":"","after":0,"revision":0}]
[1,{"op":"new","path":"~/src/app","model":"","title":"Investigate"}]
```

For an existing session, sync with its ID, last received entry sequence and previous revision. A revision match returns no snapshot. Otherwise the response contains the current catalog, queue and live state plus entries after the cursor. On a new connection or focus change reset both cursors. The GUI uses adaptive polling (85 ms while running; 1.2 s idle, plus network time) and independent reconnect backoff per host. It never retries an in-flight mutation automatically. A lost reply is ambiguous; inspect history first. Version mismatch returns an error. The schema is pre-stable; keep client and host on the same release.

## Deployment

`cosmos serve` runs in the foreground. On-demand launches detach on Windows or start a new Unix session. That is not a guarantee against SSH server job objects, logind cleanup, reboot or power loss. For a long-lived Linux host, install the binary under `~/.local/bin` and consider this user service:

```ini
[Unit]
Description=Cosmos agent host
[Service]
ExecStart=%h/.local/bin/cosmos serve
EnvironmentFile=-%h/.config/cosmos/environment
Restart=on-failure
[Install]
WantedBy=default.target
```

Ensure the environment file is private. Stop an existing idle on-demand host before starting a service. Configure the user manager's lifetime according to machine policy. Restart the service for key changes. Deploy updates with all clients closed and no active work. Keep the same profile directory. Windows desktop needs both executables in one folder; Linux headless needs just the CLI and the programs the agent will use.
