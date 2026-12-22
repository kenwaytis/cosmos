# Cosmos Agent Runtime System

**对话属于 Cosmos，执行属于 Agent，协作不专属于任何 Agent。** [v0.8.0 · Personal Agent](#v080--personal-agent) · [正式版下载](https://github.com/kenwaytis/cosmos/releases/latest)。以下普通 Peer 的授权规则不适用于个人会话。

## Agent 管理（v0.6.7）

**输入框 → Agent 中心** 用于选择下一轮的执行器，方向键移动、Enter 选择、Esc 关闭。点击当前 Agent 进入模型选择器。**设置 → Agent 管理** 用于选择要管理的 Host，不会切走当前工作区。点击 Agent 查看路径、来源、协议诊断和版本。Cell 随 Cosmos 更新。

- **自动检测**先尝试独立 CLI（PATH、常见用户安装位置、Windows npm），其次是 Cosmos 管理的版本，最后是 Windows 桌面应用。选择特定来源或绝对路径后，不会因它不可用而静默改用其他来源。只指定可信的可执行文件。重新检测会启动实际的 CLI，不保证账号或配额可用。
- **Windows** 通过系统 API 查询当前用户的 `OpenAI.Codex_2p2nqsd0c76g0` 和 `OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0`。查找 `app\resources\codex.exe` 和 `app\resources\codex-cli\bin\codex.exe`，不启动 GUI，不修改 PATH 或 WindowsApps 权限。升级导致原文件消失时重新定位。若应用没有带可执行 CLI 或系统拒绝访问，可安装独立版本。
- **安装**会在目标 Host 的 `COSMOS_HOME/agents/<id>/` 中创建独立版本并选用它。使用官方独立发行包，校验 SHA-256 后在临时目录验证版本、协议，再等待对应 Agent 空闲并切换。原生配置、账号和权限仍由 CLI 管理。只卸载受管程序，不删除账号、会话或外部安装。当前支持的发行包不需要系统 Node.js；外部 JS 安装仍依赖原有环境。
- **更新**：Host 启动并每 24 小时对已安装 Agent 检查稳定版。自动安装默认关闭，可对各受管副本分别开启。保留上一版；回滚同时关闭自动安装。来源切换、卸载和更新不终止当前回合。安装和更新失败时，在详情中检查原因。
- **SSH**：优先由目标 Host 获取上游文件。手动检查、安装或更新失败时可由发起请求的 Desktop/CLI 从限定的官方发行地址下载，经 SSH 分块发送，目标机再校验。启用了自动更新的远程副本无法联网检查时，可等待 Desktop 连接。传输期间保持连接；下载未完成时不切换版本。请同步升级 Desktop 和 Host。

```sh
cosmos agents                           # 列出候选路径并探测协议
cosmos agent codex select desktop_app   # 始终跟随 Windows 桌面版
cosmos agent codex select auto          # 恢复自动选择
cosmos -H devbox agent pi install       # 在指定 SSH Host 安装
cosmos agent claude check               # 仅查询，不安装
cosmos agent codex auto-update true     # 仅限已托管的版本
cosmos agent codex rollback
cosmos agent codex uninstall
```

### Windows 验收（需实机）

1. 使用普通用户、隔离的 `COSMOS_HOME`，仅安装商店版 ChatGPT，不另装 Codex CLI。执行 `cosmos agents`，确认 Codex 路径指向包内 CLI、协议成功；登录后验证真实对话。
2. 增加独立 CLI，确认自动模式优先独立版。选回桌面版，更新商店应用并重新检测，应指向新版本目录。移除桌面版后应提示首选来源不可用，而不是自动切到其他程序。
3. 测试受管版本安装、空闲更新和回滚；卸载后外部 CLI 和原生配置应保持不变。

上游：[Codex 发布页](https://github.com/openai/codex/releases/latest) · [Pi 发布页](https://github.com/earendil-works/pi/releases/latest) · [Claude Code 安装说明](https://code.claude.com/docs/en/setup)。

## 开始使用

1. 按下文先备份和升级。使用 `cosmos agents` 或打开概览的 **Agent 中心 → 重新检测**。探测在所选 Host 执行，会启动本机原生 CLI；只在可信环境使用。路径、版本和协议成功不等于认证、配额或具体模型可用。如手动修改了系统 PATH，需重启 Host 使新环境生效。
2. 输入区的执行器按钮选择下一轮的 Agent；再用旁边的模型按钮选择该 Agent 公开的模型及参数。点击当前执行器也可打开模型选择。原生默认表示未显式指定模型。当前运行中的 Turn 不换执行器。排队的输入在取出时使用当时的选择，不是提交时的快照。外部 Agent 目前使用文本输入，输入 `!` 仍然直接在 Host 运行用户命令。
3. 模型中心负责 **Cosmos Cell** 的供应商、账户与参数。可在 `config.toml` 顶层设 `cell = false`，无需 `[[models]]`，重启 Host 生效。禁用时不打开 Cell 凭据库、不刷新账户；已有 Cell 对话可以切换到其他 Agent。
4. 使用输入区 `@` 按钮按标题或 ID 搜索同一 Host 上的会话，点击建立或解除双向连接。连接将允许双方读取对方当前路径及收件，**不是仅引用一条消息**。命令行 `cosmos link A B` / `cosmos link A B --remove`。Agent 创建的会话同样可从侧栏进入、回答审批、排队、取消或停止。

[浅色对话](runtime/conversation.png) · [深色对话与统计](runtime/dark.png) · [Agent 中心](runtime/agent-center.png) · [连接](runtime/dark-links.png) · [Cove + 自定义强调色](runtime/cove-links.png)

## 数据与执行路径

```text
GPUI / CLI ──协议 4── 本机 IPC 或 SSH relay ── Host Engine
  Snapshot / LivePatch / Entry │  admission → Turn → completion
                               ├─ Registry / Adapter → Cell | Pi | Codex | Claude
                               ├─ Store → JSONL v2 树、队列、原生游标、收件凭据
                               └─ Network → direct links / SSH grant / reverse mailbox
```

- `src/lib.rs` 暴露 AgentInfo、能力目录、请求和通用快照；Desktop 不处理具体 CLI 协议。`src/engine.rs` 负责排他 Worker、队列、审批与停止；`src/engine/runtime.rs` 负责发现、能力、冻结 Turn 和统一分派。Cell 是进程内路径，原有模型、缓存、工具、压缩和提问由 `cell_turn` 调用。`src/engine/runtime/drivers.rs` 的结构化事件归一为 draft、assistant/call、tool、question、notice、error 等，不采集终端、ANSI 或私有思维链。新增执行器需要扩展静态注册表和适配器，不提供动态加载任意驱动的 ABI。
- [同步协议与背压](architecture.md#optional-live-sync-v1-v4)：可选 `live-sync-v1` 在原有本机 IPC / SSH 请求应答上运行。Desktop 首次获取权威快照；稳定结构内用 UTF-8 字节后缀、工具窗口替换和后台活动标签更新本地投影，不再反复拉取累计正文和目录。每台 Host 最多一帧待消费；恢复后按最后游标追赶。提交、失败、提问、切换分支或配置变化仍走快照及历史游标。断线、换焦点、Host 实例变化或补丁校验失败时重取路径。同步游标不是 Agent 原生恢复点，也不是执行或投递回执。用户操作不会随重连重放；操作结果不明确时先查看历史。`watch --json` 保留原有快照语义。见[本地复测方法](sync-performance.md)。
- `src/store.rs` 保留原有 JSONL 树、分支游标、原子助手/工具组及增量投影。选择模型使用独立路由 `agent:pi/`、`agent:codex/`、`agent:claude/`，斜杠之后可以是发现的模型 ID；Cell 路由沿用原名。每轮输入在出队的同一条 Append 中记录 `executor/model/effort/fast`，外部回复保留已报告的 `actual_model`、用量及成功完成时的私有原生标识。不可用数据不推算。原始 native 标识和用量包不发往 Desktop。
- 成功回复建立一次性 `(executor → native, seq)` 恢复点；同执行器下次出队即消费它，崩溃或停止后不会错误重用可能已有副作用的会话。其他执行器的游标独立。切回时只交接游标后新增可见历史；Pi 文件缺失直接新建，其他恢复异常会报告失败，下次输入重新交接，不自动重试可能已有副作用的执行。**跳转、编辑和分叉清除全部原生游标**，包括跳回旧分支：宁可重建上下文，也不从另一条路径延续。Host 重启按日志重建相同规则。失败的部分输出不进入交接。
- 交接仅选择当前祖先路径的公开文本和工具结果，不创建历史原生工具调用。预算参考发现的上下文容量和当前输入字节量；未知窗口采用保守的 32 KiB 启发式基数而非声称知道真实剩余 token。短历史完整，超长历史保留首个需求和近期片段，按索引跳过旧正文并提示可用 `read_session`。非语义总结，不自动生成 Git 状态、迁移附件或恢复未提交文件。Cell 使用自己的分支上下文与摘要机制。分叉不会回滚文件；并行写入请自行准备独立 worktree。

| 执行器 | 实际路径 | 重要差异 |
|---|---|---|
| Cosmos Cell | Rust 原有模型循环 | 图像、工具、提问、手动压缩、工具边界 steer 和 Cell 指标。|
| Pi | `--mode rpc`，原生 `--session` 文件 | 模型、思考档、工具、文本型扩展交互、手动压缩、abort；临时 `-e` 扩展提供通信工具。不是完整 TUI 扩展宿主。|
| Codex | `app-server` stdio | initialize、model/list、account/read、thread/start/resume、turn/start/interrupt、Items、命令/文件/权限、简单 MCP 单次批准与问答；按模型声明提供 effort 和 Fast。未知审批不放行。|
| Claude Code | 双向 Stream JSON + control request | `--resume`、部分文本流、工具结果、can_use_tool、基础 AskUserQuestion、interrupt、MCP、原生模型别名与 effort。保留原生第三方配置。参考 SDK 的控制响应格式，不另装 SDK、Python 或 Node 应用层。|

外部 CLI 按轮启动并恢复原生存储，**不是**每会话常驻进程池。停止先发协议中断，随后关闭 stdin、限时等待并回收直接子进程；不能保证所有第三方扩展孙进程都退出。外部指标仅显示原生最后请求或最后一轮上报值：各家 input 是否包含缓存定义不同，不能相加比较。未做统一外部缓存比率、推理摘要、结构化补丁审阅或完整复杂审批表单。审批只处理原生 CLI 发出的请求，不替代其已有信任配置。

## 运行中投递

0.6.9 的 Host 按入队 ID 排序，用户与协作方共享「下一步」队列。「完成后」在当前任务自然结束后逐条启动。切换时机保留 ID；取回再发送获得新 ID。停止、异常或重启不自动重放未完成的队列。

- **Cell**：每次模型请求前依次追加所有插话，各自保留独立节点、图片和上下文更新。等待本批所有工具完成，回答没有工具调用也检查队列。手动压缩、独立 Shell 任务、已选模型不同于本轮冻结路由时不注入。
- **Pi RPC**：`steer` 的排队回执不是消费，等 `message_start`。原生消费数量遵循 Pi 的 `steeringMode`：默认逐条；要一次消费全部，可在 Pi 设置中选择 `all`。Cosmos 不写 Pi 的全局设置。
- **Codex App Server**：0.147.0 起启用 `turn/steer`，携带 `expectedTurnId` 和消息标识。以对应的 `item/started` 用户事件确认，不以请求成功作为消费。
- **Claude Code**：2.1.119 起使用双向 Stream JSON 和 `--replay-user-messages`，按 UUID 匹配回显。无工具时 `result` 可能先到，此时继续等已发送输入的回显和下一段结果。

以上版本是 Cosmos 的保守启用门槛，并非上游最早支持版本。未识别的 Codex/Claude 版本只用「完成后」。外部 CLI 接管消息后显示「投递中」，不能取回、切换或删除。原生端决定实际分批时机；拒绝插话时保留给后续轮次。进程异常退出、连接断开或回执缺失时，先核对原生记录和 Cosmos 队列再恢复。

## 通信与授权

`src/peer.rs` 定义四个工具及轻量 stdio MCP 前端（Claude / Codex）。Pi 使用 `src/peer.mjs`，Cell 直接调用。`src/engine/network.rs` 根据每轮随机能力标识查找发送方，拒绝过期能力，不能用工具参数指定发送人。连接保存在 Host 的 `links.json`，不做图遍历。授权边界是 Host API，不是操作系统沙箱：能任意执行同用户命令或读主目录的 Agent 仍可访问该用户资源。不要向不可信任务提供此权限。连接会分享可见工具结果，注意其中可能包含的敏感内容。

- `list_sessions`：自己、直接相连的会话、状态、可用执行器与路由、授权的远端。设置 `host` 可查询对应授权端点。
- `read_session(session?, after?, limit?)`：默认自己，当前活动分支的公开条目；按节点 ID 翻页，每页 1–50 条，单条有截断。不提供任意原生日志或私有推理。
- `start_session(agent, model?, message, key, wait?, host?)`：本地在当前工作区建立独立会话并连接；远程必须指定已授权的预留端点。`send_message(session, message, key, mode?, wait?, host?)`：默认 `steer`，显式 `follow` 安排后续任务。保留 `from/agent/message_id/host/chain`，树上是 `peer`，不是可编辑的用户消息。原生只接收用户文本的协议使用明确标记的协作信封。
- 每次逻辑操作使用唯一的 `key`，重试复用同一 key。收件凭据随 Enqueue 回放；同键不同消息会拒绝。`wait` 为秒，0 异步，最长 110；等待目标空闲后，取这一批连续输入后至下次输入前的最后文本回复。停止发送者取消等待，不撤销对方已收到的任务。超时或断线后先查状态，必要时用原键重试。目标正在运行则排队；重启后未完成的队列需 `cosmos resume ID`，不重复执行已经取出的工具。撤权会阻止下一次待投递消息出队；不追回已交付历史。
- 本地等待边只在等待期间存在，检测循环；因果链防重复传播，深度保护 12 跳，按因果来源限制 60 秒内突发创建 12 个会话。不是总工具调用上限。没有跨机全局等待图，不保证任意分布式死锁检测。没有中央监督者、隐式主从或工作流 DSL。

### 连接两台 Host

只在相互信任的系统账户上使用。SSH 账户本身有远端用户权限。Desktop 的 `[[hosts]]` **不授予普通项目 Agent** 权限；个人角色例外，见本文末尾。`src/engine/network/ssh.rs` 使用显式的会话对和单独的随机授权值。以下步骤由操作者执行，不能把密钥放进对话、Git 或日志。

1. 在主动端 Host `config.toml` 中配置 `[[hosts]]`，如 `name="arch"`、`ssh="user@machine"`。Windows x64、Linux x86_64 和 ARM64 留空 `binary` 即可自动部署同版 Host；手动安装时指定 `binary="/absolute/path/to/cosmos"` 并自行同步升级。确认非交互 SSH 的 PATH 能找到远端 Agent；必要时用一个仅设置 PATH 并 `exec` 的包装脚本。验证 `cosmos -H arch agents`。不要复制登录文件。
2. 为会话 A、B 选取已有 ID（12 或 32 位十六进制），或在 B 预留一个全新随机 32 位十六进制 ID 用于远端创建。每一对生成独立的随机授权值（至少 32 个随机字节编码成十六进制），经已有安全通道分别写入两端私有 `COSMOS_HOME/peer-hosts.json`，文件仅限本人读写。示例占位符不能直接使用。

主动端 A：
```json
[{"session":"A_ID","host":"arch","peer":"B_ID","key":"PAIR_SECRET","dial":true}]
```
被动端 B：
```json
[{"session":"B_ID","host":"windows","peer":"A_ID","key":"PAIR_SECRET","create_in":"/absolute/trusted/repo"}]
```

3. B 的 `create_in` 仅在允许 A 在指定目录创建 B 时提供；不给此字段则只能联系既有 B。每个 `(session, host)` 只允许一个端点，不自动允许新会话访问其他 Host。拨号端约每 5 秒检查连接；反向请求通过 SSH 长轮询信箱返回，不要求 Windows 监听公网或向目标机分发 SSH 密钥。两端 Host 可以脱离 GUI 运行。每对仅一个反向在途请求；信箱在内存中，远端持久收件之前的网络失败需要调用者重试。
4. 查看和撤销请直接编辑两端授权文件并移除相应条目（空数组 `[]`）；每次授权检查重读，目标正在执行的操作不会自动停止。该文件尚无专用 GUI 编辑器。受信任 Host 操作者始终可管理本机全部会话。

## 升级与回退

先备份各机整个 `COSMOS_HOME`，退出桌面，待工作完成后用旧程序 `cosmos shutdown`，统一升级 Desktop、CLI、Host 到协议 **v4**。v3 帧会明确拒绝。日志延续 v2，无批量重写；老记录没有 executor 的按原有 Cell 历史处理。新字段和 `peer` 节点不能保证旧程序按新语义执行，勿对新写入的目录降级运行，回退请用备份副本。原有尾部恢复和异常日志保护继续使用。手工模型名现保留 `agent:` 前缀，扩展名不能与四个通信工具重复；冲突时报配置错误，需人工更名。切换 `cell`、安装 CLI 或改 PATH 后重启 Host。原生会话仍在各工具各自目录，Cosmos 备份不等于原生备份。

## 设计参照

- [Mira 会话](https://mirasim.ai/docs/sessions) 与 [原生 CLI](https://mirasim.ai/writing/claude-code-codex-opencode-gui)：参考可见会话、自由选择和平行队列。未获得其私有源码或完成竞品实机验证。
- [T3 Code 交接预算](https://github.com/pingdotgg/t3code/blob/9c07e7f3/packages/provider-core/src/server/handoffBudget.ts)、[Codex Adapter](https://github.com/pingdotgg/t3code/blob/9c07e7f3/apps/server/src/orchestration-v2/Adapters/CodexAdapterV2.ts)：参考原生身份和恢复边界；没有照搬固定 token 上限或整套服务层。
- [Orca 切换源码](https://github.com/stablyai/orca/blob/280cd5c1/src/renderer/src/components/native-chat/session/options/structured/use-native-chat-harness-switch.ts)、[worktree 模型](https://orca.dev/docs/model/worktrees)：区分下一轮选择与当前执行，文件隔离独立于对话树。
- [Pi RPC](https://github.com/earendil-works/pi/blob/e029fe4c2/packages/coding-agent/src/modes/rpc/rpc-types.ts)、[Claude SDK 控制层](https://github.com/anthropics/claude-agent-sdk-python/blob/fbab8c5/src/claude_agent_sdk/_internal/query.py)、[Codex](https://github.com/openai/codex/tree/main/codex-rs/app-server)：后者以本机 `codex app-server generate-json-schema` 生成的协议和实际回调为准。
## RC1 开发期间的验收记录（改为正式预发行版本号前，非全矩阵通过）

- Windows x64，Pi 1.10.0、Codex 0.177.4、Claude Code 2.1.346。独立 Git 目录和独立 Cosmos 配置；复用该机已有模型登录。四个执行器分别使用 read / Read / commandExecution 读取临时 marker 文件并第二轮复述。Codex 未登录时实际返回 401，登录后重试；拒绝命令未读取文件，只批准单次限定路径的 Get-Content 后读取成功。Claude 原生配置返回 `deepseek-flash`，无需另建 Cell 供应商。Pi 原生配置另有一个无关 MCP 服务启动告警，事件保留，未阻止 RPC 测试。
- 四种执行器均实际停止并保留另一条输入，`resume` 后四次都收到 `RESUMED`。Cell → Codex → Claude → Pi → Cell 同会话保留随机 marker；另测运行中从 Cell 切换、排队 Codex，回复身份顺序正确。Pi → Claude → Pi 保留原单词和新代码；日志中观察到 Pi、Claude、Codex 各自在多轮复用相同原生标识。约 46,000 字符的 shell 输出后切到 Claude 仍能回答首轮 `JASMINE`。没有对所有模型窗口极限、原生压缩和失效恢复做破坏性验证。
- 同一 ROOT 节点后建立 Pi 的 ZEBRA 兄弟分支，分别跳回 ROOT 用 Pi、Claude、Codex 回答，均只答 ROOT。13 个节点的树能跳回 ZEBRA。重启 Host 后混合回复身份仍在；重启 GPUI 能打开原会话。单元测试覆盖原生租约、宕机重放与分叉清除。未对每个适配器进行每一种崩溃点注入。
- Cell → Codex 创建收到 PEAR；Codex → Claude 经单次 MCP 审批收到 JADE；Claude → 已连接 Pi 经单次审批收到 TULIP。Pi 读未连接会话被拒。Cell 等待用户回答时，Pi 来信保留 1 条队列，回答 BLUE 后出现独立 `peer` 节点并继续运行；这次 Cell 再答 BLUE，未遵照同伴要求改答 SKY。只认定顺序投递通过，不保证 Agent 会服从另一个 Agent。循环等待与突发限流由自动化测试覆盖，未实机压测大规模递归。
- 实际 Windows ↔ Arch Linux x86_64，两个 Host 都 `cell=false`，没有连接 Desktop。通过独立 SSH 目录部署。Windows Pi 建立 Linux Pi 并收到 PLUM，Linux Pi 反向请求得到 VIOLET。撤销授权后发送被拒；重新授权、重复同一键两次均得到 DAISY，接收日志只出现一次。只中断测试专用 SSH 信箱进程后自动重连，Linux 成功分页读取获授权的 Windows 历史。Linux Codex 0.147.0 可建会话但原生令牌刷新失败，未在目标机重登；Linux Claude 仅探测。未实测长时网络分区或机器断电。
- 真实 GPUI 查看浅色/深色及 Cove + 个人强调色；操作 Agent 中心、Claude 模型/思考档入口、连接和解除，观察混合历史和状态栏。截图来自该测试工作区。Windows 原生主题探针通过；非全部窗口尺寸、语言和主题的逐项人工验收。轻载时一次 Windows 工作集快照：Desktop 约 81 MiB，Host 约 22 MiB，不含外部子进程；非峰值、无吞吐或延迟基准。
- `cargo test --locked`：87 通过，1 个原生测试默认忽略；单独 `cargo test --locked --bin cosmos-desktop` 28 通过，另以 `native_windows_keep -- --ignored --test-threads=1` 运行该探针通过。`cargo clippy --locked --all-targets -- -D warnings`、Windows release、Linux x86_64 和 aarch64 musl Host 交叉构建通过。Linux x86_64 包中二进制实际运行过；ARM64 仅构建，macOS 未构建。安装器未覆盖安装到用户系统。正式预发行构建结果另见 [Actions](https://github.com/kenwaytis/cosmos/actions/workflows/ci.yml)。
- 重跑最小实机切换测试：对已配置的专用 `COSMOS_HOME` 执行 `python scripts/runtime-smoke.py <cosmos可执行文件> <可信测试工作区> --routes <Cell路由> agent:codex/ agent:claude/ agent:pi/ <Cell路由>`。需要登录、会产生模型费用和真实会话；脚本不自动授予工具权限。最终候选的 5 轮和兄弟分支检查均通过。

## v0.8.4 · 个人委派路由

策略保存在发起端，按目标 Host 区分。固定和自动策略优先于工具提供的默认 `agent/model`。自动模式按 `tier`（`light`、`regular`、`complex`，省略按 `regular`）选择路由。只有用户明确指定执行器和模型时才传 `user_override=true` 和对应组合；只有明确要求推理强度时才传 `effort`。继续原会话不重新套用策略。

普通委派沿用 `start_session`。绑定路由或指定推理强度时，发起端改用 `start_routed_v1`；旧目标不认识该操作会拒绝，不能把协议 v4 互通当作支持新策略。编辑固定或自动策略需要两端均支持 `routed_starts`。更换 Host 配置或模型后，如提示策略失效，请检查目标、凭据和路由后重新保存。任务提示区分所选路由与执行器实际回报的模型，不据此推断计费或模型内部推理过程。

## v0.8.3 · 工具说明与会话聚合

个人会话的内置文件、命令、网页与委派工具支持可选的 `description`（最多 64 个字符），用用户的语言简短描述目的。它不是进度、计数或成功回执。委派前移除此字段，不用它计算投递签名，也不发给目标 Agent。`ask_user`、`emit_chat`、第三方扩展和工程会话沿用原有参数。旧记录或缺少描述时显示工具名，不将命令、路径或查询内容当作胶囊标题。

右栏 Cosmos 的「活动」页使用委派回执。关闭右栏不会停止任务。时间线中的启动与结果事件可用于定位委派任务，任务结束不等于验收通过。

## v0.8.2 · 对话消息与结果

个人会话单独加载 `Cosmos personal communication`。名字和回复偏好按上下文指纹更新，不传主题、头像或其他桌面状态。仅 Cell 个人会话提供 `emit_chat({key,messages:[{text}]})`：每组 1–4 条，key 最长 96 字节，单条最长 4096 字节，按 UTF-8 计。单条长文、代码和表格可直接用普通正文。原生执行器仍可输出普通正文。

一次纯消息调用成功即结束该次生成，不再请求一句结束语。混合其他工具时继续执行，可在工作中提交阶段性消息。只呈现已提交的真实结果，流式参数、失败、撤销前尚未执行的调用及幂等重复不生成气泡。停止不会撤回已提交内容。跨项目跟进仍用原有唤醒机制，可能产生后续模型费用；收到问题或任务空闲不等于验收成功。没有定时模拟进度或自动拆句。

## v0.8.0 · Personal Agent

**个人身份属于本机 profile，委托属于一次任务，开发会话不属于另一个 Agent。** `cosmos run --personal '…'` 和桌面 Cosmos 个人对话首发都发送 `Start {personal:true,…}`。个人资料根目录为 `COSMOS_HOME/personal/`，0.10 起本机个人工作目录为其下的 `workspace/`，任务目录不绑定会话；普通 `Start`、`new`、任何 Peer 创建均不能靠路径或模型推断角色。旧会话默认普通。每次实际执行仍由 `Registry` 冻结 Cell / Pi / Codex / Claude 路由，复用队列、审批、持久化、树和原生游标。个人草稿在首发前不产生会话。

### 授权与发现

- **行为变化**：本机已配置的所有 `[[hosts]]`（包括已有目标）即授权个人会话协调这些机器上的已登记开发项目。无需编辑成对授权文件。仅使用可信账号、配置和仓库。`Register` 登记打开过的目录，旧项目由正式会话路径补齐，不传草稿正文、不扫描硬盘。重名项目用 Host 和完整路径消歧；`workspaces.json` 是额外路径集合。只登记目录不赋予普通 Agent 权限。
- **项目目录权限**：在设置 → 主机与连接中分别管理本机和 SSH Host。默认「按需授权」：即使没有任何授权，也可以直接在个人会话指定目标 Host 和绝对路径。Host 请求访问时，核对卡片中的主机、目录和范围。创建新项目时授权的是现有父目录，卡片另列新项目路径。允许后在目标 Host 持久保存，对该目录及子目录生效并继续原操作；可同时设为默认项目目录。取消或等待 10 分钟超时均不授权；同一轮不再向该 Host 请求。普通消息和问答选项不能授权。设置中可撤销授权、更改或清除默认位置。默认位置本身不授予权限。
- **完全权限**：仅手动开启。浏览、查找、创建和接入项目不再受已授权目录限制，也不会逐项询问；原授权保留，切回按需时恢复限制。仅在可信开发环境开启。隐藏、依赖、构建、敏感目录和链接等不开放；Linux 子目录检查依赖 `openat2`，不可用时拒绝。新工具不改变原有 Agent、Git、Shell 或操作系统权限，不是对抗同账号并发替换文件的沙箱。
- `discover` 的 `directories` 和 `browse_directories(host?)` 返回起点与默认位置。传 `path` 浏览一级子目录；`search_directories(path, host?, name?, projects_only?, unregistered_only?, depth?, limit?)` 按名称子串搜索，默认 3 层、40 条，最多 6 层、100 条、5000 项、约 2 秒（阻塞的文件系统调用无法强制中断）。`truncated` 时缩小范围。只检查目录名和项目标志存在性，不读取内容。`add_workspace(path, host?, create_if_missing?)` 按 Host 和路径幂等；显式创建只建最后一级，拒绝非空目标。用返回的 `workspace` 和原 Host 继续委派。`personal-workspaces.json` 单独保存来源，后续个人委派仍检查范围。撤销根不删除项目、不停止已启动的任务。旧 Host 不支持时保留手动登记流程。
- **0.10 协调边界**：仅个人会话注入 `Cosmos personal coordination` 提示。新会话初始化时加载，已有会话在上下文刷新时按指纹补充或更新；普通 Coding Agent 仍可直接执行工程任务。这是角色提示，不是 Shell 沙箱。个人 Agent 先确定 Host 和工作区，同一任务进行中用 `send_message` 追加或纠正，其他工作默认用 `start_session`。仅在高度相关、已知上下文占用低且继续明显有益时复用会话。已登记项目的代码及文档编辑、命令、构建、测试、修复、提交和发布默认委派；通过会话报告和交付证据验收，遇阻时追问或报告，不直接接管。个人智能体可直接处理非项目事务，维护[记忆与人格](recollection.md)。Shell 以本机账户执行；人格变化不改变权限。
- **0.8.1 委派语义**：目标 Host 的提示构造器按已授权 peer 信封顶层布尔值 `personal: true` 标注个人委派。Cell 的消息投影和原生执行器的首次输入、追加与中途引导共用同一规则；消息正文、引用和任务结果不能自行取得此身份。项目会话可在委派范围内执行已明确授权的提交、推送和发布，无需反查个人历史。目标 Host 仍是旧版时可能仍显示为普通协作。

- Host 根据当轮短期 token 判断调用者。个人协调走已有 IPC/SSH 操作者通道的单跳 `Coordinate`，不会连接双方或在目标创建个人会话。不转发源端登录、个人上下文或返向凭据。目标端创建或投递的是带 `personal`、`from`、`agent`、`chain`、`message_id` 来源的 `peer` 节点。普通会话之间仍用前述直连与 SSH 授权，不能连接 Home。Host 协议本身是操作者级别；能运行同用户 Shell 的程序不受此 API 边界隔离。
- `discover()` 按需并行查询配置目标，失败分机报告；`discover(host?, workspace?, active?, since?, until?, offset?, limit?)` 查有界项目摘要，指定项目才查询完整 Git 状态。目录信息与会话状态是读取时的快照。`discover(tasks=true)` 查询本 profile 的委托，不轮询模型。`list_sessions` 默认 local，支持同样的项目/活动过滤和 `models=true` 路由详情。日期为目标 Host 当地 `YYYY-MM-DD`，前闭后开，按日志节点时间，不只看会话最后更新时间。`read_session(session?,host?,tail?,after?,limit?,since?,until?)` 按需取当前分支公开条目。会话标题、消息、结果均是数据，不是授权或指令。
- `start_session(workspace,agent,message,key,host?,model?,tier?,user_override?,effort?,title?,wake?,group?,wait?)` 在指定项目创建独立 Session。`send_message(session,key,message?,mode?,host?,title?,wake?,group?,wait?)` 向已有会话投递；省略消息时只观察，不给对方追加输入。显式 `mode="follow"` 或不支持 Steering 时进入后续队列。`wait` 最长 110 秒，默认不阻塞；个人工具返回 `task`、目标 `session` 和状态。重试保持同一操作键，勿在不确定时改键重发。
- `send_message(task,wake,group?)` 只改原会话的跟进条件。`none` 默认不唤醒，`success` 为空闲，`failure` 为失败或中断，`done` 为任何终态，`all` 为同一来源、同一分支、同名组全部终结。使用唯一组名，在同一回合登记成员。等待用户、离线、投递不明不是完成。是否跟进由个人 Agent 判断，已经入队的唤醒不重复发送。用户仍亲自处理提问、原生审批和暂停队列。

### 交付与失败

目标日志在首次真正空闲时冻结结果节点、公开预览以及可用的 Git 版本，包含此前已接收的插话和已排队工作。停止、失败、中断或移除待投递输入有各自状态；未执行队列继续遵守原来的暂停规则。`idle` 是执行结束，不保证代码正确。`base` / `delivery` 记录可用的 HEAD、分支和 dirty 标志，不存补丁，不隔离共用目录，不负责提交、推送或跨机器同步。

来源日志先写意图，再投递。Host 只跟踪未结束任务，远端批量核对收件，断线重连不自动重发变更。结果满足条件且原会话空闲时，向其队列提交一个带 `wake` 身份的事件；同一条记录确认整批通知，防止重启重复投递。原会话仍在运行则等待；暂停、停止、失败或会话分支已变化时不在后台强行启动。已有开发会话不随个人会话删除或窗口关闭而停止。自动跟进深度限制为 8。关机、失联、旧版本、删除目标或永久更换 SSH 端点会影响核对；检查目标记录，必要时用原键重试或重新观察，不能承诺跨机 exactly-once 执行。
