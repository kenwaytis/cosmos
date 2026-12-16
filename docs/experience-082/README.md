# Cosmos 0.8.2 · Personal Agent Experience

这是针对 `e236c30` / v0.8.1 的产品设计评审包。**不连接 Cosmos Host，不操作真实项目、记忆、密钥或会话。** 无需编译、联网或安装前端环境。保留整个目录，直接用桌面浏览器打开 [index.html](index.html)。如文件预览器只显示源码，请在本机用浏览器打开该文件。

[浅色总览](overview.jpg) · [深色总览](overview-dark.jpg) · [正式实施草案](PLAN.md) · [头像研究与许可](BLOBATAR.md) · [可重跑的交互检查](verify.cjs)

## 评审结论

正式选择 **[第一轮 A · Muse Reference（轻盈的聊天层）](A.html)**。其余方案与 [第二轮交互](interaction/index.html) 仅存档，不是产品实现依据。以下原型和规划保留评审时的状态；正式行为以 [使用指南](../guide.zh.md) 和 [架构](../architecture.md) 为准。原型资源不编入桌面，不进入发行包。

## 十套完整入口

每个字母打开独立界面；图片都是 1920×1080 Chromium 实际渲染，未绘制替代 UI。为便于比较，十套共用同一封面插画、中文对话与身份，而非各自挑选最有利的演示数据。某些方案默认右栏打开，点大头像或 × 即可切回。

| 方案 | 空间与行为试验 | 取舍 | 预览 |
|---|---|---|---|
| [A · Muse Reference](A.html) | 浮动标题、中央头像、浅气泡、行内活动、小胶囊 Tab | 最接近提供的 Muse 截图；活动可能随历史滑走 | [浅](previews/A.webp) / [深](previews/A-dark.webp) |
| [B · iMessage](B.html) | 紧凑导航、气泡尾巴、送达回执、分离的附件键 | 小消息清楚；频繁回执会挤占高度，产品须有承载回执的真实事件 | [浅](previews/B.webp) / [深](previews/B-dark.webp) |
| [C · WhatsApp Desktop](C.html) | 双轨导航、通信壁纸、气泡时间、独立底座和发送键 | 频繁回看时间很方便；工程长文宜降低底纹 | [浅](previews/C.webp) / [深](previews/C-dark.webp) |
| [D · Cosmos Native](D.html) | 陶橙强调、项目树、圆角内画布、内嵌工作状态和横向身份卡 | 迁移成本低，仍有明显工作台感 | [浅](previews/D.webp) / [深](previews/D-dark.webp) |
| [E · Floating](E.html) | 透明浮岛、独立消息面板、浮动名牌、分组对话卡 | 空间层级清楚；模糊开销和可读性需要原生替代 | [浅](previews/E.webp) / [深](previews/E-dark.webp) |
| [F · Minimal](F.html) | 来信退化为留白与页边线，日期横线，极简目录、书写底线 | 长时间阅读轻松；操作发现性较低 | [浅](previews/F.webp) / [深](previews/F-dark.webp) |
| [G · Soft Companion](G.html) | 暖色手记、相纸与胶带、插画肖像、图文纵向 Tab | 亲近且有记忆点；不宜把纸张装饰延伸到日志和代码 | [浅](previews/G.webp) / [深](previews/G-dark.webp) |
| [H · Modern Desktop](H.html) | 固定工具轨、分栏标题线、紧凑检查器、并排身份与任务行 | 适合频繁跨 Host 往返；日常聊天时工具感强 | [浅](previews/H.webp) / [深](previews/H-dark.webp) |
| [I · Immersive](I.html) | 星湖全景、默认窄轨、悬浮操作组、磨砂背景 | 有私人空间感；应为可选背景，不能牺牲高对比度 | [浅](previews/I.webp) / [深](previews/I-dark.webp) |
| [J · Orbit](J.html) | 按 Host 分组，星轨身份，右下固定 Tab，在输入框上沿停靠未完成的工作 | 聊天与工作共存最好；多个并行任务不能无限叠加 | [浅](previews/J.webp) / [深](previews/J-dark.webp) |

## 浏览器与场景

