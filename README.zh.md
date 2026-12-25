<img src="assets/cosmos.png" width="80" height="80" alt="Cosmos">

# Cosmos

**Cosmos 是拥有工程能力的个人智能体。** 先说目标，不用先选仓库，也不用自己管理多个会话。Cosmos 可以把工作交给你已有的 **Codex、Claude Code 或 Pi**，也可以用内置的编程智能体 **Cell**，再把结果带回原对话。

[下载稳定版](#下载) · [快速开始](#快速开始) · [CLI](#cli) · [English](README.md)

> 我刚接手 Atlas。请委派编程智能体只读梳理这个项目：本地怎么启动？每一步的依据在哪个文件？不要安装依赖、启动服务或修改文件。

**一个个人智能体，多个项目会话。** 从对话里的委派事件进入项目，核对命令和文件，再回到个人智能体。Host 在项目所在的机器上运行，可以在本机，也可以通过 SSH 连接。关掉桌面窗口后，仍能用 CLI 跟踪同一会话。无需云端协调服务，也不必同步仓库。

![Cosmos 对话树](docs/conversation-tree.png)

**在 Cell 中并行工作。** 可以让个人智能体或工程会话派两个只读 explorer 分别检查实现和测试。在对话内展开任务组，查看工具记录或单独停止任务；按 Esc 回到父会话草稿。临时任务留在当前 Host，不占侧栏会话。只有个人智能体能通过模型工具委派长期工程会话。[设置与角色](docs/runtime.md#子智能体设置sub-agents) · [任务组](docs/subagents/dark-group.png) · [详情](docs/subagents/tools.png)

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

### Linux 桌面安装

解压 **x86-64 GNU** 包，在解压目录运行 `bash install.sh`，然后从应用菜单启动 **Cosmos**。两个程序安装在 `~/.local/lib/io.github.kenwaytis.Cosmos/`，启动器和 hicolor 图标安装到 `$XDG_DATA_HOME`（默认 `~/.local/share`），不改动 `PATH` 中已有的 CLI。也可以不安装，直接运行 `./cosmos-desktop`。

结束任务并关闭桌面端后，在新版解压目录重复运行安装命令即可更新程序和图标。应用内更新只替换配套程序，保留启动器。运行 `bash install.sh uninstall` 卸载，用户数据保留。多用户共享时用 `sudo bash install.sh --system` 安装或升级到 `/usr/local`，用 `sudo bash install.sh --system uninstall` 卸载。两种范围选一种即可。若曾手工创建入口，请核对旧快捷方式，必要时重新固定 Cosmos。

## 快速开始

> **只在可信项目中用非特权账户尝试。** “只读”是任务要求，不是沙箱。智能体和扩展可能无需确认就读写文件、执行命令。需要强制隔离时，请在操作系统层面限制权限。

1. **打开 Cosmos。** 运行 Windows 安装程序或解压桌面版，保持两个可执行文件在同一目录，启动 `cosmos-desktop`（Windows 为 `cosmos-desktop.exe`）。首次进入与 **Cosmos** 的对话。以后默认恢复上次会话。
2. **连接对话模型。** 在**设置 → 模型中心 → 渠道与模型 → 连接供应商**配置本机模型。只在设置中填写凭据，别发到聊天里。发送前核对所用模型。API 用量与订阅分开计费。[账号选项](#模型与账号)
3. **发送上面的请求。** 把 Atlas 换成你的项目名。找不到项目或遇到重名时，补充 Host 和绝对路径。在对话中核对目录搜索或登记请求，无需开放全部目录。
4. **核对结果。** 看回复是否列出前置条件、启动命令，以及 README 章节或包脚本等依据。如果文档和脚本不一致，追问：“CI 实际用了哪条命令？请引用工作流文件，不要执行。”点委派事件查看项目会话，或在右栏 **Cosmos → 活动** 跟踪任务。

**回到 Cosmos 还是直接编码？** 点击左栏的头像卡片，继续与唯一的个人智能体对话。点具体项目旁的 **+** 则直接在该项目新建会话。详见[使用指南](docs/guide.zh.md)。

## 模型与账号

每台 Host 独立认证。回复个人对话的模型和执行项目工作的智能体可以不同。在**设置 → Agent 管理**检查目标 Host 上的执行器，另行配置该 Host 的委派策略。

- **Cell：**支持 DeepSeek、OpenAI Responses、Anthropic Messages 和兼容 Chat Completions 的服务，包括本地服务。填写基础 URL 后获取目录或手动添加准确的模型 ID。协议和环境变量见[配置示例](config.example.toml)。`cosmos init` 显示配置路径，`cosmos reload` 重新加载配置。
- **ChatGPT 订阅：**通过 OpenAI 登录是实验功能，与 OpenAI API 独立计费。可用模型取决于账号。续期、撤销和套餐限制[未完整实测](docs/verification.md#native-conversation-timeline)。
- **外部编程智能体：**Codex、Claude Code 和 Pi 沿用各自 CLI 的凭据、权限和配额。`cosmos agents` 探测可执行程序，不验证账号可用性。只配置可信程序。[安装与适配限制](docs/runtime.md)

## CLI

**无需 API 密钥即可自检。** 将解压后包含 `cosmos` 的目录加入 `PATH`，在可信项目中运行。把 `SESSION_ID` 换成 `new` 输出的 ID。历史中应出现 `hello`。这只验证 Host 和 Shell，不验证模型。

```sh
cosmos --version
cosmos new .
cosmos shell SESSION_ID 'echo hello'
cosmos watch SESSION_ID
```

**配好模型后**，可从终端发起同样的个人委派。脚本可用 `models --json` 获取模型路由，用 `show SESSION_ID --json` 查看会话状态和指标。用 `ls` 查项目会话 ID。

```sh
cosmos models --json
cosmos run --personal '请委派智能体只读梳理 Atlas，逐步列出启动方法和文件依据。不要安装依赖、启动服务或编辑文件。'
cosmos ls
cosmos show SESSION_ID --json
cosmos tree SESSION_ID
cosmos export SESSION_ID > transcript.md
```

每个会话有独立的追加式 JSONL 日志。分支或移动 Head 只改变对话上下文，**不会回滚工作目录**。[会话树](docs/conversation-tree.png) · [会话指标](docs/architecture.md#session-metrics) · [运行时与会话授权](docs/runtime.md#通信与授权)

## 隐私与限制

Cosmos 适合可信的本地和 SSH 开发环境，不提供不可信代码隔离或多租户执行服务。

- **确认所有 Host 都可信。** 个人对话能读取所有已配置 SSH Host（含旧配置）的公开项目历史和工具结果，并委派任务。目录授权与 Shell、Git 权限分开。委派不会让普通项目会话反向访问个人对话。
- **本地存储不等于离线。** 提示、文件内容和工具结果可能以明文保存在 Host 并发送给供应商。切换供应商可能传递旧上下文；需要隔离时请新建会话。桌面直接加载公网图片，图片服务器可见你的 IP 和请求 URL。
- **注意费用。** 自动标题可能单独发送首条消息。关闭桌面后，委派跟进仍可能计费。无论使用哪个模型，配置 DeepSeek 密钥后，Cell 都会将搜索词和抓取网址发送给 DeepSeek，单独计费。未配置密钥、鉴权失败、余额不足或被限流时，搜索词会发送给 Exa 的免费 MCP 服务（有限流），项目主机直接抓取公开网页并将 HTML 转为 Markdown。
- **个人工作区在本机。** Cosmos 使用 `COSMOS_HOME/personal/` 下的[记忆与人格](docs/recollection.md)和 `workspace/` 工作目录。个人智能体可按需回查对话、维护文档，不由后台模型提取记忆。Shell 使用本机账户权限。

## SSH

用 `ssh -T -oBatchMode=yes devbox echo ok` 验证可信 OpenSSH 别名，再到**设置 → 主机与连接**添加。Linux x86-64/ARM64 或 Windows x64（PowerShell 5.1）可留空 `binary` 自动部署。只部署程序，不复制仓库或凭据。不要把 `cosmos connect` 暴露为未经认证的网络服务。

```sh
cosmos -H devbox ls
cosmos -H devbox remote --json
```

将 `devbox` 换成配置的 Host 名称。Host 按需启动，注销策略可能终止进程。[部署](docs/architecture.md#deployment) · [SSH 会话](docs/ssh-session.png)

**升级：**桌面默认在启动时及每小时检查 GitHub。**设置 → 更新**显示实际运行的 Host。更新桌面不会替换 SSH 守护进程。远端默认空闲时自动更新，也可改为先询问或手动。升级前请等任务完成、保存草稿，备份各机配置目录及外部智能体数据。**0.4.0 之前的数据与协议 v4 / 日志 v2 不兼容**，不会自动迁移。替换程序前请阅读[恢复说明](RELEASE.md)。

## 文档

[使用指南](docs/guide.zh.md) · [架构](docs/architecture.md) · [扩展与技能](docs/extensions.md) · [上下文检查点](docs/epochs.md) · [用量与缓存](docs/prefix.md) · [主题](docs/themes.md) · [主题预览](docs/themes/gallery.png)

## 构建与贡献

使用最新稳定 Rust（2024 edition）和锁文件。贡献时请附复现步骤、操作系统、Host 版本和相关测试，移除凭据和私人对话。参见 [CI 依赖](.github/workflows/ci.yml)。

日常开发先运行 `cargo build --locked --bins`，让 Desktop 与同目录的 `cosmos` Host 保持一致。只改 `src/desktop/` 后，用 `cargo run --locked --bin cosmos-desktop` 即可。修改共享源码、依赖或配置模板后，请重新构建两个程序。开发构建默认启用增量编译，CI 关闭增量编译；只有推送匹配版本的 `vX.Y.Z`（含预发布）标签才制作发行包。

用 `python3 scripts/bench-build.py` 测量开发编译时间。脚本在临时副本中依次执行首次构建、无改动构建、修改窗口标题和修改共享源码，检查 Host 构建标识及共享库复用情况。需要 Git、Python 3 和数 GB 临时空间，不会清理本地 `target`。

```sh
cargo build --locked --release                      # both binaries
cargo build --locked --release --no-default-features --bin cosmos  # host only
cargo test --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

Windows 需要 C/C++ 工具和含 `fxc.exe` 的 Windows SDK；macOS 需要 Xcode 命令行工具和 macOS SDK。无头 Host 不需要图形栈。[平台要求与打包发布](README.md#build) · [源码导航](README.md#repository)

## 许可证

[Apache-2.0](LICENSE) · [Lucide/Feather 图标声明](docs/LICENSE-LUCIDE)。Cosmos 独立于 Pi、herdr、DeepSeek Harness 和 Zed。
