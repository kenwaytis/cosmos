// Optional laboratory regression. No Node dependency at preview time.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const { pathToFileURL } = require("node:url");
(async () => {
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH || undefined,
  });
  const p = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  p.setDefaultTimeout(2300);
  let errors = [];
  p.on("pageerror", (e) => errors.push(e.message));
  p.on("console", (e) => {
    if (e.type() === "error") errors.push(e.text());
  });
  const open = async (d) =>
    p.goto(
      pathToFileURL(
        __dirname +
          (process.env.PORTABLE ? "/index.html" : "/../interaction.html"),
      ).href +
        "?design=" +
        d,
    );
  const val = (s) => p.locator(s).first().inputValue(),
    text = (s) => p.locator(s).first().innerText(),
    el = (s) => p.locator(s).filter({ visible: true }).first(),
    click = (k) => el(`[data-do="${k}"]`).click(),
    vis = (s) => el(s).isVisible();
  const draft = (s) => p.fill("#draft", s);
  try {
    for (const d of "ABCDEFGHIJ") {
      try {
        await open(d);
        for (const [width, height] of [
          [1366, 768],
          [1440, 900],
          [1920, 1080],
          [2560, 1440],
        ]) {
          await p.setViewportSize({ width, height });
          for (const dark of [false, true]) {
            if (
              dark !==
              (await p.evaluate(() => document.body.classList.contains("dark")))
            )
              await click("theme");
            const issues = await p.evaluate(() => {
              const bad = [];
              for (const selector of [
                "#app",
                "main",
                "#studio",
                "#scroll",
                ".fixed-compose",
                ".draft-paper",
                ".reading",
                ".machines",
                ".pair-primary",
                ".canvas",
                ".inbox-chat",
                ".lab-head",
                ".replay",
                ".page",
              ]) {
                const el = $(selector);
                if (!el || el.closest(".mapstage")) continue;
                if (el.scrollWidth > el.clientWidth + 3)
                  bad.push([selector, el.scrollWidth - el.clientWidth]);
              }
              const box = $("#draft").getBoundingClientRect();
              if (
                !box.width ||
                box.bottom > innerHeight ||
                box.right > innerWidth
              )
                bad.push("draft");
              if ($$(".icon").some((n) => !n.childElementCount))
                bad.push("icons");
              if (!$(".mo-always")) bad.push("motion");
              return bad;
            });
            assert.deepEqual(
              issues,
              [],
              `${d} ${width} ${JSON.stringify(issues)}`,
            );
          }
        }
        await p.setViewportSize({ width: 1366, height: 768 });
        await click("theme");
        await draft(d + "-测试");
        await el(".person,.floatname").click();
        for (const n of [1, 2, 3, 0]) {
          await click("tab:" + n);
          assert(await vis(".tabbody"));
        }
        await el("#right .close").click();
        if (await vis("#left.mini")) await click("left");
        await el(".session").click();
        assert(await vis(".inspect"));
        await el(".brandbtn").click();
        assert.equal(await val("#draft"), d + "-测试");
        await draft("");
        switch (d) {
          case "A":
            await click("inline");
            assert(await vis(".runrow"));
            await click("annotate");
            await click("mark:A");
            assert(await vis(".pinpoint"));
            assert((await text(".pending")).includes("标注"));
            break;
          case "B":
            await click("chapter:2");
            await click("focusTopic:2");
            assert.equal(await p.locator(".chapter").count(), 1);
            await draft("封面要保留窗里的灯");
            await p.keyboard.press("Enter");
            await p.waitForSelector(".typing", {
              state: "hidden",
              timeout: 3000,
            });
            assert((await text(".chapter")).includes("暖光"));
            await click("alltopics");
            assert.equal(await p.locator(".chapter").count(), 4);
            break;
          case "C":
            await draft("保留草稿");
            await p.fill("#secondary", "你好");
            await click("swap");
            assert.equal(await val("#secondary"), "你好");
            await click("pairSend");
            assert((await text("#other-scroll")).includes("你好"));
            await click("cross:other");
            assert.equal(await val("#draft"), "保留草稿");
            assert(await vis(".pending"));
            break;
          case "D":
            await click("mark:D");
            await click("asset:1");
            await click("citeRun:1");
            assert((await text(".pending")).includes("Linux"));
            await click("asset:2");
            await click("todo:2");
            assert((await text(".document")).includes("3 / 4"));
            break;
          case "E":
            await click("decide:0");
            assert.equal(await text(".letter h3"), "新版本封面");
            await click("inboxTab:1");
            await click("reopen");
            assert.equal(await text(".letter h3"), "安装包分发");
            break;
          case "F":
            await click("time:1");
            assert.equal(await val("#scrub"), "1");
            await click("citePast");
            assert.equal(await val("#scrub"), "4");
            assert((await text(".pending")).includes("压缩"));
            break;
          case "G": {
            const node = el('[data-node="2"]'),
              rect = await node.boundingBox();
            await p.mouse.move(rect.x + 12, rect.y + 20);
            await p.mouse.down();
            await p.mouse.move(rect.x + 60, rect.y + 42, { steps: 4 });
            await p.mouse.up();
            await p.waitForTimeout(100);
            assert((await node.boundingBox()).x > rect.x + 30);
            await click("zoom:1");
            await click("pinNode:1");
            assert(await vis(".nodepeek"));
            await click("visit:cover");
            assert((await text(".chatname")).includes("封面"));
            break;
          }
          case "H":
            await click("chooseMachine:1");
            await click("runLog");
            assert((await text(".loglines")).includes("42"));
            await click("askRun");
            assert((await text(".pending")).includes("Linux"));
            await click("minBench");
            assert(!(await vis(".machines")));
            break;
          case "I":
            await click("pageNext");
            await click("markPage");
            await click("savedPages");
            assert((await text(".pager")).includes("/ 2"));
            await click("pageList");
            assert(!(await vis(".pages")));
            break;
          case "J":
            await draft("等我确认。");
            await click("addDraft");
            await click("upDraft:2");
            assert.equal(
              await text(".draftrow:nth-child(2) .drafttext"),
              "等我确认。",
            );
            await click("sendSet");
            assert.equal(await p.locator(".draftrow").count(), 0);
            assert((await text("article")).includes("等我确认。"));
            break;
        }
        console.log("PASS", d);
      } catch (e) {
        console.log("FAIL", d, e.message);
        errors.push([d, e.message]);
      }
    }
  } finally {
    console.log("Errors:", JSON.stringify(errors));
    await browser.close();
    process.exitCode = errors.length ? 1 : 0;
  }
})();
