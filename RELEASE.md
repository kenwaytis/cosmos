# Safer Windows updates and shutdown

**Cosmos 0.11.4**

- A busy Windows Host pipe no longer leaves Desktop waiting indefinitely to connect or close. Desktop and the update helper now coordinate Host shutdown and file replacement. If the Host is busy or the helper cannot reserve the profile, Desktop stays open.
- Restart checks for unsent project messages and saves drafts again before closing. Check Settings → Updates for errors. `COSMOS_HOME/update.log` records bounded diagnostic events, including lock waits, installer status and the first local sync after restart, without chat text or file paths.

**Upgrading from earlier versions:** The old updater still runs this time. If it stalls, do not launch another installer while an update is running. Save unsent text, finish tasks on all clients and close Desktop and CLI windows normally. If only Desktop is frozen, end only that unresponsive Desktop as a last resort after confirming work is idle; unsaved text may be lost. Never force-stop a busy Host or delete locks. Once the updater has exited, stop the idle Host and back up `COSMOS_HOME`. Verify `SHA256SUMS`, then run the Windows Setup asset manually for an installed copy, or replace both executables from the ZIP for a portable copy. If files are still in use, cancel and retry later. Check Desktop, CLI and the running local Host version after reopening.

## 中文

**Cosmos 0.11.4：修复 Windows 更新期间的连接和退出卡死**

- Windows 本地 Host 管道繁忙时，桌面端不会再无限等待管道而无法连接或关窗。更新时桌面端和辅助程序接力保护 Host 停机与文件替换。Host 忙碌或无法接管时保留当前窗口。
- 重启前检查项目对话中未发的消息，并在关窗前再次保存草稿。失败请看「设置 → 更新」。`COSMOS_HOME/update.log` 限量记录锁等待、安装退出码、重启后本机首次同步等诊断事件，不记录聊天内容或文件路径。

**从旧版升级请注意：** 本次仍由旧版更新器执行。若卡住，不要在更新仍在运行时叠加安装。先保存未发内容，确认所有客户端任务已结束，正常关闭桌面端和 CLI 窗口。若只有桌面端无响应，确认空闲后，最后才考虑仅结束无响应的桌面端，未保存文字可能丢失。不要强杀忙碌的 Host 或删除锁。等待更新程序退出后，停止空闲 Host 并备份 `COSMOS_HOME`。核验 `SHA256SUMS`，安装版手动运行本页的 Windows Setup，便携版从 ZIP 同时替换两个程序。若仍提示占用，请取消并稍后重试。重开后核对桌面端、CLI 和运行中的本地 Host 版本。

Packages are unsigned; macOS is not notarized. 安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.11.4/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.11.4/docs/guide.zh.md)
