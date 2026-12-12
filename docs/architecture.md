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

A process lock serializes host startup. Unix uses a filesystem socket in a private directory. Windows uses an OS named pipe with a random name stored under the current profile. Host control uses no TCP listener. During an explicit OpenAI sign-in the desktop alone temporarily listens on a random 127.0.0.1 port for the OAuth redirect. Protect the profile and system login as you would a shell account. No additional application login or tool policy exists.

A short-lived state mutex protects a single SQLite connection and the map of active turns. Each session has at most one worker. Queue insert plus transition to running are transactional. Dequeuing and appending the input are one transaction. Empty-queue detection and removal of the worker share an admission lock. Network requests, shell I/O and file tool work are not awaited while holding the state lock. Independent sessions progress concurrently. Within one reply, up to four adjacent `read` calls may overlap. The host waits for each batch before starting any other tool; shell commands, mutations, extensions and billed requests remain ordered. Results are journaled on completion and joined to the original call order by ID for presentation and model history. Cosmos serializes file mutations and checks for external changes before replacing a file; this does not lock out other editors or shells.

Every completed message and tool result gets a monotonic sequence number. Transient deltas are coalesced in memory. Partial output on a handled failure is display-only. A hard process failure may lose incomplete output. On next host startup, previously running sessions are marked interrupted and the remaining queue stays paused. A tool invocation without a committed result becomes a synthetic interruption result **only in model context**. Reconnect does not replay mutations. A summary starts a new context projection; the original transcript is still searchable. The active projection starts with the latest summary, its retained tail and all newer messages. Automatic handoffs use a soft budget (80% of the effective token window, capped by an explicit `context_chars` estimate), prior measured usage, tool and image costs, and bounded overflow recovery. Estimates are not a tokenizer. Oversized single inputs can still fail. The host keeps image bytes and opaque replay data in the journal, not in incremental snapshots. Snapshots expose image counts as null placeholders, plus visible reasoning text and reported usage.

## Provider boundaries

- [OpenAI OSS registration](https://developers.openai.com/siwc/token-sharing-open-source/sign-in.md) uses Cosmos's own host UUID, state, nonce, PKCE and issued client per registration. The host verifies RS256 via issuer JWKS and checks identity and granted scopes. [Session renewal](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions.md) is serialized and independent of turn cancellation. Tokens, channel keys and model defaults are stored only on the selected host: DPAPI on Windows, owner-only atomic file in a private directory on Unix. No cross-host credential sync. A GUI-initiated remote key save or callback travels over the selected SSH connection. Host and OS account are trusted, not isolated from their tools.
- [Models and inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference.md): public OpenAI `/v1/models` and `/v1/responses`, not the consumer chat backend. Only listed slugs; account fields override [Codex model metadata](https://raw.githubusercontent.com/openai/codex/rust-v0.177.3/codex-rs/models-manager/models.json) and matching Pi catalog output caps. Metadata grants no access. Ordinary efforts exclude harness-specific modes. [Preview restrictions](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations.md) require stateless streamed input; function tools use the `cosmos` namespace. Only `response.completed` admits effects. Same-account/model replay retains encrypted reasoning and output items; switching uses portable text, calls and results. Usage headers are not a quota estimate.
- [DeepSeek discovery](https://api-docs.deepseek.com/api/list-models.md), [thinking](https://api-docs.deepseek.com/guides/thinking_mode.md) and [vision](https://api-docs.deepseek.com/guides/vision.md): send same-model reasoning with tools, including non-tool assistant turns. [Standalone Search & Fetch](https://api-docs.deepseek.com/guides/search/) always post to `/v1/tools/search` and `/v1/tools/fetch` on DeepSeek. Results are tool data, not instructions. The client never supplies the credential to a model as a tool argument.


## Wire contract v1

`cosmos connect` reads one UTF-8 JSON value per line and emits one reply in order. No terminal escapes. A request is `[1, request]`; all operations are defined in `src/lib.rs`. For example:

```json
[1,{"op":"sync","id":"","after":0,"revision":0}]
[1,{"op":"new","path":"~/src/app","model":"","title":"Investigate"}]
```

For an existing session, sync with its ID, last received entry sequence and previous revision. A revision match returns no snapshot. Otherwise the response contains the current catalog, queue and live state plus entries after the cursor. On a new connection or focus change reset both cursors. The GUI uses adaptive polling (50 ms while running; 1.2 s idle, plus network time) and independent reconnect backoff per host. It never retries an in-flight mutation automatically. A lost reply is ambiguous; inspect history first. Version mismatch returns an error. The schema is pre-stable; keep client and host on the same release.

### Conversation projection

`live.draft` is the next journal entry, not a second transcript. The provider adapter records first-seen blocks as UTF-8 byte ranges in the answer or visible reasoning, or slots into the ordered `calls` array. Argument deltas update their own slot. A draft and its committed entry share block positions and timestamp. Commit and removal of the draft share the snapshot lock. `live.tools` contains running output by call ID; completing a call replaces its live value with a result entry under the same lock. A handled interruption preserves a display-only partial; unfinished calls are never executed. Encrypted replay items are not part of the draft.

The desktop projects an immutable prefix plus a revisable tail. It keys rows by their position within the selected session, not by global SQLite sequence or a provider ID alone. Results attach to their original slot within the immediately preceding call group, including after a full reconnect. Older entries without blocks fall back to reasoning, text, then calls. Manual command and output entries also share a row. Only changed heights are invalidated; GPUI retains the reader’s anchor. Visible active labels use one paint clock per window and honor reduced motion. Previews are derived locally from fields already received; no summarization request is made.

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
