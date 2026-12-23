# A new Cosmos icon and better Linux desktop integration

**Cosmos 0.11.1**

- The new black-and-white orbital C appears in Desktop, the Windows executables and Setup. Your Personal Agent avatar stays yours.
- The GNU Linux desktop archive now includes a launcher and hicolor icons. The window uses the same identity on Wayland and X11. Extract the archive and run `bash install.sh` for a per-user installation. Direct launch still works.
- Run the installer again from the new archive to refresh icons, or `bash install.sh uninstall` to remove the installation and keep your data.

## 中文

**Cosmos 0.11.1：全新 Cosmos 图标与 Linux 桌面集成改进**

- 桌面端、Windows 可执行文件及安装程序采用全新黑白星环 C 标志，不改变个人智能体头像。
- Linux GNU 桌面包新增应用入口与 hicolor 图标，Wayland 和 X11 窗口使用统一应用标识。解压后运行 `bash install.sh` 即可为当前用户安装，也可直接运行。
- 在新版解压目录重复安装即可刷新图标；运行 `bash install.sh uninstall` 卸载，保留用户数据。

## Upgrade / 升级

Finish active work and back up `COSMOS_HOME` on every machine. Verify `SHA256SUMS` for manual downloads. Install matching Desktop and CLI binaries and check the running version of each Host. Packages are unsigned; macOS is not notarized.

请先结束任务并备份各台机器的 `COSMOS_HOME`。手动下载时核验 `SHA256SUMS`，同步安装桌面端与 CLI，在「设置 → 更新」检查本机和 SSH Host 的运行版本。安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.11.1/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.11.1/docs/guide.zh.md)
