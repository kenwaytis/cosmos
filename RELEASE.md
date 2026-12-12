# Cosmos v0.4.4 — Windows 覆盖升级与卸载

- **空闲 Host 自动退出**：解决关闭桌面后后台 Host 仍占用 `cosmos.exe`、无法覆盖升级的问题。从 v0.4.x 升级可直接运行新版安装包，无需手动执行 `cosmos shutdown`。新安装包生成的卸载程序也会在删除文件前执行检查。
- **保护运行中的任务**：先检查本地任务，再询问是否关闭桌面。请先保存未发送的内容。任务正在运行或等待回答时可以重试、取消，或选择强制升级／卸载。静默模式遇到需要确认的情况会中止。
- **强制操作**：确认后尝试正常停止任务，若本地 Host 在 10 秒后仍未退出，强制结束已核实的目标进程。此操作可能中断文件写入或留下子进程。若其他 CLI 或其他配置目录的实例仍在占用文件，请关闭后重试。

平时关闭桌面仍不停止 Host。协议 v3、日志 v2 不变，不迁移 v0.4.x 会话。安装程序不管理 SSH 远端或其他目录的便携版，请分别升级。从 v0.3.x 或更早版本升级请先阅读 [v0.4.0 说明](https://github.com/kenwaytis/cosmos/releases/tag/v0.4.0)。

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host；`cosmos-windows-x64.zip` 为便携版。卸载不删除用户资料或项目。
- Linux：`cosmos-linux-x86_64-musl.tar.gz` 和 `cosmos-linux-aarch64-musl.tar.gz` 仅含 CLI 与无界面 Host，均为交叉编译，未在对应硬件上实机运行。
- 发布文件未签名。下载后使用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。只在可信目录运行，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.4.4/docs/guide.zh.md) · [Architecture](https://github.com/kenwaytis/cosmos/blob/v0.4.4/docs/architecture.md) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.4.4/docs/verification.md)
