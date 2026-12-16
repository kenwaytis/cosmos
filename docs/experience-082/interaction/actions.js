// Turn on the interaction lab after the shared offline prototype engine boots.
icons["arrow-left"] = '<path d="M20 12H4m7-7-7 7 7 7"/>';
icons.minus = '<path d="M5 12h14"/>';
const layouts = {
  A: inlineView,
  B: topicView,
  C: pairView,
  D: artView,
  E: inboxView,
  F: replayView,
  G: mapView,
  H: benchView,
  I: focusView,
  J: composerView,
};
const studyState = {},
  suspended = new Set();
let lastVisible = null,
  renderedPeer,
  heldPoint;
const enabled = () =>
  activeLab() && !suspended.has(D) && room().msgs.length > 1;
layout = function () {
  return (views[D + space] ??= {
    left: space === "code" || !["C", "G", "I"].includes(D),
    right: space === "code",
  });
};
toolbar = function () {
  return core
    .toolbar()
    .replace(/href="[A-J]\.html\?/, 'href="interaction.html?')
    .replace("0.8.2", "交互研究")
    .replace(
      '</b><button data-do="grid"',
      "</b>" +
        ib("helpLab", "circle-help", "试试这个交互") +
        '<button data-do="grid"',
    );
};
center = function () {
  if (!enabled()) return core.center();
  return layouts[D]();
};
const activeRoomKey = () => D + ":" + space + ":" + room().id;
function saveView() {
  const s = $("#scroll");
  if (!lastVisible || !s) return;
  studyState[lastVisible] =
    s.scrollHeight - s.scrollTop - s.clientHeight < 24 ? "bottom" : s.scrollTop;
  if ($("#secondary") && renderedPeer)
    renderedPeer.draft = $("#secondary").value;
}
const perRoomJ = new Map(),
  perRoomI = new Map();
let studyRoom = "main";
render = function (opts = {}) {
  if (studyRoom !== current) {
    perRoomJ.set(studyRoom, { ...J });
    perRoomI.set(studyRoom, { ...I });
    studyRoom = current;
    Object.assign(J, perRoomJ.get(current) || { edit: -1, rows: [] });
    Object.assign(
      I,
      perRoomI.get(current) || {
        page: 9999,
        savedOnly: false,
        marked: new Set(),
      },
    );
  }
  saveView();
  core.render(opts);
  lastVisible = activeRoomKey();
  document.title = `${D} · ${designs[D][0]} — Cosmos 交互研究`;
  const scroll = $("#scroll"),
    pos = studyState[lastVisible];
  if (!opts.bottom)
    scroll.scrollTop =
      pos === "bottom" || pos === undefined ? scroll.scrollHeight : pos;
  document.body.classList.toggle("lab-mode", enabled());
  if (!enabled() && space === "pa") {
    const n = $(".chatname");
    if (n) {
      n.insertAdjacentHTML(
        "afterend",
        action("resumeLab", "返回 · " + designs[D][0], "undo-2", "resumeLab"),
      );
    }
  }
  if ($("#secondary")) {
    renderedPeer = rooms[C.peer];
    $("#other-scroll").scrollTop = $("#other-scroll").scrollHeight;
    grow2();
  }
  if ($(".mapstage")) {
    transformMap();
    scroll.scrollTop = scroll.scrollLeft = 0;
  }
  if (
    enabled() &&
    D === "B" &&
    current === "main" &&
    pos === undefined &&
    !opts.bottom
  )
    scroll.scrollTop = 0;
  if ($(".draftlist") && opts.focus)
    $(".draftlist").scrollTop = $(".draftlist").scrollHeight;
  if ($(".bench") && H.log) $(".bench").scrollTop = $(".bench").scrollHeight;
  if ($(".topic-target")) $(".topic-target").remove();
  if (enabled() && D === "B" && current === "main" && B.focus !== null)
    $("#draft").placeholder = "接着聊 · " + topics[B.focus][1];
  if (enabled() && D === "J") {
    $("#draft").placeholder =
      J.edit < 0 ? "写一条草稿，按 Enter 加入…" : "修改草稿…";
    $(".send").title = J.edit < 0 ? "直接发送输入框内容" : "保存修改";
  }
  if ($(".nodepeek")) $(".nodepeek>div:nth-child(2)").scrollTop = 99999;
  tails();
};
function grow2() {
  const e = $("#secondary");
  e.style.height = "1px";
  e.style.height = Math.min(118, e.scrollHeight) + "px";
}
function appendQuote(s) {
  room().quote = s;
  render({ focus: true });
}
function stopReplay() {
  clearInterval(F.timer);
  F.playing = false;
}
function timeTo(i) {
  F.at = Math.min(4, Math.max(0, i));
  if (F.at === 4) stopReplay();
  render({ bottom: true });
}
function segmentText() {
  const id = moments[F.at][3],
    msgs = id === "cover" ? chats.cover : rooms[id]?.msgs || chats[id];
  return moments[F.at][2] + " · " + msgText(msgs.filter((m) => m.text).at(-1));
}
function slide(dir) {
  const ids = pages()
    .map((_, i) => i)
    .filter((i) => !I.savedOnly || I.marked.has(i));
  const n = ids.indexOf(I.page);
  I.page = ids[(n + dir + ids.length) % ids.length];
  render({ bottom: true });
}
function inboxNext() {
  E.index = decisions.findIndex((_, k) => +!!E.done[k] === E.filter);
}
function transformMap() {
  const stage = $(".mapstage");
  if (!stage) return;
  const fit = Math.min(
    (stage.clientWidth - 40) / 1040,
    (stage.clientHeight - 74) / 565,
  );
  const zoom = Math.max(0.3, fit) * map.zoom;
  $(".world").style.transform =
    `translate(-50%,-50%) translate(${map.x}px,${map.y}px) scale(${zoom})`;
  $("#percent").textContent = Math.round(map.zoom * 100) + "%";
  return zoom;
}
function enterPlain() {
  suspended.add(D);
  render({ bottom: true });
}
function addDraft() {
  const e = $("#draft"),
    text = e.value.trim();
  if (!text) {
    e.focus();
    return flash("先写一条消息");
  }
  if (room().attachments.length || room().quote)
    return flash("引用和附件请用发送箭头直接发送");
  if (J.edit === -1) J.rows.push({ text });
  else J.rows[J.edit] = { text };
  J.edit = -1;
  e.value = "";
  render({ focus: true });
}
function sendBundle() {
  if (!J.rows.length) return flash("先加入一条草稿");
  if (J.edit !== -1 || $("#draft").value.trim())
    return flash("请先将输入内容加入草稿或保存修改");
  const r = room();
  if (r.busy) return flash("请等当前回复结束");
  const texts = J.rows.map((row) => row.text);
  r.msgs.push(...texts.map(me));
  J.rows = [];
  simulate(r, texts.join(" "));
  render({ bottom: true });
}
function sendSecond() {
  const r = rooms[C.peer],
    e = $("#secondary"),
    text = e.value.trim();
  if (!text) return e.focus();
  r.msgs.push({ ...me(text), quote: r.quote });
  r.quote = "";
  e.value = "";
  r.draft = "";
  simulate(r, text);
  render();
  $("#secondary").focus();
}
// Let a second conversation finish without overwriting the primary input or scrolling it.
const coreUpdate = update;
update = function (r, opts) {
  if (enabled() && D === "C" && rooms[C.peer] === r) {
    const el = $("#other-scroll");
    if (el) {
      el.firstChild.innerHTML = miniMessages(r);
      el.scrollTop = el.scrollHeight;
    }
    return;
  }
  coreUpdate(r, opts);
};
const baseStream = streamAnswer;
streamAnswer = function (r, text, turn) {
  if (r !== room()) r.msgs.push(bot(text));
  else baseStream(r, text, turn);
};
send = function () {
  if (enabled() && ($("#draft").value.trim() || room().attachments.length)) {
    if (D === "F") {
      F.at = 4;
      stopReplay();
    }
    if (D === "G") suspended.add(D);
    if (D === "E") E.hidden = true;
    if (D === "I") {
      I.page = 9999;
      I.savedOnly = false;
    }
    if (D === "B" && current === "main") {
      if (B.focus !== null && B.focus !== 3)
        room().quote = topics[B.focus][1] + " · " + (room().quote || "接着聊");
      B.open.add(B.focus ?? 3);
    }
    if (D === "J" && J.edit !== -1) return addDraft();
  }
  core.send();
};
commands = function (a, b, c, node) {
  const r = room(),
    n = +b;
  if (["design", "view", "chat", "brand", "code", "new"].includes(a))
    stopReplay();
  if (["design", "view"].includes(a)) {
    suspended.delete(a === "design" ? b : D);
    if (a === "design" && space === "pa" && !scenes[current]) {
      current = "main";
      scene = "main";
    }
  }
  if (
    ["older", "branch", "restore", "edit", "retry", "jump"].includes(a) &&
    enabled()
  ) {
    suspended.add(D);
    if (a === "older") render();
  }
  switch (a) {
    case "grid":
      return modal(
        "Cosmos · 十种交互方式",
        `<div class="gallery">${letters.map((k) => btn("design:" + k, "", `<img src="interaction/previews/${k}${dark ? "-dark" : ""}.webp" alt="${designs[k][0]}"><div><b>${k}　${designs[k][0]}</b><small>${designs[k][1]}</small></div><p>${designs[k][2]}</p>`, k === D ? "current" : "")).join("")}</div>`,
        null,
        "",
        "big",
      );
    case "helpLab":
      return modal(
        D + " · " + designs[D][0],
        `<p>${designs[D][1]}</p><p class="hint">${designs[D][2]}</p><p class="hint">在主对话体验本方案。按 G 浏览全部，1–0 切换，Esc 隐藏预览栏。</p>`,
        () => commands("resumeLab"),
        "回到本方案",
      );
    case "resumeLab":
      suspended.delete(D);
      return switchChat("main");
    case "inline":
      inline.open = !inline.open;
      break;
    case "annotate":
      inline.annotate = !inline.annotate;
      if (inline.annotate) flash("点击图片上要聊的位置");
      break;
    case "mark": {
      const p = heldPoint || { x: 50, y: 50 };
      heldPoint = null;
      if (b === "A") {
        inline.annotate = false;
        inline.point = p;
      } else Dv.pins.push(p);
      return appendQuote(
        `星湖 · 标注 ${b === "A" ? 1 : Dv.pins.length}　位置 ${p.x}%, ${p.y}%`,
      );
    }
    case "quotejob":
      return appendQuote("Windows · 验证安装与覆盖升级");
    case "toggleLocal":
      r.closed.has(n) ? r.closed.delete(n) : r.closed.add(n);
      break;
    case "chapter":
      if (B.focus !== null) {
        B.focus = null;
        B.open.add(n);
      } else B.open.has(n) ? B.open.delete(n) : B.open.add(n);
      break;
    case "alltopics":
      if (B.focus !== null) {
        B.open = new Set([B.focus, 3]);
        B.focus = null;
      } else B.open = B.open.size === 4 ? new Set() : new Set([0, 1, 2, 3]);
      break;
    case "focusTopic":
      B.focus = n;
      return render({ focus: true });
    case "swap":
      C.reversed = !C.reversed;
      break;
    case "cross": {
      const other = rooms[C.peer];
      if (b === "other")
        return appendQuote(
          other.title +
            " · " +
            msgText(other.msgs.filter((x) => x.text).at(-1) || {}).slice(0, 90),
        );
      other.quote =
        r.title +
        " · " +
        msgText(r.msgs.filter((x) => x.text).at(-1) || {}).slice(0, 90);
      render();
      return $("#secondary").focus();
    }
    case "clearSecond":
      rooms[C.peer].quote = "";
      break;
    case "pairPick":
      return menu(
        node,
        Object.keys(rooms)
          .filter((k) => k !== current && !["first", "ask", "work"].includes(k))
          .map((k) =>
            btn(
              "pairChoose:" + k,
              k === C.peer ? "check" : "message-circle",
              esc(rooms[k].title),
            ),
          )
          .join(""),
      );
    case "pairChoose":
      C.peer = b;
      break;
    case "pairSend":
      return sendSecond();
    case "asset":
      Dv.file = n;
      break;
    case "undoPin":
      if (!Dv.pins.length) return flash("还没有标注");
      Dv.pins.pop();
      if (r.quote?.startsWith("星湖 · 标注")) r.quote = "";
      break;
    case "light":
      return modal(
        "星湖 · 封面草图",
        `<img src="${art}" alt="星湖">`,
        null,
        "",
        "lightbox",
      );
    case "todo":
      Dv.tasks[n] = !Dv.tasks[n];
      break;
    case "citeRun":
      return appendQuote(machines[n][1] + " · " + machines[n][4]);
    case "citeTodo":
      return appendQuote(
        checklist.filter((_, i) => !Dv.tasks[i]).join("、") ||
          "迁移检查清单 · 已检查全部",
      );
    case "letter":
      E.index = n;
      return render({ bottom: true });
    case "inboxTab":
      E.filter = n;
      inboxNext();
      break;
    case "inboxHide":
      E.hidden = true;
      break;
    case "inboxShow":
      E.hidden = false;
      break;
    case "decide": {
      const info = decisions[E.index];
      if (!info) return;
      const choice = info[4][n];
      E.done[E.index] = choice;
      r.msgs.push(
        { ...me(choice), quote: info[1] },
        bot("好，" + choice + "。"),
      );
      inboxNext();
      if (E.index === -1) flash("全部处理完了");
      return render({ bottom: true });
    }
    case "reopen":
      delete E.done[E.index];
      E.filter = 0;
      break;
    case "quoteLetter":
      E.hidden = true;
      return appendQuote(decisions[E.index][3]);
    case "time":
      stopReplay();
      return timeTo(n);
    case "prevTime":
      stopReplay();
      return timeTo(F.at - 1);
    case "nextTime":
      stopReplay();
      return timeTo(F.at + 1);
    case "now":
      return timeTo(4);
    case "play":
      if (F.playing) {
        stopReplay();
        break;
      }
      if (F.at === 4) F.at = 0;
      F.playing = true;
      F.timer = setInterval(() => timeTo(F.at + 1), 1800);
      break;
    case "citePast": {
      const quote = segmentText();
      F.at = 4;
      stopReplay();
      return appendQuote(quote);
    }
    case "pinNode":
      map.preview = n;
      break;
    case "unpin":
      map.preview = null;
      break;
    case "zoom":
      map.zoom = Math.min(2.4, Math.max(0.55, map.zoom + n * 0.15));
      return transformMap();
    case "resetMap":
      map.nodes = places.map((x) => [...x]);
      map.preview = null;
    case "fit":
      map.zoom = 1;
      map.x = map.y = 0;
      break;
    case "listView":
    case "pageList":
      return enterPlain();
    case "visit":
      if (b === "main") return enterPlain();
      return switchChat(b);
    case "chooseMachine":
      H.selected = n;
      break;
    case "minBench":
      H.min = !H.min;
      break;
    case "runLog":
      H.log = !H.log;
      H.height = 0;
      break;
    case "askRun":
      return appendQuote(
        machines[H.selected][1] + " · " + machines[H.selected][2],
      );
    case "page":
      I.page = n;
      return render({ bottom: true });
    case "pageNext":
      return slide(1);
    case "pageBack":
      return slide(-1);
    case "markPage":
      I.marked.has(I.page) ? I.marked.delete(I.page) : I.marked.add(I.page);
      break;
    case "savedPages":
      if (!I.marked.size) return flash("先收藏一轮对话");
      I.savedOnly = !I.savedOnly;
      break;
    case "extract":
      return modal(
        "摘录到待发送消息",
        r.msgs
          .map((m, i) =>
            m.text
              ? btn(
                  "excerpt:" + i,
                  m.photo ? "image" : "message-circle",
                  plainMessage(m),
                  "result",
                )
              : "",
          )
          .join(""),
      );
    case "excerpt":
      J.rows.push({ text: "「" + msgText(r.msgs[n]) + "」" });
      break;
    case "editDraft":
      if (
        (J.edit !== -1 && J.edit !== n) ||
        (J.edit === -1 && $("#draft").value.trim())
      )
        return flash("先保存当前草稿");
      J.edit = J.edit === n ? -1 : n;
      $("#draft").value = J.edit === -1 ? "" : J.rows[n].text;
      return render({ focus: true });
    case "upDraft":
    case "downDraft": {
      const to = n + (a === "upDraft" ? -1 : 1);
      if (to < 0 || to >= J.rows.length)
        return flash(to < 0 ? "已经在最上方" : "已经在最下方");
      const editing = J.rows[J.edit];
      [J.rows[to], J.rows[n]] = [J.rows[n], J.rows[to]];
      J.edit = J.rows.indexOf(editing);
      break;
    }
    case "removeDraft":
      if (J.edit === n) {
        $("#draft").value = "";
        J.edit = -1;
      } else if (J.edit > n) J.edit--;
      J.rows.splice(n, 1);
      break;
    case "addDraft":
      return addDraft();
    case "sendSet":
      return sendBundle();
    default:
      return core.commands(a, b, c, node);
  }
  render();
};
// Direct gestures: world-space dragging, scrub preview, page swipe, panel splitter.
let suppressClick = false;
document.addEventListener(
  "click",
  (e) => {
    if (suppressClick) {
      suppressClick = false;
      e.stopImmediatePropagation();
      return;
    }
    const t = e.target.closest('[data-do^="mark:"]');
    if (t) {
      const b = t.getBoundingClientRect();
      heldPoint = {
        x: Math.round((100 * (e.clientX - b.left)) / b.width),
        y: Math.round((100 * (e.clientY - b.top)) / b.height),
      };
    }
  },
  true,
);
document.addEventListener("input", (e) => {
  if (e.target.id === "secondary") {
    rooms[C.peer].draft = e.target.value;
    grow2();
  }
  if (e.target.id === "scrub") {
    stopReplay();
    F.at = +e.target.value;
    $("#scroll article").innerHTML = replayFrame();
    $("#scroll").scrollTop = $("#scroll").scrollHeight;
    $$(".timeline button").forEach((t, i) =>
      t.classList.toggle("current", i === F.at),
    );
  }
});
document.addEventListener("change", (e) => {
  if (e.target.id === "scrub") render();
});
document.addEventListener(
  "keydown",
  (e) => {
    if (e.isComposing || e.key !== "Enter" || e.shiftKey || !enabled()) return;
    if (
      e.target.id === "secondary" ||
      (D === "J" && e.target.id === "draft" && !e.ctrlKey && !e.metaKey)
    ) {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) e.target.id === "secondary" ? sendSecond() : addDraft();
    }
  },
  true,
);
document.addEventListener("pointerdown", (e) => {
  const node = e.target.closest("[data-node]"),
    bg = e.target.closest(".mapstage #scroll"),
    handle = e.target.closest(".dividerdrag"),
    page = e.target.closest(".page");
  if (
    e.button !== 0 ||
    (!bg && !handle && !page) ||
    (page && e.target.closest("button"))
  )
    return;
  const i = node ? +node.dataset.node : null,
    origin = node ? map.nodes[i].slice(2) : [map.x, map.y],
    zoom = bg ? transformMap() : 1,
    height = handle ? $(".bench").offsetHeight : 0;
  let dragged = false;
  function move(ev) {
    const x = ev.clientX - e.clientX,
      y = ev.clientY - e.clientY;
    if (Math.abs(x) + Math.abs(y) < 6) return;
    if (page) return;
    dragged = true;
    document.body.style.userSelect = "none";
    if (node) {
      map.nodes[i][2] = origin[0] + x / zoom;
      map.nodes[i][3] = origin[1] + y / zoom;
      node.style.left = map.nodes[i][2] + "px";
      node.style.top = map.nodes[i][3] + "px";
      $(".edges").innerHTML = mapPaths();
    } else if (bg) {
      map.x = origin[0] + x;
      map.y = origin[1] + y;
      transformMap();
    } else if (handle && !H.min) {
      H.height = Math.min(innerHeight * 0.52, Math.max(160, height - y));
      $(".bench").style.height = H.height + "px";
    }
  }
  function end(ev) {
    document.removeEventListener("pointermove", move);
    document.removeEventListener("pointerup", end);
    document.removeEventListener("pointercancel", end);
    document.body.style.userSelect = "";
    if (
      page &&
      Math.abs(ev.clientX - e.clientX) > 100 &&
      Math.abs(ev.clientY - e.clientY) < 60
    )
      slide(ev.clientX < e.clientX ? 1 : -1);
    if (dragged) {
      suppressClick = true;
      setTimeout(() => (suppressClick = false), 60);
    }
  }
  document.addEventListener("pointermove", move);
  document.addEventListener("pointerup", end);
  document.addEventListener("pointercancel", end);
});
window.addEventListener("resize", transformMap);
if (innerWidth < 960) layout().left = false;
render();
