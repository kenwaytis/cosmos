# Cosmos v0.5.0 — Color Themes

- 桌面端新增 12 套内置配色，支持跟随系统、分别指定浅色与深色主题、即时预览和独立强调色。原有浅深偏好会自动保留。
- 「设置 → 外观」可导入、复制、打开本地主题目录。支持 UTF-8 JSON、按需覆盖、自动热重载及错误恢复，不需重启或修改远程主机。
- 主会话、输入、Markdown、Diff、提问、工具、对话树、指标和设置共用一份语义配色。主题仅改变颜色，不修改字体和布局。沿用协议 v3 与会话日志 v2。

[实机主题画廊](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/themes/gallery.png) · [制作和分享](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/themes.md) · [JSON Schema](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/theme-v1.schema.json)

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host；`cosmos-windows-x64.zip` 为便携版。
- Linux：`cosmos-linux-x86_64-musl.tar.gz`、`cosmos-linux-aarch64-musl.tar.gz` 包含 CLI 与无界面 Host。本次仅交叉构建，未实机运行。
- 发布文件未签名。下载后用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。仅连接可信账号，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/guide.zh.md) · [部署截图](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/ssh-deploy.png) · [远程任务截图](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/ssh-session.png) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.5.0/docs/verification.md)
