# Cosmos 使用指南

Cosmos 把会话留在项目所在的机器上。窗口与 CLI 都只是客户端。关闭窗口不会发送停止命令，SSH 断线后可以重新接入。主机进程自身退出、操作系统清理登录会话或重启机器是另一回事：已经提交的历史仍在，执行中的步骤标成 interrupted，不冒险自动重复写文件或运行命令。

v0.4.1 修复了 OpenAI 订阅渠道的提示缓存复用问题，兼容 v0.4.0。更新时请退出桌面并停止空闲的 Host。

> **从 v0.4.0 之前的版本升级不兼容**：先关闭旧客户端，等任务结束，用旧版本执行 `cosmos shutdown`，逐台备份完整 `COSMOS_HOME`。请同时升级桌面、CLI 和远端 Host。协议 v3 与日志格式 v2 不兼容旧版本，不读取、迁移或删除旧会话。如需查看旧记录，请用旧版和单独的资料副本。

## 第一次运行

[下载 Cosmos v0.4.1](https://github.com/kenwaytis/cosmos/releases/tag/v0.4.1) · [SHA256 校验值](https://github.com/kenwaytis/cosmos/releases/download/v0.4.1/SHA256SUMS) · [图片输入截图](https://github.com/kenwaytis/cosmos/blob/v0.4.1/docs/image-session.png)

Windows x64 包含桌面端、命令行和主机。Linux x86-64 和 ARM64 包只包含命令行与无界面主机，在 Windows 上交叉编译，尚未在 Linux 上实机运行。请只在可信项目中使用，工具执行命令和写入文件前不会请求确认。

1. Windows 推荐运行 `cosmos-windows-x64-setup.exe`，默认装到当前用户的 `%LOCALAPPDATA%\Programs\Cosmos`，可修改目录。默认创建开始菜单快捷方式，桌面图标和用户 PATH 可选，重开终端后生效。覆盖安装前关闭桌面、停止 Host；从 Windows 设置卸载只移除软件，不清理资料或项目。也可使用 ZIP：便携包解压到普通目录，保持 `cosmos.exe` 和 `cosmos-desktop.exe` 在一起。双击后者。源码构建见 [README](https://github.com/kenwaytis/cosmos/tree/v0.4.1#build)。
2. 在概览右上角或左下角齿轮打开 **模型中心**，先选本机或 SSH 主机，切到 **渠道**。如需尝试实验性的 OpenAI 登录（Windows 下已用真实会话验证推理和工具调用，未实测令牌续期、撤销或套餐限额），点击 **使用 OpenAI 继续**，在系统浏览器中选择正确的账号和工作区，批准 Cosmos。回到桌面，点 **模型 → 默认模型**。从账号实际可用的模型中选择。OpenAI API Key、OpenAI 订阅和 DeepSeek API 分开计费，不会互相替代。
3. 要使用 DeepSeek 或让其他模型联网，请在同一主机的 DeepSeek 输入框保存密钥。即时生效。**移除密钥** 后若主机仍有 `DEEPSEEK_API_KEY`，会回退到环境变量。选择 **刷新模型** 可重新发现账号能力；目录基于实际账号，不会把随包元数据当作授权。若登录后尚未授予订阅权限，点账号旁的 **授权使用订阅**。收到订阅限额错误后会暂停该账号的新请求，确认限制解除后点 **刷新模型** 再继续。用量与限额会打开 [OpenAI 用量](https://chatgpt.com/settings/usage)，请确认浏览器里的账号。
4. **打开文件夹**，选择可信的项目目录，确认输入框下的模型，再发送「这个项目的测试在哪里，如何运行？请不要修改文件。」若已有会话，请直接在输入框下改模型，修改默认值不会覆盖已有会话。输入 `!git status --short` 只在主机执行，不自动送入模型。Shift + Enter 换行。
5. 点击齿轮或按 Ctrl/⌘ + 逗号打开设置。窗口内按 Ctrl/⌘ + F 搜索所有分类，可直接在结果里调整选项。**常规 → 界面语言** 支持跟随系统、English、简体中文、繁體中文、日本語。立即生效，重启保留。终端可设置 `COSMOS_LANG=zh-CN`、`zh-TW`、`ja` 或 `en`，不会改写对话、程序标识或 JSON。**常规 → 配置文件 → 打开所在目录** 打开本地配置目录。用外部编辑器调整模型和扩展后，在 **主机与连接** 重载对应主机的配置。在这里也可以添加、编辑和移除 SSH 主机；连接变更在重开 Cosmos 后生效，不删除远端文件。`key_env` 只填变量名。修改环境变量后需在主机空闲时执行 `cosmos shutdown` 并从新环境重启。

无需 API Key 也可以试用命令行：将解压目录加入 `PATH`，在可信工作目录执行 `cosmos new .`，将返回的会话 ID 替换到 `cosmos shell ID 'echo hello'` 与 `cosmos watch ID` 中，依次执行即可查看输出。

[查看 0.2.0 会话时间线截图](https://github.com/kenwaytis/cosmos/blob/v0.4.1/docs/timeline.png)：智能体复现 UTF-16 索引错误，修改代码并重新运行测试。

### 新建会话和上下文

- 项目旁的 **+** 进入虚拟会话；相同主机、相同项目反复点击只回到同一个草稿。切到其他会话后隐藏该行，点 **+** 找回。未发送的文字和图片保存在桌面所在机器的 `drafts.json`，重启可恢复。该文件包含明文内容，需像保护会话一样保护它。正式会话里的普通输入草稿只保存在窗口内存中。
- 首次有效发送才在 Host 建立日志；空内容、无效路径和不支持的图片不会创建空会话。网络中断时先重连核对，已受理的首发不会重放。模型或工具在受理后失败，错误留在正式会话中。CLI `cosmos new` 是显式建立正式会话的命令。
- 每个正式会话只在创建时记录一次隐藏的用户初始化消息，包含指令、运行环境、目录、AGENTS.md 与技能目录，不注入动态日期或时间。它始终排在首位，不参与标题、聊天气泡或分支树。指令、技能或上下文扩展的变化以追加方式进入当前路径。压缩不改写原日志。
- 复制、会话树按钮位于用户气泡外左下方、助手正文下方。缓存命中率只看最近一次推理请求：命中的输入令牌数 ÷ 该次全部输入令牌数；数据缺失显示 `—`，不累计。

### 模型、推理与工具

- **模型中心 → 渠道**：可添加多个兼容 API 或本地服务。填写 Base URL（如 `http://127.0.0.1:11434/v1`），按需填写 API Key。保存前会请求 `/models`；实际推理使用 `/chat/completions`。只连接可信地址，远程服务应使用 HTTPS。修改地址时不会转发旧密钥，旧会话需重新选择模型。OAuth 授权仅供内置 OpenAI 渠道使用。内置渠道用顶部刷新按钮；自定义渠道点对应行的刷新按钮。
- **模型中心 → 模型**：按渠道、收藏或可见性筛选，点击模型设置默认参数。隐藏只移出选择器，停用还会阻止已有会话的后续推理。切换默认模型不改写已有会话。
- 上下文长度留空时使用自动值。可输入整数或十进制 `K`、`M`（例如 `1M` 表示 1,000,000 个令牌，并不表示模型一定支持）。只有渠道明确返回的上限用于校验。自动压缩预算按生效窗口的 80% 计算，仍受 `context_chars`、初始化消息和工具开销约束。状态栏比例是最近一次请求总令牌数除以生效窗口，不是会话累计量或订阅余额。
- 点击输入框右下角模型名，拖动滑轨调节思考强度；仅支持优先服务时显示 Fast，开启后请求会发送 `service_tier: priority`。再次点模型名或按 Ctrl/⌘ + M 搜索，方向键选择、Enter 确认，Esc 返回。调整只影响当前会话的后续轮次，切回同一模型会恢复；会话操作中的 **恢复模型默认参数** 或 `cosmos set ID parameters default` 可重新跟随模型默认值。当前轮次内的工具调用和引导不会中途换模型。
- `read`、`write`、`edit`、`shell` 在项目主机运行。`web_search` 与 `web_fetch` 分别向 DeepSeek 发送查询和网址，**不随模型更换**，单独计费。不要在查询或网址里放秘密。网页是数据，打开外链前核对来源。
- 点击输入框的 + 添加本地 PNG/JPEG/WebP/GIF。单图最多 8 MiB，最多 8 张，编码后合计不超过 24 MiB。附件会发送给所选主机；模型也可用 `read` 读该主机的图片。历史图像在不支持图片的模型上用文字提示代替。命令行示例：`cosmos run --model DeepSeek/deepseek-flash --image ./assets/cosmos.png '描述图标'`。`cosmos send` 同样支持重复 `--image`。
- `cosmos models --json` 查看能力，`cosmos refresh` 刷新，`cosmos set ID effort high` 调整，`cosmos set ID model MODEL_NAME` 切换到目录中的模型。自动压缩优先保留近期消息，手动压缩生成交接摘要；摘要可能丢细节，原文仍可搜索。切换账号或供应商后，普通历史和工具输出会随请求发送给新模型；不要混用有保密要求的会话。
- 桌面登录只在本机临时监听 `127.0.0.1`；授权码通过原连接发到选定主机，由其完成交换和刷新。不导入其他应用的令牌。退出清除本地授权并尝试撤销，保留账号注册标识供重新登录。凭据文件 `providers.dat` 在 Windows 使用当前用户 DPAPI，在 Unix 使用受权限保护的本地文件（不是磁盘加密）。不要复制到另一台主机。网页设置中的账号可能与 Cosmos 不同。

使用已有本地推理服务时可将以下内容作为配置的第一项。URL 和 ID 换成实际值。若服务拒绝 stream_options，则设置 `stream_usage = false`。服务还须支持流式 Chat Completions 与工具调用。

```toml
[[models]]
name = "Local server"
id = "your-model-id"
url = "http://127.0.0.1:8080/v1/chat/completions"
extra = { temperature = 0.2, max_tokens = 8192 }
```

测试环境只使用临时配置，不会替你导入、读取或改写其他 Agent 的密钥。Cosmos 本身不做工具审批、命令白名单或应用沙箱。它会读项目的 AGENTS.md 和技能说明，工具、扩展可执行当前系统账户能做的操作。不要在不信任的工作区或高权限账户下使用。

## 日常使用

| 操作 | 入口 |
| --- | --- |
| 新建会话 / 隐藏侧栏 / 搜索 | Ctrl 或 ⌘ + N / B / K |
| 在当前项目追加一条并行线 | 项目名称右侧的 + |
| 对多个项目发同一个任务 | 侧栏顶部四格图标 → Run across projects；选择不同机器或项目并点 Start。每个目标使用列表显示的模型，分别创建会话，不共享历史。 |
| 跟进 / 调整方向 | 运行中 Enter 进入队列，Ctrl 或 ⌘ + Enter 优先在下一批工具结束后送入模型。不会强行打断正在写文件的调用。 |
| 停止 | Stop 取消当前轮，未执行队列保留。可以逐条移除或 Resume paused queue。有暂停队列时必须显式恢复或移除，普通发送不会暗中重启队列。 |
| 分叉 | 右上角会话菜单 → 对话树，或点消息、工具参数或结果旁的分叉按钮。点选只预览，明确切换后再发消息才形成新路径，原分支仍在同一个会话内。编辑重发用户消息保留原附件。**不会复制工作目录或回滚文件**，并发修改同一仓库时请自行使用不同 checkout/worktree。 |
| 管理历史 | 右上角菜单重命名、置顶、归档、压缩。侧栏 Archive 可恢复。搜索框实时过滤标题和路径，Enter 检索当前主机历史，点命中项定位消息。 |
| 查看调用 | 点击思考或工具行，查看并复制供应商返回的思考摘要、命令、参数和输出。`edit` / `write` 有补丁时显示彩色 diff。上滚或展开详情暂停跟随；滚回底部或点击右上角向下箭头，恢复跟随。 |
| 模型与扩展 | 输入框下切换模型。命令图标与右上角菜单都能启动扩展。活动轮次保留启动时的模型与配置，下轮生效。 |

运行中的思考和工具与历史记录使用同一行。流光表示正在生成或执行，等待执行、失败和取消有独立标记。相邻 `read` 最多四个并行；写入和命令仍按顺序执行。折叠时的省略号只影响预览。详情展示主机实际返回的内容：Shell 运行中显示最近 4,000 字节，完成后保留最近 48,000 字节；补丁最多展示 16,000 字节，修改前后合计达到 500,000 字节时不生成补丁。需要完整进程日志时，请让命令另存文件。

## 对话树

[查看原生分支时间轴截图](https://github.com/kenwaytis/cosmos/blob/v0.4.1/docs/conversation-tree.png)

- 在会话中按 **Ctrl/⌘ + T** 或点顶部的分叉图标。按写入顺序查看分支，橙色路径指向 Head，浅色底表示正在预览。点击顶部 Head 可定位，Esc 返回聊天。
- 点击「展开过程」查看工具调用与结果；收起时仍保留失败、分叉点、已命名节点和路径终点。点「全部节点」依次筛选分叉点、失败和已命名节点。搜索框可输入预览文本、名称或 `#编号`。长消息全文请用全局搜索。
- 点选节点只打开底部预览。可跳到父节点、在兄弟节点之间翻动，或为节点命名。名称不会进入模型上下文。点击「切换到此节点」才改变共享 Head；「从此处分叉」则从此处发出新消息。「编辑」从原用户消息的父节点重发，保留附件与旧分支。

```sh
cosmos tree SESSION_ID                   # > 为 Head，* 为当前路径，← 为父节点
cosmos preview SESSION_ID 7              # 只读：不修改其他客户端或 Worker 的路径
cosmos label SESSION_ID 7 '测试基线'       # 省略名称即可移除
cosmos branch SESSION_ID 7 '换一种方案'    # 一次提交完成切换和消息入队
cosmos jump SESSION_ID 7 --expected 12   # 仅当当前 Head 仍为 12，才切换到 7
cosmos send SESSION_ID '从这里继续'
cosmos edit SESSION_ID 1 '修改后的问题'    # 回到原用户消息的父节点并发送，保留原路径
```

`jump` 的目标 `0` 是虚拟根。切换时不能有运行中的任务或未处理队列。模型回答和其中的工具调用分开编号；在调用组中间继续时只带入已经选中的调用，缺失的结果在模型请求中标为未知。未完成输出仅供查看。**工具可能已改变文件，切换不会撤销或重放调用。** 下次发出任务仍可能触发新的工具调用。压缩只使用当前路径。`show`、`export` 展示当前路径；跨分支查找用 `search`。不默认请求分支摘要。

详见[日志格式和协议](architecture.md#file-and-path-invariants)。

## 远程主机

先在对端安装同版本的 `cosmos`。Linux 主机不需要桌面或 GPUI。确认二进制有执行权限，远端账号可以在非交互 SSH 中执行 `cosmos --version`，并已配置该机器的模型和环境。通过系统 OpenSSH 完成身份与主机密钥验证；Cosmos 使用 BatchMode，不弹密码窗口，也不修改 known_hosts 策略。

本地配置示例：

```toml
[[hosts]]
name = "lab"
ssh = "lab-alias"
binary = ".local/bin/cosmos"
```

`ssh` 对应 `~/.ssh/config` 中的 Host，端口、代理跳转、用户和私钥路径都在那里设置。重开客户端后点主机旁的 +，可以在远端浏览目录，也可直接输入 `~/src/project` 或绝对路径。若系统在 SSH 注销后回收所有子进程，需使用常驻的用户服务，参见 [部署说明](architecture.md#deployment)。

```sh
cosmos -H lab models
cosmos -H lab browse '~/src'
cosmos -H lab new /absolute/project --model 'Local server'
cosmos -H lab send SESSION_ID '检查项目，先不要改代码'
cosmos -H lab watch SESSION_ID
cosmos -H lab queue SESSION_ID
cosmos -H lab stop SESSION_ID
cosmos -H lab resume SESSION_ID
cosmos -H lab export SESSION_ID > handoff.md
```

## 数据与故障排查

`COSMOS_HOME` 可覆盖默认位置，建议用绝对路径。Unix 上目录须为私有（0700）。每台机器目录中的 `sessions/v2/<id>.jsonl` 保存完整对话树、工具参数、路径变更和队列；`daemon.log` 记录启动和连接错误；`desktop.json` 保存语言、主题、选中会话和阅读游标。备份时先关闭所有客户端并停止无活动任务的主机。不要把运行目录提交进 Git。

连接异常先单独测试 `ssh lab-alias .local/bin/cosmos --version`。若有额外欢迎语输出到标准输出，请把它限制在交互终端中。`cosmos serve` 可前台运行排查；同一目录同时只允许一个主机。请求断线后若不能确认命令是否送达，先查看 `show` 或 `queue`，再决定是否重发。