- `1…9`、`0` 选 A–J；`←` / `→` 相邻方案；`G` 总览；`S` 场景；`T` 深浅；`[` / `]` 左右栏；`F` 全屏；`Esc` 关闭弹层或隐藏/恢复预览栏。编辑文本时普通字符不触发快捷键。独立入口默认不显示预览栏。
- 八个场景：日常对话、首次见面、协作进行中、技术长文、日常分享、等待确认、历史与未读、项目会话。切换设计沿用对话数据，宽度与开合按方案和空间记忆。拖侧栏内边缘调宽；I 默认收起左栏。主题、预览和布局变化不应清空草稿。
- 聊天：Enter 发送，Shift+Enter 换行，`+` 上传本地文件或选择发送时机，可粘贴图片。工作中切换「插话 / 稍后发」，可撤回、停止。协作场景的 **模拟结果回传** 在预览栏，非产品按钮。发送普通问候会出现输入指示、两条独立消息与局部文字增长。实际模型没有接入。
- 右键气泡或悬停点 `…`，可复制、引用、编辑用户消息、重新生成回答或分叉。在对话树中可回到原路径、加载更早的消息或定位。点图放大。复制等权限受浏览器限制。
- 交谈时点头像、名称或右上面板；右栏可切对话、活动、记忆、设置。右键对话可改名、删除或查看树；主对话不开放直接删除。活动点「查看执行过程」，切到对应工程，会看到 Git / 资源管理器。点左上品牌回到此前的 Cosmos 对话。
- 点击身份区的在线状态可预览八种状态；铅笔修改名称和形象。浏览器允许存储时只用 `cosmos-lab-*` 保存外观身份和减少动效偏好。其余都是内存中的场景数据，刷新复位；文件仅生成本机 Blob URL。首次/审批/协作场景可从预览栏重演。

## 验证与边界

Linux / Chromium headless / Playwright 1.61.1。对 A–J 逐一实际打开，校验 1366×768、1440×900、1920×1080、2560×1440 与明暗两色共 80 个组合：主要容器横向越界、末条消息与输入栏重叠、首日期与悬浮头像相撞、图片解码、图标节点、动效。每套另在 1366×768 执行交互链：头像折叠/打开、四 Tab、修改示例记忆、打开身份编辑、富文本、主对话、新建、输入与多消息、活动跳项目、Git/文件切换、左右状态和两份草稿、欢迎、未读、审批、工作回传、图片、引用、隐藏预览栏与键盘切换。**10/10 通过，页面/控制台错误 0。** 此外验证了独立页、明暗缩略图、全屏、队列撤回、附件、停止、分叉恢复及减少动效。截图生成与检查在 Chromium 完成，不代表所有浏览器和平台实机通过。

回归脚本是可选开发辅助，不是运行依赖。在装有 Playwright 和对应 Chromium 的环境运行 `node verify.cjs`；自定义浏览器二进制可用 `CHROMIUM_PATH` 指定。无需运行 Cargo 或真实 Agent。

这是高保真 HTML 交互样品，不是前端技术选型。Coding 仅表现工程工作区的导航、会话和检查器，不重新实现完整 IDE。模型项、工具、委派、构建结果、回执、审批、队列、历史、记忆文件和树操作均使用演示数据；没有写入用户 profile，未发送或发布任何内容。工作期间的回复是本地场景重放，不是 Host 一致性测试。全部项目主题、语言、SSH、存储兼容和原生性能留待选定后按 [PLAN.md](PLAN.md) 验收。

## 文件

- `index.html`、`A.html` 至 `J.html` 为入口，共享 `data.js`、`view.js`、`app.js`、`base.css`、`studies.css`。`assets/lake.webp` 是本次绘制的星湖、山脊与木屋插画，`orbit.svg`、`meadow.svg` 为头像装饰。产品标识来自仓库 `assets/cosmos.svg`。
- `assets/vendor.js` 是离线打包的 Blobatar 2.7.0（含 `internal._parts`、`serializeVars`、`expression`、`gaze`）、Marked 18.4.2 与 DOMPurify 3.5.1；`motion.css` 含官方 motion/gaze 两层。Lucide Static 1.92.0 子集用于 `icons.js` 与通信壁纸。见 [第三方许可](assets/NOTICES.txt) 和 [MPL](assets/LICENSE-MPL)。
