# What has been exercised

## Personal Agent · 0.8.0

### Real Windows and SSH exercises

- Isolated profiles, Windows x64. Opened [Home](personal-home.png) in GPUI without a project. Observed a background Pi delegation and unread state without moving the current personal draft. Clicked its task card, entered the project session, and returned to the originating personal chat. Reopened the release build and verified the saved reading position and compact wake row. Inspected simplified Chinese/light and Japanese/Frost with a custom accent. The isolated native Windows composition/theme probe passed. One unrelated third-party MCP integration reported a connection warning in Pi; Cosmos peer tools worked.
- Pi 1.10.0, Codex CLI 0.177.4 and Claude Code 2.1.346 independently answered a personal identity marker, then read the new preference marker after an edit to the shared `MEMORY.md`. A live Pi turn created a Markdown note and produced an undoable change; `undo_memory` removed the new file.
- Windows personal Pi → Arch Linux x86-64 Pi over real OpenSSH. Isolated 0.8.0 musl Host with a manual binary wrapper, disposable Git repository and no session-pair grants. Observed discovery, asynchronous dispatch, original-chat wake, response and Git metadata. Repeated with one local and one remote task in an `all` group on the release binaries: both receipts, one wake node, and both requested strings in the final model response. No test Desktop was required for the origin Host.
- Generated a session using the installed 0.7.3 CLI and a shell marker. The release 0.8.0 CLI read it as an ordinary conversation with the same output; the file SHA-256 was unchanged.

### Automated and unverified

The Windows `cargo test --locked` run passed 157 tests with two opt-in tests skipped, followed by a separate successful `native_windows_keep` run. Headless tests, formatting, Clippy with warnings denied, Windows release and both Linux musl cross-builds passed. `tests/host.rs` uses a local HTTP fixture with real Host workers for Cell tool schemas, one-way permissions, stable retries, steering, user answers, follow-up, first-idle result isolation, grouped observation and restart replay. Store tests cover dropped and interrupted deliveries. A metrics-only revision assertion failed twice during development and subsequently passed on repeated isolated and full runs; the initial timing cause was not confirmed.

No live Cell account was moved into the isolated test profile. No claim of a full executor-by-executor scheduling matrix, complete theme/language visual matrix, managed deployment of the new tag before publication, physical ARM64 or macOS UI testing, forced power loss during delivery, or long network partition testing.

## Color themes

v0.5.0 · Native Windows x64 GPUI, 200% scale, isolated `COSMOS_HOME`, real Cosmos Host and Desktop with a local loopback streaming model fixture. No third-party model account was used. Captures are downsampled window images or crops stacked vertically, not browser mockups.

- [All twelve themes](themes/gallery.png): switched and saved through the desktop picker, checked persisted mode/ID per selection, inspected the same Markdown session with sidebar, selected row, code, link, composer, toolbar and metrics. [Settings](themes/appearance.png) · [preview](themes/preview.png) · [Release build, imported Ocean and personal accent](themes/ocean.png). The original palettes and each of the seven presets are covered by automated contrast checks. These are selected color pairs, not certification.
- [Live generation](themes/streaming.png) · [history during another streaming turn](themes/live-anchor.png) · [static history anchor](themes/history.png). The first run emitted 70 blocks; an upward wheel scroll during a subsequent turn retained the same earlier text across dark → light → dark. The expanded [30-second Shell tool](themes/tool.png) finished once. The [waiting question](themes/question.png) kept the selected answer across switches; Host received `Ocean` on the same pending call. [Diagnostic write diff](themes/diagnostic.png) · [selected conversation tree node](themes/tree.png) · [open metrics card](themes/metrics-panel.png).
- [Draft selection](themes/input-selection.png): selected `this draft`, changed colors, broke JSON temporarily, repaired it and typed `my draft` over the same selection. [Markdown selection](themes/markdown-selection.png) remained on the same text. [Invalid file on cold start](themes/fallback.png) and [automatic repair](themes/repaired.png) kept the requested ID. A burst of seven incomplete writes and atomic replacements to the saved theme while previewing another left the preview capture unchanged; Esc resolved the latest file, and the saved preferences were byte-identical before and after preview. Native import, copying, author reset, independent light/dark accent persistence and switching into system mode were exercised.
- Reproduce the optional interactive probe separately on Windows: `cargo test --locked --bin cosmos-desktop native_windows_keep -- --ignored --nocapture --test-threads=1`. It opens two real windows with cached views, injects preedit via GPUI's `EntityInputHandler::replace_and_mark_text_in_range`, and checks the marked text, selection, font and current Cosmos/component/Base projection across six switches in each window. It simulates system state changes during preview and also runs the production directory watcher against a temporary directory (load, malformed edit, repair). This is not a physical keyboard IME candidate-window test or a change to the machine's OS appearance settings. The product currently opens one workspace window.
- No Linux or macOS desktop runtime verification in this round. Linux x86-64 and ARM64 musl CLI/Host builds were cross-compiled only. Native titlebar decoration follows platform capabilities. No guarantee of unchanged layout under a concurrent content or window size change.

