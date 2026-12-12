<img src="assets/cosmos.png" width="72" alt="Cosmos mark">

# Cosmos

**Run coding agents from a native desktop app or the command line, locally or over SSH.** Start a task in the desktop app, close the window, and follow the same session from a terminal. The host runs alongside your checkout and keeps the conversation, tool results and queued work in SQLite. No cloud coordinator is required.

[Download v0.2.0](https://github.com/kenwaytis/cosmos/releases/tag/v0.2.0) · [中文使用指南](docs/guide.zh.md) · [Architecture](docs/architecture.md) · [Extensions](docs/extensions.md) · [Verification & limits](docs/verification.md)

| Platform | Download | Contents |
| --- | --- | --- |
| Windows x64 | [ZIP](https://github.com/kenwaytis/cosmos/releases/download/v0.2.0/cosmos-windows-x64.zip) | Desktop, CLI and host |
| Linux x86-64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/download/v0.2.0/cosmos-linux-x86_64-musl.tar.gz) | CLI and headless host (musl) |
| Linux ARM64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/download/v0.2.0/cosmos-linux-aarch64-musl.tar.gz) | CLI and headless host (musl) |

Compare the archive hash with [SHA256SUMS](https://github.com/kenwaytis/cosmos/releases/download/v0.2.0/SHA256SUMS) using PowerShell `Get-FileHash` or Linux `sha256sum`. The packages are unsigned. Windows x64 was tested locally. Both Linux builds were cross-compiled on Windows and have not been run on Linux.

![Cosmos v0.2 on Windows: a coding agent runs a failing test, edits the Python code and reruns the test](docs/timeline.png)

*Windows, v0.2.0 (Chinese UI): the agent finds a UTF-16 indexing error, edits the code and reruns the test.* [Image input](docs/image-session.png) · [Earlier English UI](docs/session.png) and [diff view](docs/night.png) (v0.1)

## First session

> **Use a trusted checkout and a non-privileged account.** Agents and extensions can read files, write changes and run commands without confirmation or a sandbox. Prompts, file contents and tool results may be sent to your provider and saved in plain text on the host.

**Windows desktop**

1. Extract the ZIP. Keep both executables together and open `cosmos-desktop.exe`.
2. In **Settings → Model center**, select the host, configure a provider and choose a default model. In **Channels**, add a compatible or local Chat Completions server by base URL. For servers without `/models`, set the `Local` URL and model ID in `~/.cosmos/config.toml` and run `cosmos reload`. See [example configuration](config.example.toml).
3. Choose **Open folder**, select a trusted repository and ask: *Where are the tests, and how do I run them? Do not edit files.* To try the terminal without a model, enter `!git status --short` instead.
4. Add the extracted directory to `PATH`. Run `cosmos ls` to find the session ID, then `cosmos watch SESSION_ID` to follow it after closing the window.

**Try the CLI without an API key**

Extract the archive for your platform and add the directory containing `cosmos` to `PATH`. From a trusted working directory, run the following in PowerShell or a Linux shell. Replace `SESSION_ID` with the ID printed by `cosmos new .`.

```sh
cosmos --version
cosmos new .
cosmos shell SESSION_ID 'echo hello'
cosmos watch SESSION_ID
```

You should see `hello` in the session history. For a remote Linux host, see [SSH setup](#ssh).

## Working with sessions

- **Monitor projects.** Projects are grouped by host. Active sessions float to the top of Overview. Dispatch a prompt to several projects, inspect their progress, or switch without losing your draft.
- **Control a running session.** Enter queues a follow-up; Ctrl/Cmd + Enter steers at a tool boundary. Stop leaves pending work intact. Fork at a message, change models, summarize context, or search the original transcript.
- **Six built-in tools.** `read`, `write`, `edit`, `shell`, `web_search`, `web_fetch`. The last two use DeepSeek standalone APIs, regardless of the selected model. Add capabilities with executable extensions, Markdown skills, host and project instructions. GUI actions can fill the composer or open a native output panel.
- **Choose a provider.** Experimental OpenAI sign-in, DeepSeek API, OpenAI Responses or Chat Completions-compatible streaming servers, Anthropic Messages and local servers. Configure full URLs, environment keys, additional headers and provider-specific JSON.

## Provider setup

Each host authenticates independently. Use **Model center** for the selected machine, or run `cosmos init` on the host to print its configuration path without overwriting an existing file.

1. **OpenAI (experimental):** choose **Continue with OpenAI** in the desktop app and approve access in your browser. Only models returned for your account are offered under `OpenAI/`. This is separate from OpenAI API billing. A [live Windows session](docs/verification.md#native-conversation-timeline) exercised inference and tool calls. Token renewal, revocation and plan limits were not tested against a live account.
2. For DeepSeek models or web tools, enter a DeepSeek API key and choose **Save key**. This takes precedence over `DEEPSEEK_API_KEY` on the host. Web requests are separately billed, including when a different model invokes them. Search sends the query and Fetch sends the URL to DeepSeek. Web content is untrusted.
3. Open a folder. Use the composer to select a model, supported reasoning level and images. Model changes take effect on the next turn. Switching providers can send the conversation and previous tool results to the new provider; start a new session if that history must stay private. A fork copies earlier messages. **Settings → General → Language** overrides system detection (English, 简体中文, 繁體中文, 日本語); `COSMOS_LANG` overrides CLI display. Identifiers, JSON and conversation language are independent of UI language.

### Configuration and CLI

Open **Settings** with the gear or Ctrl/⌘ + comma. Search across all five pages with Ctrl/⌘ + F while settings are open. Desktop preferences are saved immediately. **Hosts & connections** manages SSH destinations; reopen Cosmos to apply connection changes. **General → Configuration file → Open folder location** opens the local configuration directory in the system file manager. Use an external editor for additional models and extensions. Use `api = "responses"` for an API-key Responses endpoint or `vision = true` for image-capable Chat Completions. The first configured model normally supplies the initial default; the host preference takes precedence. Set `key_env` to an environment variable **name**, never its value. `cosmos reload` rereads TOML; use `cosmos refresh` to rediscover providers. Changing the daemon environment requires an idle `cosmos shutdown` and relaunch. A model is not needed for `!` commands. When upgrading, close old clients and shut down the old host before replacing binaries. Keep your existing profile; the host migrates history in place.

Use **Model center → Models** to filter by channel or visibility, star a model, set its defaults, or override the automatic context window. A hidden model can still run in an existing conversation; a disabled one cannot. Click the bottom-right model name to adjust the current conversation, or press Ctrl/⌘ + M to search directly. Per-model choices survive switching; **Session actions → Reset model parameters** restores inheritance. Fast requests priority service only when the subscription advertises it. A custom context window changes compression and the usage percentage, not the provider’s actual capacity.

Use the model names returned by your own host. The examples below assume the corresponding providers are configured.

```sh
cosmos models --json
cosmos run --model DeepSeek/deepseek-flash --image ./assets/cosmos.png 'Describe this icon.'
cosmos set SESSION_ID effort high
cosmos run --model Local 'Inspect this checkout and explain the test entry points.'
cosmos run --detach 'Investigate the failing tests. Do not edit yet.'
cosmos ls
cosmos watch SESSION_ID
cosmos send SESSION_ID --steer 'Focus on the parser first.'
cosmos export SESSION_ID > transcript.md
```

## SSH

Never expose `cosmos connect` as an unauthenticated network service. Install the matching `cosmos` binary on the remote machine (for example, in `~/.local/bin`), configure its own models, and verify that `ssh devbox cosmos --version` works non-interactively. Set up the host key and agent/key authentication normally. Add to the **local** config, then reopen the desktop:

```toml
[[hosts]]
name = "build"
ssh = "devbox"                 # ~/.ssh/config alias, including ProxyJump etc.
# binary = ".cargo/bin/cosmos" # simple path, no shell quoting or spaces
# ssh_config = "/absolute/path/to/config"
```

```sh
cosmos -H build browse '~'
cosmos -H build run -p /srv/work/app --detach 'Run the tests and summarize failures.'
cosmos -H build ls
```

Cosmos starts a host on demand, not a login service. For logout survival on hosts with process cleanup policies, run `cosmos serve` under a user service manager. See [deployment notes](docs/architecture.md#deployment). SSH does not copy files, credentials or configuration between machines.

[Screenshot: dispatching a task to a local project and a loopback SSH host (v0.1)](docs/dispatch.png)

## Build

Use a current Rust stable toolchain (edition 2024; development used Rust 1.100.1). To keep local paths out of published binaries, set `RUSTFLAGS` before building. For example, in PowerShell, when using the default Cargo home:

```powershell
$env:RUSTFLAGS += " --remap-path-prefix=$HOME\.cargo=/cargo --remap-path-prefix=$PWD=/cosmos --remap-path-prefix=$HOME=/build"
```

The GPUI snapshot is pinned to the same version as GPUI Component. SQLite is bundled. Use the lockfile.

```sh
cargo build --locked --release                      # both binaries
cargo build --locked --release --no-default-features --bin cosmos  # host only
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

- Windows: C/C++ build tools and a Windows SDK including `fxc.exe`. If SDK autodetection fails set `GPUI_FXC_PATH` to its full path. The tested Windows toolchain was x86_64 GNU/MinGW with SDK 10.0.26100.0. PowerShell 7 is preferred; Windows PowerShell is the fallback.
- Linux desktop: install the development packages listed in [CI](.github/workflows/ci.yml); provide a Vulkan-capable driver and X11 or Wayland. A headless host needs no graphical stack.
- macOS: Xcode command line tools and the macOS SDK. CI is provided but not evidence of a passing native build.

## Repository

`src/engine.rs` owns admission, queues and cancellation. `src/model.rs` translates provider formats. `src/providers.rs` manages the model catalog and `src/auth.rs` handles credentials. `src/tools.rs` implements file/process effects. `src/store.rs` owns SQLite projections. `src/transport.rs` is the only local/SSH split. `src/desktop/` is the GPUI client; `src/main.rs` is the CLI. Black-box tests launch real hosts with temporary state and a deterministic local HTTP fixture.

Apache-2.0. See [LICENSE](LICENSE) and the [Lucide/Feather icon notice](docs/LICENSE-LUCIDE). Cosmos is independent of Pi, herdr, DeepSeek Harness and Zed.
