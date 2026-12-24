# Parallel Cell subagents, draft autosave and clearer session status

**Cosmos 0.11.6**

- Cell can delegate independent tasks to temporary subagents in parallel and collect their results automatically. Set concurrency limits and follow subagent activity in the desktop app.
- Desktop drafts now save in the background. Closing the window flushes pending changes, and unsent project messages no longer block update restarts.
- Sidebar waves distinguish running sessions from questions waiting for your reply. Status marks stay visible on hover, and animations respect reduced motion.
- Long conversations now use indexed timeline pages. Cosmos also skips redundant idle checks and limits how much tool output is loaded at once.

## 中文

**Cosmos 0.11.6：Cell 子代理并行协作、草稿自动保存与侧栏状态提示**

- Cell 可将独立任务分派给临时子代理并行处理，并自动收集结果。你可以在桌面端设置并发上限、查看子代理的工作进度。
- 桌面端在后台自动保存草稿，关闭窗口时会写入尚未保存的修改。项目中有未发送的消息时，也能正常重启以完成更新。
- 侧栏用不同的波浪效果区分正在运行和等待你回答的会话。鼠标悬停时仍可看到状态标记，动画也会遵循减少动态效果的设置。
- 长对话改用索引分页加载，空闲时会跳过重复检查，工具输出也会限制单次加载量。

Packages are unsigned; macOS is not notarized. 安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.11.6/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.11.6/docs/guide.zh.md)
