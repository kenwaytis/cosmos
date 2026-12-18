# One Cosmos, many conversations

**Cosmos 0.10.0** brings personal chats, repositories and SSH projects together in one native desktop. Start an independent topic with **+** in My Cosmos Agent, or return to the permanent global conversation. Pin the personal project to keep it in view. The default launch behavior resumes your last conversation.

- **A quieter transcript.** The title moves to the window bar. A 676 px reading column, multiline composer, collapsible work and lightweight delegation events leave room for actual replies. Open an assignment and jump back to its source.
- **A global inspector.** Activity, Memory, History and Persona sit beside Files and Git. Tune work expansion and intermediate replies in General settings.
- **A shared personal agent.** Topics have independent transcripts, not separate trust boundaries. The global chat can receive recent excerpts and personal chats can search related history on demand. The agent can maintain `SOUL.md`, `USER.md` and durable notes. There is no separate background model extracting memories. Temporary chat and the old two-space navigation are removed.

**Permissions changed:** Personal Cell can now run commands and manipulate files as your local OS account. `personal/workspace/` is the default working directory, **not a sandbox**. Delegating repository work by default is a behavioral rule. Only use trusted models, tools and Hosts. Personal history and shared documents may reach the chosen provider. Never store credentials in them.

## Upgrade and recovery

1. Finish work and back up the **entire** `COSMOS_HOME` on every machine before upgrading. Existing conversations, attachments, profile files and memory should be kept. The one-time Desktop configuration snapshot is **not** a full journal or filesystem backup. Older clients cannot represent all new settings.
2. Verify `SHA256SUMS`. Install matching Desktop and CLI binaries together; packages are unsigned and macOS is not notarized. Update the active local Host and each SSH Host separately. If an older daemon is still serving, use **Update local Host** or the new `cosmos update-host` with the same profile. Never force-kill an active writer.
3. If rollback is necessary, stop the new Host and restore both the previous binaries and the matching full backup. Do not downgrade in place.

## 中文

**Cosmos 0.10.0：一个窗口，多个话题。** 「我的 Cosmos Agent」和本机、SSH 项目共用左栏。全局会话永久置顶，普通话题上下文独立；右侧 Cosmos 面板提供活动、记忆、历史和人格。会话标题融入顶栏，支持工作过程折叠、双层输入框、委派与来源会话双向跳转。移除临时对话和后台模型记忆提取。

**权限变化：个人 Agent 现在可以直接以当前系统账号运行 Shell 和操作本机文件，工作目录不是沙箱。** 新话题不是隐私模式，相关历史和共享记忆可能发往所选模型。升级前结束任务，完整备份各机 `COSMOS_HOME`，核验校验值，同步安装桌面及 CLI，并分别更新运行中的本机及远端 Host。回退须同时恢复旧二进制及完整备份。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.10.0/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.10.0/docs/guide.zh.md) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.10.0/docs/verification.md)
