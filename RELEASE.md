# Cosmos v0.4.6 — Session Metrics

- 输入框下的三个指标组分别展示活跃分支上下文、累计执行时间与平均 TPS、累计 Token 与加权缓存命中率。点击向上展开，再次点击、点外部或 Esc 关闭。
- Host 记录模型请求和并行工具的实际耗时，排除回合间空闲和等待用户答复的时间。计入重试、压缩和中断前已报告的用量。切换分支不会重置消耗。`≈` 表示估算，`—` 表示没有有效数据。
- 沿用协议 v3、会话日志 v2。旧会话尽量恢复已报告的用量，不补造时间。旧 Host 不提供新数据，请升级。自动管理的 SSH Host 空闲后重新连接即可更新。升级 Windows 前请保存草稿，等待本地任务完成。

[状态栏](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/metrics.png) · [上下文](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/metrics-context.png) · [会话统计](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/metrics-performance.png) · [用量](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/metrics-usage.png)

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host；`cosmos-windows-x64.zip` 为便携版。
- Linux：`cosmos-linux-x86_64-musl.tar.gz`、`cosmos-linux-aarch64-musl.tar.gz` 包含 CLI 与无界面 Host。已通过真实 SSH 验证 Linux x86_64，ARM64 仅交叉构建。
- 发布文件未签名。下载后用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。仅连接可信账号，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/guide.zh.md) · [部署截图](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/ssh-deploy.png) · [远程任务截图](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/ssh-session.png) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.4.6/docs/verification.md)
