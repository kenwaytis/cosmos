# Cosmos v0.4.2 — Ask User 与会话导航

- **会话内提问**：Agent 可以用 `ask_user` 等待单选、多选、自定义或开放文本回答，一次可问多题。选择和提交分离，折叠不丢填写内容。点输入区上方的等待提示返回题卡。提交后以 Tool Result 继续本轮，历史可展开查看，不可直接改写。
- **跨客户端接力**：本地与 SSH Host 持有等待状态。断开不取消，重连可答；未提交的内容只保留在原窗口。停止取消本轮，Host 重启明确中断。CLI 增加 `cosmos answer`，用 `cosmos show` 查看节点号。
- **消息导航**：会话右侧短线对应活跃分支的用户消息，支持预览、跳转和长列表滚动。
- **新建会话**：左上角按钮与 Ctrl/⌘ + N 复用当前或最近项目的草稿。首次发送才创建正式会话。换目录仍可点主机旁的 **+**。

继续使用协议 v3 和日志 v2，无需迁移 v0.4.x 会话。保留 v0.4.1 的 OpenAI 订阅缓存修复。新增工具会改变工具定义前缀，更新后首次请求可能冷启动。请先结束任务、退出桌面、执行 `cosmos shutdown`，同步升级 Desktop、CLI 和本地/远端 Host。旧客户端不能回答；同名 `ask_user` 扩展需先改名。从 v0.3.x 或更早版本升级请先阅读 [v0.4.0 说明](https://github.com/kenwaytis/cosmos/releases/tag/v0.4.0)。

## 下载与安装

- Windows x64：`cosmos-windows-x64-setup.exe` 为当前用户安装 Desktop、CLI 和 Host；`cosmos-windows-x64.zip` 为便携版。卸载不删除用户资料或项目。
- Linux：`cosmos-linux-x86_64-musl.tar.gz` 和 `cosmos-linux-aarch64-musl.tar.gz` 仅含 CLI 与无界面 Host，均为交叉编译，未在对应硬件上实机运行。
- 发布文件未签名。下载后使用 `Get-FileHash` 或 `sha256sum` 对照 `SHA256SUMS`。只在可信目录运行，文件和命令工具可直接产生副作用。

[中文指南](https://github.com/kenwaytis/cosmos/blob/v0.4.2/docs/guide.zh.md) · [Architecture](https://github.com/kenwaytis/cosmos/blob/v0.4.2/docs/architecture.md) · [Verification](https://github.com/kenwaytis/cosmos/blob/v0.4.2/docs/verification.md)
