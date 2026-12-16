// Optional. Requires Playwright and Chromium only for verification; not for viewing.
const { chromium } = require("playwright");
const P = __dirname;
async function open(w = 1440, h = 900) {
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH || undefined,
  });
  const p = await browser.newPage({ viewport: { width: w, height: h } });
  let errs = [];
  p.on("pageerror", (e) => {
    console.log("ERROR", e);
    errs.push(e);
  });
  p.on("console", (x) => {
    if (x.type() === "error") {
      console.log(x.text());
      errs.push(x.text());
    }
  });
  return { browser, p, errs };
}
const assert = require("node:assert/strict");
(async () => {
  const { browser, p, errs } = await open();
  p.setDefaultTimeout(2200);
  let fails = 0;
  const click = async (cmd) =>
      p
        .locator('[data-do="' + cmd + '"]')
        .filter({ visible: true })
        .first()
        .click(),
    has = async (sel) => p.locator(sel).first().isVisible(),
    q = (s) => p.locator(s).first();
  const scene = async (k) => {
    await click("scene");
    await click("view:" + k);
  };
  try {
    for (const d of "ABCDEFGHIJ")
      try {
        await p.goto(
          require("url").pathToFileURL(P + "/index.html").href + "?design=" + d,
        );
        for (const [width, height] of [
          [1920, 1080],
          [1440, 900],
          [2560, 1440],
          [1366, 768],
        ]) {
          await p.setViewportSize({ width, height });
          for (const dark of [false, true]) {
            if (
              (await p.evaluate(() =>
                document.body.classList.contains("dark"),
              )) !== dark
            )
              await click("theme");
            const issues = await p.evaluate(() => {
              const bad = [],
                rect = (s) => $(s)?.getBoundingClientRect();
              for (const s of [
                "body",
                "#app",
                "#left",
                "#right",
                "main",
                "#scroll",
                ".compose",
                ".tabs",
                ".hostlist",
                "#studio",
                ".tabbody",
              ])
                if ($(s) && $(s).scrollWidth > $(s).clientWidth + 3)
                  bad.push([
                    s,
                    "overflow",
                    $(s).scrollWidth - $(s).clientWidth,
                  ]);
              if (
                rect(".compose").bottom > innerHeight + 1 ||
                rect(".line:last-child").bottom > rect(".compose").top
              )
                bad.push("overlap");
              if (
                !$(".face.large .mo-always, .face.small .mo-always") ||
                !document.getAnimations().length
              )
                bad.push("motion");
              if ([...document.images].some((i) => !i.naturalWidth))
                bad.push("image");
              if ($$(".icon").some((el) => !el.childElementCount))
                bad.push("icon");
              if (
                rect(".floatname").height &&
                rect(".date").top < rect(".floatname").bottom - 2
              )
                bad.push([
                  "date",
                  rect(".date").top,
                  rect(".floatname").bottom,
                ]);
              return bad;
            });
            assert.deepEqual(
              issues,
              [],
              `${d} ${width} dark=${dark}: ${JSON.stringify(issues)}`,
            );
          }
        }
        await click("theme");
        if (await has("#right")) await p.locator(".portrait .large").click();
        await p.locator(".floatname").click();
        assert(await has("#right"));
        await click("tab:1");
        assert(await has(".task"));
        await click("tab:2");
        await click("memo:0");
        await q("#value").fill("请使用中文。");
        await click("submit");
        assert((await p.textContent(".memo")).includes("请使用中文"));
        await click("tab:3");
        await click("identity");
        await click("submit");
        await click("tab:0");
        await click("chat:rich");
        assert(await has("table"));
        assert(await has("pre"));
        await click("chat:main");
        await click("new");
        await q("#draft").fill("你好");
        await p.keyboard.press("Enter");
        assert(await has(".typing"));
        await p.waitForSelector(".typing", { state: "hidden", timeout: 2700 });
        assert.equal(await p.locator(".bubble").count(), 3);
        await click("chat:main");
        await q("#draft").fill("草稿 - " + d);
        await click("tab:1");
        await click("code:1");
        assert(await has(".inspect"));
        await click("git:1");
        await q("#draft").fill("项目草稿");
        await click("left");
        assert(await has("#left.mini"));
        await p.locator(".brandbtn").click();
        assert.equal(await q("#draft").inputValue(), "草稿 - " + d);
        assert(await has(".task"));
        if (await has("#left.mini")) await click("left");
        await p.locator('.session[data-do="code:1"]').click();
        assert.equal(await q("#draft").inputValue(), "项目草稿");
        assert(await has(".inspect details"));
        await p.locator(".brandbtn").click();
        await scene("first");
        assert.equal(await p.locator(".bubble").count(), 2);
        await scene("life");
        assert(await has(".group"));
        await scene("past");
        await click("older");
        assert(await has(".unread"));
        await scene("ask");
        await click("answer:5:0");
        await scene("work");
        await click("receive");
        assert((await p.textContent("article")).includes("覆盖升级都通过"));
        await scene("main");
        await click("photo:3");
        await click("close");
        await q(".bubble").click({ button: "right" });
        await click("reply:1");
        assert(await has(".pending"));
        await click("clear");
        await click("hide");
        assert(!(await has("#studio")));
        await p.keyboard.press("Escape");
        assert(await has("#studio"));
        await p.keyboard.press("ArrowRight");
        assert(!(await p.title()).startsWith(d));
        console.log("pass", d);
      } catch (e) {
        fails++;
        console.log("fail", d, e.message.slice(0, 740));
        console.log("URL", p.url());
      }
  } finally {
    await browser.close();
    console.log({ fails, errs: errs.length });
    process.exitCode = errs.length + fails;
  }
})();
