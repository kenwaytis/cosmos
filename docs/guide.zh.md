# Cosmos 使用指南

Cosmos 把会话留在项目所在的机器上。窗口与 CLI 都只是客户端。关闭窗口不会发送停止命令，SSH 断线后可以重新接入。主机进程自身退出、操作系统清理登录会话或重启机器是另一回事：已经提交的历史仍在，执行中的步骤标成 interrupted，不冒险自动重复写文件或运行命令。

## 第一次运行

1. Windows 便携包解压到普通目录，保持 `cosmos.exe` 和 `cosmos-desktop.exe` 在一起。双击后者。源码构建见 [README](../README.md)。
2. 左下角齿轮 → **Edit local configuration**。配置按机器隔离，默认在 `~/.cosmos/config.toml`。点击 Validate & save 校验并保存。外部编辑后点 Reload host；要让新增的 SSH 主机出现在左侧，重开窗口。
3. 先选择模型。模板首项是 DeepSeek；按账户实际可用的模型名调整 `id`。密钥只引用环境变量名，不能把密钥填进 `key_env`。已运行的主机不会刷新环境变量，修改后先关窗口，等任务结束，运行 `cosmos shutdown`，再从有正确变量的终端启动。托管模型会收到上下文与工具输出。
4. **Open folder** 进入项目。输入 `!git status --short` 可以先验证工作目录，不需要模型，也不会把这条命令和输出自动塞进模型上下文。普通文本发给 Agent，Shift + Enter 换行。

使用已有本地推理服务时可将以下内容作为配置的第一项。URL 和 ID 换成实际值。若服务拒绝 stream_options，则设置 `stream_usage = false`。服务还须支持流式 Chat Completions 与工具调用。

```toml
[[models]]
name = "Local Qwen"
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
| 停止 | Stop 取消当前轮，未执行队列保留。可以逐条移除或 Resume paused queue。再次发送也会启动现有队列。 |
| 分叉 | 消息右侧分叉按钮复制截至该消息的历史；右上角菜单可复制整条线。**不会复制工作目录或回滚文件**，并发修改同一仓库时请自行使用不同 checkout/worktree。 |
| 管理历史 | 右上角菜单重命名、置顶、归档、压缩。侧栏 Archive 可恢复。搜索框实时过滤标题和路径，Enter 检索当前主机历史，点命中项定位消息。 |
| 查看调用 | 点击工具行展开输出，edit/write 成功会显示统一 diff。点击向下箭头回到最新位置。 |
| 模型与扩展 | 输入框下切换模型。命令图标与右上角菜单都能启动扩展。活动轮次保留启动时的模型与配置，下轮生效。 |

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
cosmos -H lab new /absolute/project --model 'Local Qwen'
cosmos -H lab send SESSION_ID '检查项目，先不要改代码'
cosmos -H lab watch SESSION_ID
cosmos -H lab queue SESSION_ID
cosmos -H lab stop SESSION_ID
cosmos -H lab resume SESSION_ID
cosmos -H lab export SESSION_ID > handoff.md
```

## 数据与故障排查

`COSMOS_HOME` 可覆盖默认位置，建议用绝对路径。Unix 上目录须为私有（0700）。每台机器目录中的 `history.sqlite3` 保存历史、工具参数和待执行队列；`daemon.log` 记录启动和连接错误；`desktop.json` 保存主题、选中会话和阅读游标。备份时先关闭所有客户端并停止无活动任务的主机，或使用 SQLite 一致性备份。不要把运行目录提交进 Git。

连接异常先单独测试 `ssh lab-alias .local/bin/cosmos --version`。若有额外欢迎语输出到标准输出，请把它限制在交互终端中。`cosmos serve` 可前台运行排查；同一目录同时只允许一个主机。请求断线后若不能确认命令是否送达，先查看 `show` 或 `queue`，再决定是否重发。
