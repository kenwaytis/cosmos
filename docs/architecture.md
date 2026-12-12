# Host first

A Cosmos workspace is a directory on one host. A session belongs to one workspace. There is no coordinating cloud account and no replication of model keys. Projects are grouped by their path string, not by Git remote. Two checkouts of one repo are two projects.

```text
GPUI  ──┬─ per-host connection ───── local IPC ───────── cosmos serve ─ JSONL / model / tools
CLI   ──┘                      └─── ssh -T ─ bootstrap / relay ─ IPC ─ cosmos serve
```

## Decisions and references

- Pi `packages/coding-agent/src/core/session-manager.ts` (`getBranch`, `buildSessionProjection`, `branch`), `agent-session.ts` (`navigateTree`), `compaction/compaction.ts` and `modes/interactive/components/tree-selector.ts`: immutable parent links, path reconstruction, legal summary boundaries, flattening single-child chains. Cosmos also records an explicit Head move even when no new message follows. Branch summaries are not automatically requested.
- DSH `packages/client/ui-trajectory/src/client/TrajectoryView.tsx`: separate selection, timeline layout and search. See [the offline studies](https://github.com/kenwaytis/cosmos/tree/v0.3.0/docs/tree-lab).
- herdr Core: inspected `hc --help`, `hc schema` (SubscribeResult, MachineView, AttachResult) and `hc machine add --help`. In particular, an attachable machine endpoint is distinct from the program it owns. No claim to have reviewed private herdr source. Cosmos reconnects to typed agent history, not terminal screens, and uses an ordered stdio relay instead of a multiplexed PTY protocol.
- DeepSeek Harness desktop 0.2.2-rc.5: installed `@deepseek-ai/dsh-client-ui-session/README.md` and `@deepseek-ai/dsh-session-projection/README.md` distinguish per-view interaction state from committed-log projections. Here, drafts and follow state live in the view; durable history, usage and queue live on the host. No DSH runtime dependency.
- Zed's [conversation view](https://github.com/zed-industries/zed/blob/main/crates/agent_ui/src/conversation_view.rs) and GPUI list source informed variable-height virtualization and tail following. GPUI is provided by the `gpui-pre` snapshot paired with GPUI Component. Cosmos renders its own shell and timeline, with native multiline editing, Markdown and Lucide icons from GPUI Kit.

## Invariants

A process lock serializes host startup. Unix uses a filesystem socket in a private directory. Windows uses an OS named pipe with a random name stored under the current profile. Host control uses no TCP listener. During an explicit OpenAI sign-in the desktop alone temporarily listens on a random 127.0.0.1 port for the OAuth redirect. Protect the profile and system login as you would a shell account. No additional application login or tool policy exists.

The Host owns `daemon.lock`. A state mutex serializes journal transitions and the map of active turns. Each session has at most one worker. Queue insert plus transition to running are transactional. Dequeuing and appending the input are one transaction. Empty-queue detection and removal of the worker share an admission lock. Network requests, shell I/O and file tool work are not awaited while holding the state lock. Independent sessions progress concurrently. Within one reply, up to four adjacent `read` calls may overlap. The host waits for each batch before starting any other tool; shell commands, mutations, extensions and billed requests remain ordered. Results are journaled on completion and joined to the original call order by ID for presentation and model history. Cosmos serializes file mutations and checks for external changes before replacing a file; this does not lock out other editors or shells.

Each commit has a strictly increasing session-local sequence, independent of node IDs. Transient deltas are coalesced in memory. Partial output on a handled failure is display-only. A hard process failure may lose incomplete output. On next host startup, previously running sessions are marked interrupted and the remaining queue stays paused. A tool invocation without a committed result becomes a synthetic interruption result **only in model context**. Reconnect does not replay mutations. A summary starts a new context projection; the original transcript is still searchable. After the fixed initialization, the active projection starts with the latest summary, its retained tail and all newer messages. Automatic handoffs use a soft budget (80% of the effective token window, capped by an explicit `context_chars` estimate), prior measured usage, tool and image costs, and bounded overflow recovery. Estimates are not a tokenizer. Oversized single inputs can still fail. The host keeps image bytes and opaque replay data in the journal, not in incremental snapshots. Snapshots expose image counts as null placeholders, plus visible reasoning text and reported usage.

## Provider boundaries

- [OpenAI OSS registration](https://developers.openai.com/siwc/token-sharing-open-source/sign-in.md) uses Cosmos's own host UUID, state, nonce, PKCE and issued client per registration. The host verifies RS256 via issuer JWKS and checks identity and granted scopes. [Session renewal](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions.md) is serialized and independent of turn cancellation. Tokens, channel keys and model defaults are stored only on the selected host: DPAPI on Windows, owner-only atomic file in a private directory on Unix. No cross-host credential sync. A GUI-initiated remote key save or callback travels over the selected SSH connection. Host and OS account are trusted, not isolated from their tools.
- [Models and inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference.md): public OpenAI `/v1/models` and `/v1/responses`, not the consumer chat backend. Only listed slugs; account fields override [Codex model metadata](https://raw.githubusercontent.com/openai/codex/rust-v0.177.3/codex-rs/models-manager/models.json) and matching Pi catalog output caps. Metadata grants no access. Ordinary efforts exclude harness-specific modes. [Preview restrictions](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations.md) require stateless streamed input; function tools use the `cosmos` namespace. Only `response.completed` admits effects. Same-account/model replay retains encrypted reasoning and output items; switching uses portable text, calls and results. Usage headers are not a quota estimate.
- [DeepSeek discovery](https://api-docs.deepseek.com/api/list-models.md), [thinking](https://api-docs.deepseek.com/guides/thinking_mode.md) and [vision](https://api-docs.deepseek.com/guides/vision.md): send same-model reasoning with tools, including non-tool assistant turns. [Standalone Search & Fetch](https://api-docs.deepseek.com/guides/search/) always post to `/v1/tools/search` and `/v1/tools/fetch` on DeepSeek. Results are tool data, not instructions. The client never supplies the credential to a model as a tool argument.


## File and path invariants

`$COSMOS_HOME/sessions/v2/<session id>.jsonl` is the unit of portability. The first line contains `version:2`, initial session metadata, initialization, optional start hash and route overrides. Each following line is `{seq, at, event}`. The event is `append`, `head`, `label`, `enqueue`, `drop`, `state`, `settings` or `context`. A project is still the session's Host/path pair; no second project catalog. Host config, credentials, model preferences and local desktop preferences keep their existing files. Images, reasoning and tool arguments in history are sensitive; protect the profile and backups.

- An append commits one or more `{id,parentId,kind,at,text,data}` nodes. IDs are consecutive **within a session**, not provider IDs or log offsets. 0 is the virtual root. The durable Head follows appends or explicit moves, never the last line by convention. A branch starts with a new child, not a new file. A user edit commits the original parent and replacement queue item together. Dequeue and the new input node are another single record. An admitted Worker owns Head while running; `worker` identifies its current input. A restart marks it interrupted and leaves untouched items paused; submit and path changes cannot implicitly restart them.
- On load, replay one line at a time. Keep metadata, pending inputs and an offset/parent/preview index, not all tool outputs or images. Capture committed offsets under the lock; read search, model and sync payloads outside it. `tree` returns a flattened DFS index; `preview` reads one record. The native timeline sorts by monotonically allocated node ID (not wall clock time), links collapsed spans through their nearest visible ancestor and virtualizes fixed-height rows. Five lanes carry edges, prioritizing the active path; overflow uses a parent reference instead of a misleading line. The last lane remains available for detached nodes. Labels are metadata only and advance the sync cursor without moving Head. Initial sync still returns the complete selected path. Search scans text across all branches, capped at 100 matches, and has no persistent index.
- An assistant's text, reasoning blocks and provider envelope stay together. Its calls form a chain in declaration order in the **same commit**; results are individual children in completion order. To resume inside that chain, reconstruct only selected calls, trim block references and discard the incompatible native envelope. Rejoin results by call ID within the answer. Supply a non-executable unknown-result marker for each missing result. Partial responses and local shell activity are not executable history. Only a newly completed provider response can schedule tools. This cannot undo effects or prevent a model from proposing new actions.
- Rebuild model input by walking parents from Head. Only the newest summary on this path contributes; `firstKept` references an ancestor user/assistant ID, never a tool result. No sibling enters the model request. Route preferences, total billed tokens, pin/archive and title are session-wide, not file rollback state.
- Each commit is written under the single-writer lock and flushed before applying it. Write failures fence further appends until restart. On restart an unterminated final fragment is backed up as `*.tail-<uuid>` and truncated. A malformed committed line, invalid parent/sequence or unsupported header stops opening the store, rather than silently joining unrelated messages. Stop the Host, copy the complete profile, restore from backup or inspect the reported byte offset **in a copy**. Do not remove arbitrary middle lines, edit a live log or share a writable profile between Hosts.

## Everything is history. Append, don't rewrite.

`initialization.message` is a hidden User Initialization Message, not node 0 or a visible turn. It captures the agent instructions, OS, shell, working directory, available AGENTS.md and skill catalog once, without a generated date or clock. Every model request starts with that literal user message, including handoffs and post-summary requests. The initialization is excluded from the summarized transcript, title, snapshots, tree and search. There is no Cosmos system/developer role or top-level instructions field. Native tools and provider-specific content encoding stay in the adapters.

On user or steering input, compare SHA-256 source fingerprints against the root plus updates on the projected path. A changed or removed source appends a context event attached to that input, read only by the model projection. Explicit skills are loaded on invocation. Tool iterations reuse admitted context. A branch does not inherit sibling updates; material outside a summary boundary can be supplied again. Cache display uses only the latest reported cached input divided by that request’s input, never session totals.

Desktop stores virtual editors locally in `drafts.json`, keyed by Host and project, outside Host history. `start` validates the first input and atomically publishes a header plus the enqueue record. A 32-hex client ID and request hash protect against replay and conflicting reuse. Desktop reconciles against Host snapshots, not a guessed successful write. `new` is the explicit CLI command for formal creation without a turn.

**Breaking change:** stop old Hosts and back up entire profiles first. Only format 2 in `sessions/v2` is opened. No migration, compatibility reader, dual writes or cleanup of old databases or logs. Upgrade all clients and Hosts together.

## Wire contract v3

`cosmos connect` reads one UTF-8 JSON value per line and emits one reply in order. No terminal escapes. A request is `[3, request]`; all operations are defined in `src/lib.rs`. For example:

```json
[3,{"op":"sync","id":"","after":0,"revision":0}]
[3,{"op":"new","path":"~/src/app","model":"","title":"Investigate"}]
```

For an existing session, sync with its ID, `Session.last` (not the last message ID) and previous revision. A revision match returns no snapshot. Otherwise the response contains the current catalog, queue and live state plus entries after the cursor. `Session.head` identifies a node. `Session.branch` is the last path-change cursor. `reset:true` means **replace** the entire transcript, even when it is empty or ends at the same assistant with fewer calls. On a new connection or focus change reset both cursors. `tree`/`preview` are read-only. `jump`/`edit`/`branch` accept `expected` Head, and `submit` accepts the observed `branch` to reject stale drafts. The GUI uses adaptive polling (50 ms while running; 1.2 s idle, plus network time) and independent reconnect backoff per host. It never retries an in-flight mutation automatically. A lost reply is ambiguous; inspect history first. Version mismatch returns an error. The schema is pre-stable; keep client and host on the same release.

### Conversation projection

`live.draft` is the next journal entry, not a second transcript. The provider adapter records first-seen blocks as UTF-8 byte ranges in the answer or visible reasoning, or slots into the ordered `calls` array. Argument deltas update their own slot. A draft and its committed entry share block positions and timestamp. Commit and removal of the draft share the snapshot lock. `live.tools` contains running output by call ID; completing a call replaces its live value with a result entry under the same lock. A handled interruption preserves a display-only partial; unfinished calls are never executed. Encrypted replay items are not part of the draft.

The desktop projects an immutable prefix plus a revisable tail. It keys rows by their position within the selected session, not by log cursor or a provider ID alone. Results attach to their original slot within the immediately preceding call group, including after a full reconnect. Manual command and output entries also share a row. Only changed heights are invalidated; GPUI retains the reader’s anchor. Visible active labels use one paint clock per window and honor reduced motion. Tool-row summaries are derived locally; node previews are read-only Host requests; no summarization request is made.

## Human-completed tools and navigation (v0.4.2)

`ask_user` accepts `questions: [{question, options?: [{label, description?}], multi_select?: boolean}]`. Question order is the key, so even repeated question text is unambiguous. No client-only “Other” is sent as an option. The result is `{"answers":[{"selected":["A","B"],"custom":"C"},{"custom":"free text"}]}`. Empty fields are omitted. Each answer must be nonempty. Labels must be distinct and match offered choices; only multi-select permits combining choices or adding text to a choice.

The worker stays running. `snapshot.live.question` is set **only** while waiting, and contains the session-local call node ID, not a provider ID or a log cursor. Match it against `assistant.data.calls[].nodeId` and parse `arguments` (or request `preview` for that node). The original call is durable before the wait begins. Two additive protocol v3 operations:

```json
[3,{"op":"answer","id":"SESSION","node":3,"answers":[{"custom":"go"}]}]
[3,{"op":"cancel_question","id":"SESSION","node":3}]
```

The first valid answer wins under the Host lock. It commits a regular `tool` entry before waking the worker. The next request reuses the same history projection, tool definitions and cache identifiers. A scoped cancellation stops the turn, not a later question; Stop records a cancelled result for the current wait and leaves the queue paused. A disconnected client owns no worker or timeout. A restarted Host follows the interrupted-run rule above; moving Head to a call never reopens it. Unsent answer drafts are window-local only. The navigation rail indexes visible user row offsets during the normal incremental projection. It uses a separate virtual list and logical transcript offsets, not measured pixel totals or a second journal.

## Deployment

`Client::connect_with` drives the existing OpenSSH child. Without `hosts.binary` it runs the embedded `/bin/sh` bootstrap. A bounded prelude on the same stream probes `uname`, negotiates the compile-time package/protocol pair and checks candidates. A compatible manual install in `~/.local/bin`, `~/.cargo/bin` or the non-interactive PATH can satisfy a release client. An explicit simple `binary` path skips provisioning and uses the original `connect` command. All SSH connections must complete a read-only v3 Sync with the actual daemon before application requests.

Only Linux x86_64/aarch64 musl assets are published. The remote needs ordinary Linux utilities (`stat`, `sha256sum`, `mktemp`, `head -c`, `mv -T`), a private writable executable profile and a clean non-interactive stdout. The client checks the tagged HTTPS archive against its release SHA256SUMS, reads only the regular `cosmos` entry and transfers exactly the announced byte count. The manifest is not a signature; this trusts the publisher, GitHub, SSH destination and OS account. Local development builds are trusted inputs instead. A private same-directory upload is hashed and probed before rename to `$COSMOS_HOME/hosts/<arch>/{v<version>|dev-<version>}-<sha256>/cosmos`. Retries ignore partial files and recheck installed bytes. Old versions are retained, not automatically garbage-collected or launched on protocol failure.

The managed relay checks Linux socket peer credentials and `/proc/<pid>/exe` against the managed directory. It requests a normal idle-only Shutdown for older versions or a changed same-version development build. No process kill, profile migration, downgrade or replacement of a manual service. Busy compatible daemons remain usable until a later connection; incompatible or unidentifiable services may require manual intervention. Per-host Desktop backoff and Retry never resubmit commands. A working deployment is not a login service:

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
