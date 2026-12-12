# Cosmos v0.4.1 — OpenAI subscription prompt caching

Cosmos now sends the existing per-session `prompt_cache_key` as the `session_id` HTTP header on ChatGPT subscription requests. This improves prompt reuse across tool calls, follow-up messages and Host restarts. No change to initialization, tool definitions, history replay, cache accounting or other providers.

**兼容 v0.4.0**：继续使用协议 v3 和会话日志格式 v2，无需迁移。更新前退出 Desktop，等任务完成，使用 `cosmos shutdown` 停止旧 Host。本地或 SSH 工作区请更新实际执行请求的 Host。若从 v0.3.x 或更早版本升级，请先阅读[升级说明](https://github.com/kenwaytis/cosmos/releases/tag/v0.4.0)。

在一次 Windows 实机对照中，使用 `gpt-6.3-astra`、相同长度的长前缀和六次连续 `read`，v0.4.0 七次请求的缓存读取均为零。修复后，首条请求冷启动，后六条命中率为 97.27%–98.55%。缓存由服务端管理，短输入、新增内容和路由变化都可能影响命中率；不保证固定比例或额度节省。

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host；`cosmos-windows-x64.zip` 为便携版。卸载不删除用户资料或项目。
- Linux：`cosmos-linux-x86_64-musl.tar.gz` 和 `cosmos-linux-aarch64-musl.tar.gz` 仅含 CLI 与无界面 Host，均为交叉编译，未在对应硬件上实机运行。
- 发布文件未签名。下载后使用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。只在可信目录运行，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.4.1/docs/guide.zh.md) · [Architecture](https://github.com/kenwaytis/cosmos/blob/v0.4.1/docs/architecture.md) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.4.1/docs/verification.md)
