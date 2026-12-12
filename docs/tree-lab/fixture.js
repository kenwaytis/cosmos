// Same IDs and parent links in all six views. No network, storage or model calls.
const kinds = { user: "你", assistant: "模型", thought: "思考", call: "工具调用", tool: "工具结果" };
let nodes, head, selected;
function add(parent, kind, text, extra = {}) {
  const id = nodes.length,
    n = { id, parent, kind, text, children: [], ...extra };
  nodes.push(n);
  nodes[parent].children.push(id);
  return id;
}
function path(id) {
  const list = [];
  while (id) {
    list.push(nodes[id]);
    id = nodes[id].parent;
  }
  return list.reverse();
}
function fixture(scale) {
  nodes = [{ id: 0, children: [] }];
  let p = 0;
  function step(kind, text, extra) {
    p = add(p, kind, text, extra);
    return p;
  }
  step("user", "指南针在负角度下方向错了，先定位原因。");
  step("thought", "先看角度归一化，再确认边界输入。");
  step("call", "read　src/lib.rs");
  step("tool", "第 18 行　let heading = angle % 360;");
  step("assistant", "Rust 取余保留被除数的符号。−90° 得到 −90，而不是期望的 270°。");
  step("user", "补一个回归测试，验证这个判断。");
  step("call", "shell　cargo test negative_heading");
  const split = step("tool", "断言失败　left: −90　right: 270", { failed: true });
  step("assistant", "已复现。可以统一使用欧几里得余数，或者只在渲染层修正。");
  const choice = p;
  step("user", "统一在核心层修复。", { label: "核心层修正" });
  step("thought", "使用 rem_euclid，顺便验证多圈旋转。");
  step("call", "edit　src/lib.rs:18");
  step("tool", "− angle % 360\n+ angle.rem_euclid(360)");
  step("call", "shell　cargo test -q");
  step("tool", "12 passed · 0 failed　418 ms");
  head = step("assistant", "已修复负角度和多圈旋转，12 项测试全部通过。");
  if (scale !== "linear") {
    p = choice;
    step("user", "只改显示层，保持原 API。", { label: "渲染层兼容" });
    step("call", "read　src/render.rs");
    const nested = step("tool", "draw_arrow(heading.to_radians())");
    step("assistant", "三角函数本来就接受负角度。只改显示层不能修复导出的数值。");
    p = nested;
    step("user", "那就对导出的值单独处理。", { label: "导出时规范化" });
    step("thought", "需要同时检查 CSV 和 JSON。");
    step("call", "read　src/export.rs");
    step("tool", "没有找到文件 src/export.rs", { failed: true });
    step("assistant", "当前项目没有独立的导出模块，先保留这个方向。");
    p = split;
    step("user", "先不改代码，记录边界条件。", { label: "测试矩阵" });
    step("assistant", "建议覆盖 −721、−360、−90、0、360 和 721 度。");
  }
  if (scale === "large") {
    for (let branch = 0; branch < 120; branch++) {
      p = choice;
      const topic = ["角度换算", "像素对齐", "坐标变换", "航向校准"][branch % 4];
      step("user", `检查 ${topic} 的第 ${branch + 1} 组样本。`, { label: `${topic} · ${branch + 1}` });
      for (let j = 0; j < 3 + (branch % 5); j++) {
        step("thought", "检查基准值和渲染结果是否一致。");
        step("call", `shell　cargo test case_${branch}_${j}`);
        const failed = (branch + j) % 13 === 0;
        step("tool", failed ? "误差超限　0.32°" : "通过　误差 < 0.01°", { failed });
      }
      step("assistant", `${topic}样本 ${branch + 1} 已完成检查。`);
    }
  }
  selected = scale === "linear" ? head : 20;
}
