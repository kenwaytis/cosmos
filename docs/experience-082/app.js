const query = new URLSearchParams(location.search);
if (document.body.dataset.study && !query.has("design")) {
  query.set("design", document.body.dataset.study);
  query.set("solo", "1");
}
const read = (k, d) => {
    try {
      return JSON.parse(localStorage.getItem("cosmos-lab-" + k)) ?? d;
    } catch {
      return d;
    }
  },
  save = (k, v) => {
    try {
      localStorage.setItem("cosmos-lab-" + k, JSON.stringify(v));
    } catch {}
  };
let D = letters.includes(query.get("design")) ? query.get("design") : "A",
  solo = query.has("solo"),
  hidden = solo,
  dark = query.has("dark"),
  scene = Object.hasOwn(scenes, query.get("scene"))
    ? query.get("scene")
    : "main",
  space = scene === "code" ? "code" : "pa",
  current = space === "code" ? "main" : scene,
  project = 1,
  tab = 0,
  gitTab = 0,
  model = "DeepSeek",
  effort = "自动",
  stylePref = "自然",
  motionOff = read("motion", false),
  manual = "",
  identity = read("identity", { seed: "csm-0219", name: "Cosmos", skin: 0 }),
  gazelog = [],
  serial = 0;
const folds = {},
  removed = new Set(),
  added = [],
  codes = {},
  views = {};
const hostFor = (p) =>
    hosts.find((h) => h[2].some((g) => g[1].includes(p)))?.[0] || "本机",
  projectName = (p) =>
    hosts.flatMap((h) => h[2]).find((g) => g[1].includes(p))?.[0] || "cosmos";
function room() {
  return space === "pa"
    ? rooms[current]
    : (codes[project] ??= {
        id: "code" + project,
        msgs: [],
        draft: "",
        attachments: [],
        mode: "steer",
      });
}
function layout() {
  return (views[D + space] ??= {
    left: space === "code" || D !== "I",
    right: space === "code" || "CEGHJ".includes(D),
  });
}
const stateMap = {
  idle: ["在线", "idle"],
  hover: ["注视", "idle"],
  thinking: ["正在思考", "thinking"],
  working: ["正在工作", "thinking"],
  waiting: ["等你确认", "idle"],
  completed: ["已完成", "happy"],
  error: ["遇到问题", "unsure"],
  away: ["已断开", "sleepy"],
};
const status = () =>
    manual ||
    (room().busy
      ? "thinking"
      : room().msgs.some((m) => m.ask && !m.choice)
        ? "waiting"
        : room().done
          ? "completed"
          : "idle"),
  pose = () => stateMap[status()][1],
  stateLabel = () => stateMap[status()][0];
const reduced = () =>
  motionOff || matchMedia("(prefers-reduced-motion:reduce)").matches;
function address(single) {
  const q = new URLSearchParams({
    design: D,
    scene: space === "code" ? "code" : scene,
  });
  if (dark) q.set("dark", 1);
  if (single) q.set("solo", 1);
  return "?" + q;
}
let mounted,
  toastTimer,
  apply,
  wasHidden = false;
function flash(t) {
  $("#toast").textContent = t;
  $("#toast").classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $("#toast").classList.remove("show"), 1800);
}
function close() {
  $("#layer").replaceChildren();
  apply = null;
}
function menu(node, html) {
  close();
  $("#layer").innerHTML = `<div class="popup">${html}</div>`;
  const el = $(".popup"),
    r = node.getBoundingClientRect ? node.getBoundingClientRect() : node;
  el.style.left =
    Math.max(8, Math.min(r.left, innerWidth - el.offsetWidth - 10)) + "px";
  el.style.top =
    Math.max(
      5,
      r.bottom + el.offsetHeight + 12 < innerHeight
        ? r.bottom + 5
        : r.top - el.offsetHeight - 5,
    ) + "px";
}
function modal(t, html, action, submit = "保存", cls = "") {
  close();
  apply = action;
  $("#layer").innerHTML =
    `<div class="veil"><div class="dialog ${cls}" role="dialog" aria-modal="true"><div class="dialoghead"><h3>${esc(t)}</h3>${ib("close", "x", "关闭")}</div>${html}${action ? `<div class="row end">${btn("close", "", "取消")}${btn("submit", "", submit, "primary")}</div>` : ""}</div></div>`;
  $(".dialog input:not([type=radio]), .dialog textarea")?.focus();
}
const askText = (title, value, cb) =>
  modal(title, field("value", "请输入", value), () => {
    const s = $("#value").value.trim();
    if (!s) return flash("请填写内容");
    cb(s);
    render();
  });
