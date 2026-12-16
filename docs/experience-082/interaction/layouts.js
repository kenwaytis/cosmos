// A single palette, fixture set, identity and composer. Each study has its own interaction/state model.
const proposals = {
  A: [
    "原地对话",
    "消息就是操作入口",
    "点图片上的批注，或在消息内展开验证过程。",
  ],
  B: [
    "话题折页",
    "在长对话里切换话题",
    "展开任一话题，选择「接着聊」，再返回全部。",
  ],
  C: [
    "双线并聊",
    "两份草稿，两个上下文",
    "在两边分别输入，用中间的交换键调换主次。",
  ],
  D: [
    "共读画布",
    "对着一份内容讨论",
    "点图上任意位置做标注，或从报告引用一项。",
  ],
  E: [
    "待处理信箱",
    "集中处理需要你决定的事",
    "选择待办，作出决定，依次处理下一项。",
  ],
  F: ["时间回放", "找回当时的上下文", "拖动时间游标，引用当时的消息回到现在。"],
  G: [
    "对话地图",
    "按关系而非日期找话题",
    "拖动卡片、缩放地图，点开一个节点继续聊。",
  ],
  H: [
    "并行协作台",
    "比较多台机器的进展",
    "展开某一条执行记录，选择主机继续追问。",
  ],
  I: ["一问一页", "一次专注一轮交流", "点左右页或滑动切换，收藏后按标记回看。"],
  J: [
    "消息编排",
    "先整理，再连续发送",
    "从对话摘录，写多条草稿，调整顺序并一起发送。",
  ],
};
Object.assign(designs, proposals);
const core = {
  center,
  toolbar,
  commands,
  bubbles,
  send,
  simulate,
  remember,
  render,
  layout,
};
for (const key of Object.keys(views)) delete views[key];
const activeLab = () =>
  space === "pa" &&
  current !== "first" &&
  (current === "main" || "ABCDEHIJ".includes(D));
const action = (cmd, label, ic = "", cls = "plain") =>
  btn(cmd, ic, label, cls, "", 15);
const spacer = '<span class="spacer"></span>';
const portrait = () =>
  btn(
    "right",
    "",
    avatar() + `<b>${esc(identity.name)}</b>`,
    "person",
    "打开或收起对话面板",
  );
const tools = () =>
  `<div class="headtools">${ib("searchmsg", "search", "搜索消息")}${ib("tree", "git-branch", "对话树")}${ib("right", "panel-right", "对话侧栏")}</div>`;
const titleBar = (label = "", icon = "messages-square", extra = "") =>
  `<div class="lab-head">${btn("threads", icon, `<b>${esc(label || room().title)}</b>${ico("chevron-down", 13)}`, "chatname", "所有对话")}${portrait()}${extra || tools()}</div>`;
const foldBar = (icon, name, description, buttons = "") =>
  `<div class="row subsection">${ico(icon, 18)}<b>${name}</b><small>${description}</small>${spacer}${buttons}</div>`;
const footer = () => `<div class="fixed-compose">${compose()}</div>`;
const feed = (body, cls = "") =>
  `<div id="scroll" class="${cls}"><article>${body}</article></div>${ib("tail", "arrow-down", "回到最新消息", "tail")}`;
const wrap = (body, head = titleBar(), foot = footer(), cls = "") =>
  `<main class="lab ${cls}">${head}${body}${foot}</main>`;
