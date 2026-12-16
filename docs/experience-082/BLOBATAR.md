# Blobatar × GPUI · 设计研究

## 依据与复现

[官网](https://blobatar.dev/) · [开发者文档](https://blobatar.dev/docs) · [特征编辑器](https://blobatar.dev/editor) · [版本元数据](https://registry.npmjs.org/blobatar/2.7.0) · [含完整 TypeScript 源码的官方 npm 发布包](https://registry.npmjs.org/blobatar/-/blobatar-2.7.0.tgz)。本次以该固定版本包内的实际 `src/`、`README.md`、`LICENSE` 和 `dist/` 为准，不假设开发分支与发布版相同。包校验值为 `sha512-tL1p2J3dXE/Z9U/ITwHqU7HBHmTH+Am+hif1J1hWAhvFT1VYC2HG+eXtN7081yuY+L2lrp9bs/VaF7dVH3S2jw==`。

**许可 MIT，Copyright (c) 2026 Alain**。允许使用、修改、分发，须随软件副本或实质性部分保留版权和许可。原型收录于 [NOTICES](assets/NOTICES.txt)。Rust 移植也应在派生模块标来源、保留声明并进入产品第三方许可清单。不要把用户名、邮箱、聊天或机器信息拼进 HTTP 头像 URL；原型和正式设计都无需此请求。

## 生成链路：不能用一个随机数代替

1. `src/hash.ts`：默认 NFC → JS trim → 非地域小写。初值 `1779033703 XOR s.length`，这里是 **UTF-16 code unit 数**，而后续 feed 是 **UTF-8 字节**。每字节 `h = (h ^ byte).wrapping_mul(3432918353).rotate_left(13)`。每个 trait 从同一个种子状态独立继续，先喂 `0xff`、再喂 key 字节；以 Murmur3 fmix32（右移 16 / 13 / 16，乘数 2246822507、3266489909）终结，除以 2³² 得 `[0,1)`。Rust `str::len()` 或 `chars().count()` 不能代替 JS 长度；用 `encode_utf16().count()`，补 NFC 与大小写边界样本。实际生成种子用 ASCII 随机 ID，仍保留 Unicode 测试向量。
2. `traits.ts`：键名是稳定命名空间；`int` 上界包含，`pick` 选项有序。配置覆盖统一以归一化实数表示，数组覆盖仍按同一键索引，不能顺序消耗 RNG。`styles/blob.ts` 定义第二代十个区间，累计阈值为 `.22 / .48 / .60 / .70 / .79 / .86 / .915 / .95 / .98 / 1`，对应 round、organic、boxy、capsule、nub、cloud、droplet、hexagon、sun、triangle。
3. `styles/compose.ts`、`styles/shapes.ts`、`shape.ts`：100×100 画布，中心有种子扰动，基准半径 31–38 乘形状系数；超椭圆、样条、圆角多边形和花瓣装饰形成轮廓。`faceFit` 按面部可用半径、眼距、伸展和偏移缩放眼睛，限制倾角，不能直接以边界盒中心代替眼睛。`color.ts` 由 hue / 离散 tone 选择 OKLCH 色阶并做色域及对比修正；眼睛与身体的对比不等于头像与任何主题背景都有对比。自定义材质要单独验证。
4. `render.ts` 的字符串 `blobatar()` 返回静态 SVG，**仅传 animate 不会生成动画层**。本原型照适配器做法调用锁定版本的 `blobatar/internal._parts`：变量放外层 SVG，`cls` 放根 g，子树使用 `inner`。这属于适配层接口，升级时须重验，不能视为永久公开 API。用 `motion.css`、`gaze.css` 和 `gaze()` 驱动，销毁时 `stop()`。`animate.ts` 按 seed 给出相位、频率，`idle.ts`、`motion.css` 实现呼吸、轻浮、眨眼、视线小移动；`expression.ts` 与 `morph.ts` 把表情映射为眼形、倾角、位置和身体姿态，支持烘焙静态姿态。`gaze.ts` 的追踪与默认视线互斥，静止后不需要永续指针循环。
5. 原型固定示例 seed `csm-0219`，默认 sun，明确指定花瓣和眼睛分布，用额外渐变、高光和脸颊微色增强亲近感；这是对真实生成器的外观定制，不是换图或 Emoji。可从设置切到另五种轮廓。正式持久化 `seed + generation + preset_version + overrides`，名字、执行器、主题都不参与哈希。默认品牌形象是否跨 profile 完全一致可由产品决定；同一 profile 必须确定，只有主动操作才换形象。

## 原生路线决策

项目锁定 [`gpui-pre 0.3.16`](https://docs.rs/crate/gpui-pre/0.3.16)（见 [Cargo.toml](../../Cargo.toml)）。核对本机该版本 `src/window.rs::paint_svg/paint_animated_svg` 调用 `render_alpha_mask`，路径与像素尺寸参与图集键，颜色另传。**直接把带多色的 SVG 当单色 glyph 画会丢失层次，复用同 path 更换 bytes 也可能命中旧缓存。** `src/svg_renderer.rs` 有解析与栅格化路径，`window.rs::paint_path` 支持路径绘制；须在选定后验证应用可用的公开接口、渐变与像素格式，而非依赖私有调用。GPUI 不执行 CSS 动画。

| 路线 | 第一帧与外观 | 动画和限制 | 工程判断 |
|---|---|---|---|
| ① 预生成离线 SVG / 多尺寸 RGBA | 最快冻结默认形象，做基准图；RGBA 或按层遮罩保色 | 可切预烘焙表情、整体轻移，无法自然扩展任意 seed；若烘焙全序列，资源数随形象和倍率增加 | 回退、减少动态效果、首个原生验证样品 |
| ② Rust 生成几何 → SVG / 图片缓存 | 生成开销仅在身份或倍率变化；比较官方 golden，稳定输出 | 整图每帧重新拼 SVG、解析、上传不合适；分离眼层可低成本追踪 | **先做**：共享纯 Rust 生成器，体色与装饰缓存，眼睛独立 |
| ③ Rust 生成几何 → GPUI 分层绘制 | 同一份几何，路径/遮罩按部件复用，可保持动画一致性 | 眼睛平移、眨眼和身体变换自然，需测 AA、特定路径与重绘代价 | **目标为 ② + 局部 ③**，先动态眼睛；仅在视觉收益明确时动态形变全身体 |

不引入 WebView、JS Runtime 或进程服务。移植先做好算法快照再动绘制：固定 10 种形状边界及相邻值、中文、预组合与分解字符、非 BMP、空白与大小写，比较 hash、traits、坐标、色值和 36/52/120 px 在 1/1.25/1.5/2× 的截图。Rust 浮点舍入和 JS `Math.round` 负半值有差别，几何比较设容差，不拿 SVG 文本顺序做唯一标准。

## 状态与性能门槛（尚非实测指标）

- 优先级：断开 > 错误 > 等待确认 > 短暂完成 > 执行 > 思考 > 空闲；hover 是可叠加的眼神输入，不遮盖审批。文字、图标和操作共同表达状态，不仅靠眼色。后台 Agent 在运行不等于 Cosmos 自己无法聊天。
- Idle：轻呼吸，低频眨眼；Hover：视线在局部指针范围内平滑偏移；Thinking：上视、轻倾；Working：极小幅节律；Waiting：停止闲视，直视并显示真正的待答卡。Completed：收到确认结果后单次短跳；Error：unsure；Disconnected：sleepy + 降饱和。减少动态效果时仅显示静态姿态，仍可区分状态。
- 头像是独立绘制实体，避免每次眨眼重建消息列表。只让可见主头像持续动，左侧品牌仅悬停/事件驱动；窗口隐藏、失焦、头像被替换或不在可见区域时停止不必要的 tick，恢复按当前单调时钟采样而非补帧。复用已有窗口时钟与减少动画偏好；静止时不调度新帧。身份/代际/外观/物理像素尺寸纳入有界缓存，绝不用当前时间作资源键。
- 验证有无动效时的 UI 线程帧耗、空闲唤醒、滚动丢帧、图集分配与 30 分钟常驻内存；比较窗口隐藏、拖动换屏、12 主题切换、长时间流式生成。若出现持续高占用或图集增长，先退到缓存身体 + 事件触发的静态眼层，而非增加浏览器依赖。