const confirmAction = (title, text, fn) =>
  modal(
    title,
    `<p>${esc(text)}</p>`,
    () => {
      fn();
      render();
    },
    "确认",
  );
function syncDraft() {
  const e = $("#draft");
  if (!e) return;
  e.style.setProperty("--auto-height", "1px");
  e.style.height = "1px";
  e.style.height = Math.min(152, e.scrollHeight) + "px";
  e.style.setProperty(
    "--auto-height",
    Math.min(152, Math.max(42, e.scrollHeight + 2)) + "px",
  );
  e.style.overflowY = e.scrollHeight > 152 ? "auto" : "hidden";
  const ar = $("article");
  if (ar) ar.style.paddingBottom = $(".dock").offsetHeight + 8 + "px";
}
function remember() {
  const el = $("#scroll");
  if (mounted && el) {
    mounted.scroll =
      el.scrollHeight - el.scrollTop - el.clientHeight < 22
        ? null
        : el.scrollTop;
    mounted.draft = $("#draft").value;
  }
}
function tails() {
  const el = $("#scroll");
  $(".tail").classList.toggle(
    "up",
    el.scrollHeight - el.scrollTop - el.clientHeight > 120,
  );
}
function disconnect() {
  gazelog.forEach((g) => g.stop());
  gazelog = [];
}
function gaze() {
  disconnect();
  if (!reduced() && !document.hidden)
    $$(".face.small svg,.face.large svg").forEach((s) => {
      if (!s.getClientRects().length) return;
      const g = kit.gaze(s, {
        travel: 3,
        lookAt: status() === "waiting" ? "rest" : "pointer",
      });
      gazelog.push(g);
    });
}
function render({ bottom = false, keep = false, focus = false } = {}) {
  const list = $(".hostlist")?.scrollTop || 0,
    side = $(".tabbody")?.scrollTop || 0;
  const keepFocus = document.activeElement?.id === "draft",
    selectAt = $("#draft")?.selectionStart;
  if (!keep) close();
  remember();
  disconnect();
  mounted = room();
  const v = layout();
  document.body.className = `d${D} ${dark ? "dark" : ""} ${space} ${hidden ? "hiddenbar" : ""} ${v.right ? "hasright" : ""} ${reduced() ? "reduced" : ""} state-${status()}`;
  document.title = `${D} · ${designs[D][0]} — Cosmos 0.8.2`;
  try {
    history.replaceState(null, "", address(solo));
  } catch {}
  $("#studio").innerHTML = toolbar();
  $("#app").style.cssText =
    `${v.lw ? "--lw:" + v.lw + "px;" : ""}${v.rw ? "--rw:" + v.rw + "px;" : ""}`;
  $("#app").innerHTML = sidebar() + center() + rightPanel();
  $(".hostlist").scrollTop = list;
  if ($(".tabbody")) $(".tabbody").scrollTop = side;
  syncDraft();
  const el = $("#scroll");
  el.scrollTop = bottom ? el.scrollHeight : (mounted.scroll ?? el.scrollHeight);
  el.onscroll = tails;
  tails();
  syncDraft();
  gaze();
  if (focus || keepFocus) {
    const draft = $("#draft");
    draft.focus({ preventScroll: true });
    const n = focus ? draft.value.length : selectAt;
    draft.setSelectionRange(n, n);
  }
  if ($("#filter")) $("#filter").oninput = filterThreads;
}
function filterThreads(e) {
  const s = e.target.value.trim().toLowerCase();
  $$(".thread").forEach((t) => {
    const id = t.firstChild.dataset.do.split(":")[1];
    t.hidden =
      !!s &&
      ![rooms[id].title, ...rooms[id].msgs.map((m) => m.text || "")]
        .join(" ")
        .toLowerCase()
        .includes(s);
  });
  $$(".threadlist h5").forEach((h) => (h.hidden = !!s));
}
function switchChat(id) {
  if (!rooms[id]) return;
  current = id;
  scene = scenes[id] ? id : "main";
  space = "pa";
  manual = "";
  if (innerWidth < 960) layout().right = false;
  render();
}
function switchScene(id) {
  if (id === "code") return goCode(1);
  if (!rooms[id] || id === "first" || id === "work" || id === "ask")
    rooms[id] = {
      id,
      title: titles[id],
      msgs: structuredClone(chats[id]),
      busy: id === "work",
      draft: "",
      mode: "steer",
      attachments: [],
      history: [],
    };
  if (id === "first") tab = 0;
  switchChat(id);
}
function goCode(id) {
  space = "code";
  project = +id;
  render();
}
function newChat(name = "新对话", msgs = []) {
  const id = "c" + ++serial;
  added.unshift(id);
  rooms[id] = {
    id,
    title: name,
    msgs,
    history: [],
    draft: "",
    mode: "steer",
    attachments: [],
    time: "刚刚",
  };
  tab = 0;
  switchChat(id);
  $("#draft").focus();
}
function update(r, opts) {
  if (r === room()) render(opts);
}
function attach(files) {
  const r = room();
  for (const file of files)
    r.attachments.push({
      name: file.name,
      url: URL.createObjectURL(file),
      pic: file.type.startsWith("image/"),
    });
  render({ focus: true });
}
function streamAnswer(r, text, turn) {
  // Replay one provider text stream into one mutable tail, independent of paragraphs.
  const tail = bot("");
  r.msgs.push(tail);
  const chunks = Array.from(text);
  let length = 0;
  function frame() {
    if (r.turn !== turn || r.msgs.at(-1) !== tail) {
      tail.text = text;
      return;
    }
    length += 3;
    tail.text = chunks.slice(0, length).join("");
    if (r === room()) {
      const el = $("#scroll"),
        p = $("#m" + (r.msgs.length - 1) + " .bubble p");
      const follow = el.scrollHeight - el.scrollTop - el.clientHeight < 20;
      if (p) p.textContent = tail.text;
      if (follow) el.scrollTop = el.scrollHeight;
    }
    if (length < chunks.length) requestAnimationFrame(frame);
  }
  frame();
}
function simulate(r, text) {
  const code = r.id.startsWith("code"),
    work = /项目|测试|验证|构建|发布|安装|开发|架构/.test(text),
    turn = (r.turn = (r.turn || 0) + 1);
  r.busy = true;
  r.done = false;
  r.status = work ? "正在联系项目 Agent" : "正在输入";
  manual = "";
  const replies = code
    ? ["收到。我会先核对当前分支和工作区，再对照测试结果。"]
    : work
      ? [
          "好，我让项目里的 Agent 核对一下。",
          "我会把结果带回这里，你可以接着聊。",
        ]
      : /offer|面试/i.test(text)
        ? ["哇，这么快？", "是你之前最想去的那家吗？"]
        : /你好|嗨|hi/i.test(text)
          ? ["嗨，我在。", "刚才还在想那张星空的封面。"]
          : /图|照片|封面/.test(text)
            ? [
                "我也喜欢窗户透出来的那一点暖光。",
                "要不要看看把小屋挪到画面右边的版本？",
              ]
            : ["嗯，我在听。", "你刚才说的这点，和我们之前聊到的方向很像。"];
  // One mock completion batch: no per-message typing delays.
  setTimeout(() => {
    if (r.turn !== turn) return;
    r.busy = false;
    r.status = "";
    r.done = true;
    if (!work && !code && stylePref !== "简洁") {
      r.msgs.push(bot(replies[0]));
      streamAnswer(r, replies[1], turn);
    } else
      r.msgs.push(...replies.slice(0, stylePref === "简洁" ? 1 : 2).map(bot));
    if (work && !code) r.msgs.push({ ...job });
    if (r.queued?.length) {
      let s = r.queued.splice(0);
      r.msgs.push(...s);
      simulate(r, s.at(-1).text);
    }
    update(r, { keep: true });
    setTimeout(() => {
      if (r.turn === turn) {
        r.done = false;
        update(r, { keep: true });
      }
    }, 1450);
  }, 1400);
}
function send() {
  const r = room(),
    text = $("#draft").value.trim();
  if (!text && !r.attachments.length) {
    if (r.busy) {
      r.turn = (r.turn || 0) + 1;
      r.busy = false;
      r.status = "";
      render();
      flash("已停止");
    } else $("#draft").focus();
    return;
  }
  const rows = r.attachments.map((f) => ({
    you: true,
    photo: f.pic ? f.url : null,
    file: f.pic ? null : f.name,
    url: f.url,
    text: f.name,
  }));
  if (text)
    rows.push({
      ...me(text),
      quote: r.quote,
      time: new Date().toTimeString().slice(0, 5),
    });
  r.quote = "";
  r.attachments = [];
  r.draft = "";
  $("#draft").value = "";
  if (r.busy && r.mode === "follow") {
    (r.queued ??= []).push(...rows);
    flash("已排到当前回复之后");
  } else {
    r.msgs.push(...rows);
    if (r.title === "新对话") r.title = (text || rows[0].text).slice(0, 18);
    simulate(r, text);
  }
  render({ bottom: true, focus: true });
}
function navList() {
  return hosts
    .map(
      ([h, , groups]) =>
        `<h5>${h}</h5>${groups
          .map(([n, ids]) =>
            ids
              .filter((id) => !removed.has(id))
              .map((id) =>
                btn(
                  "code:" + id,
                  "message-square",
                  esc(projects[id]) + `<small>${n}</small>`,
                  "result",
                ),
              )
              .join(""),
          )
          .join("")}`,
    )
    .join("");
}
function searchable(title, items) {
  modal(title, field("search", "输入关键词") + items);
  $("#search").oninput = (e) =>
    $$(".result").forEach(
      (t) =>
        (t.hidden = !t.innerText
          .toLowerCase()
          .includes(e.target.value.toLowerCase())),
    );
}
function commands(a, b, c, node) {
  const r = room(),
    m = r.msgs[+b],
    v = layout();
  switch (a) {
    case "design":
      D = b;
      return render();
    case "grid":
      return modal(
        "Cosmos · 十套设计",
        `<div class="gallery">${letters.map((k) => btn("design:" + k, "", `<img src="previews/${k}${dark ? "-dark" : ""}.webp" alt="${designs[k][0]}"><div><b>${k}　${designs[k][0]}</b><small>${designs[k][1]}</small></div><p>${designs[k][2]}</p>`, k === D ? "current" : "")).join("")}</div>`,
        null,
        "",
        "big",
      );
    case "scene":
      return menu(
        node,
        Object.entries(scenes)
          .map(([k, t]) => btn("view:" + k, k === scene ? "check" : "", t))
          .join(""),
      );
    case "view":
      return switchScene(b);
    case "full":
      if (document.fullscreenElement) document.exitFullscreen();
      else {
        wasHidden = hidden;
        if (document.documentElement.requestFullscreen)
          document.documentElement
            .requestFullscreen()
            .catch(() => flash("请使用浏览器全屏键"));
        else flash("请使用浏览器全屏键");
      }
      return;
    case "hide":
      hidden = !hidden;
      if (hidden) flash("按 Esc 恢复方案栏");
      break;
    case "theme":
      dark = !dark;
      break;
    case "left":
    case "right":
      v[a] = !v[a];
      break;
    case "tail":
      close();
      $("#scroll").scrollTop = $("#scroll").scrollHeight;
      return;
    case "brand":
      space = "pa";
      break;
    case "fold":
      folds[b] = !folds[b];
      break;
    case "code":
      return goCode(b);
    case "git":
      gitTab = +b;
      break;
    case "threads":
    case "activity":
      v.right = true;
      tab = a === "threads" ? 0 : 1;
      break;
    case "tab":
      tab = +b;
      break;
    case "new":
      return newChat();
    case "chat":
      return switchChat(b);
    case "chatmenu":
      return menu(
        node,
        btn("tree:" + b, "git-branch", "对话树") +
          (b === "main"
            ? ""
            : btn("rename:" + b, "pencil", "重命名") +
              btn("delete:" + b, "trash-2", "删除对话")),
      );
    case "rename":
      return askText("重命名对话", rooms[b].title, (s) => (rooms[b].title = s));
    case "delete":
      return confirmAction("删除对话？", rooms[b].title, () => {
        delete rooms[b];
        if (current === b) {
          current = "main";
          scene = "main";
        }
      });
    case "newcode":
      return modal(
        "新建会话",
        hosts
          .map(
            ([h, , gs], i) =>
              `<h5>${h}</h5>` +
              gs
                .map(([n], j) =>
                  btn(`createcode:${i}:${j}`, "folder", n, "result"),
                )
                .join(""),
          )
          .join(""),
      );
    case "createcode":
      hosts[+b][2][+c][1].unshift(projects.length);
      projects.push("新会话");
      goCode(projects.length - 1);
      return $("#draft").focus();
    case "codemenu":
      return menu(
        node,
        btn("code:" + b, "square-terminal", "打开会话") +
          btn("editcode:" + b, "pencil", "重命名") +
          btn("arch:" + b, "archive", "归档"),
      );
    case "editcode":
      return askText("重命名会话", projects[b], (s) => (projects[b] = s));
    case "arch":
      return confirmAction("归档会话？", projects[b], () => {
        removed.add(+b);
        if (project === +b) space = "pa";
      });
    case "findcode":
      return searchable("查找会话", navList());
    case "agents":
      return modal(
        "Agent Center",
        hosts
          .map(
            ([h, i]) =>
              `<h5>${h}</h5><div class="pref">${ico(i)} Cosmos Cell <span class="spacer"></span>${dot()} 在线</div>`,
          )
          .join("") + btn("newcode", "plus", "新建会话", "result"),
      );
    case "settings":
      return modal(
        "工作区设置",
        btn(
          "theme",
          dark ? "sun" : "moon",
          dark ? "使用浅色模式" : "使用深色模式",
          "result",
        ) +
          btn(
            "motion",
            "activity",
            motionOff ? "恢复动态效果" : "减少动态效果",
            "result",
          ) +
          btn("agents", "blocks", "Agent Center", "result") +
          btn("grid", "layout-grid", "浏览设计方案", "result"),
      );
    case "motion":
      motionOff = !motionOff;
      save("motion", motionOff);
      break;
    case "identity":
      return modal(
        "名字与形象",
        field("value", "Cosmos", identity.name) +
          `<div class="skins">${skins.map((_, i) => `<label><input type="radio" name="skin" value="${i}" ${i === identity.skin ? "checked" : ""}>${avatar("sample", i)}</label>`).join("")}</div>`,
        () => {
          identity.name = $("#value").value.trim().slice(0, 20) || "Cosmos";
          identity.skin = +$("[name=skin]:checked").value;
          save("identity", identity);
          render();
        },
      );
    case "pose":
      return menu(
        node,
        btn("setpose:", "refresh-cw", "跟随对话") +
          Object.entries(stateMap)
            .map(([k, [s]], i) =>
              btn(
                "setpose:" + k,
                [
                  "sun",
                  "scan-eye",
                  "brain",
                  "activity",
                  "clock",
                  "check",
                  "triangle-alert",
                  "wifi-off",
                ][i],
                s,
              ),
            )
            .join(""),
      );
    case "setpose":
      manual = b;
      break;
    case "memo":
      return modal(
        memories[b][0],
        `<textarea id="value" rows="5">${esc(memories[b][1])}</textarea>`,
        () => {
          if (!$("#value").value.trim()) return flash("请填写内容");
          memories[b][1] = $("#value").value;
          render();
        },
      );
    case "forget":
      return confirmAction("删除记忆？", memories[b][0], () =>
        memories.splice(+b, 1),
      );
    case "tree":
    case "searchmsg": {
      const target = b ? rooms[b] : r;
      return searchable(
        a === "tree" ? "对话树 · " + target.title : "搜索消息",
        (!target.loaded && target === r && chats[r.id] && r.id !== "first"
          ? btn("older", "history", "加载更早的消息", "result")
          : "") +
          target.msgs
            .map((m, i) =>
              m.date
                ? ""
                : btn(
                    "jump:" + target.id + ":" + i,
                    m.you ? "circle-user-round" : "message-circle",
                    esc(m.text?.slice(0, 95)),
                    "result",
                  ),
            )
            .join("") +
          (a === "tree"
            ? target.history
                .map((path, i) =>
                  btn(
                    "restore:" + target.id + ":" + i,
                    "git-branch",
                    "分支 " +
                      (i + 1) +
                      " · " +
                      esc(path.at(-1)?.text.slice(0, 30)),
                    "result",
                  ),
                )
                .join("")
            : ""),
      );
    }
    case "restore": {
      const t = rooms[b],
        old = t.msgs;
      t.msgs = t.history[+c];
      t.history[+c] = old;
      return switchChat(b);
    }
    case "jump":
      switchChat(b);
      $("#m" + c)?.scrollIntoView({ block: "center" });
      $("#m" + c)?.classList.add("highlight");
      return;
    case "older": {
      const scroll = $("#scroll"),
        height = scroll.scrollHeight,
        at = scroll.scrollTop;
      r.loaded = true;
      r.msgs.unshift(
        marker("12 月 10 日  15:22"),
        me("这次重构，不要把工程工具都塞进聊天窗口。"),
        bot("明白。你要看执行细节时，再从活动里跳回项目。"),
      );
      render();
      $("#scroll").scrollTop = at + $("#scroll").scrollHeight - height;
      return;
    }
    case "msgmenu":
      return menu(
        node,
        btn("copy:" + b, "copy", "复制") +
          btn("reply:" + b, "reply", "引用回复") +
          btn("branch:" + b, "git-branch", "从这里分叉") +
          (m.you
            ? btn("edit:" + b, "pencil", "编辑")
            : btn("retry:" + b, "refresh-cw", "重新生成")),
      );
    case "copy":
      close();
      navigator.clipboard
        ?.writeText(m.text)
        .then(() => flash("已复制"))
        .catch(() => flash("浏览器未允许复制"));
      return;
    case "reply":
      r.quote = m.text.slice(0, 120);
      return render({ focus: true });
    case "branch":
      r.history.push(r.msgs);
      r.msgs = r.msgs.slice(0, +b + 1);
      r.turn = (r.turn || 0) + 1;
      r.busy = false;
      render({ focus: true, bottom: true });
      return flash("已分叉，原路径保留在对话树中");
    case "edit":
    case "retry":
      r.history.push(r.msgs);
      r.msgs = r.msgs.slice(0, +b);
      r.turn = (r.turn || 0) + 1;
      r.busy = false;
      if (a === "edit") $("#draft").value = m.text;
      else simulate(r, r.msgs.filter((x) => x.you).at(-1)?.text || "");
      return render({ focus: true, bottom: true });
    case "answer":
      m.choice = m.options[+c];
      r.msgs.push(
        me(m.choice),
        bot(+c ? "好，先交给内测组，不会公开发布。" : "好，包先留在测试机上。"),
      );
      return render({ bottom: true });
    case "photo":
      return modal(
        m.text,
        `<img src="${esc(m.photo)}" alt="${esc(m.text)}">`,
        null,
        "",
        "lightbox",
      );
    case "file": {
      const link = document.createElement("a");
      link.href = m.url || URL.createObjectURL(new Blob([m.text]));
      link.download = m.file;
      link.click();
      return;
    }
    case "clear":
      r.quote = "";
      r.attachments = [];
      break;
    case "recall": {
      const rows = r.queued.splice(0);
      $("#draft").value =
        rows
          .filter((x) => !x.photo && !x.file)
          .map((x) => x.text)
          .join("\n") + $("#draft").value;
      r.attachments.push(
        ...rows
          .filter((x) => x.photo || x.file)
          .map((x) => ({ name: x.text, url: x.url, pic: !!x.photo })),
      );
      r.quote = rows.at(-1)?.quote;
      return render({ focus: true });
    }
    case "receive": {
      r.result = true;
      r.busy = false;
      r.turn = (r.turn || 0) + 1;
      manual = "completed";
      r.msgs.forEach((x) => {
        if (x.job === 1) {
          x.done = true;
          x.text = "Windows 安装包验证通过";
        }
      });
      r.msgs.push(
        bot(
          "Windows 那边刚回了结果。干净安装、覆盖升级都通过了，原来的配置也还在。",
        ),
        bot(
          "不过升级通过不等于所有旧会话都能恢复。还有个边界：主对话引用丢了的时候，不能默认创建新会话。",
        ),
      );
      if (r.queued?.length) {
        const next = r.queued.splice(0);
        r.msgs.push(...next);
        simulate(r, next.at(-1).text);
      }
      return render({ bottom: true });
    }
    case "send":
      return send();
    case "timing":
      r.mode = r.mode === "steer" ? "follow" : "steer";
      break;
    case "more":
      return menu(
        node,
        btn("attach", "paperclip", "上传图片或文件") +
          btn(
            "timing",
            "clock",
            r.mode === "steer" ? "运行时：插话" : "运行时：稍后发",
          ) +
          btn(
            space === "pa" ? "personalsettings" : "settings",
            "sliders-horizontal",
            "设置",
          ),
      );
    case "personalsettings":
      v.right = true;
      tab = 3;
      break;
    case "attach":
      close();
      return $("#files").click();
    case "submit":
      return apply?.();
    case "close":
      return close();
    default:
      return;
  }
  render();
  if ($(".tabbody") && ["activity", "threads", "tab"].includes(a))
    $(".tabbody").scrollTop = 0;
}
function dispatch(cmd, n) {
  const [a, b, c] = cmd.split(":");
  commands(a, b, c, n);
}
document.addEventListener("click", (e) => {
  const n = e.target.closest("[data-do]");
  if (!e.target.closest("#layer") && $(".popup")) close();
  if (e.target.matches(".veil")) return close();
  if (n) return dispatch(n.dataset.do, n);
  const link = e.target.closest(".bubble a");
  if (link) {
    e.preventDefault();
    if (/^https?:/i.test(link.getAttribute("href")))
      window.open(link.href, "_blank", "noopener,noreferrer");
  }
});
document.addEventListener("contextmenu", (e) => {
  const t = e.target.closest("[data-msg],.session,.thread");
  if (!t) return;
  e.preventDefault();
  const action = t.dataset.msg
    ? "msgmenu:" + t.dataset.msg
    : t.matches(".session")
      ? "codemenu:" + t.dataset.do.split(":")[1]
      : "chatmenu:" + t.firstChild.dataset.do.split(":")[1];
  dispatch(action, { left: e.clientX, top: e.clientY, bottom: e.clientY });
});
document.addEventListener("keydown", (e) => {
  if (e.isComposing) return;
  const k = e.key.toLowerCase();
  if (k === "escape") {
    if ($("#layer").children.length) return close();
    if (!document.fullscreenElement) dispatch("hide");
    return;
  }
  if (k === "enter" && apply && !e.shiftKey && e.target.tagName !== "TEXTAREA")
    return apply();
  if ($(".dialog")) return;
  if ((e.ctrlKey || e.metaKey) && ["k", "n"].includes(k)) {
    e.preventDefault();
    dispatch(k === "k" ? "findcode" : "newcode");
    return;
  }
  if (e.target.matches("textarea,input,select")) {
    if (e.target.id === "draft" && k === "enter" && !e.shiftKey) {
      e.preventDefault();
      if (!e.repeat) send();
    }
    return;
  }
  if (e.ctrlKey || e.altKey || e.metaKey) return;
  const idx = letters.indexOf(D),
    cmd =
      {
        "[": "left",
        "]": "right",
        t: "theme",
        g: "grid",
        f: "full",
        s: "scene",
        arrowleft: "design:" + letters[(idx + 9) % 10],
        arrowright: "design:" + letters[(idx + 1) % 10],
      }[k] || (/^\d$/.test(k) ? "design:" + letters[(+k + 9) % 10] : null);
  if (cmd) {
    e.preventDefault();
    dispatch(cmd, $(".scene"));
  }
});
document.addEventListener("input", (e) => {
  if (e.target.id === "draft") {
    syncDraft();
    room().draft = e.target.value;
    if (room().busy)
      $(".send").innerHTML = ico(e.target.value ? "arrow-up" : "square");
  }
});
document.addEventListener("change", (e) => {
  if (e.target.id === "files") {
    attach(e.target.files);
    e.target.value = "";
  }
  if (e.target.id === "effort") effort = e.target.value;
  if (e.target.id === "model") model = e.target.value;
  if (e.target.id === "style") stylePref = e.target.value;
});
document.addEventListener("paste", (e) => {
  if (e.target.id === "draft" && e.clipboardData.files.length) {
    e.preventDefault();
    attach(e.clipboardData.files);
  }
});
document.addEventListener("pointerdown", (e) => {
  const side = e.target.dataset.side;
  if (!side) return;
  const v = layout(),
    base = $("#" + side).offsetWidth;
  document.body.style.userSelect = "none";
  document.onpointermove = (ev) => {
    const n = Math.max(
      side === "left" ? 225 : 290,
      Math.min(
        innerWidth * 0.36,
        480,
        base + (ev.clientX - e.clientX) * (side === "left" ? 1 : -1),
      ),
    );
    v[side[0] + "w"] = n;
    $("#app").style.setProperty("--" + side[0] + "w", n + "px");
  };
  document.onpointerup = () => {
    document.onpointermove = document.onpointerup = null;
    document.body.style.userSelect = "";
  };
});
document.addEventListener("fullscreenchange", () => {
  hidden = document.fullscreenElement ? true : wasHidden;
  render();
});
document.addEventListener("visibilitychange", gaze);
window.addEventListener("resize", () => {
  close();
  syncDraft();
  tails();
});
if (innerWidth < 760) layout().left = false;
if (innerWidth < 960) layout().right = false;
render();
