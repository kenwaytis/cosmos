# Cosmos v0.4.5 — SSH 远程 Host 自动部署

- 在 **设置 → 主机与连接** 添加 SSH 别名，保存后立即连接。无需预先在 Linux x86_64 或 ARM64 安装 Cosmos，也不需要 sudo、Rust、改 PATH 或让远端访问 GitHub。使用系统 OpenSSH，需已完成主机密钥确认和非交互式密钥登录。
- 本机按客户端版本获取 Linux musl 发行包，核对 SHA-256，通过同一条 SSH 连接传输并验证。受管二进制按版本和摘要存放在远端 `~/.cosmos/hosts/` 下。匹配时跳过下载和部署；连接失败可重试。
- 升级仅请求已确认的旧版受管进程在空闲时退出，不强制中断任务。忙碌时复用兼容进程，空闲后下次连接再切换。保留手动安装、项目、历史和配置。模型与凭据仍在执行任务的主机上配置。已设置 `hosts.binary` 的用户保持手动模式；如需自动部署，请移除此项并重开客户端。

沿用协议 v3、会话日志 v2。从 v0.3.x 或更早版本升级请先阅读 [v0.4.0 说明](https://github.com/kenwaytis/cosmos/releases/tag/v0.4.0)。

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host；`cosmos-windows-x64.zip` 为便携版。
- Linux：`cosmos-linux-x86_64-musl.tar.gz`、`cosmos-linux-aarch64-musl.tar.gz` 包含 CLI 与无界面 Host。已通过真实 SSH 验证 Linux x86_64，ARM64 仅交叉构建。
- 发布文件未签名。下载后用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。仅连接可信账号，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.4.5/docs/guide.zh.md) · [部署截图](https://github.com/kenwaytis/cosmos/blob/v0.4.5/docs/ssh-deploy.png) · [远程任务截图](https://github.com/kenwaytis/cosmos/blob/v0.4.5/docs/ssh-session.png) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.4.5/docs/verification.md)