## Session metrics · v0.4.6

[Collapsed](metrics.png) · [Context](metrics-context.png) · [Performance](metrics-performance.png) · [Usage](metrics-usage.png) · [Narrow / dark](metrics-dark.png). These are resized captures of the native Windows app, not fixtures. The same session was reopened after Host restart. Verified group switching, second click, outside click, Esc, light and dark with a visible sidebar at 1408 physical pixels (200% DPI).

- Fresh isolated profiles, no local model service. Real DeepSeek Flash and ChatGPT OAuth GPT-6.3-Astra: an empty session, multi-turn writing, two parallel reads, another read, `ask_user`, a long reasoning problem, branch jumps, model and custom window changes, summary, a new branch and a final poem. Checked equality of session counters during a three-second user wait across client disconnect and equality of totals after returning to another branch. Tested Stop separately; no imputed usage for an unfinished request.
- Independent sum across the journal (including branches and the summary): DeepSeek 7 reported requests, 9,136 input / 7,040 cached / 8,353 output, including 6,902 reasoning tokens. ChatGPT 5 requests, 3,164 input / 0 cached / 653 output including 142 reasoning tokens. Combined: 21,306 tokens, 7,040 / 12,300 = 57.2% hit rate. The active 8,192-token window ended at 15.3% estimated. Active 57.340 s, model 57.193 s, tool union 3.958 ms, 12 TTFT samples averaging 1.998 s. Estimated generation: 8,838.85 tokens over 30.144 s (≈293 TPS). These are observations on one run, not performance guarantees.
- A separate Linux x86_64 machine over real OpenSSH ran the musl Host with a disposable private profile. For this test only, one fixed DeepSeek request used a one-shot SSH reverse tunnel to a local credential-bearing relay; credentials were not installed on Linux. Verified remote Shell timing, fresh CLI connections and recovery across Host shutdown. With an initially disconnected tunnel, retry succeeded: 1.705 s active, 0.703 s HTTP, 0.495 s TTFT for the successful attempt and 996 reported tokens. Backoff was excluded from the HTTP counter. The final post-restart comparison had no differing fields. A last-bit float discrepancy observed in testing was reproduced and fixed with round-trip JSON parsing and a regression test. ARM64 was cross-built only.
- Closed Desktop during a local shell turn, observed progress by CLI and reopened Desktop while still running. Across a v0.4.5 → v0.4.6 → v0.4.5 → v0.4.6 journal round trip, transcript and cumulative metrics survived. Historical time was unavailable, not backfilled.
- Automated coverage includes coalesced first batches, hidden reasoning, missing samples, cache weighting, interval union, wait exclusion, legacy journals, repeated usage frames, interrupted-stream retry, cancellation after usage, frozen state, metrics-only synchronization, restart and formatter boundaries. See [architecture](architecture.md#session-metrics) for limitations.

## SSH deployment · v0.4.5

- Windows OpenSSH → remote Linux x86_64 SSH destination (zsh, no `cosmos` in PATH, no existing profile). On-demand install without sudo; verified binary digest, `ls`, `browse`, and unchanged daemon PID on reconnect. [GPUI during deployment](ssh-deploy.png) and [after reconnect](ssh-session.png) are resized native window captures.
- DeepSeek Flash on the remote Host used `read` and `write` to uppercase a random verification string. Checked the output independently via SSH. The disposable model environment was stopped after the task. No provider data is bundled.
- Staged the actual v0.4.4 Linux binary in a managed slot. A running shell task survived the new connection. Once idle, the next connection switched daemon executables. Compared both journals, configuration and project files by SHA-256 and reopened the six-entry agent turn. Broke a real SSH transfer after about 1 MiB; no partial executable was published and retry reproduced the original bytes. Restarted Desktop and verified reattachment.
- `tests/bootstrap.rs` runs the embedded script with the real CLI under a private Linux profile, including truncated input, wrong hash, handshake, warm attach and corruption repair. `tests/ssh_desktop.py` retains explicit-binary compatibility coverage. ARM64 is cross-built, not hardware-tested. These checks do not cover power failure, every sshd policy, or a signed distribution chain.

## Windows maintenance · v0.4.4

- `cargo test --locked --no-default-features --test maintenance` on Windows uses isolated executable images and profiles. It checks no profile bootstrap, a mismatched pipe owner plus an unrelated file lock, idle shutdown, busy refusal, graceful cancellation recorded as `stopped`, and the ten-second fallback against a deliberately stalled test pipe server.
- Local upgrade fixture: v0.4.2 Windows binaries, separate `COSMOS_HOME`, an installation path with spaces and Chinese characters, and a test AppId, shortcuts and PATH ownership key. Silent upgrade and uninstall refused a running shell task without replacing or deleting the CLI. Retrying each with an idle Host succeeded; uninstall preserved the session journal. Silent setup left the old Desktop open. Interactive setup closed it after consent and installed v0.4.4. The upgrade and uninstall dialogs both exercised Retry, going back from the force warning, and confirmed forced cancellation of a disposable task. Both journals ended in `stopped`.
- For interactive acceptance, keep a question open, cancel or retry without closing the window, then test forced cancellation on disposable work only. Verify the separate force confirmation, normal Desktop close, untouched portable and SSH instances, and that unknown locks block file changes. Never run installer fixtures over a production installation.

## Ask User and conversation navigation · v0.4.2

- Windows Desktop + `OpenAI/gpt-6.3-astra`, real subscription: one call with a described single choice, two checked choices plus custom text, and a free-text note. Collapsed and reopened from the composer, switched to a project draft and back, submitted and expanded read-only history. The tree was user → assistant → call → tool → assistant. A second question returned only `JA` after changing a preset to custom. A third was stopped; a late answer was rejected.
- Windows OpenSSH client through an isolated AsyncSSH loopback server, separate local and remote Hosts, real model: severed Desktop transport at the wait, observed automatic resync to the same call, closed Desktop, answered using CLI over SSH. The remote model echoed the supplied value. One remote journal, none local. The continuation read 2,816 cached input tokens out of 3,022 with a synthetic long prefix. This is not a guaranteed hit rate or a physical Linux remote test.
- 120-turn local HTTP fixture: jumped from the tail to off-screen user #83, changed Head from another client to a three-message path, checked preview and jump to #1. Project new-session and overview reuse returned to the same draft without a new journal.
- `cargo test --locked` includes 1,500-turn incremental vs replay indexing, competing submissions over separate relays, invalid responses, ordered consecutive waits, immutable branch replay, cancellation and process death. `tests/ssh_desktop.py` separately checks reconnect after a Head change and background completion without credentials.

## OpenAI subscription cache · v0.4.1

Windows, one ChatGPT subscription, `gpt-6.3-astra`, native `/v1/responses`. Measurements use `response.completed.usage.input_tokens_details.cached_tokens`, not local estimates or cache writes.

- Fixed 7,959-token input, medium effort, default tier, six Cosmos tools. Each group used its own stable key and distinct early text. In both forward and reverse order, the second request read 0 tokens with just the body key or with `x-client-request-id` added. It read 7,808 with `session_id` added, with or without `x-client-request-id`.
- At 2,009 tokens the key-only sequence read 0 / 0 / 1,792; adding `session_id` gave 0 / 1,792 / 1,792. One session-affine tool-loop probe also missed on a follow-up. Affinity improves reuse, not a guarantee of a hit.
- Real Host comparison, high effort and Fast enabled. A fixed-length AGENTS.md fixture varied near the beginning between sessions. Six sequential native `read` calls followed by a short answer gave identical input counts in both runs. Follow-ups used the patched Host only.

| Request | Input | v0.4.0 cached | Patched cached | Patched hit rate |
| --- | ---: | ---: | ---: | ---: |
| 1 | 7467 | 0 | 0 | 0% |
| 2 | 7500 | 0 | 7296 | 97.28% |
| 3 | 7533 | 0 | 7424 | 98.55% |
| 4 | 7566 | 0 | 7424 | 98.12% |
| 5 | 7599 | 0 | 7424 | 97.70% |
| 6 | 7632 | 0 | 7424 | 97.27% |
| 7 | 7665 | 0 | 7552 | 98.53% |
| Follow-up | 7686 | — | 7552 | 98.26% |
| After Host restart | 7711 | — | 7552 | 97.94% |

## Context and desktop · v0.4.0

- Windows: `cargo test --locked` (29 library, 14 desktop, 10 process tests), `cargo test --locked --no-default-features` (29 + 10), fmt and strict all-target Clippy. Local HTTP fixtures capture the literal first message, branch-local changes, tool history, restart, handoff and first-send idempotency. Adapter tests include Responses, Chat Completions, DeepSeek and Anthropic.
- Isolated live OpenAI subscription and DeepSeek sessions used native `read` and recalled the result on a second turn. DeepSeek also exercised summarization, restart, an AGENTS.md change and a new branch. This is not a throughput benchmark or a promise of cache hits.
- Windows GPUI: [light](messages-light.png) and [dark](messages-dark.png) with short and wrapped turns. A local fixture exercised project drafts, repeated selection, attachment, restart and first send. The optional loopback SSH script below was also rerun.
- Windows x64 Inno Setup: custom path, Start menu, optional desktop icon and user PATH, upgrade from a fixture built with the published v0.3.0 binaries, same-version overwrite, installed CLI, Host and GPUI launch, uninstall and profile retention. Packages are unsigned. Linux musl artifacts were cross-built, not run on Linux hardware.

The sections below record historical checks, not compatibility guarantees. Old data is left alone; v0.4.0 has no importer.

## Conversation Tree · v0.3.0

Windows, Rust 1.100.1. Tests use temporary homes and deterministic local fixtures, not live provider credentials.

- `cargo test --locked --all-targets`: 28 library, 13 GPUI client, 9 Host process tests. `cargo test --locked --no-default-features`: 28 library and 9 Host tests. Counts overlap. `cargo clippy --locked --all-targets -- -D warnings` and `cargo fmt --all -- --check`.
- [Native GPUI branch timeline](https://github.com/kenwaytis/cosmos/blob/v0.3.0/docs/conversation-tree.png): verified on Windows with a local sample profile. Selecting #20 left the CLI at #15; explicit navigation changed it to #20. Tests cover non-chronological wall clocks, collapsed tools, active path edges, exact-ID search and 5,000-node fan-out. Node labels survive restart and are not sent to the model.
- The real CLI/relay test captures SSE requests, executes a file change, replaces the file with a sentinel, cuts inside a four-call answer and verifies the next request contains just one call and its unknown result. The sentinel is unchanged. Editing the first user input produces a clean sibling path. Restart restores the previous Head. A separate forced Host termination leaves an in-flight HTTP request unreplayed and a queued command paused until explicit resume.
- A generated legacy SQLite fixture covers path, pin, tokens, queue IDs/images, old summaries, per-route parameters and reread without reimport. Invalid import never publishes the staging directory. Torn bytes, invalid parents, invalid versions and sequence gaps are covered separately. No user's real database was migrated.
- `cargo test --locked --lib large_session_index_and_delta -- --nocapture`: 5,000 linear user nodes (512-byte prefix plus suffix) generated before timing. One Windows debug run: 52.6 ms reopen/index, 2.71 ms build tree, 0.157 ms one-node delta, 57.1 ms full-text search. Warm local files, no rendering, network, model calls, image payloads or durable write latency included. These are observations, not thresholds.
- Optional Windows loopback exercise: `cargo build --locked`, install AsyncSSH in a separate Python environment, then `python tests/ssh_desktop.py` from the repository root. Requires a graphical session and OpenSSH client. A temporary authenticated SSH endpoint only relays `cosmos connect`. Verified that GPUI requested the new Head after a forced SSH disconnect and CLI jump; killed the desktop during a shell task, watched completion from CLI and checked the only JSONL was on the executing Host. This checks protocol traffic, not native pixel fidelity or real remote machine policies.
- [Six offline UI studies](https://github.com/kenwaytis/cosmos/tree/v0.3.0/docs/tree-lab) tested in headless Chrome at 1360 × 850 across three fixture sizes and two themes (36 combinations). Checked search/preview without moving Head, busy-state rejection, explicit jump and a new child after branching. Screenshots are taken from these prototypes, not GPUI.

## Earlier builds


## 0.2 provider and desktop validation

Windows x86_64, Rust stable GNU, MinGW and Windows SDK fxc 10.0.26100.0. A temporary `COSMOS_HOME` outside the repository was used for provider tests. The test key was removed via the host and a restart confirmed it was absent. No tokens or keys are required by the automated tests.

| Path | What was actually exercised |
| --- | --- |
| Live DeepSeek | `/models` returned `deepseek-flash` and `deepseek-v4-pro` on the test account. Flash low ran web search → fetch → write → read. Pro with thinking disabled read the same artifact. Manual handoff, switch to Flash high, shell and read succeeded. A separate session edited and reread a file. A stop request left a live turn stopped. |
| Images & cache | Flash max saw an attached PNG and a second image from `read`. A sequence of consecutive responses reported 0, 1152, 1664 and 2176 cache hits in tokens. CLI `--image` returned a correct color description. A snapshot contained an image placeholder, not the image data. |
| Pressure and history | Lowered the budget of a test-only official DeepSeek config (`context_chars = 25000`). Two long turns triggered automatic handoff with the last user request retained. The model followed the request to return only OK and recalled the earlier identifier on the next turn. A single oversized message produced the explicit size diagnostic. This was not a million-token load test. |
| Mixed provider | Local **simulated** Responses HTTP stream issued function calls. Real standalone DeepSeek Search and Fetch were executed by the host, and the fixture verified encrypted-item replay, call IDs and tool outputs. Switched the same session to real Flash. This is not live OpenAI inference. |
| ChatGPT | Validated public discovery and JWKS reachability and generated a dynamic registration URL without completing personal authorization. Tests cover state, issued-client binding, denied scope, token rotation parsing, catalog precedence, reasoning, function-argument deltas, encrypted replay, image outputs, account isolation and failed terminal events. That initial check did not exercise a personal plan. See the separate live timeline run below; refresh, revocation, priority service and plan quota were not evaluated. |
| Desktop & SSH | Native Windows GPUI: opened providers, used the language controls and checked preference writes across all four languages. In the release build, selected high effort, reopened the session, and verified mixed Simplified Chinese, Traditional Chinese, Japanese and Latin input wrapping and caret display via Unicode window messages. This is not an IME candidate-window test. Loopback OpenSSH → AsyncSSH → Cosmos used a separate client profile, queried the live model list, used Flash and read, then disconnected and continued over SSH. No client credential file was produced. This is not a remote Linux login. |
| Headless builds | `cargo zigbuild --release --locked --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl --no-default-features --bin cosmos` on Windows. Not executed on Linux. |

Automated checks: `cargo test --locked`, `cargo test --locked --no-default-features`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo fmt --all -- --check`. On Windows, 31 tests passed with default features and 28 without the desktop. Both runs covered 21 library tests and 7 host process tests, including legacy session migration, summary-tail forks, crash recovery and a Windows-only cold-start pipe regression. The default build also ran 3 desktop timeline tests.

### Native conversation timeline

- Ran a real ChatGPT `gpt-6.3-astra` high-effort session through a separate Windows desktop profile and loopback SSH. Captured 456 frames while the model implemented and tested a UTF-8/UTF-16 converter. The journal contained one user message, 12 assistant entries and 14 tool results, including a deliberately failing test, two edits, retries and a multiline PowerShell loop with eight progress ticks. Inspected provider-supplied summary text, arguments, diff, failure, streaming Markdown and final reply. No external keys or live requests are required by the regression suite.
- Verified the moving tint on active text, manual scroll-up while records increased from 18 to 24, returning to the tail, switching themes and resizing between 2406×1663 and 1410×1180 physical pixels at Windows 200% scaling. Reopened the same 27 records in the release build. Across 98 frames including a forced disconnect and reconnect, the cropped conversation viewport had one pixel hash. Expanded a separate running manual multiline shell command; its output and disclosure stayed in place on completion. This is not a physical remote host or a multi-DPI matrix.
- Three desktop projection tests cover incremental versus full replay, interleaved and reused call IDs, out-of-order results, partial JSON, Unicode and a 20,000-entry prefix. The process fixture uses real file operations around a pair of reads and checks model result order; a second fixture stops an open SSE response after receiving a valid write call and checks that nothing is written. The live model run preceded the parallel-read scheduling change; the concurrent executor was checked with the fixture, not timed against a live provider.

## Historical 0.1 checks (not rerun against a local model for 0.2)

Windows x86_64, Rust stable GNU, MinGW, SDK fxc 10.0.26100.0. Both `cargo test --locked` and `cargo test --locked --no-default-features` passed the same 13 tests. `cargo clippy --locked --all-targets -- -D warnings` passed. The default and host-only dependency graphs differ. The native release GUI was launched on Windows with 200% scaling.

- Unit tests: exact and overlapping text edits, Unicode, transactional queue and branch cutoff, search, crash-state recovery on database initialization, model context boundaries, streamed OpenAI and Anthropic chunks and usage, interrupted tool history, local skill precedence.
- Process tests: real temporary host and IPC, relay version and error handling, independent shell sessions, stop and resume, fork/archive, invalid configuration and transactional reload, executable prompt, simulated HTTP SSE tool request → real file write → tool result → reply. Tests do not use external API keys.
- Manual: Qwen at a local OpenAI-compatible endpoint read a text file, created an inventory and returned a response. Two independent shell sessions were started; the GUI was closed, one was stopped, the other completed. Verified exported history, a panel command, light/dark themes, real tool expansion, opening an existing session and restoration of preferences.
- End-to-end Rust exercise: submitted `/fix` against a disposable Cargo project with a project-local Markdown skill. Qwen used `read`, reproduced the failing `heading(-90)` test with `shell`, changed `% 360` to `.rem_euclid(360)` using `edit`, then verified both tests passed. An independent run of `cargo test --locked` also passed. Screenshots are native window captures, not mock-ups.
- SSH: Windows OpenSSH client, disposable key, strictly pinned test host key and a temporary loopback AsyncSSH fixture supporting only `cosmos connect`, with a second profile. Verified browse, new, shell submission, disconnect and watch after reconnect. The desktop dispatch sheet created one local and one SSH session; both returned `orchard` via Qwen. This is not a second physical machine, production sshd or a test of post-logout policy.
- `cargo zigbuild --release --locked --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl --no-default-features --bin cosmos` succeeded on Windows. Cross-built binaries have **not** been executed on Linux. After extraction on Unix, `chmod +x cosmos` may be needed.

## Not claimed

No native Linux or macOS desktop validation here. See [GitHub Actions](https://github.com/kenwaytis/cosmos/actions/workflows/ci.yml) for hosted build results. A successful build does not establish desktop runtime support. Anthropic event handling has fixture coverage, not paid API testing. No cloud provider SLA, notarization, code signing, updater, remote bootstrap or high-availability replication. Validate provider model IDs and tool-call compatibility yourself.

The shell captures non-interactive processes, not a persistent PTY. A process that deliberately detaches may outlive Stop. Sessions sharing a directory do not provide Git isolation. The GUI virtualizes timeline rows but fetches the whole selected transcript on first attach. Large archives, highly latent SSH links, long tool-heavy turns, high concurrent fan-out, IME edge cases and accessibility require more testing. New-project drafts stay on the Desktop machine, not in the Host queue. Extension panels are text, not arbitrary embedded views.

## Repeat a low-cost smoke test

Set `COSMOS_HOME` to a fresh absolute directory. Run `cosmos init`, `cosmos new .`, then `cosmos shell ID 'echo hello'` and `cosmos watch ID`. Start the desktop, open that session and compare with `cosmos export ID`. Close the desktop and call `cosmos shutdown` after all sessions are idle. Never use an active production profile for fixture tests.
