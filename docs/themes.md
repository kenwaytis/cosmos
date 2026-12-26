# Cosmos Color Theme v1

**设置 → 外观**（Ctrl/⌘ + `,`）。主题只影响本机桌面；换色不向本地或 SSH Host 发送请求。字号、字体、间距、圆角、阴影形状、动画、品牌图标和系统标题栏不属于这个文件协议。Windows 和 Linux 上的 Cosmos 自绘顶栏沿用应用外壳、文字、边框和交互颜色。

[外观设置](themes/appearance.png) · [实时预览](themes/preview.png) · [JSON Schema](theme-v1.schema.json) · [真实窗口验收](verification.md#color-themes)

![紫色强调色下的用户气泡与消息提醒：Linux GPUI 浅色和深色实机对照](themes/chat-accents.png)

下方主题图库为旧版实机截图，最新配色以应用内预览为准。

![十二套主题，来自同一 Windows GPUI 工作区](themes/gallery.png)

| 浅色实机截图 | 深色实机截图 |
| --- | --- |
| [Cosmos Light](themes/cosmos-light.png) · 中性白与炭黑 | [Cosmos Dark](themes/cosmos-dark.png) · 中性深灰与浅灰 |
| [Graphite](themes/graphite.png) · 冷灰蓝 | [Cosmos Midnight](themes/midnight.png) · 纯黑与银白 |
| [Parchment](themes/parchment.png) · 纸张与棕墨 | [Kiln](themes/kiln.png) · 暖炭与琥珀 |
| [Cove](themes/cove.png) · 清浅青绿 | [Frost](themes/frost.png) · 低饱和冷蓝 |
| [Dawn](themes/dawn.png) · 柔粉 | [Plum Velvet](themes/plum.png) · 梅紫 |
| | [Tidal Night](themes/tidal.png) · 深海蓝 |
| | [High Contrast](themes/contrast.png) · 黑白、黄色与青色 |

## 选择与预览

- 新配置默认跟随系统。旧 `desktop.json` 的 `dark: true/false` 分别迁移到手动深色/浅色。在「外观模式」中可切换浅色、深色或跟随系统。
- 点击「浅色主题」或「深色主题」。点击列表或按 ↑ / ↓ 预览；右侧面板不加遮罩，方便观察原有会话。色卡依次是作者的画布、主文字、主按钮和成功色。来源区分内置与本地。
- 「保存」或 Enter 只更新正在编辑的模式对应的主题与强调色，不改变外观策略。编辑非当前模式时保存后会回到当前模式。「保存并立即使用」同时切换为相应的**手动**模式。Esc、关闭或取消不写入临时选择，恢复的是最新有效设置，不是旧截图。
- 可点选中性（浅色用炭灰、深色用浅灰）、蓝、青、绿、黄、橙、粉、紫，或输入 `#RRGGBB`。浅、深各保存一个个人颜色种子，切换同模式主题时继续生效。「主题原色」暂时移除覆盖，可切回已保存的「个人颜色」比较。确认保存原色才真正清除对应覆盖。「恢复默认外观」重置两个模式的选择、强调色和外观策略，不删除文件。

## 制作、安装与分享

最简单的方式是在外观页点击主题行旁的复制图标，再点「打开主题文件夹」。副本有新 ID，保留作者写下的稀疏定义，不带个人强调色。也可以直接在 **`COSMOS_HOME/themes/`**（默认 `~/.cosmos/themes/`）中创建 `ocean.json`：

```json
{
  "schema_version": 1,
  "id": "example.ocean",
  "name": "Ocean",
  "appearance": "dark",
  "colors": {
    "surface.canvas": "#14212B",
    "foreground.primary": "#E1EDF2",
    "accent.fill": "#3B91A8",
    "accent.text": "#78D5E7",
    "text.selection": "#78D5E74D"
  },
  "data": {
    "palette": ["#89D5ED", "#83D6A0", "#B8A7F6", "#97A9B3"]
  }
}
```

保存后直接在对应模式列表选择。可以把 [Schema](theme-v1.schema.json) 下载到主题目录**之外**，在 JSON 根对象加 `"$schema": "../theme-v1.schema.json"` 供编辑器提示。应用不会联网读取 Schema。一个文件就是一个主题；分享这个 JSON 即可，不要分享整个 profile。使用第三方素材时保留许可和署名。

「导入主题」校验并复制选中的文件，不修改原件、不覆盖同名文件或自动切换。之后要编辑的是主题文件夹内的副本。更新已安装的主题时直接替换该副本，保留 `id`。文件名可改；要同时保留两个版本，请更换其中一个的 `id`。

### 文件契约

- 单个 UTF-8 JSON 对象，常规 `.json` 文件，不递归，不跟随文件符号链接，最多 256 KiB。无注释、尾逗号、继承、变量、动态表达式或可执行脚本。
- 必填：`schema_version` 为数字 `1`；`id` 匹配 `^[a-z][a-z0-9._-]{0,79}$`；`name` 是非空单行显示名，最多 80 个字符；`appearance` 为 `light` 或 `dark`。ID 不可与内置或其他本地主题冲突。名称不用于寻址。
- `colors`、每个颜色和 `data` 均可省略。键为**扁平的点分隔字符串**。`data.palette` 如果提供，须一次给出四个不透明色，顺序为系统提示、工具定义、对话消息、其他。它是分类色，不用于推理等级。
- 颜色为 sRGB `#RRGGBB` 或 `#RRGGBBAA`，Alpha 在最后。仅下表标有 **α** 的字段允许非 FF 的 Alpha；`00` 表示透明。其余字段必须不透明。透明覆盖色在实际背景上合成，不代表窗口透明。
- 编辑器 Schema 严格检查拼写。运行时对同版本未知颜色给出警告并忽略，便于新主题在旧客户端降级。已知颜色格式错误、重复主题 ID 或不支持的版本不会被静默应用。

## 全部颜色角色

| Key | 用途与缺省关系 |
| --- | --- |
| `surface.base` | 应用外壳、侧栏。由画布向暗部或前景轻微偏移。 |
| `surface.canvas` | 对话和主要阅读面。省略则使用 v1 明暗基础色。 |
| `surface.subtle` | 用户气泡、队列和弱化嵌入区。画布轻混前景。 |
| `surface.input` | Composer、搜索与普通输入区。由画布提亮。 |
| `surface.elevated` | 卡片、菜单、设置、提示框、指标浮层。由画布提亮，可与其他表面相同。 |
| `foreground.primary` | 正文、主要图标。由基础前景和实际表面对比决定。 |
| `foreground.secondary` | 辅助信息、工具说明与普通图标。由画布与主前景混合。 |
| `foreground.muted` | 时间、弱提示、占位符。比次级文字更弱，仍需可读。 |
| `foreground.disabled` | 不可用操作。由画布与前景混合。 |
| `border.default` | 普通边框、分隔线、轨道。 |
| `border.strong` | 强边界、滚动条滑块等。比普通边框更突出。 |
| `border.focus` | 键盘焦点环。默认基于强调文字。 |
| `accent.fill` | 主按钮、开启的开关。无覆盖时用作者填色或基础强调色。 |
| `accent.fill_hover` | 主按钮悬停。从填色推导，检查按钮文字对比。 |
| `accent.fill_pressed` | 主按钮按下。与持续选中不同。 |
| `accent.on_fill` | 主按钮上的文字、图标和启用的开关滑块。默认优选黑或白。 |
| `accent.text` | 普通背景上的强调文字、Agent 名、Sweep 波峰。由填色校正明度。 |
| `accent.subtle` **α** | 低强度强调背景。默认来自填色，作为普通选中背景的缺省来源。 |
| `accent.message` | 用户气泡底色。由强调色与画布混合。 |
| `accent.on_message` | 用户气泡正文。由正文与强调色混合，按气泡底色校正。 |
| `accent.jump` | 跳到最新消息按钮的底色，比气泡更浓。 |
| `accent.jump_hover` | 跳到最新消息按钮的悬停底色。 |
| `accent.on_jump` | 跳到最新消息按钮的文字与箭头，同时校验普通和悬停背景。 |
| `interaction.hover` **α** | 普通按钮、菜单和列表的悬停层。 |
| `interaction.pressed` **α** | 一般可点击项的按下层。 |
| `interaction.selected` **α** | 持久选中行。默认来自 `accent.subtle`。 |
| `interaction.selected_foreground` | 选中项上的前景。默认依据最终合成背景校正。 |
| `text.link` | Markdown、搜索结果的链接。默认来自强调文字。 |
| `text.link_hover` | 链接悬停。默认向主前景靠近。 |
| `text.selection` **α** | 输入与富文本鼠标选区的背景，不是选中行。默认按可读性取强调色透明层。 |
| `text.caret` | 输入光标。默认来自强调文字。 |
| `status.success` | 成功、已连接。 |
| `status.warning` | 警告、已停止。 |
| `status.error` | 失败、错误、破坏性操作。 |
| `status.info` | 中性消息、命令。 |
| `status.running` | Agent 正在执行，默认基于成功色。 |
| `status.waiting` | Agent 正在等待用户选择，默认基于强调文字。 |
| `status.error_background` **α** | 错误条背景，默认由错误色推导。 |
| `overlay.scrim` **α** | 模态遮罩，不是弹窗的底色。 |
| `code.background` | Markdown 围栏代码块背景，默认来自 `surface.subtle`。 |
| `code.inline_background` **α** | 内联代码底色，默认是弱前景覆盖层。 |
| `diff.added` | `+` 行，默认基于成功色。 |
| `diff.removed` | `-` 行，默认基于错误色。 |
| `diff.hunk` | `@` 行，默认基于强调文字。 |
| `graph.line` | 树的普通节点与连线，默认取弱前景。 |
| `graph.active` | 当前路径与节点，默认取强调文字。 |

## 推导、诊断与恢复

解析顺序为 v1 基础锚点 → 画布与前景 → 表面和其他前景 → 强调色族 → 交互、文本及状态 → 内容和数据。每个角色优先采用合法的作者定义。基础锚点不读取上一个主题或最新的产品主题文件；新增可选字段必须提供默认值。表面混合使用 OKLab，色相和饱和度不变的明度搜索用线性化 sRGB 相对亮度评估。推理等级独立按顺序及稳定等级名取色，渐变、粒子、动效时间基准由 Cosmos 控制。

用户消息和跳到最新消息按钮始终跟随当前强调色，助手正文仍用主题文字色。旧版已保存的个人色值不会被新预设替换。

个人强调色不是逐字替换。它重新生成整个 `accent.*`，必要时调整按钮和文字明度。未独立定义的链接、焦点、选中项等随之重算；作者单独指定的 `text.link`、`interaction.selected` 等保留。若要让选中行跟随个人颜色，请省略该背景及其前景。恢复原色后重新使用文件里的完整定义。

应用检查五种表面、选中行与文字选区的合成结果、按钮三态、代码、Diff 等代表性色对。普通文字目标 4.5:1，焦点和光标 3:1。具体背景彼此矛盾时可能不存在同时满足约束的共享前景；请在外观页查看诊断并调整配色。检查不等同于整套应用的无障碍认证。不会因对比度不足静默改写作者指定的合法值。

主题目录变动会合并后在后台读取。编辑中暂时无效的 JSON 保留该文件上次成功的内存版本，错误在外观页显示。冷启动没有旧快照、文件确实被删除或模式不符时，使用对应的 Cosmos Light / Dark，保留所选 ID；修复文件后自动恢复。主题名称可重复，但 ID 必须唯一。主题文件本身不是偏好保存位置；请勿在应用运行时直接修改 `desktop.json` 来换色。

## 开发者

`src/desktop/theme/registry.rs` 负责文件、诊断和身份；`colors.rs` 纯计算完整的 `Ink`；`mod.rs` 集中决定当前主题，先考虑预览，再考虑用户策略及系统模式；`component.rs` 是颜色到 gpui-component 的单向适配器。每次发布在同一 App 更新内安装不可变快照和组件配置，利用 `Theme::update` 同步 Base、TextView 并刷新窗口。

```rust
let ink = cx.ink();
div().bg(ink.surface.canvas).text_color(ink.foreground.primary)
    .border_1().border_color(ink.border.default)
```

优先使用 `Desk::button`、`Desk::primary`、`click`、`glyph`、`label` 等通用构造器。不要复制普通按钮的 hover/pressed 配方，不把 `gpui_component::Theme::accent` 当作实心按钮填色。自绘闭包从当前 `cx` 取色，不在业务 Entity 保存调色板。仅颜色变化不改元素 ID、字体或几何，不重建 Desk、Input、列表、连接或动画。完整约定见仓库 `src/desktop/AGENTS.md`。Syntax 和 ANSI 终端目前没有 v1 Token。
