// player/edl.ts 的测试：按字幕改剪辑方案的换算要和核心库算的一样（同一组例子：crates/captae-core/src/edl_cases.json，
// 核心库那边是 edl.rs 的 shared_cases）；撤销 / 重做。
// 运行：node --test apps/desktop/src/pages/library/player/edl.test.mjs（Node 22.18 以上能直接读 .ts；不用装任何东西）
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { change, cutLines, keepLines, lineKept, newHistory, NO_EDL, redo, restoreLine, sameEdl, subtract, undo } from "./edl.ts";

const cases = JSON.parse(readFileSync(new URL("../../../../../../crates/captae-core/src/edl_cases.json", import.meta.url), "utf8")).cases;
const r6 = (x) => Math.round(x * 1e6) / 1e6;

test("和核心库共用的例子", () => {
  assert.ok(cases.length >= 12);
  for (const c of cases) {
    const all = c.all.map(([start, end]) => ({ start, end }));
    const got =
      c.op === "cut"
        ? cutLines(c.dur, c.edl, c.lines, all)
        : c.op === "keep"
          ? keepLines(c.dur, c.edl, c.lines, all)
          : restoreLine(
              c.dur,
              c.edl,
              all.find((l) => l.start === c.lines[0]),
            );
    assert.deepEqual(
      got.segments.map((s) => [r6(s.start), r6(s.end)]),
      c.want.segments,
      `${c.name}：留下的段`,
    );
    assert.deepEqual(got.cut, c.want.cut, `${c.name}：删掉的句子`);
    assert.deepEqual(
      got.segments.map((s) => s.id),
      got.segments.map((_, i) => i + 1),
      `${c.name}：编号从 1 排`,
    );
  }
});

test("减一截：剩下的小截不要，没碰到的段原样", () => {
  const L = [
    { id: 4, start: 20, end: 30 },
    { id: 2, start: 0, end: 10 },
  ];
  assert.deepEqual(subtract(L, 12, 15), [L[1], L[0]], "没碰到：只是按时间排好");
  assert.deepEqual(subtract(L, 5, 25), [
    { id: 2, start: 0, end: 5 },
    { id: 0, start: 25, end: 30 },
  ]);
  assert.deepEqual(subtract(L, 0.1, 29.9), [], "两头剩下的都不到 0.2 秒");
  assert.deepEqual(subtract(L, 8, 8), [L[1], L[0]], "空的范围");
});

test("这一句还在不在留下的段里", () => {
  assert.equal(lineKept([], { start: 5, end: 6 }), true, "没标过段：都在");
  const L = [{ id: 1, start: 10, end: 20 }];
  assert.equal(lineKept(L, { start: 19, end: 21 }), true);
  assert.equal(lineKept(L, { start: 20, end: 21 }), false);
});

const seg = (id, start, end) => ({ id, start, end });
const edl = (...segments) => ({ ...NO_EDL, segments });

test("撤销、重做：拖动中的不进历史，松手才算一步", () => {
  let h = newHistory(NO_EDL);
  // 拖出一段：一路在变
  h = change(h, edl(seg(1, 3, 4)), { live: true });
  h = change(h, edl(seg(1, 3, 6)), { live: true });
  assert.equal(h.undo.length, 0);
  assert.equal(h.now.segments[0].end, 6, "界面上看到的是拖到的地方");
  // 松手
  h = change(h, edl(seg(1, 3, 8)));
  assert.equal(h.undo.length, 1);
  // 再标一段
  h = change(h, edl(seg(1, 3, 8), seg(2, 20, 30)));
  assert.equal(h.undo.length, 2);
  // 撤销两次回到空的，再重做一次
  h = undo(h);
  assert.deepEqual(h.now.segments, [seg(1, 3, 8)]);
  h = undo(h);
  assert.deepEqual(h.now.segments, []);
  assert.equal(undo(h), h, "没有可撤销的了");
  h = redo(h);
  assert.deepEqual(h.now.segments, [seg(1, 3, 8)]);
  // 撤销以后又改了：重做的那一支作废
  h = change(h, edl(seg(1, 3, 9)));
  assert.equal(h.redo.length, 0);
  assert.equal(redo(h), h);
});

test("撤销、重做：没变的不记；拖了一半又放回原处不记", () => {
  let h = newHistory(edl(seg(1, 3, 8)));
  h = change(h, edl(seg(1, 3, 8)));
  assert.equal(h.undo.length, 0);
  h = change(h, edl(seg(1, 3, 5)), { live: true });
  h = change(h, edl(seg(1, 3, 8)));
  assert.equal(h.undo.length, 0);
  assert.ok(sameEdl(h.now, edl(seg(1, 3, 8))));
});

test("撤销、重做：把手上连着按方向键并成一步", () => {
  let h = newHistory(edl(seg(1, 3, 8)));
  h = change(h, edl(seg(1, 3.04, 8)), { tag: "1:start", at: 1000 });
  h = change(h, edl(seg(1, 3.08, 8)), { tag: "1:start", at: 1200 });
  h = change(h, edl(seg(1, 3.12, 8)), { tag: "1:start", at: 1400 });
  assert.equal(h.undo.length, 1, "连着按的并成一步");
  // 换了一端、或者隔了一会儿：另算一步
  h = change(h, edl(seg(1, 3.12, 8.04)), { tag: "1:end", at: 1500 });
  h = change(h, edl(seg(1, 3.12, 8.08)), { tag: "1:end", at: 5000 });
  assert.equal(h.undo.length, 3);
  h = undo(undo(undo(h)));
  assert.deepEqual(h.now.segments, [seg(1, 3, 8)]);
});
