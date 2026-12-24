# 外部执行器的原生子任务

Codex、Claude Code 和 Pi 仍然使用自己的工具、模型配置、权限与生命周期。Cosmos 在父执行器现有的协议流中**只观察**有结构化依据的子任务，不给它们创建工程 Session，不为此启动第二个执行器，也不把 Cell 的派发工具注入原生运行时。没有这种信号时仍按普通工具或消息显示，不从模型文本、终端日志、进程名、输出文件名推断有子任务。

## 哪些信息能看到

| 执行器 | 关联依据 | 状态与详情 |
| --- | --- | --- |
| Codex App Server | 父回合的 `collabAgentToolCall`，按 `receiverThreadIds` 和 `agentsStates` 的线程 ID 合并；新协议另有 `subAgentActivity.agentThreadId` | `spawnAgent` 完成是创建成功，不是子任务完成。`wait` 仅在指定目标上标记父等待；超时、等待失败都不表示目标失败。以目标状态、消息或明确的开始/中断/完成活动更新摘要。服务器若同时转发已关联子线程的消息、工具活动和 `thread/tokenUsage/updated`，它们只更新子详情和子线程累计用量，不并入父回答。不会主动订阅或读取其他线程。 |
| Claude Code Stream JSON | 父 `Agent` / 旧版 `Task` 工具调用 ID，`parent_tool_use_id`，以及与该调用绑定的 `task_id` | 处理 `task_started`、`task_progress`、`task_updated`、`task_notification` 及工具返回。申请 `forwardSubagentText`，仅保留收到的公开文本、工具调用与返回；旧版本可能只提供部分信息。前后台以显式字段为准，不能把启动后台任务的工具返回当成任务完成。普通 Bash、Monitor 等也有 `task_*` 消息，不据此创建子任务。用量来自 `totalTokens` 或 `usage.total_tokens`。 |
| Pi RPC | **可选** `subagent` 示例扩展的 `tool_execution_update.partialResult.details` 或 `tool_execution_end.result.details`，按调用节点与 `results` 下标区分 | 支持示例的 `single`、`parallel`、`chain` 结构。忽略 `pending` 占位；按每项的 `status`、`messages` 和 `usage` 更新，不重复追加累计消息。输入、输出和缓存读写取同一份累计快照，非每次更新相加。不自动安装扩展；其他扩展、旧版或仅返回文本时不承诺可观察性。 |

父任务摘要中的时间是 Host 观察时间。SubAgents 面板只显示最近一次模型请求的完整输入（含缓存）和当次输出：Codex 取子线程的 `last`，Pi 取最近一条助手消息的单次用量。Claude Code 这些子任务事件只提供累计用量，面板显示 `—`；其他未上报的字段也显示 `—`，不以累计用量代替。累计统计仍按原口径保留，**不要把子任务统计再加到执行器账单上**。缺失的模型、用量、消息或推理过程不会通过父模型或耗时估算。更新粒度为协议事件和已完成的公开消息块，不保证逐 token 或完整转录。原生工具本身返回给父执行器的结果仍按原有方式处理。

## 记录、恢复和权限

- `src/engine/runtime/drivers/observation.rs` 将事件归一化成 `native_agent` 日志节点，`summary` 保存最新状态，任务正文和子消息按需写入。省略原始协议包、思考块、图片和 SDK 私有元数据。任务、消息及工具参数有截断；工具参数和输出与常规工具历史一样可能含有敏感内容。
- `native:` 标识是父运行内的观察记录，不是原生线程 ID、Host 令牌或会话地址。父分支决定可见范围；模型上下文和跨执行器文本交接不包含观察节点。客户端重连可重新读取摘要和详情，无须重发派发请求。
- 父协议流结束仍无终态时，`interrupted` 表示 **Cosmos 观察中断**，不是已证明远端任务被取消。Host 重启或切到其他历史分支不会重新执行原生任务。原生子任务不接受 Cosmos 的单独停止、发消息或恢复命令；父回合停止仍沿用执行器自身的中断机制。
- 原生观察不是沙箱。第三方 CLI 自己派发的线程、扩展、Shell 和继承的环境由其自身安全模型约束。Cosmos 不能据此保证它们遵守 Cell 子任务的角色限制、并行上限或工具隔离；只应使用可信的 CLI 和扩展。

## 协议依据与复核

- [Codex 子智能体文档](https://developers.openai.com/codex/subagents/)、[App Server v2 事件与目标状态](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/src/protocol/v2/item.rs)、[线程用量类型](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/src/protocol/v2/thread.rs)、[TUI 协作事件展示](https://github.com/openai/codex/blob/main/codex-rs/tui/src/multi_agents.rs)。特别区分 `interacted` 和完成事件，以及工具状态和目标状态。
- [Claude Code 子智能体文档](https://code.claude.com/docs/en/sub-agents)、[Anthropic 官方 Agent SDK 0.3.358](https://www.npmjs.com/package/@anthropic-ai/claude-agent-sdk/v/0.3.358) 中 `sdk.d.ts` 和 `sdk-tools.d.ts` 的 `SDKTask*`、`SDKControlInitializeRequest`、`AgentOutput`。未假设闭源 CLI 内部实现。
- [Pi 事件类型](https://github.com/earendil-works/pi/blob/main/packages/agent/src/types.ts)、[官方示例扩展与渲染](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/examples/extensions/subagent/index.ts)，另核对本地 `@earendil-works/pi-coding-agent` 1.11.0。示例是扩展协议，并非所有 Pi 安装的内置功能。

离线运行 `cargo test --locked --no-default-features --lib engine::runtime::drivers::observation::tests`。夹具覆盖等待超时、目标失败、活动去重、非目标线程隔离、后台启动、前后台缺省、结构化结果、私有字段过滤、并行累计快照和断流。不需要账号；这不等价于已对每种 CLI 版本和账号做在线端到端验证。

### 递归限制

Cosmos 对每个 Codex App Server 进程传入 `-c agents.max_depth=1`，不写用户全局配置。[Codex 的配置 schema](https://github.com/openai/codex/blob/c38deaad741577294d6fc4769532ec6c3d07dc79/codex-rs/core/config.schema.json) 明确该字段适用于 V1、V2 忽略。不能以这个参数保证 V2、Claude 或 Pi 的递归深度。Pi 的扩展集合可变，RPC 观察不提供可靠的跨扩展工具去重、长期令牌隔离和父结果注入；本版不额外注册派发工具。

启动 Codex App Server 时仅为该进程传入 `-c agents.max_depth=1`，不改全局配置。此限制针对 V1，不应依赖它约束 V2。适配器测试使用结构化事件夹具，不代表所有 CLI 版本均已实机验证。
