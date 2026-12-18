# Free web search, local page fetching and expanded work in progress

**Cosmos 0.10.3**

- **Web tools without a key.** Cell sends searches to Exa’s free, rate-limited service and fetches public pages directly from the project Host. The Host converts static HTML to Markdown without running JavaScript. Websites see the Host’s outbound IP address.
- **Automatic fallback.** A configured DeepSeek key still takes priority, with separate billing. If DeepSeek rejects access, reports insufficient credit or rate-limits a request (HTTP 401, 402, 403 or 429), Cosmos retries the search via Exa or fetches locally. The DeepSeek key is never sent to either destination.
- **Active work.** This update turns on **Automatically expand work in progress** once for existing profiles, including those that previously turned it off. You can turn it off again in Settings and Cosmos will remember your choice.

## 中文

**Cosmos 0.10.3：免费搜索、本机抓取与工作自动展开**

- **无密钥也能联网**：Cell 使用 Exa 免费搜索（有限流），项目主机直连公开网站，将静态 HTML 转成 Markdown，不执行 JavaScript。目标网站会看到主机出口 IP。
- **自动切换**：已配置密钥时优先使用 DeepSeek，单独计费。遇到密钥失效、权限不足、余额不足或限流（HTTP 401、402、403、429），搜索词会自动发送给 Exa，网页则改由项目主机抓取。不会向 Exa 或目标网站发送 DeepSeek 密钥。
- **工作自动展开**：本次升级会为已有配置开启一次「自动展开正在进行的工作」，包括曾经关闭该选项的用户。之后可在设置中再次关闭，重启后保留选择。

## Upgrade / 升级

Finish active work and back up `COSMOS_HOME` on every machine. Verify `SHA256SUMS` for manual downloads. Install matching Desktop and CLI binaries and check the running version of each Host. Packages are unsigned; macOS is not notarized.

请先结束任务并备份各台机器的 `COSMOS_HOME`。手动下载时核验 `SHA256SUMS`，同步安装桌面端与 CLI，在「设置 → 更新」检查本机和 SSH Host 的运行版本。安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.10.3/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.10.3/docs/guide.zh.md)
