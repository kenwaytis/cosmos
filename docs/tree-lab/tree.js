const $ = (s) => document.querySelector(s),
  stage = $("#stage"),
  scale = $("#size"),
  filter = $("#filter"),
  query = $("#query");
const names = ["分支时间轴", "节点画布", "树与预览", "聊天侧栏", "行内分支", "探索路径"];
const notes = [
  "按写入顺序看分叉，适合排查工具先后；分支多时需要横向追线。",
  "拖动画布，滚轮缩放。空间关系直观；长链需要收起过程或频繁移动。",
  "左边选节点，右边核对内容与上下游。操作明确；需要离开聊天。",
  "收起侧栏即可回到聊天，路径切换成本低；窄窗下挤占正文。",
  "在消息间翻看兄弟分支，单路径时控件消失；远端分支较难发现。",
  "按探索目标对比结论和失败，展开查看节点；共享前缀会重复出现。",
];
const letters = "ABCDEF",
  params = new URLSearchParams(location.search);
let mode = Math.max(0, letters.indexOf(params.get("view") || "C")),
  busy = false,
  sidebar = true,
  page = 0,
  active,
  leaves,
  compact = true;
let zoom = 1,
  dx = 30,
  dy = 32,
  formAction,
  folded = new Set(),
  opened = new Set();
const esc = (s) =>
  String(s)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
const btn = (action, text, cls = "", disabled = false) =>
  `<button data-act="${action}" class="${cls}" ${disabled ? "disabled" : ""}>${text}</button>`;
const chip = (n) => (n.id === head ? '<span class="chip">Head</span>' : "");
const tag = (n) => `<span class="role">${kinds[n.kind]}</span>`;
const mark = (n) =>
  `${n.id === selected ? "picked" : ""} ${active.has(n.id) ? "on" : ""} ${n.failed ? "failed" : ""}`;
const point = '<i class="point"></i>';
const text = (n) => esc(n.label || n.text);
const row = (n, before = "", after = "") =>
  `<button class="node ${mark(n)}" data-kind="${n.kind}" data-n="${n.id}" title="${esc(n.text)}">${before || point + `<span class="tiny">#${n.id}</span>`}${tag(n)}<span class="ell">${text(n)}</span>${chip(n)}${after}</button>`;
