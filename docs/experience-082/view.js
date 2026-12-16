const $ = (s) => document.querySelector(s),
  $$ = (s) => [...document.querySelectorAll(s)],
  esc = (v) =>
    String(v ?? "").replace(
      /[&<>"']/g,
      (c) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        })[c],
    );
const ico = (n, size = 17) =>
  n
    ? `<svg class="icon" aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">${icons[n] || ""}</svg>`
    : "";
const btn = (a, i, t = "", c = "", tip = "", size) =>
  `<button data-do="${a}" class="${c}" ${tip ? `title="${esc(tip)}" aria-label="${esc(tip)}"` : ""}>${ico(i, size)}${t}</button>`;
const ib = (a, i, t, c = "", size) => btn(a, i, "", "ib " + c, t, size);
const dot = (cls = "") => `<i class="dot ${cls}"></i>`;
const field = (id, ph, value = "") =>
  `<input id="${id}" placeholder="${ph}" value="${esc(value)}" autocomplete="off">`;
let avatarId = 0;
const skins = [
  [0.967, 55],
  [0.807, 286],
  [0.731, 159],
  [0.325, 27],
  [0.63, 232],
  [0.875, 87],
];
function avatar(kind = "small", index = identity.skin) {
  const [shape, hue] = skins[index],
    mood = kind === "brand" || kind === "sample" ? "idle" : pose();
  const opts = {
    hue,
    tone: 0.5,
    animate:
      reduced() || kind === "sample"
        ? undefined
        : kind === "brand"
          ? "hover"
          : "always",
    expression: kit[mood],
    traits: {
      shape,
      "sun.n": 0.93,
      "sun.dist": 0.08,
      "sun.r": 0.94,
      "body.r": 0.91,
      "eye.gap": 0.73,
      "eye.lean": 0.51,
      "eye.lean2": 0.5,
      "eye.ratio": 0.28,
      "eye.rx": 0.98,
      "eye.scale": 0.68,
      "eye.dy": 0.5,
      "gaze.x": 0.53,
      "gaze.y": 0.45,
      "nub.a0": 0.65,
      "nub.a1": 0.85,
      "nub.n": 0.95,
    },
  };
  const p = kit._parts(identity.seed, opts);
  // The exact v2 generator still owns the body, pose, eyes and gaze. Only the default preset gets a finish.
  if (index === 0) {
    const id = "sun" + ++avatarId;
    const rim = `<defs><radialGradient id="${id}" gradientUnits="userSpaceOnUse" cx="43" cy="32" r="54"><stop stop-color="#ffdb82"/><stop offset=".53" stop-color="#ffaf4e"/><stop offset="1" stop-color="#fa7735"/></radialGradient><radialGradient id="${id}glow"><stop stop-color="#ff614b" stop-opacity=".6"/><stop offset="1" stop-color="#ff604e" stop-opacity="0"/></radialGradient></defs>`;
    const blush = [32, 67]
      .map(
        (x) =>
          `<ellipse cx="${x}" cy="56" rx="7" ry="4.5" fill="url(#${id}glow)"/>`,
      )
      .join("");
    p.inner =
      rim +
      p.inner
        .replace(/<g fill="#[0-9a-f]+">/, `<g style="fill:url(#${id})">`)
        .replace(/<\/g><g fill=/, blush + "</g><g fill=")
        .replace(
          /(transform-origin:([0-9.]+)px ([0-9.]+)px"><path[^>]+>)/g,
          (_, path, x, y) =>
            path +
            `<circle cx="${x - 0.65}" cy="${y - 3.1}" r="1.15" fill="#ffffffdc"/>`,
        );
  }

  return `<span class="face ${kind} ${mood}"><svg viewBox="0 0 100 100" ${p.vars ? `style="${kit.serializeVars(p.vars)}"` : ""}><g class="${p.cls || ""}">${p.inner}</g></svg></span>`;
}
function toolbar() {
  const v = layout(),
    title = designs[D][0];
  return `<div class="wordmark"><img src="assets/cosmos.svg" alt="">Cosmos <small>0.8.2</small></div><div class="picker">${letters.map((k, i) => btn("design:" + k, "", k, k === D ? "chosen" : "", `${designs[k][0]} · ${i + 1 === 10 ? 0 : i + 1}`)).join("")}</div><b class="dname">${title}</b>${ib("grid", "layout-grid", "方案总览 · G")}<div class="spacer"></div>${space === "pa" && current === "work" && !room().result ? btn("receive", "inbox", "模拟结果回传", "receive") : ""}${btn("scene", "", `${scenes[space === "code" ? "code" : scene]} ${ico("chevron-down", 14)}`, "scene", "切换场景 · S")}<i class="divider"></i>${ib("left", "panel-left", "左侧栏 · [", v.left ? "on" : "")}${ib("right", "panel-right", "右侧栏 · ]", v.right ? "on" : "")}${ib("theme", dark ? "sun" : "moon", dark ? "浅色模式 · T" : "深色模式 · T")}<i class="divider"></i><a class="ib" title="独立预览 · ${D}" href="${D}.html${address(true)}" target="_blank" rel="noopener">${ico("external-link")}</a>${ib("full", document.fullscreenElement ? "minimize" : "maximize", "全屏 · F")}${ib("hide", "eye-off", "隐藏工具栏 · Esc 恢复")}`;
}
function sidebar() {
  const v = layout(),
    rail = "CH".includes(D),
    logo = btn(
      "brand",
      "",
      `${avatar("brand")}${space === "code" || room().busy ? dot("notify") : ""}<strong>${esc(identity.name)}</strong>`,
      "brandbtn",
      "回到 " + identity.name,
    );
  const compact = ib("left", "panel-left", "展开或收起工作区"),
    tools = [
      ["newcode", "square-pen", "新建会话", "N"],
      ["agents", "blocks", "Agent Center", ""],
      ["findcode", "search", "查找会话", "K"],
    ];
  const actions = tools
    .map(([a, i, t, k]) =>
      btn(
        a,
        i,
        `<span>${t}</span>${k ? `<kbd>⌘ ${k}</kbd>` : ""}`,
        "tool " + a,
        t,
        18,
      ),
    )
    .join("");
  const foot = btn(
    "settings",
    "settings",
    "<span>设置</span>",
    "tool settings",
    "工作区设置",
    18,
  );
  const branch = hosts
    .map(
      ([name, icon, groups], h) =>
        `<section class="host"><div class="hostHead">${btn("fold:h" + h, "", `${dot()}<b>${name}</b>${ico(folds["h" + h] ? "chevron-right" : "chevron-down", 13)}`, "hostbtn")}${ib("newcode:" + h, "plus", "新建会话", "", 15)}</div>${
          folds["h" + h]
            ? ""
            : groups
                .map(
                  ([name, ids], g) =>
                    `<div class="project">${btn(`fold:p${h}${g}`, folds[`p${h}${g}`] ? "folder" : "folder-open", `<b>${name}</b>${ico(folds[`p${h}${g}`] ? "chevron-right" : "chevron-down", 14)}`, "folder")}<div class="leaves">${
                      folds[`p${h}${g}`]
                        ? ""
                        : ids
                            .filter((i) => !removed.has(i))
                            .map((i) =>
                              btn(
                                "code:" + i,
                                "",
                                `${i === 1 && !rooms[current]?.result ? '<i class="spin"></i>' : i === 6 ? dot("orange") : i === 7 ? dot("blue") : '<i class="leafdot"></i>'}<span>${esc(projects[i])}</span><time>${["24 分", "刚刚", "8 分", "昨天", "昨天", "周一", "昨天", "5 分", "周二"][i] || "刚刚"}</time>`,
                                "session " +
                                  (space === "code" && project === i
                                    ? "selected"
                                    : ""),
                                projects[i],
                              ),
                            )
                            .join("")
                    }</div></div>`,
                )
                .join("")
        }</section>`,
    )
    .join("");
  return `<aside id="left" class="${v.left ? "" : "mini"} ${rail ? "railed" : ""}"><div class="brandline">${logo}${compact}</div>${rail ? `<div class="railtool">${actions}<div class="spacer"></div>${foot}</div><div class="railtitle">${btn("brand", "", `<b>${esc(identity.name)}</b>`, "railbrand")}${compact}</div>` : `<div class="actions">${actions}</div>`}<div class="hostlist">${branch}</div><div class="bottomtools">${foot}${ib("theme", dark ? "sun" : "moon", "切换外观")}</div>${v.left ? '<div class="grip" data-side="left"></div>' : ""}</aside>`;
}
function floatHead() {
  const v = layout(),
    name = esc(identity.name),
    title = esc(room().title),
    show = !v.right || "BFGH".includes(D);
  const center = btn(
    "right",
    "",
    `${show ? avatar() : ""}<span>${name} ${ico("chevron-down", 12)}</span>`,
    "floatname " + (!show ? "nohead" : ""),
    "打开或收起 " + name + " 面板",
  );
  const top = btn(
    "threads",
    D === "A" ? "menu" : "messages-square",
    `<b>${title}</b>${D !== "A" ? ico("chevron-down", 13) : ""}`,
    "chatname",
    "查看对话",
  );
  const tools =
    ib("searchmsg", "search", "搜索消息") +
    ib("tree", "git-branch", "对话树") +
    ib("right", "panel-right", "对话侧栏");
  return `<div class="chathead">${top}${center}<div class="headtools">${tools}</div></div>`;
}
function activity(m) {
  return btn(
    "activity",
    "",
    `${m.done ? ico("circle-check", 16) : '<i class="spin"></i>'}<span>${esc(m.text)}</span>${ico("chevron-right", 14)}`,
    "activity",
    "展开活动记录",
  );
}
function bubbles() {
  const r = room(),
    msgs = r.msgs;
  let time = "09:41";
  return (
    (r.loaded || !chats[r.id] || r.id === "first"
      ? ""
      : btn("older", "history", "加载更早的消息", "older")) +
    msgs
      .map((m, i) => {
        const prev = msgs[i - 1],
          next = msgs[i + 1],
          same = (n) => n && !n.date && !n.job && !m.job && !!n.you === !!m.you,
          group = same(prev),
          end = !same(next);
        if (m.date && !m.unread) time = m.date.slice(-5);
        if (m.date)
          return `<div class="date ${m.unread ? "unread" : ""}"><span>${m.date}</span></div>`;
        if (m.job)
          return D === "J" && !m.done
            ? ""
            : `<div class="jobline">${activity(m)}</div>`;
        const body = m.photo
          ? btn(
              "photo:" + i,
              "",
              `<img src="${esc(m.photo)}" alt="${esc(m.text)}">`,
              "photo",
              m.text,
            )
          : m.file
            ? btn("file:" + i, "file-text", `<b>${esc(m.file)}</b>`, "file")
            : m.ask
              ? `<b>${esc(m.text)}</b><div class="choices">${m.choice ? ico("check") + esc(m.choice) : m.options.map((s, j) => btn(`answer:${i}:${j}`, "", s)).join("")}</div>`
              : kit.md(m.text);
        const data = m.quote ? `<blockquote>${esc(m.quote)}</blockquote>` : "";
        return `<div id="m${i}" class="line ${m.you ? "me" : ""} ${group ? "group" : ""} ${end ? "last" : ""}"><div data-msg="${i}" class="bubble ${m.wide ? "wide" : ""} ${m.photo ? "picture" : ""} ${m.ask ? "ask" : ""}">${data}${body}<time class="stamp">${m.time || time}${m.you ? ico("check-check", 13) : ""}</time></div><div class="hoverops">${ib("reply:" + i, "reply", "引用回复", "", 15)}${ib("msgmenu:" + i, "ellipsis", "消息操作", "", 16)}</div>${m.you && end ? '<small class="receipt">已送达</small>' : ""}</div>`;
      })
      .join("") +
    (r.busy
      ? `<div class="typing"><span><i></i><i></i><i></i></span>${r.status || "正在输入"}</div>`
      : "")
  );
}
function codeFlow() {
  const p = project,
    t = esc(projects[p]),
    task = tasks.find((a) => a[0] === p),
    returned = p === 1 && rooms[current]?.result,
    status = returned ? "已完成" : task?.[3] || "已完成";
  return `<div class="eng"><small>${ico("git-branch", 15)} main <span> / </span> ${hostFor(p)} <span> / </span> ${t}</small>${p < 9 ? `<div class="request">请帮我${t}，核对相关实现和测试结果。不要提交任何文件。</div><h4>${ico("component")} Cosmos Cell</h4><p>我会先对照当前分支和架构文档，再检查${p === 1 ? "安装器的升级逻辑，尤其是旧版本配置的保留情况。" : "涉及的模块和现有测试。"}</p><details open><summary>执行记录 · 3 项</summary><pre>✓  读取   docs/architecture.md\n✓  检查   git status --short\n${p === 1 ? (returned ? "✓" : "›") + "  运行   installer-smoke.ps1  -Upgrade" : "✓  运行   cargo test --locked"}</pre></details><p>${returned ? "安装与覆盖升级测试通过，原配置已保留。" : task?.[4] || "检查已完成，工作树没有新增变更。"}</p><small>${status === "正在运行" ? '<i class="spin"></i>' : ico("circle-check")} ${status}</small>` : ""}${room()
    .msgs.map(
      (m) => `<div class="${m.you ? "request" : ""}">${kit.md(m.text)}</div>`,
    )
    .join("")}${room().busy ? '<i class="spin"></i>' : ""}</div>`;
}
function compose() {
  const r = room(),
    code = space === "code",
    dock = !code && D === "J" && r.msgs.find((m) => m.job && !m.done);
  return `<div class="dock">${r.queued?.length ? btn("recall", "undo-2", `待发送 ${r.queued.length} · 撤回`, "queue") : ""}${dock ? activity(dock) : ""}<div class="compose ${code ? "engineering" : ""}">${r.quote || r.attachments.length ? `<div class="pending">${esc(r.quote || "")} ${r.attachments.map((f) => esc(f.name)).join(" · ")}${ib("clear", "x", "清除引用和附件")}</div>` : ""}${code ? `<div class="route">${ico("component")} Cosmos Cell · ${esc(model)} · ${effort}</div>` : ""}<div class="write">${ib("more", "plus", "添加附件或调整发送方式", "add", 21)}<textarea rows="1" id="draft" placeholder="${code ? "描述代码变更，或输入 ! 运行命令…" : "发消息给 " + esc(identity.name) + "…"}">${esc(r.draft)}</textarea>${r.busy ? btn("timing", "", r.mode === "steer" ? "插话" : "稍后发", "timing", "切换插话 / 稍后发") : ""}${ib("send", r.busy && !r.draft ? "square" : "CG".includes(D) ? "send" : "arrow-up", r.busy ? "停止或发送" : "发送消息", "send", 19)}</div></div></div>`;
}
function center() {
  const code = space === "code";
  return `<main class="${code ? "coding" : ""}">${code ? `<div class="codehead">${ico("folder-open")} ${projectName(project)} ${ico("chevron-right", 13)}<b>${esc(projects[project])}</b><div class="spacer"></div>${ib("right", "panel-right", "工程面板")}</div>` : floatHead()}<div id="scroll"><article>${code ? codeFlow() : bubbles()}</article></div>${ib("tail", "arrow-down", "回到最新消息", "tail")}${compose()}</main>`;
}
const tabs = [
  ["message-circle", "对话"],
  ["activity", "活动"],
  ["brain", "记忆"],
  ["sliders-horizontal", "设置"],
];
function profile() {
  return `<section class="profile"><div class="portrait">${btn("right", "", avatar("large"), "", "收起面板")}${ib("identity", "pencil", "编辑名字与形象", "edit", 14)}</div><div class="bio"><h2>${btn("right", "", esc(identity.name), "", "收起面板")}</h2>${btn("pose", "", `${dot()} ${stateLabel()}`, "online", "预览状态")}</div></section>`;
}
function threads() {
  const active = room().id;
  const entry = (id, i) => {
    const r = rooms[active === "first" && id === "main" ? "first" : id];
    if (!r) return "";
    const main = id === "main",
      current = active === id || (main && active === "first"),
      preview = r.msgs.filter((m) => m.text).at(-1)?.text || "还没有消息";
    return `<div class="thread ${current ? "selected" : ""}">${btn("chat:" + r.id, "", `<span class="tticon">${ico(main ? "message-circle-more" : "message-square", 18)}</span><div class="trtext"><b>${esc(r.title)}${main ? ico("pin", 13) : ""}</b><p>${esc(preview)}</p></div><time>${r.time || ["09:41", "09:36", "09:20", "21:36", "17:24", "周二", "周一", "周日", "周六"][i] || ""}</time>`, "openchat")}${ib("chatmenu:" + id, "ellipsis", "对话操作", "threadmenu")}</div>`;
  };
  let ids = [
    ...added,
    "work",
    "rich",
    "cover",
    "past",
    "compress",
    "route",
    "life",
    "ask",
  ].filter((k) => rooms[k]);
  if (active === "first") ids = [];
  return `<div class="threadtools"><label>${ico("search", 16)}${field("filter", "搜索对话")}</label>${ib("new", "square-pen", "新建对话", "create", 18)}</div><div class="threadlist">${entry("main", 0)}${ids.map((id, i) => (["work", "cover", "compress"].includes(id) ? `<h5>${{ work: "今天", cover: "昨天", compress: "更早" }[id]}</h5>` : "") + entry(id, ["", "work", "rich", "cover", "past", "compress", "route", "life", "ask"].indexOf(id))).join("")}</div>`;
}
function activities() {
  if (current === "first") return `<p class="hint">还没有进行中的工作。</p>`;
  return `<h5>今天 · 来自项目的进展</h5>${tasks.map(([id, t, h, s, desc], i) => `<div class="task"><div class="step">${i === 0 && !room().result ? '<i class="spin"></i>' : ico(i === 3 ? "circle-help" : "circle-check", 17)}</div><div><b>${t}</b><p>${i === 0 && room().result ? "已完成" : s} · ${h} / cosmos</p><small>${i === 0 && room().result ? "覆盖升级通过，原配置保留。" : desc}</small>${btn("code:" + id, "", "查看执行过程 " + ico("arrow-up-right", 14))}</div></div>`).join("")}`;
}
function memoryView() {
  if (current === "first") return `<p class="hint">还没有保存的记忆。</p>`;
  return `<p class="hint">这些是跨对话保留的记忆，不是聊天记录。</p>${memories.map(([t, v, path], i) => `<div class="memo"><div class="row"><b>${esc(t)}</b><div class="spacer"></div>${ib("memo:" + i, "pencil", "编辑记忆", "", 15)}${ib("forget:" + i, "trash-2", "删除记忆", "", 15)}</div><p>${esc(v)}</p><small>${path}</small></div>`).join("") || "<p>还没有保存的记忆</p>"}`;
}
function select(id, choices, val) {
  return `<select id="${id}">${choices.map((k) => `<option ${val === k ? "selected" : ""}>${k}</option>`).join("")}</select>`;
}
function preferences() {
  return `<h5>身份</h5>${btn("identity", "user-round", '名字与形象 <span class="spacer"></span>' + esc(identity.name) + ico("chevron-right", 14), "pref")}<h5>模型与回复</h5><label class="pref">模型${select("model", ["DeepSeek", "GPT-5", "Claude"], model)}</label><label class="pref">推理强度${select("effort", ["自动", "低", "中", "高"], effort)}</label><label class="pref">回复偏好${select("style", ["自然", "简洁", "详细"], stylePref)}</label><h5>外观</h5>${btn("motion", "", `减少动态效果<i class="switch ${motionOff ? "enabled" : ""}"></i>`, "pref")}${btn("pose", "", `预览头像状态 ${ico("chevron-right")}`, "pref")}`;
}
function inspector() {
  return `<div class="inspect"><h3>项目工具</h3><div class="tabs">${["Git", "资源管理器"].map((k, i) => btn("git:" + i, i ? "files" : "git-branch", k, gitTab === i ? "chosen" : "")).join("")}</div>${gitTab ? `<h5>${projectName(project)}</h5>${["src", "docs", "tests", "assets", "Cargo.toml", "README.md"].map((s, i) => `<details><summary>${ico(i > 3 ? "file-text" : "folder")} ${s}</summary><p>${["desktop/ · engine/ · context.rs", "architecture.md · runtime.md", "host.rs · remote_host.rs", "themes/ · cosmos.svg", 'version = "0.8.1"', "# Cosmos · Agent Workspace"][i]}</p></details>`).join("")}` : `<div class="pref">${ico("git-branch")} main <small>origin/main</small></div><h5>变更</h5><p class="hint">工作树干净</p><h5>最近提交</h5>${["Host 兼容性检查", "优化委派状态同步", "增加跨平台验证"].map((s) => `<p class="commit">${ico("git-commit-horizontal")} ${s}</p>`).join("")}`}</div>`;
}
function rightPanel() {
  if (!layout().right) return "";
  const nav = `<div class="tabs">${tabs.map(([ic, t], i) => btn("tab:" + i, ic, `<span>${t}</span>`, tab === i ? "chosen" : "", t, 16)).join("")}</div>`,
    body = `<section class="tabbody">${[threads, activities, memoryView, preferences][tab]()}</section>`;
  return `<aside id="right"><div class="grip" data-side="right"></div>${ib("right", "x", "关闭面板", "close", 19)}${space === "code" ? inspector() : D === "H" ? `<h3>Cosmos</h3>${nav}${profile()}${body}` : D === "J" ? `${profile()}${body}${nav}` : `${profile()}${nav}${body}`}</aside>`;
}
