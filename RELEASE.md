# Xiaomi MiMo and a steadier agent timeline

**Cosmos 0.10.1**

- In **Settings → Model center → Providers**, choose **Xiaomi MiMo API** for pay-as-you-go or **Xiaomi MiMo Token Plan** for a subscription. Save the matching key, then add models. The built-in V2.6 list works without `/models`; access depends on your account. Chat Completions preserves `reasoning_content` across tool calls and later turns on the same profile.
- Thinking and tool calls now have separate expandable rows. Completed thoughts stay in the transcript, and individual tools retain their names and elapsed times.
- The bottom bar now uses a fixed-width `HH:MM:SS` clock. Click it for detailed timing.

## 中文

**Cosmos 0.10.1：小米 MiMo 与运行界面改进**

- 在**设置 → 模型中心 → 供应商**选择**小米 MiMo 按量付费**或**小米 MiMo Token Plan**，保存对应密钥后添加模型。内置 V2.6 目录不依赖 `/models`，实际权限以账号为准。使用 OpenAI 兼容协议，同一模型配置的多轮工具调用和后续对话保留 `reasoning_content`。
- 思考和工具调用分行显示，思考完成后仍可展开查看，单个工具完成后保留名称和耗时。
- 底栏使用固定宽度 `HH:MM:SS` 时钟，点击可查看详细耗时。

## Upgrade / 升级

Finish active work and back up `COSMOS_HOME`. Verify `SHA256SUMS`, install the matching Desktop and CLI, and update each local or SSH Host. Packages are unsigned; macOS is not notarized.

请先结束任务并备份 `COSMOS_HOME`，核验 `SHA256SUMS` 后同步安装桌面端与 CLI，分别更新本机及 SSH Host。安装包未签名，macOS 版本未经公证。

[Quick start](https://github.com/kenwaytis/cosmos/blob/v0.10.1/README.md#quick-start) · [中文使用指南](https://github.com/kenwaytis/cosmos/blob/v0.10.1/docs/guide.zh.md) · [MiMo API](https://mimo.mi.com/docs/zh-CN/quick-start/summary/first-api-call)