function reset() {
  fixture(scale.value);
  busy = false;
  folded.clear();
  opened.clear();
  opened.add(selected);
  page = 0;
  query.value = filter.value = "";
  compact = true;
  zoom = 1;
  dx = 30;
  dy = 32;
  render(true);
}
function index() {
  active = new Set(path(head).map((n) => n.id));
  leaves = nodes.slice(1).filter((n) => !n.children.length);
  const stack = [[0, 0, 0]];
  let lane = 0;
  while (stack.length) {
    const [id, depth, col] = stack.pop(),
      n = nodes[id];
    n.depth = depth;
    n.lane = col;
    for (let i = n.children.length - 1; i >= 0; i--)
      stack.push([n.children[i], depth + (n.children.length > 1), i ? ++lane : col]);
  }
}
function pager(count, limit = 80) {
  const last = Math.ceil(count / limit) - 1;
  return last > 0
    ? `<div class="row page">${btn("prev", "‹ 上一页", "", !page)} ${page + 1} / ${last + 1} ${btn("next", "下一页 ›", "", page >= last)}</div>`
    : "";
}
function visible() {
  const skip = new Set();
  return nodes.slice(1).filter((n) => {
    if (skip.has(n.parent) || folded.has(n.parent)) {
      skip.add(n.id);
      return false;
    }
    return (
      !compact ||
      n.label ||
      n.failed ||
      ["assistant", "user"].includes(n.kind) ||
      n.id === selected ||
      n.id === head ||
      n.children.length > 1
    );
  });
}
const density = () => btn("density", compact ? "展开过程" : "收起过程", "outline");
function graph(list) {
  const part = list.slice(page * 80, page * 80 + 80),
    pos = new Map(),
    edges = [],
    lanes = [...new Set(part.map((n) => n.lane))];
  const rows = part
    .map((n, i) => {
      let x = 15 + lanes.indexOf(n.lane) * 22,
        y = i * 39 + 19.5,
        p = nodes[n.parent];
      while (p.id && !pos.has(p.id)) p = nodes[p.parent];
      if (p.id) {
        const [a, b] = pos.get(p.id);
        edges.push(
          `<path d="M${a} ${b} C${a} ${b + 24} ${x} ${b + 8} ${x} ${b + 38} V${y}" fill="none" stroke="var(--${active.has(n.id) ? "accent" : "soft"})" opacity="${active.has(n.id) ? 1 : 0.55}" stroke-width="1.6"/>`,
        );
      }
      pos.set(n.id, [x, y]);
      return row(
        n,
        `<span style="width:${lanes.length * 22 + 18}px;display:flex;padding-left:${x - 5.5}px">${point}</span><span class="tiny">#${n.id}</span>`,
        `<small>${n.children.length > 1 ? "⑂ " + n.children.length : ""}</small><span class="tiny time">14:${String(31 + (Math.floor(n.id / 4) % 29))}:${String((n.id * 13) % 60).padStart(2, "0")}</span>`,
      );
    })
    .join("");
  return `<section><div class="strip"><div class="row"><b>对话树</b><small>按写入时间　/　橙色为当前路径</small><span class="grow"></span>${density()}</div><div class="graph" style="min-width:${lanes.length * 22 + 470}px"><svg width="100%" height="100%">${edges.join("")}</svg>${rows}</div>${pager(list.length)}</div></section>`;
}
function canvas(list, locate) {
  const points = new Map(),
    edges = [],
    cards = [];
  const part = list.slice(page * 80, page * 80 + 80);
  let lane = 0;
  for (const n of part) {
    let p = nodes[n.parent];
    while (p.id && !points.has(p.id)) p = nodes[p.parent];
    const prev = points.get(p.id),
      x = prev ? prev.x + 218 : 0,
      y = prev && !prev.used ? prev.y : lane++ * 110;
    points.set(n.id, { x, y });
    if (prev) {
      prev.used = true;
      edges.push(
        `<path d="M${x - 34} ${prev.y + 38} C${x - 9} ${prev.y + 38} ${x - 25} ${y + 38} ${x} ${y + 38}" stroke="var(--${active.has(n.id) ? "accent" : "soft"})" stroke-width="1.5" fill="none"/>`,
      );
    }
    cards.push(
      `<button data-n="${n.id}" class="card ${mark(n)}" style="left:${x}px;top:${y}px" title="${esc(n.text)}"><span class="row">${point} ${tag(n)}<span class="tiny">#${n.id}</span>${chip(n)}</span><span class="ell">${text(n)}</span></button>`,
    );
  }
  if (locate) {
    let w = Math.max(...Array.from(points.values(), (p) => p.x)) + 200;
    zoom = Math.max(
      0.56,
      Math.min(1, (stage.clientWidth - 60) / w, (stage.clientHeight - 90) / (lane * 110)),
    );
    dx = Math.max(30, (stage.clientWidth - w * zoom) / 2);
    dy = Math.max(30, (stage.clientHeight - lane * 110 * zoom) / 2);
    const focus = points.get(selected);
    if (focus) {
      dx = Math.min(dx, stage.clientWidth - (focus.x + 201) * zoom);
      dy = Math.min(dy, stage.clientHeight - 100 - (focus.y + 76) * zoom);
    }
  }
  return `<section id="canvas"><div class="map"><svg width="1" height="1">${edges.join("")}</svg>${cards.join("")}</div><div class="row zoom">${btn("minus", "−")}<span id="percent"></span>${btn("plus", "＋")}${btn("fit", "适应窗口")}${density()}${pager(list.length)}</div></section>`;
}
function transform() {
  if (!$(".map")) return;
  $(".map").style.transform = `translate(${dx}px,${dy}px) scale(${zoom})`;
  $("#percent").textContent = Math.round(100 * zoom) + "%";
}
function magnify(by, x = stage.clientWidth / 2, y = stage.clientHeight / 2) {
  const z = Math.max(0.2, Math.min(2, zoom * by));
  dx = x + ((dx - x) * z) / zoom;
  dy = y + ((dy - y) * z) / zoom;
  zoom = z;
  transform();
}
let drag;
stage.onpointerdown = (e) => {
  if (e.target.id === "canvas") {
    drag = [e.clientX - dx, e.clientY - dy];
    stage.setPointerCapture(e.pointerId);
  }
};
stage.onpointermove = (e) => {
  if (drag) {
    dx = e.clientX - drag[0];
    dy = e.clientY - drag[1];
    transform();
  }
};
stage.onpointerup = stage.onpointercancel = () => (drag = null);
stage.onwheel = (e) => {
  if (mode === 1) {
    e.preventDefault();
    magnify(e.deltaY < 0 ? 1.12 : 1 / 1.12, e.clientX, e.clientY - stage.getBoundingClientRect().top);
  }
};
function outline(list, drawer = false) {
  const rows = list
    .slice(page * 80, page * 80 + 80)
    .map(
      (n) =>
        `<div class="row" style="padding-left:${Math.min(n.depth, 5) * 10}px">${n.children.length > 1 ? btn("fold:" + n.id, folded.has(n.id) ? "›" : "⌄", "fold") : ""}<div class="grow">${row(n, point + `<span class="tiny">${n.id}</span>`)}</div></div>`,
    )
    .join("");
  const el = drawer ? "aside" : "section";
  return `<${el} class="${drawer ? "drawer" : "outlineList"}"><div class="pane"><b>对话树</b><small>${leaves.length} 条路径</small><span class="grow"></span>${density()}${drawer ? btn("drawer", "‹") : ""}</div>${rows}${pager(list.length)}</${el}>`;
}
function inspect() {
  const n = nodes[selected],
    ancestors = path(n.parent);
  return `<section><div class="chat"><div class="pane"><b>上下文预览</b><span class="grow"></span><small>只读　/　未改变执行位置</small></div>${ancestors
    .slice(-3)
    .map((n) => row(n))
    .join(
      "",
    )}<div class="detail"><div class="row"><b>${kinds[n.kind]}</b> <span class="tiny">#${n.id}　←　#${n.parent}</span>${chip(n)}<span class="grow"></span>${btn("name", n.label ? "改名" : "添加名称", "link")}</div>${esc(n.text)}</div><div class="pane">${n.children.length ? "从这里出发" : "这条路径已结束"}</div>${n.children.map((id) => row(nodes[id])).join("")}<p class="context">继续时只带入从根到 #${n.id} 的路径。未配对的调用标为结果未知，不会重跑工具，也不会回滚文件。</p></div></section>`;
}
function chat(inline) {
  const chain = path(selected),
    parts = [];
  for (let i = 0; i < chain.length; i++) {
    const n = chain[i],
      siblings = nodes[n.parent].children,
      pos = siblings.indexOf(n.id);
    if (inline && siblings.length > 1)
      parts.push(
        `<div class="inline-switch row">${btn("sibling:" + siblings.at(pos - 1), "‹")}${pos + 1} / ${siblings.length}${btn("sibling:" + siblings[(pos + 1) % siblings.length], "›")}<span class="muted ell">${text(n)}</span></div>`,
      );
    if (!["user", "assistant"].includes(n.kind)) {
      parts.push(row(n));
      continue;
    }
    parts.push(
      `<div class="bubble ${mark(n)}" data-kind="${n.kind}" data-n="${n.id}"><div class="row">${n.kind === "assistant" ? '<img width="16" src="../../assets/cosmos.svg"><b>GPT-6.3-Astra</b>' : "<b>你</b>"}<small>#${n.id}</small>${chip(n)}<span class="grow"></span>${inline ? btn("fork:" + n.id, "⑂ 从此分叉", "link branch", busy) : ""}</div>${esc(n.text)}</div>`,
    );
  }
  const next = nodes[selected].children;
  return `<section class="thread"><div class="chat"><div class="pane">${!inline && !sidebar ? btn("drawer", "⑂ 对话树", "outline") : ""}<span class="grow"></span>${head === selected ? "当前路径" : "正在预览 #" + selected}　·　${chain.length} 节点</div>${parts.join("")}${next.length ? '<div class="pane">后续节点</div>' + next.map((i) => row(nodes[i])).join("") : ""}<div class="compose"><input id="draft" placeholder="${selected === head ? "描述你想完成的任务…" : "预览中 · 从此处分叉并发送…"}"><div class="row"><small>＋　⌘</small><span class="grow"></span><small>GPT-6.3-Astra　⌄　　高　⌄</small>${btn("send", "↑", "primary", busy)}</div></div></div></section>`;
}
function paths() {
  const cards = leaves
    .slice(page * 24, page * 24 + 24)
    .map((n, index) => {
      const chain = path(n.id),
        title = chain.findLast((n) => n.label)?.label || "初始路径",
        fork = chain.findLast((n) => n.children.length > 1);
      const failures = chain.filter((n) => n.failed).length;
      const steps = chain
        .map((n) => `<span class="${n.failed ? "bad" : n.kind}" title="#${n.id} ${kinds[n.kind]}"></span>`)
        .join("");
      return `<article class="path ${mark(n)}"><div class="row"><span class="tiny">PATH ${String(page * 24 + index + 1).padStart(2, "0")}</span>${chip(n)}<span class="grow"></span><small>${fork ? "分叉于 #" + fork.id : "从根开始"}</small></div><h3>${esc(title)}</h3><div class="segments">${steps}</div><p class="context">${esc(n.text)}</p><div class="row"><small>${chain.length} 节点　${failures} 次失败</small><span class="grow"></span>${btn("open:" + n.id, opened.has(n.id) ? "收起" : "展开")}${btn("leaf:" + n.id, "预览", "outline")}</div>${opened.has(n.id) ? `<div class="pathSteps">${chain.map((n) => row(n)).join("")}</div>` : ""}</article>`;
    })
    .join("");
  return `<section><div class="strip" style="max-width:1460px"><div class="pane"><b>探索路径</b><small>按叶节点聚合　/　橙色：提问　绿色：答复　红色：失败</small></div><div class="paths">${cards}</div>${pager(leaves.length, 24)}</div></section>`;
}
function search() {
  const q = query.value.trim().toLowerCase(),
    f = filter.value;
  const hits = nodes
    .slice(1)
    .filter(
      (n) =>
        (q.startsWith("#")
          ? "#" + n.id === q
          : [n.text, n.label, kinds[n.kind]].join(" ").toLowerCase().includes(q)) &&
        (!f ||
          {
            main: ["user", "assistant"].includes(n.kind),
            user: n.kind === "user",
            failed: n.failed,
            fork: n.children.length > 1,
            label: n.label,
          }[f]),
    );
  $("#results").hidden = !q && !f;
  $("#results").innerHTML =
    `<small>${hits.length} 个匹配项${hits.length > 80 ? " · 显示前 80 项，输入 #ID 直接定位" : ""}</small>` +
    hits
      .slice(0, 80)
      .map((n) => row(n))
      .join("");
}
function render(locate = false) {
  index();
  const n = nodes[selected],
    list = visible(),
    old = Array.from(stage.children, (c) => c.scrollTop);
  if (locate) {
    page = Math.max(0, Math.floor(list.indexOf(n) / 80));
    if (mode === 5) {
      let ix = leaves.findIndex((v) => path(v.id).includes(n));
      if (ix >= 0) {
        page = Math.floor(ix / 24);
        if (n !== leaves[ix]) opened.add(leaves[ix].id);
      }
    }
  }
  $("#tabs").innerHTML = names
    .map((name, i) => btn("tab:" + i, `<small>${letters[i]}</small>${name}`, mode === i ? "active" : ""))
    .join("");
  $("#notes").textContent = notes[mode];
  $("#head").textContent = "◎ Head #" + head;
  $("#count").textContent = `${nodes.length - 1} 节点 · ${leaves.length} 路径`;
  $("[data-act=busy]").textContent = busy ? "运行中 · 停止" : "模拟运行";
  $("[data-act=busy]").classList.toggle("active", busy);
  stage.innerHTML = [
    () => graph(list),
    () => canvas(list, locate),
    () => outline(list) + inspect(),
    () => (sidebar ? outline(list, true) : "") + chat(false),
    () => chat(true),
    paths,
  ][mode]();
  transform();
  $("#actions").innerHTML =
    `<b class="accent">${selected === head ? "当前" : "预览"} #${selected}</b><span class="ell" title="${esc(n.text)}">${esc(n.text)}</span><span class="grow"></span>${busy ? "<small>仅可浏览，停止任务后切换</small>" : ""}${btn("name", "命名")}${n.kind === "user" ? btn("edit", "编辑重发", "", busy) : ""}${btn("jump", "切换到这里", "outline", busy || selected === head)}${btn("branch", "从此处分叉", "active", busy)}`;
  if (!locate) Array.from(stage.children).forEach((c, i) => (c.scrollTop = old[i] || 0));
  if (locate && mode === 5)
    stage.querySelector(".path.picked, .path:has(.picked)")?.scrollIntoView({ block: "nearest" });
  if (locate && mode !== 1 && mode !== 5)
    stage.querySelector('[data-n="' + selected + '"]')?.scrollIntoView({ block: "center" });
  if (mode === 5 && locate) {
    const step = stage.querySelector(".pathSteps .picked");
    if (step) step.parentElement.scrollTop = step.offsetTop - 140;
  }
  if ($(".thread")) $(".thread").scrollTop = $(".thread").scrollHeight;
  search();
}
function select(id, locate = false) {
  selected = id;
  for (const p of path(id)) folded.delete(p.id);
  query.value = filter.value = "";
  render(locate);
}
function send(text, parent) {
  if (!text.trim() || busy) return;
  head = add(parent, "user", text.trim());
  select(head, true);
}
function modal(action) {
  const n = nodes[selected];
  formAction = action;
  $("#editor b").textContent =
    { name: "命名节点", edit: "编辑并重发 · 保留原路径", branch: "从此处分叉 · 不执行历史工具" }[action] +
    ` #${selected}`;
  $("textarea").value = action === "name" ? n.label || "" : action === "edit" ? n.text : "";
  $("#editor").showModal();
  $("textarea").focus();
}
$("form").onsubmit = (e) => {
  e.preventDefault();
  const v = $("textarea").value.trim();
  if (!v) return;
  $("#editor").close();
  if (formAction === "name") {
    nodes[selected].label = v;
    render();
  } else send(v, formAction === "edit" ? nodes[selected].parent : selected);
};
document.onclick = (e) => {
  const t = e.target.closest("[data-act],[data-n]");
  if (!t || t.disabled) return;
  if (t.dataset.n) {
    select(+t.dataset.n, !!t.closest("#results"));
    return;
  }
  const [act, num] = t.dataset.act.split(":"),
    i = +num;
  switch (act) {
    case "tab":
      mode = i;
      folded.clear();
      render(true);
      break;
    case "theme":
      document.body.classList.toggle("dark");
      break;
    case "busy":
      busy = !busy;
      render();
      break;
    case "reset":
      reset();
      break;
    case "head":
      select(head, true);
      break;
    case "density":
      compact = !compact;
      render(true);
      break;
    case "jump":
      if (!busy) {
        head = selected;
        render(true);
      }
      break;
    case "plus":
      magnify(1.2);
      break;
    case "minus":
      magnify(0.83);
      break;
    case "fit":
      render(true);
      break;
    case "drawer":
      sidebar = !sidebar;
      render(true);
      break;
    case "fold":
    case "open": {
      const set = act === "open" ? opened : folded;
      set.has(i) ? set.delete(i) : set.add(i);
      page = Math.min(page, Math.floor((visible().length - 1) / 80));
      render();
      break;
    }
    case "prev":
    case "next":
      page += act === "prev" ? -1 : 1;
      render();
      stage.firstElementChild.scrollTop = 0;
      break;
    case "leaf":
      select(i);
      break;
    case "sibling": {
      let n = nodes[i];
      while (n.children.length) n = nodes[n.children.find((id) => active.has(id)) || n.children[0]];
      select(n.id, true);
      break;
    }
    case "fork":
      select(i);
      modal("branch");
      break;
    case "edit":
    case "branch":
    case "name":
      modal(act);
      break;
    case "cancel":
      $("#editor").close();
      break;
    case "send":
      send($("#draft").value, selected);
      break;
  }
};
query.oninput = filter.onchange = search;
scale.onchange = reset;
if (["linear", "multi", "large"].includes(params.get("size"))) scale.value = params.get("size");
if (params.has("dark")) document.body.classList.add("dark");
reset();
