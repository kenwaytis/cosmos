const designs = {
  A: [
    "Muse Reference",
    "轻盈的聊天层",
    "干净的气泡与悬浮头像，工作进展缩成一句话。",
  ],
  B: ["iMessage", "原生信笺", "紧凑气泡、送达回执与分体输入栏。"],
  C: [
    "WhatsApp Desktop",
    "常驻通信台",
    "应用窄轨、独立壁纸、时间戳与固定底座。",
  ],
  D: [
    "Cosmos Native",
    "原生工作区",
    "延续陶橙、圆角画布和项目树，保留工程肌肉记忆。",
  ],
  E: ["Floating", "悬浮岛", "悬空的分组、头像岛与半透明检查器。"],
  F: ["Minimal", "素笺", "行间时间、细线与留白，弱化工具和边框。"],
  G: ["Soft Companion", "暖光手记", "大头像、纸质相片和带手绘装饰的暖色信纸。"],
  H: ["Modern Desktop", "并行工作台", "工具带、分栏检查器与可追踪的执行反馈。"],
  I: ["Immersive", "夜航", "沉浸星野与磨砂面板，默认收拢项目树。"],
  J: ["Orbit", "环轨", "把正在进行的工作停靠在输入框上方，消息只留对话。"],
};
const letters = Object.keys(designs),
  scenes = {
    main: "日常对话",
    first: "首次见面",
    work: "协作进行中",
    rich: "技术长文",
    life: "日常分享",
    ask: "等待确认",
    past: "历史与未读",
    code: "项目会话",
  };
const me = (text) => ({ you: true, text }),
  bot = (text) => ({ text }),
  marker = (date) => ({ date }),
  pic = { photo: "assets/lake.webp", text: "星湖 · 封面草图" },
  job = { job: 1, text: "正在验证 Windows 安装包" };