const T = (s) => `<span class="tiny">${esc(s)}</span>`;
function dateLine(s) {
  return `<div class="date"><span>${s}</span></div>`;
}
function rangeMessages(start = 0, end = Infinity, filter = null) {
  // Reuse the original bubble markup, stable IDs and edit/branch operations when presenting a subrange.
  const tmp = document.createElement("template");
  tmp.innerHTML = core.bubbles();
  let pos = 0;
  for (const el of [...tmp.content.children]) {
    if (el.matches(".older")) {
      el.remove();
      continue;
    }
    if (el.matches(".typing")) {
      if (
        end < room().msgs.length ||
        (filter && !filter(room().msgs.length - 1))
      )
        el.remove();
      continue;
    }
    if (pos < start || pos >= end || (filter && !filter(pos))) el.remove();
    pos++;
  }
  return tmp.innerHTML;
}
const art = pic.photo;
const shares = [
  ["image", "星湖 · 封面草图", "1920 × 960"],
  ["file-text", "构建验证报告", "2 个平台"],
  ["list-tree", "迁移检查清单", "4 个检查项"],
];
const machines = [
  [
    "monitor",
    "Windows",
    "安装包验证",
    "正在验证",
    "检查配置文件与本地历史",
    1,
    74,
    ["已生成 x64 安装包", "干净安装通过", "正在验证覆盖升级"],
  ],
  [
    "server",
    "Linux",
    "构建测试",
    "已通过",
    "42 项测试全部通过",
    7,
    100,
    ["依赖已锁定", "编译完成", "42 项测试全部通过"],
  ],
  [
    "laptop",
    "本机",
    "架构核对",
    "已完成",
    "Host 与会话边界已核对",
    2,
    100,
    ["读取架构文档", "比对 Runtime 与 Store", "确认旧会话格式兼容"],
  ],
];
function partStatus(i) {
  return i === 0 && !rooms.main.result
    ? '<i class="spin"></i>'
    : `<span class="ok">${ico("circle-check", 16)}</span>`;
}
function runRows(full = false) {
  return machines
    .slice(0, full ? 3 : 2)
    .map(
      ([ic, name, job, state, info, id], i) =>
        `<div class="runrow">${ico(ic)}<b>${name}</b>${spacer}${partStatus(i)}${state}${ib("code:" + id, "arrow-up-right", "查看原始执行", "", 15)}</div>`,
    )
    .join("");
}
const plainMessage = (m) => esc(m.photo ? "星湖 · 封面草图" : m.text || m.date);
const msgText = (m) => (m.photo ? "星湖 · 封面草图" : m.text || "");
function markerPin(point, label = "1") {
  return point
    ? `<i class="pinpoint" style="left:${point.x}%;top:${point.y}%">${label}</i>`
    : "";
}
// A. Direct manipulation inside the conversation. No inspector required for common actions.
const inline = { open: false, annotate: false, point: null };
function inlineView() {
  const tmp = document.createElement("template");
  tmp.innerHTML = core.bubbles();
  const photo = tmp.content.querySelector(".picture");
  if (photo) {
    photo.insertAdjacentHTML(
      "beforeend",
      `<div class="in-image">${action("annotate", inline.annotate ? "取消批注" : "批注", "pencil")}${ib("photo:" + photo.dataset.msg, "expand", "放大图片", "", 15)}</div>${markerPin(inline.point)}`,
    );
    if (inline.annotate) photo.querySelector(".photo").dataset.do = "mark:A";
  }
  const job = tmp.content.querySelector(".jobline");
  if (job && current === "main")
    job.innerHTML = `<div class="inline-result">${btn("inline", "", `<i class="spin"></i><b>跨平台验证</b>${spacer}<small>1 / 2 通过</small>${ico(inline.open ? "chevron-up" : "chevron-down", 15)}`, "inline-toggle")}${inline.open ? runRows() + `<div class="inline-actions">${action("quotejob", "追问进度", "reply")}${action("activity", "全部活动", "activity")}</div>` : '<div class="meter"><i style="width:50%"></i></div>'}</div>`;
  return wrap(feed(tmp.innerHTML), "", "", "direct")
    .replace('<div id="scroll"', floatHead() + '<div id="scroll"')
    .replace("</main>", compose() + "</main>");
}
// B. Semantic sections in a single long chat. Older discussions remain in-place.
const topics = [
  ["route", "环湖骑行路线", "周一", "bird"],
  ["compress", "上下文压缩策略", "周二", "layers"],
  ["cover", "新版本封面", "昨天", "image"],
  ["main", "跨平台验证", "09:41", "package-check"],
];
const B = { open: new Set([3]), focus: null };
function topicView() {
  if (current !== "main") {
    const r = room(),
      start = r.msgs.reduce((a, m, i) => {
        if (m.date) a.push(i);
        return a;
      }, []);
    if (!start.length) start.push(0);
    const hidden = (r.closed ??= new Set());
    return wrap(
      feed(
        foldBar("list", "话题目录", start.length + " 段") +
          start
            .map(
              (k, i) =>
                `<section class="chapter">${btn("toggleLocal:" + k, "message-circle", esc(r.msgs[k].date || r.title) + spacer + ico(hidden.has(k) ? "chevron-down" : "chevron-up", 16), "chaptertitle")}${hidden.has(k) ? "" : `<div class="chapterbody">${rangeMessages(k + (r.msgs[k].date ? 1 : 0), start[i + 1])}</div>`}</section>`,
            )
            .join(""),
      ),
      titleBar(),
      footer(),
      "chapters",
    );
  }

  // A quoted topic starts a local continuation, retaining the original linear history for all other designs.
  let target = 3;
  const owner = room().msgs.map((m) => {
    if (m.you) {
      const k = topics.findIndex(([, name]) =>
        m.quote?.startsWith(name + " · "),
      );
      target = k < 0 ? 3 : k;
    }
    return target;
  });
  const summary = foldBar(
    "list",
    "话题目录",
    `${topics.length} 个话题`,
    action(
      "alltopics",
      B.open.size === 4 ? "合起全部" : "展开全部",
      B.open.size === 4 ? "chevron-up" : "chevron-down",
    ),
  );
  const panes = topics
    .map(([id, t, when, ic], n) => {
      if (B.focus !== null && n !== B.focus) return "";
      const open = B.open.has(n),
        r = rooms[id],
        summary = msgText(r?.msgs.filter((m) => m.text).at(-1) || {});
      const data =
        (n === 3
          ? ""
          : n === 2
            ? rangeMessages(1, 4)
            : miniMessages(r || { msgs: chats[id] })) +
        rangeMessages(5, Infinity, (i) => owner[i] === n);
      return `<section class="chapter ${open ? "opened" : ""}">${btn("chapter:" + n, ic, `<b>${t}</b>${open ? "" : `${n === 2 ? `<img class="miniature" src="${art}" alt="封面">` : ""}<span class="excerpt">${esc(summary)}</span>`}${spacer}<small>${when}</small>${ico(open ? "chevron-up" : "chevron-down", 15)}`, "chaptertitle")}${open ? `<div class="chapterbody">${data}${B.focus === null ? action("focusTopic:" + n, "接着聊", "corner-up-left", "scope") : ""}</div>` : ""}</section>`;
    })
    .join("");
  const top =
    B.focus === null
      ? summary
      : foldBar(
          "hash",
          topics[B.focus][1],
          "当前话题",
          action("alltopics", "全部话题", "undo-2"),
        );
  return wrap(
    feed(`<div class="topics">${top}${panes}</div>`),
    titleBar(),
    footer(),
    "chapters",
  );
}
// C. Two independently editable, swappable conversations.
const C = { peer: "life", reversed: false };
function miniMessages(r) {
  return (
    r.msgs
      .map((m, i) =>
        m.date
          ? dateLine(esc(m.date))
          : m.job
            ? activity(m)
            : `<div class="line ${m.you ? "me" : ""} ${!!r.msgs[i - 1]?.you === !!m.you ? "group" : ""}"><div class="bubble ${m.photo ? "picture" : ""}">${m.quote ? `<blockquote>${esc(m.quote)}</blockquote>` : ""}${m.photo ? `<img src="${esc(m.photo)}" alt="${esc(m.text)}">` : kit.md(m.text)}</div></div>`,
      )
      .join("") +
    (r.busy
      ? `<div class="typing"><span><i></i><i></i><i></i></span>正在输入</div>`
      : "")
  );
}
function pairView() {
  if (C.peer === current || !rooms[C.peer])
    C.peer = Object.keys(rooms).find(
      (k) => k !== current && !["first", "ask", "work"].includes(k),
    );
  const r = rooms[C.peer] || rooms.main;
  const leader = `<div class="pair-primary">${foldBar("pin", esc(room().title), "", action("cross:main", "引用到另一边", C.reversed ? "arrow-left" : "arrow-right"))}${feed(rangeMessages())}${footer()}</div>`;
  const another = `<div class="pair-side"><div class="row subsection">${btn("pairPick", "messages-square", `<b>${esc(r.title)}</b>${ico("chevron-down", 14)}`)}${spacer}${action("cross:other", C.reversed ? "引用到右边" : "引用到左边", C.reversed ? "arrow-right" : "arrow-left")}</div><div id="other-scroll"><article>${miniMessages(r)}</article></div><div class="other-compose"><div class="compose">${r.quote ? `<div class="pending">${esc(r.quote)}${ib("clearSecond", "x", "取消引用")}</div>` : ""}<div class="write">${ib("pairPick", "messages-square", "切换另一边的对话", "add")}<textarea rows="1" id="secondary" placeholder="发到${esc(r.title)}…">${esc(r.draft)}</textarea>${ib("pairSend", "arrow-up", "发送到另一边", "send")}</div></div></div></div>`;
  return wrap(
    `<div class="pair ${C.reversed ? "reversed" : ""}">${leader}${ib("swap", "refresh-cw", "左右交换", "swap")}${another}</div>`,
    titleBar("并排对话", "messages-square"),
    "",
    "pairview",
  );
}
// D. Artifact-first chat. The page and the chat have separate scroll and selection.
const Dv = { file: 0, pins: [], tasks: [true, true, false, false] };
const checklist = [
  "备份本机 profile 与日志",
  "验证主对话身份",
  "从原 Head 恢复分支",
  "断线后核对首发回执",
];
function artView() {
  const n = Dv.file,
    item = shares[n];
  const asset =
    n === 0
      ? `<button class="artwork" data-do="mark:D" title="点选要讨论的位置"><img src="${art}" alt="星湖封面">${Dv.pins.map((p, i) => markerPin(p, i + 1)).join("")}</button><div class="row caption">${ico("scan-eye", 16)} 点击图片标记要聊的位置 ${spacer}${action("undoPin", "撤销标注", "undo-2")}${ib("light", "expand", "查看原图")}</div>`
      : n === 1
        ? `<div class="document"><small>COSMOS / 0.8.2</small><h2>跨平台构建验证</h2><p>本次验证包含 Linux 构建与 Windows 安装、升级。点击一行引用到对话。</p>${machines
            .slice(0, 2)
            .map(([ic, name, job, state, info], i) =>
              btn(
                "citeRun:" + i,
                ic,
                `<div><b>${name} · ${job}</b><p>${info}</p></div>${spacer}${partStatus(i)}${state} ${ico("reply", 15)}`,
                "reportrow",
              ),
            )
            .join("")}</div>`
        : `<div class="document"><small>已检查 ${Dv.tasks.filter(Boolean).length} / 4</small><h2>迁移检查清单</h2>${checklist.map((t, i) => btn("todo:" + i, Dv.tasks[i] ? "circle-check" : "circle", t, "reportrow " + (Dv.tasks[i] ? "complete" : ""))).join("")}${action("citeTodo", "讨论未完成项", "reply")}</div>`;
  const docs = `<section class="canvas"><div class="row canvas-head">${ico(item[0])}<b>${item[1]}</b>${spacer}<small>${item[2]}</small></div><div class="canvas-body"><div>${asset}</div></div><div class="filebar">${shares.map(([ic, label], i) => btn("asset:" + i, i ? ic : "", (!i ? `<img src="${art}" alt="">` : "") + label, n === i ? "chosen" : "")).join("")}</div></section>`;
  const body =
    current !== "main"
      ? rangeMessages()
      : rangeMessages()
          .replace('data-do="photo:3"', 'data-do="asset:0"')
          .replace(
            /<img [^>]*>/,
            `<span class="thumb">${ico("image")} 星湖 · 封面草图 ${ico("arrow-up-right", 15)}</span>`,
          );
  return wrap(
    docs + `<div class="reading">${titleBar()}${feed(body)}${footer()}</div>`,
    "",
    "",
    "reader",
  );
}
// E. Personal inbox groups decisions, not every event or every project.
const decisions = [
  [
    "package-check",
    "安装包分发",
    "Windows · 09:52",
    "上一个候选包已通过安装验证，现在只在测试机上。接下来交给谁？",
    ["留在测试机", "交给内测组"],
    "验证 Windows 安装包",
    1,
  ],
  [
    "image",
    "新版本封面",
    "设计 · 昨天",
    "我把这张图保留了两个比例。你想用哪一个？",
    ["保留原图", "裁成宽屏"],
    "新版本封面设计",
    2,
  ],
  [
    "git-branch",
    "主对话迁移",
    "本机 · 昨天",
    "已有几段对话。首次升级用上次打开的一段，还是自己指定？",
    ["上次打开的对话", "稍后手动指定"],
    "架构与文档核对",
    2,
  ],
  [
    "server",
    "Linux 构建",
    "Linux · 周二",
    "构建和测试已通过，没有改动工作树。",
    ["已查看"],
    "Linux 构建测试",
    7,
  ],
];
const E = { index: 0, done: { 3: "已查看" }, filter: 0, hidden: false };
function inboxView() {
  const remaining = decisions.filter((_, i) => !E.done[i]).length;
  const list = `<section class="inbox"><div class="row"><h2>收件箱</h2>${spacer}${ib("inboxHide", "panel-left-close", "暂时收起收件箱")}</div><div class="seg">${["待处理 " + remaining, "已处理 " + (4 - remaining)].map((t, i) => btn("inboxTab:" + i, "", t, E.filter === i ? "chosen" : "")).join("")}</div>${decisions.map(([ic, t, s, desc], i) => (+!!E.done[i] === E.filter ? btn("letter:" + i, ic, `<div><b>${t}</b><p>${desc}</p><small>${s}</small></div>`, E.index === i ? "selected" : "") : "")).join("") || '<p class="hint">这里已经清空了。</p>'}</section>`;
  const n = E.index,
    info = decisions[n];
  const letter = info
    ? `<section class="letter"><div class="row">${ico(info[0], 22)}<h3>${info[1]}</h3>${spacer}${ib("inboxHide", "x", "返回对话")}</div><small>${info[2]}</small>${n === 1 ? `<img src="${art}" alt="封面">` : ""}<p>${info[3]}</p><div class="row decision">${E.done[n] ? `${ico("check")} ${E.done[n]}${spacer}${action("reopen", "重新处理", "undo-2")}` : info[4].map((label, j) => action("decide:" + j, label, "", j ? "plain" : "solid")).join("")}</div><div class="row letter-foot">${action("code:" + info[6], info[5], "arrow-up-right")}${spacer}${action("quoteLetter", "先问一下", "reply")}</div></section>`
    : "";
  return wrap(
    `${E.hidden ? "" : list}<div class="inbox-chat">${titleBar()}${E.hidden ? `<div class="bringback">${action("inboxShow", "待处理 · " + remaining, "inbox")}</div>` : ""}${feed(rangeMessages(current === "main" ? 4 : 0) + (E.hidden ? "" : letter))}${footer()}</div>`,
    "",
    "",
    "mail",
  );
}
// F. Drag the playhead instead of scrolling through the entire transcript.
const moments = [
  ["周一", "18:08", "环湖骑行", "route", "bird"],
  ["周二", "14:27", "上下文压缩", "compress", "layers"],
  ["周三", "11:24", "第一个 offer", "life", "star"],
  ["昨天", "21:36", "新版本封面", "cover", "image"],
  ["今天", "09:41", "构建验证", "main", "package-check"],
];
const F = { at: 3, playing: false, timer: 0 };
function replayFrame() {
  const [day, time, t, id] = moments[F.at];
  return `${foldBar("history", day + " " + time, "· " + t, action("now", "回到现在", "arrow-right"))}<div class="segment">${id === "main" ? rangeMessages(5) : id === "cover" ? rangeMessages(1, 4) : miniMessages(rooms[id] || { msgs: chats[id] })}</div>`;
}
function replayView() {
  const n = F.at;
  const track = `<section class="replay"><div class="row">${ib("play", F.playing ? "square" : "play", F.playing ? "停止回放" : "播放时间线", "run")}<b>对话回放</b>${spacer}${action("citePast", "带到今天", "reply")}${ib("prevTime", "chevron-left", "前一段")}${ib("nextTime", "chevron-right", "后一段")}</div><div class="time-track"><div class="timeline">${moments.map(([day, time, t, id, ic], i) => btn("time:" + i, "", `<small>${day} ${time}</small><span>${ico(ic, 15)} ${t}</span>`, i === n ? "current" : "")).join("")}</div><input type="range" id="scrub" min="0" max="4" value="${n}" aria-label="回放位置"></div></section>`;
  return wrap(feed(replayFrame()) + track, titleBar(), footer(), "replayview");
}
// G. Topic map with manually arranged links; coordinates live in world space.
const places = [
  ["main", "messages-square", 386, 216],
  ["cover", "image", 35, 32],
  ["past", "calendar", 31, 351],
  ["work", "package-check", 736, 64],
  ["rich", "git-branch", 739, 363],
  ["compress", "layers", 388, 5],
  ["route", "bird", 380, 429],
];
const map = {
  nodes: places.map((x) => [...x]),
  zoom: 1,
  x: 0,
  y: 0,
  preview: null,
};
function mapPaths() {
  const links = [
    [1, 0],
    [1, 2],
    [2, 6],
    [0, 3],
    [0, 4],
    [0, 5],
    [5, 4],
    [0, 6],
  ];
  return links
    .map(([a, b]) => {
      const [, , x, y] = map.nodes[a],
        [, , xx, yy] = map.nodes[b],
        m = (x + xx) / 2 + 120;
      return `<path d="M${x + 120} ${y + 55} C ${m} ${y + 55} ${m} ${yy + 55} ${xx + 120} ${yy + 55}"/>`;
    })
    .join("");
}
function mapView() {
  const world = `<div class="world"><svg width="1020" height="570" class="edges">${mapPaths()}</svg>${map.nodes
    .map(([id, ic, x, y], i) => {
      const r = rooms[id];
      if (!r) return "";
      return `<button data-node="${i}" data-do="pinNode:${i}" style="left:${x}px;top:${y}px" class="node ${i === 0 ? "root" : ""} ${map.preview === i ? "focused" : ""}"><span class="row">${ico(ic, 17)} <b>${esc(r.title)}</b>${spacer}${ico("arrow-up-right", 15)}</span>${i === 1 ? `<img src="${art}" alt="封面">` : `<p>${plainMessage(r.msgs.filter((m) => m.text).at(-1) || {})}</p>`}<small>${r.msgs.filter((m) => m.text).length} 条消息 ${i === 3 ? " · 工作中" : ""}</small></button>`;
    })
    .join("")}</div>`;
  const sel = map.nodes[map.preview],
    r = sel ? rooms[sel[0]] : null;
  const preview = r
    ? `<div class="nodepeek"><div class="row"><b>${esc(r.title)}</b>${spacer}${ib("unpin", "x", "关闭预览")}</div><div>${miniMessages(r)}</div>${action("visit:" + r.id, "进入对话", "arrow-up-right", "solid")}</div>`
    : "";
  return wrap(
    `<div class="mapstage"><div id="scroll"><article>${world}</article></div><div class="tail"></div><div class="maptools">${ib("zoom:-1", "minus", "缩小")}<small id="percent">100%</small>${ib("zoom:1", "plus", "放大")}${ib("fit", "scan-eye", "适合窗口")}${ib("resetMap", "rotate-ccw", "还原布局")}${action("listView", "按时间阅读", "list")}</div>${preview}</div>`,
    titleBar("对话地图", "network"),
    footer(),
    "mapview",
  );
}
// H. A resizable task bench above the input, retaining the chat as the upper pane.
const H = { selected: 0, log: false, min: false, height: 0 };
function benchView() {
  const n = H.selected,
    [ic, title, job, status, detail, id, progress, logs] = machines[n];
  const cards = machines
    .map(
      ([ic, host, job, status, detail, id, progress], i) =>
        `<button data-do="chooseMachine:${i}" class="machine ${n === i ? "focused" : ""}"><span class="row">${ico(ic, 19)}<b>${host}</b>${spacer}${partStatus(i)}</span><span>${job}</span><span class="meter"><i style="width:${progress}%"></i></span><small>${status} · ${progress}%</small></button>`,
    )
    .join("");
  const panel = `<section class="bench ${H.min ? "shut" : ""}" ${H.height && !H.min ? `style="height:${H.height}px"` : ""}><div class="dividerdrag"></div>${foldBar("network", "并行工作", "1 运行中 · 2 完成", ib("activity", "activity", "全部活动") + ib("minBench", H.min ? "chevron-up" : "chevron-down", "展开或收起任务"))}${H.min ? "" : `<div class="machines">${cards}</div><div class="row detailrow">${partStatus(n)}<span>${detail}</span>${spacer}${action("runLog", H.log ? "收起记录" : "执行记录", "terminal")}${action("askRun", "追问", "reply")}${ib("code:" + id, "arrow-up-right", "进入会话")}</div>${H.log ? `<div class="loglines">${logs.map((t, i) => `<div>09:4${i}　${t}</div>`).join("")}</div>` : ""}`}</section>`;
  return wrap(
    feed(rangeMessages(current === "main" ? 4 : 0)) + panel,
    titleBar(),
    footer(),
    "benchview",
  );
}
// I. Exchange cards; the viewport is a page, not a chronological scroll position.
const I = { page: 1, marked: new Set([0]), savedOnly: false };
function pages() {
  const msgs = room().msgs;
  const out =
    current === "main"
      ? [
          {
            subject: "压缩上下文之后，旁边分支的内容会不会混进来？",
            history: true,
          },
        ]
      : [];
  let batch;
  msgs.forEach((m, i) => {
    if (m.date) return;
    if (!batch || (m.you && !msgs[i - 1]?.you)) {
      batch = { start: i, end: i + 1, subject: msgText(m), photo: false };
      out.push(batch);
    }
    batch.end = i + 1;
    if (m.photo) batch.photo = true;
  });
  return out;
}
function focusView() {
  const all = pages();
  if (!all.length) return core.center();
  const visible = all
    .map((p, i) => i)
    .filter((i) => !I.savedOnly || I.marked.has(i));
  if (!visible.length) {
    I.savedOnly = false;
    return focusView();
  }
  if (!visible.includes(I.page)) I.page = visible.at(-1);
  const n = I.page,
    idx = visible.indexOf(n),
    p = all[n];
  const adjacent = (dir) => {
    const i = visible[idx + dir],
      prev = all[i];
    return prev
      ? btn(
          `page:${i}`,
          "",
          `<small>${dir === -1 ? "上一轮" : "下一轮"}</small>${prev.photo ? `<img src="${art}" alt="封面">` : ""}<span>${esc(prev.subject)}</span>${ico(dir === -1 ? "chevron-left" : "chevron-right", 21)}`,
          "sidepage",
        )
      : "<div></div>";
  };
  const main = `<div class="pages">${adjacent(-1)}<div class="page"><div class="row pager">${ib("pageBack", "chevron-left", "上一轮")}<small>第 ${idx + 1} 轮 / ${visible.length}</small>${ib("pageNext", "chevron-right", "下一轮")}${spacer}${action("markPage", I.marked.has(n) ? "已收藏" : "收藏这一轮", I.marked.has(n) ? "bookmark-check" : "bookmark", I.marked.has(n) ? "picked" : "plain")}</div>${feed(p.history ? miniMessages(rooms.compress || { msgs: chats.compress }) : rangeMessages(p.start, p.end))}</div>${adjacent(1)}</div>`;
  const toolbar = `<div class="row pagedots">${action("savedPages", I.savedOnly ? "显示全部" : "只看收藏", "bookmark", I.savedOnly ? "picked" : "plain")}${spacer}${visible.map((i) => btn("page:" + i, "", "", n === i ? "active" : "", "第 " + (i + 1) + " 轮")).join("")}${spacer}${action("pageList", "连续阅读", "list")}</div>`;
  return wrap(main + toolbar, titleBar(), footer(), "pageview");
}
// J. Sender-side composition: messages are assembled explicitly, not split on punctuation.
const J = {
  rows: [
    { text: "先保留星湖这张，封面不加标题。" },
    { text: "Windows 那边验证完，给我发一份结果。" },
  ],
  edit: -1,
};
function composerView() {
  const cards = J.rows
    .map(
      (m, i) =>
        `<div class="draftrow ${J.edit === i ? "editing" : ""}"><small>${String(i + 1).padStart(2, "0")}</small>${btn("editDraft:" + i, "", `<span>${esc(m.text)}</span>`, "drafttext", "编辑这条草稿")}${ib("upDraft:" + i, "arrow-up", "向上移", "", 15)}${ib("downDraft:" + i, "arrow-down", "向下移", "", 15)}${ib("removeDraft:" + i, "x", "移除", "", 15)}</div>`,
    )
    .join("");
  const main = `<div class="draft-source">${foldBar("messages-square", "对话", "", action("extract", "摘录消息", "plus"))}${feed(rangeMessages())}</div>`;
  const composeSide = `<section class="draft-paper"><div class="row"><h2>准备发送</h2>${spacer}${action("extract", "从对话摘录", "copy")}</div><small>点选草稿编辑，按顺序发给 ${esc(identity.name)}</small><div class="draftlist">${cards || '<div class="draftempty">还没有待发送消息</div>'}</div>${footer()}<div class="row sendset">${action("addDraft", J.edit < 0 ? "加入草稿" : "保存修改", "plus")}${spacer}${action("sendSet", `连续发送 ${J.rows.length} 条`, "send", "solid")}</div></section>`;
  return wrap(
    `<div class="sendboard">${main}${composeSide}</div>`,
    titleBar(),
    "",
    "batchview",
  );
}
