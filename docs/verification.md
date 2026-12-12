# What has been exercised

## Local development checks

Windows x86_64, Rust stable GNU, MinGW, SDK fxc 10.0.26100.0. Both `cargo test --locked` and `cargo test --locked --no-default-features` passed the same 13 tests. `cargo clippy --locked --all-targets -- -D warnings` passed. The default and host-only dependency graphs differ. The native release GUI was launched on Windows with 200% scaling.

- Unit tests: exact and overlapping text edits, Unicode, transactional queue and branch cutoff, search, crash-state recovery on database initialization, model context boundaries, streamed OpenAI and Anthropic chunks and usage, interrupted tool history, local skill precedence.
- Process tests: real temporary host and IPC, relay version and error handling, independent shell sessions, stop and resume, fork/archive, invalid configuration and transactional reload, executable prompt, simulated HTTP SSE tool request → real file write → tool result → reply. Tests do not use external API keys.
- Manual: Qwen at a local OpenAI-compatible endpoint read a text file, created an inventory and returned a response. Two independent shell sessions were started; the GUI was closed, one was stopped, the other completed. Verified exported history, a panel command, light/dark themes, real tool expansion, opening an existing session and restoration of preferences.
- End-to-end Rust exercise: submitted `/fix` against a disposable Cargo project with a project-local Markdown skill. Qwen used `read`, reproduced the failing `heading(-90)` test with `shell`, changed `% 360` to `.rem_euclid(360)` using `edit`, then verified both tests passed. An independent run of `cargo test --locked` also passed. Screenshots are native window captures, not mock-ups.
- SSH: Windows OpenSSH client, disposable key, strictly pinned test host key and a temporary loopback AsyncSSH fixture supporting only `cosmos connect`, with a second profile. Verified browse, new, shell submission, disconnect and watch after reconnect. The desktop dispatch sheet created one local and one SSH session; both returned `orchard` via Qwen. This is not a second physical machine, production sshd or a test of post-logout policy.
- `cargo zigbuild --release --locked --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl --no-default-features --bin cosmos` succeeded on Windows. Cross-built binaries have **not** been executed on Linux. After extraction on Unix, `chmod +x cosmos` may be needed.

## Not claimed

No native Linux or macOS desktop validation here. The CI workflow has not been run on hosted runners. Anthropic event handling has fixture coverage, not paid API testing. No cloud provider SLA, notarization, code signing, installer, updater, remote bootstrap or high-availability replication. Validate provider model IDs and tool-call compatibility yourself.

The shell captures non-interactive processes, not a persistent PTY. A process that deliberately detaches may outlive Stop. Sessions sharing a directory do not provide Git isolation. The GUI virtualizes timeline rows but fetches the whole selected transcript on first attach. Large archives, highly latent SSH links, long tool-heavy turns, high concurrent fan-out, IME edge cases and accessibility require more testing. The GUI keeps unsent drafts in memory, not in the durable host queue. Extension panels are text, not arbitrary embedded views.

## Repeat a low-cost smoke test

Set `COSMOS_HOME` to a fresh absolute directory. Run `cosmos init`, `cosmos new .`, then `cosmos shell ID 'echo hello'` and `cosmos watch ID`. Start the desktop, open that session and compare with `cosmos export ID`. Close the desktop and call `cosmos shutdown` after all sessions are idle. Never use an active production profile for fixture tests.
