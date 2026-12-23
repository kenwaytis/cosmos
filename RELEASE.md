# More reliable Windows taskbar icon updates

**Cosmos 0.11.2**

- Windows Setup and the installed desktop app now share a stable taskbar identity with the Start menu and desktop shortcuts.
- When the artwork changes, Setup points shortcuts at a new icon file. Setup and portable updates notify Windows about changed files without restarting Explorer or clearing the system icon cache. Existing taskbar pins are not rewritten.

## 中文

**Cosmos 0.11.2：改进 Windows 任务栏图标更新**

- Windows 安装版与开始菜单、桌面快捷方式使用统一且稳定的任务栏应用标识。
- 图标内容变化时，安装程序自动更新快捷方式引用的图标路径。安装版和便携版升级时都会通知 Windows 刷新变更的文件，不重启资源管理器，不清空系统图标缓存，也不改写已有的任务栏固定项。

## Upgrade / 升级

Finish active work and back up `COSMOS_HOME` on every machine. Verify `SHA256SUMS` for manual downloads. Install matching Desktop and CLI binaries and check the running version of each Host. Packages are unsigned; macOS is not notarized.

请先结束任务并备份各台机器的 `COSMOS_HOME`。手动下载时核验 `SHA256SUMS`，同步安装桌面端与 CLI，在「设置 → 更新」检查本机和 SSH Host 的运行版本。安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.11.2/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.11.2/docs/guide.zh.md)