const chats = {
  main: [
    marker("昨天  21:36"),
    me("新版本的封面，我想要一点「宇宙里有人在等你」的感觉。"),
    bot("我试了一个方向。把星空留给宇宙，把灯光留给人。"),
    pic,
    marker("今天  09:41"),
    me("喜欢这张，就用它吧。"),
    me("对了，昨天让 Agent 跑的构建怎么样了？"),
    bot("Linux 已经通过了，Windows 还在验证安装包。"),
    job,
    bot("你先忙，等那边有结果了我告诉你。"),
  ],
  first: [
    bot("嗨，我是 Cosmos。"),
    bot(
      "以后有什么想法都可以直接跟我聊。你也可以让我去找项目里的 Agent，一起把事情做出来。",
    ),
  ],
  work: [
    marker("今天  10:16"),
    me("帮我看看 Cosmos 现在的架构怎么样了。"),
    bot("好，我让项目里的 Agent 对照最新源码和设计文档看一遍。"),
    { job: 2, text: "已核对 Host 与会话边界" },
    me("昨天那个 Windows 安装包的问题也顺便看看。"),
    bot("嗯，我让 Windows 那边一起验证一下。"),
    job,
    me("这次我比较担心的还是旧会话迁移，有风险吗？"),
  ],
  rich: [
    marker("今天  10:28"),
    me("怎么给主对话一个稳定的身份？尽量别动历史格式。"),
    {
      wide: true,
      text: "### 主对话是一个引用，不是新类型\n\n现有的 `Session.personal` 已经能区分角色。只要在本机保存一个稳定的 **main_session_id**，就不必把对话树搬进另一个文件。\n\n| 数据 | 保存位置 | 切换对话后 |\n| --- | --- | --- |\n| 主对话引用 | 本机配置 | 固定不变 |\n| 历史与分支 | JSONL v2 | 沿 Head 重建 |\n| 回复草稿 | personal-replies.json | 按会话恢复 |\n\n如果引用失效，要先核对本机目录，不能直接创建一个空会话。",
    },
    bot("比如，查找时同时验证角色和 ID："),
    {
      wide: true,
      text: "```rust\nfn main_chat<'a>(all: &'a [Session], id: &str) -> Option<&'a Session> {\n    all.iter().find(|s| s.personal && s.id == id)\n}\n```\n\n更多细节见 [Cosmos 架构文档](https://github.com/kenwaytis/cosmos/blob/main/docs/architecture.md)。",
    },
    {
      file: "main-chat.md",
      text: "主对话迁移检查清单\n\n1. 备份本机配置与历史\n2. 验证会话角色\n3. 检查未发送的草稿和分支",
    },
  ],
  life: [
    marker("昨天  20:19"),
    me("简历终于改完了。"),
    bot("那段跨平台调试的经历写得真好。光看结果，想不到中间绕了多少弯。"),
    marker("今天  11:24"),
    me("今天拿到第一个 offer 了。"),
    bot("哇，这么快？"),
    bot("你昨天才刚把简历彻底改完吧，今天就拿到了哈哈哈。"),
    bot("是哪家公司？做 Agent 方向的吗？"),
  ],
  ask: [
    marker("今天  11:32"),
    me("Windows 这次能走到哪一步？"),
    bot("干净安装和覆盖升级都跑完了。还有一个地方需要你定。"),
    { job: 1, done: true, text: "安装与升级验证通过" },
    bot("包已经生成，现在只在测试机上。你想先自己试试，还是交给内测组？"),
    {
      ask: true,
      text: "选择安装包的下一步",
      options: ["保留在测试机", "发给内测组"],
    },
  ],
  past: [
    marker("12 月 12 日  16:04"),
    me("周六没安排，想带着相机出去走走。"),
    bot("去湖边怎么样？上次你说差一点就拍到日落了。"),
    marker("昨天  21:10"),
    me("那就去西边的栈道。把上次的构图找出来看看。"),
    { unread: true, date: "以下是未读消息" },
    pic,
    bot("是这张吧？小屋在左下角，天光刚好照到水面。"),
  ],
  cover: [
    marker("昨天  21:36"),
    me("封面可以画得再安静一些吗？"),
    pic,
    bot("少了一些星星，窗里的灯还亮着。"),
  ],
  compress: [
    marker("周二  14:27"),
    me("压缩上下文之后，旁边分支的内容会不会混进来？"),
    bot("不会。模型只看到当前 Head 的祖先链，最新摘要和保留下来的尾部。"),
    bot("不过旁支仍然能搜到。它没被删除，只是不会发给模型。"),
  ],
  route: [
    marker("周一  18:08"),
    me("这周想骑一条不赶时间的路线。"),
    bot("沿湖往北，骑到旧码头就折返。去程有一小段碎石，正好下车走走。"),
  ],
};
const titles = {
  main: "主对话",
  first: "主对话",
  rich: "Cosmos 架构讨论",
  work: "跨平台构建验证",
  life: "第一个 offer",
  ask: "安装包分发",
  past: "周末摄影计划",
  cover: "新版本封面设计",
  compress: "上下文压缩策略",
  route: "环湖骑行路线",
};
const rooms = Object.fromEntries(
  Object.entries(chats).map(([id, msgs]) => [
    id,
    {
      id,
      title: titles[id],
      msgs: structuredClone(msgs),
      draft: "",
      attachments: [],
      history: [],
      mode: "steer",
      busy: id === "work",
    },
  ]),
);
const hosts = [
  [
    "本机",
    "laptop",
    [
      ["cosmos", [2, 0, 3]],
      ["orbit-web", [4, 5]],
    ],
  ],
  ["Windows", "monitor", [["cosmos", [1, 6]]]],
  ["Linux", "server", [["cosmos", [7, 8]]]],
];
const projects = [
  "重构消息渲染",
  "Windows 安装包验证",
  "架构与文档核对",
  "主题系统适配",
  "着陆页动效",
  "修复导航栏布局",
  "升级路径兼容性",
  "运行构建测试",
  "SSH 连接恢复",
];
const tasks = [
  [
    1,
    "验证 Windows 安装包",
    "Windows",
    "正在运行",
    "检查覆盖升级后的配置文件是否保留。",
  ],
  [7, "Linux 构建测试", "Linux", "已完成", "构建已通过，测试产物已生成。"],
  [
    2,
    "核对 Cosmos 项目架构",
    "本机",
    "已完成",
    "核对了 Host、Session、Runtime 的边界。",
  ],
  [6, "确认升级路径", "Windows", "等待确认", "等待选择下一步分发范围。"],
];
const memories = [
  [
    "交流偏好",
    "日常交流用中文，技术名词保留英文。简单的问题直接回答。",
    "MEMORY.md",
  ],
  [
    "Cosmos 开发",
    "以 Rust 和 GPUI 为主，优先复用已有机制。未经确认不提交、不推送、不发布。",
    "projects/cosmos.md",
  ],
  [
    "工作环境",
    "Linux 用于开发，Windows 用于安装与升级验证。",
    "memory/devices.md",
  ],
  ["兴趣", "周末喜欢沿湖骑行，常带着相机去拍日落。", "memory/life.md"],
];
