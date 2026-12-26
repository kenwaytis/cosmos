<p align="center"><img src="assets/cosmos.png" width="80" height="80" alt="Cosmos"></p>

# Cosmos

**换个项目，接着聊。换个思路，从任意一步分叉。关掉窗口，任务照常运行。**

Cosmos 是用 Rust 和 GPUI 构建的开源、本地优先的 AI 编程工作台。**Cosmos Agent** 是你的个人智能体，能记住你的偏好，跨项目协调工作。你可以让它把任务交给已有的 **Codex、Claude Code、Pi** 或内置的编程智能体 **Cell**，再从原生桌面或 CLI 跟进本机和 SSH 主机上的进展。

[下载](#下载) · [快速开始](#快速开始) · [Host 架构](#host-first) · [认识 Cell](#认识-cell) · [CLI](#cli) · [使用指南](docs/guide.zh.md) · [English](README.md)

> Atlas 在我电脑上能跑过测试，为什么到 CI 就挂了？让一个智能体查测试命令，另一个对比运行环境。找出两边从哪一步开始不一样，先别改代码。

![Cosmos 深色界面：三个临时智能体的任务、状态和用量汇总在同一条回复里](docs/subagents/dark-group.png)

## 一个个人智能体，串起多个项目

**先说问题，不必先选仓库。** Cosmos Agent 可以为你开一个项目会话，把调查结果带回原对话。想看依据，点开委派记录就能核对具体命令。点左栏头像回到 Cosmos，下次追问时，它还能接着之前的项目会话往下查。

**长期记忆是你能读写的 Markdown 文件。** 比如告诉它：“以后排查 CI，先把失败的那条命令列出来。” 你可以在本机 `COSMOS_HOME/personal/` 下的 `USER.md`、`MEMORY.md` 和项目笔记里核对、修正它记住的内容。想确认当时的原话，还能让它[查找历史消息](docs/history.md)。Cosmos 在对话中维护[长期记忆](docs/recollection.md)，不额外调用后台模型提取记忆。

## Host first

**会话属于运行代码的主机，不属于打开它的窗口。** 在桌面端把任务派到开发机，关掉窗口，稍后从终端运行 `cosmos -H devbox watch SESSION_ID`。只要远端 Host 还在运行，你接上的就是原来的会话，能看到工具记录和最新进展。

```text
Desktop (GPUI) ─┬─ local IPC ─── Local Host  ── checkout A
CLI ────────────┤
                └─ SSH ───────── Remote Host ── checkout B
```

- **桌面端和 CLI 是同一个 Host 的两种客户端。** Host 管理任务队列、工具执行和 JSONL 历史。独立会话可以并行推进，同一会话里的消息按队列处理。重连不会重新执行命令。
- **代码在哪，Host 就在哪。** 本机走进程间通信，远端走 SSH。仓库不用同步，模型凭据按主机管理，也无需为 Host 开放额外的 TCP 端口或部署云端协调服务。

[架构设计](docs/architecture.md) · [本机与 SSH 传输](src/transport.rs) · [连接远端](#ssh)

## 从改变主意的那一步，试试另一条路

假设智能体查出了版本差异，建议升级 CI 环境。你想看看另一种做法：如果把本地依赖固定到旧版本呢？按 **Ctrl/⌘ + T** 打开对话树，找到第一次出现版本差异的工具结果，预览后从那里分叉。两套方案都留在同一个会话里。

![对话树中橙色连线标出当前路径，右侧可预览所选节点并从这里分叉](docs/conversation-tree.png)

- **改写问题，保留原路。** 编辑旧消息并重新发送，附件会一起带上。原问题和后续回复都还在，随时可以切回去。
- **历史记录开放可读。** 每个会话都是一份[只追加的 JSONL 日志](src/store.rs)，保存在 `COSMOS_HOME/sessions/v2/<id>.jsonl`。你可以用自己的工具分析日志，跨分支搜索，或把当前路径导出成 Markdown。
- **分叉的是对话，不是文件。** 切换分支只改变智能体看到的上下文，不会重放命令或回滚文件。要并行修改同一个仓库，请用 Git worktree 隔离工作目录。

## 左边看对话，右边管文件和 Git

智能体改完代码，不用翻回工具记录找文件。打开**本地项目**的右侧栏，就能一边对照它的解释，一边整理这次提交。

- **文件资源管理器**：展开项目目录，复制文件的绝对路径，或双击文件用系统默认应用打开。
- **Git 管理器**：查看当前分支、变更文件和提交历史图。用 `+` 和 `−` 逐个暂存或取消暂存，再填写提交信息。提交会包含仓库里所有已暂存的改动，包括在其他工具中暂存的文件。

## 认识 Cell

### Pi 式极简内核

从[编程提示词](src/context.rs)和[工具定义](src/tools.rs)就能读懂 Cell 的基本工作方式。日常编码围绕 `read`、`edit`、`write`、`shell` 展开。提示词交代主机环境、Shell 和工作目录，项目约定写进 `AGENTS.md`，更具体的工作流交给[技能与扩展](docs/extensions.md)。

### 只追加上下文，让提示词缓存尽量命中

如果每轮都更新提示词开头的时间戳，后面再长的相同内容也可能无法复用。Cell 只在会话开始时写入一次初始化信息，不插入动态时间。之后即使项目指令或技能有变化，也把变化追加到末尾。沿同一路径继续时，上一次请求的输入就能完整保留为下一次请求的前缀。

在覆盖五种请求格式的[离线回放测试](src/metrics/prefix.rs)中，**25 次追加都保留了 100% 的上一轮输入前缀**，包括更新记忆和写入工具结果。前缀保留率衡量的是可复用的部分；供应商实际命中了多少，另看[缓存用量](docs/prefix.md)。切换模型、跳转分支或压缩上下文都可能影响复用。

### 并行做事，不让临时任务占满侧栏

只读查代码，用 **explorer**；负责一处明确的改动，用 **worker**；通用任务交给 **default**。Cell 把同一轮派出的子智能体收在一个任务组里。你可以展开[工具记录](docs/subagents/tools.png)，单独停止某个任务，按 **Esc** 回到刚才写了一半的草稿。临时任务留在当前 Host，[外部智能体](docs/native-subagents.md)则沿用各自的工具和权限。

### 原生桌面，只同步变化的部分

桌面端用 **GPUI** 渲染。写到一半想先讨论方案？在编程会话里按 **Tab**，只对这一条消息开启讨论模式。看对话树时，展开能看到工具调用和结果，收起后仍能一眼找到失败节点与分叉点。[浏览主题](docs/themes/gallery.png)

Rust Host 可以[脱离图形环境运行](#构建与贡献)。模型流式回复时，Host 可以只传新增的文字。在一次[本机同步基准测试](docs/sync-performance.md)中，已有 1,000 个会话时，传送一条 100 KiB 回复的序列化数据量从全量快照的 **30.6 MB 降至 141 KB**。测试只统计回复更新，不含首次同步和界面渲染。

## 快速开始

> **请使用可信仓库和非特权账户。** “先别改代码”是任务要求，不是沙箱。智能体和扩展可能无需确认就执行命令、修改文件。

1. [下载桌面版](#下载)。运行 Windows 安装程序，或解压桌面包，保持两个可执行文件在同一目录，启动 `cosmos-desktop`。
2. 打开**设置 → 模型中心 → 渠道与模型 → 连接供应商**，为本机 Host 配置对话模型。凭据只填在设置里，不要发到聊天中。
3. 选择 **Cosmos Agent**，把开头的 Atlas 换成你的项目名或绝对路径。没有现成的 CI 故障？可以先问：“我想在本地按 CI 的方式跑测试，该用哪些命令？请引用工作流和脚本，先不要执行。”
4. 点开委派记录核对依据。想直接在某个仓库开始工作，点仓库旁的 **+** 即可。

## 下载

| 平台 | 下载 | 内容 |
| --- | --- | --- |
| Windows x64 | [安装程序](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-windows-x64-setup.exe) · [ZIP](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-windows-x64.zip) | 桌面、CLI 与 Host |
| Linux x86-64 Desktop | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-linux-x86_64-gnu.tar.gz) | 桌面、CLI 与 Host (GNU) |
| Linux x86-64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-linux-x86_64-musl.tar.gz) | CLI 与无头 Host (musl) |
| Linux ARM64 | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-linux-aarch64-musl.tar.gz) | CLI 与无头 Host (musl) |
| macOS Apple silicon | [tar.gz](https://github.com/kenwaytis/cosmos/releases/latest/download/cosmos-macos-arm64.tar.gz) | 桌面、CLI 与 Host (未公证) |

[最新稳定版](https://github.com/kenwaytis/cosmos/releases/latest) · [NixOS](docs/nixos.md) · [升级与恢复](RELEASE.md) · [验证范围](docs/verification.md)

安装包未签名。安装前请用 `sha256sum`（Linux）、`shasum -a 256`（macOS）或 `Get-FileHash`（PowerShell）与 [SHA256SUMS](https://github.com/kenwaytis/cosmos/releases/latest/download/SHA256SUMS) 核对。Linux 桌面需要 Vulkan 和 X11 或 Wayland。

<details>
<summary>Linux 桌面安装与卸载</summary>

解压 **x86-64 GNU** 包，在解压目录运行 `bash install.sh`，然后从应用菜单启动 **Cosmos**。两个程序安装在 `~/.local/lib/io.github.kenwaytis.Cosmos/`，启动器和 hicolor 图标安装到 `$XDG_DATA_HOME`（默认 `~/.local/share`），不改动 `PATH` 中已有的 CLI。也可以不安装，直接运行 `./cosmos-desktop`。

结束任务并关闭桌面端后，在新版解压目录重复运行安装命令即可更新程序和图标。应用内更新只替换配套程序，保留启动器。运行 `bash install.sh uninstall` 卸载，用户数据保留。多用户共享时用 `sudo bash install.sh --system` 安装或升级到 `/usr/local`，用 `sudo bash install.sh --system uninstall` 卸载。两种范围选一种即可。若曾手工创建入口，请核对旧快捷方式，必要时重新固定 Cosmos。

</details>

## 模型与账号

个人对话和项目任务可以用不同的模型。每台 Host 独立认证，委派策略在**设置 → Agent 管理**中配置。

| 使用方式 | 如何接入 |
| --- | --- |
| Cell | 支持 DeepSeek、OpenAI Responses、Anthropic Messages 和兼容 Chat Completions 的服务，包括本地模型服务。见[配置示例](config.example.toml)。 |
| Codex、Claude Code、Pi | 沿用各自 CLI 的凭据、权限和配额。`cosmos agents` 检查可执行程序，不验证登录状态。见[适配说明](docs/runtime.md)。 |
| ChatGPT 订阅 | 通过 OpenAI 登录是实验功能，与 API 分开计费。见[验证范围](docs/verification.md)。 |

## CLI

**不用 API 密钥，先试试 Host。** 将 `cosmos` 所在目录加入 `PATH`，在可信项目里运行下面的命令。把 `SESSION_ID` 换成 `new` 输出的 ID，历史中应出现 `hello`。

```sh
cosmos new .
cosmos shell SESSION_ID 'echo hello'
cosmos watch SESSION_ID
```

**配置好模型后，从终端委派任务。** 把 Atlas 换成你的项目名，用 `ls` 查找项目会话 ID。

```sh
cosmos models --json
cosmos run --personal '请委派编程智能体查一下 Atlas 的 CI 如何跑测试。引用文件，不改代码，也不运行测试。'
cosmos ls
cosmos show SESSION_ID --json
cosmos tree SESSION_ID
cosmos export SESSION_ID > transcript.md
```

**从旧节点试另一种方案。** 在空闲的 Cell 会话中，把 `7` 换成 `tree` 列出的节点编号。`preview` 只预览，`branch` 则切换路径并发送新消息。

```sh
cosmos preview SESSION_ID 7
cosmos branch SESSION_ID 7 '如果改成固定本地依赖版本呢？'
```

## SSH

用 `ssh -T -oBatchMode=yes devbox echo ok` 验证可信 OpenSSH 别名，再到**设置 → 主机与连接**添加。Linux x86-64/ARM64 或 Windows x64（PowerShell 5.1）可留空 `binary` 自动部署。只部署程序，不复制仓库或凭据。不要把 `cosmos connect` 暴露为未经认证的网络服务。

```sh
cosmos -H devbox ls
cosmos -H devbox remote --json
```

将 `devbox` 换成配置的 Host 名称。Host 按需启动，注销策略可能终止进程。[部署](docs/architecture.md#deployment) · [SSH 会话](docs/ssh-session.png)

## 隐私与限制

Cosmos 适合可信的本地和 SSH 开发环境，不提供不可信代码隔离或多租户执行服务。

- **确认所有 Host 都可信。** 个人对话能读取所有已配置 SSH Host（含旧配置）的公开项目历史和工具结果，并委派任务。目录授权与 Shell、Git 权限分开。委派不会让普通项目会话反向访问个人对话。
- **本地存储不等于离线。** 提示、文件内容和工具结果可能以明文保存在 Host 并发送给供应商。切换供应商可能传递旧上下文；需要隔离时请新建会话。桌面直接加载公网图片，图片服务器可见你的 IP 和请求 URL。
- **注意费用。** 自动标题可能单独发送首条消息。关闭桌面后，委派跟进仍可能计费。无论使用哪个模型，配置 DeepSeek 密钥后，Cell 都会将搜索词和抓取网址发送给 DeepSeek，单独计费。未配置密钥、鉴权失败、余额不足或被限流时，搜索词会发送给 Exa 的免费 MCP 服务（有限流），项目主机直接抓取公开网页并将 HTML 转为 Markdown。

<details>
<summary>升级、远程 Host 与数据兼容性</summary>

**升级：**桌面默认在启动时及每小时检查 GitHub。**设置 → 更新**显示实际运行的 Host。更新桌面不会替换 SSH 守护进程。远端默认空闲时自动更新，也可改为先询问或手动。升级前请等任务完成、保存草稿，备份各机配置目录及外部智能体数据。**0.4.0 之前的数据与协议 v4 / 日志 v2 不兼容**，不会自动迁移。替换程序前请阅读[恢复说明](RELEASE.md)。

</details>

## 构建与贡献

使用稳定版 Rust（2024 edition）和仓库中的锁文件。各平台依赖见 [CI 配置](.github/workflows/ci.yml)。反馈问题时请附复现步骤、操作系统、Host 版本和相关测试，移除凭据和私人对话。

```sh
cargo build --locked --bins                                      # 桌面端与配套 Host
cargo build --locked --release --no-default-features --bin cosmos  # 仅 CLI 与无头 Host
cargo test --locked
```

<details>
<summary>开发流程与平台要求</summary>

日常开发先运行 `cargo build --locked --bins`，让 Desktop 与同目录的 `cosmos` Host 保持一致。只改 `src/desktop/` 后，用 `cargo run --locked --bin cosmos-desktop` 即可。修改共享源码、依赖或配置模板后，请重新构建两个程序。开发构建默认启用增量编译，CI 关闭增量编译；只有推送匹配版本的 `vX.Y.Z`（含预发布）标签才制作发行包。

用 `python3 scripts/bench-build.py` 测量开发编译时间。脚本在临时副本中依次执行首次构建、无改动构建、修改窗口标题和修改共享源码，检查 Host 构建标识及共享库复用情况。需要 Git、Python 3 和数 GB 临时空间，不会清理本地 `target`。

```sh
cargo build --locked --release                      # both binaries
cargo build --locked --release --no-default-features --bin cosmos  # host only
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

Windows 需要 C/C++ 工具和含 `fxc.exe` 的 Windows SDK；macOS 需要 Xcode 命令行工具和 macOS SDK。无头 Host 不需要图形栈。[平台要求与打包发布](README.md#build)

</details>

## 源码导航

| 跟着一次请求读源码 | 入口 |
| --- | --- |
| 从桌面或终端连接本机或远端 Host | [GPUI](src/desktop/) · [CLI](src/main.rs) · [传输](src/transport.rs) · [实时同步](src/live_sync.rs) |
| 从个人智能体委派到项目会话，再拆分临时任务 | [委派](src/delegation.rs) · [执行引擎](src/engine.rs) · [子智能体](src/engine/subagents.rs) |
| 从会话日志构造模型输入，发送给供应商 | [存储](src/store.rs) · [上下文](src/context.rs) · [请求格式](src/model.rs) · [供应商](src/providers.rs) |

[使用指南](docs/guide.zh.md) · [架构](docs/architecture.md) · [上下文检查点](docs/epochs.md) · [运行时](docs/runtime.md) · [主题](docs/themes.md)

## 许可证

[Apache-2.0](LICENSE) · [Lucide/Feather 图标声明](docs/LICENSE-LUCIDE)。Cosmos 独立于 Pi、herdr、DeepSeek Harness 和 Zed。
