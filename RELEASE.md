# Cosmos v0.4.0 — Context Architecture & Experience Refinement

**Breaking release / 不兼容升级**：先在每台机器关闭旧客户端，等待任务结束，使用旧版 `cosmos shutdown` 停止 Host，备份完整 `COSMOS_HOME`。桌面、CLI、SSH Host 必须同步升级。协议 v3、日志格式 v2；不读取、迁移、覆盖或删除旧会话。旧记录请使用旧版本和独立的备份副本查看。

## Everything is history. Append, don't rewrite.

- A formal session records one hidden User Initialization Message. It stays first across tool loops, restarts, branch changes and summaries. No Cosmos system/developer prompt, top-level instructions or ticking clock. Native provider tools remain available.
- AGENTS.md, skill and context-extension changes append to the active branch. The first visible prompt supplies the default title, not the initialization.
- Project **+** opens a local draft, not a Host session. Text and images survive switching and reopening. A validated first send publishes the journal and queue item together. Copy and Conversation Tree sit below the message. Cache percentage uses the latest request’s reported input only.

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host。可选目录、桌面快捷方式和用户 PATH，开始菜单可启动。覆盖安装前先退出应用并停止 Host。卸载不删除用户资料或项目。也可选择 `cosmos-windows-x64.zip` 便携版。
- Linux：`cosmos-linux-x86_64-musl.tar.gz` 和 `cosmos-linux-aarch64-musl.tar.gz` 仅含 CLI 与无界面 Host。两者均为交叉编译，未在对应硬件上实机运行。
- 发布文件未签名。下载后使用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。只在可信目录运行，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.4.0/docs/guide.zh.md) · [Architecture](https://github.com/kenwaytis/cosmos/blob/v0.4.0/docs/architecture.md) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.4.0/docs/verification.md)
