# A continuous work timeline and channel-first model management

**Cosmos 0.10.2**

- **Work timeline.** Tool calls and model-provided thinking summaries share a single timeline. A temporary wait gives way to the next step without erasing completed work. Expand a summary below its one-line, 24-character preview. New profiles show active work expanded; existing preferences are preserved.
- **Session statistics.** Personal chats and project sessions use the same footer. Time and speed sit on the left; context, usage, cache hits and quota appear on the right as available. Session, model and tool clocks update from one Host sample. External agents retain their reported usage scope.
- **Composer.** The attachment button stays in place. Find project session connections and session actions under **…** in the top right. Sending, steering, queues and stopping are unchanged.
- **Model center.** Browse and search models by channel, add profiles, manage visibility and favorites, and test connections separately from model calls. **Defaults & behavior** groups the Host default and title settings. Existing conversations keep their model selection.
- **Updates.** A single page shows Desktop and each Host, with expandable build, protocol and policy details. Review blocking tasks before restarting. Checking for Desktop updates does not install SSH updates.

## 中文

**Cosmos 0.10.2：连续工作时间线与按渠道管理模型**

- **工作时间线**：思考摘要与工具调用同级计步，临时等待由下一步原位接替。首行最多预览 24 个字符，点击后从下一行展开完整内容。新配置默认展开进行中的工作，已有配置保留原偏好。
- **会话统计**：个人话题与项目会话共用左右分区底栏。左侧是耗时和速度，右侧按可用数据展示上下文、用量、缓存命中与额度。三项耗时按同一份主机快照同步显示，外部执行器保留各自的统计范围。
- **输入框**：左侧仅保留附件入口。会话操作和项目会话连接都可从右上角「…」打开，发送时机、队列与停止行为不变。
- **模型中心**：「渠道与模型」按渠道搜索和管理配置，支持直接收藏、切换可见性、添加模型，区分连接测试和实际调用。「默认与行为」集中管理主机默认与会话标题模型，不改变已有会话选择。
- **更新**：桌面端与各台 Host 在同一页展示，构建、协议与远程策略按需展开。可查看阻塞重启的本机任务。手动检查桌面更新不会触发 SSH 更新。

## Upgrade / 升级

Finish active work and back up `COSMOS_HOME` on every machine. Verify `SHA256SUMS` for manual downloads. Install matching Desktop and CLI binaries and check the running version of each Host. Packages are unsigned; macOS is not notarized.

请先结束任务并备份各台机器的 `COSMOS_HOME`。手动下载时核验 `SHA256SUMS`，同步安装桌面端与 CLI，在「设置 → 更新」检查本机和 SSH Host 的运行版本。安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.10.2/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.10.2/docs/guide.zh.md)
