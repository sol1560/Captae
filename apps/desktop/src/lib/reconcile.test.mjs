// lib/reconcile.ts 的测试：事件连接重连以后，拿快照里还在跑的后台任务对一遍页面记着的。
// 运行：node --test apps/desktop/src/lib/reconcile.test.mjs（Node 22.18 以上能直接读 .ts；不用装任何东西）
import assert from "node:assert/strict";
import { test } from "node:test";
import { reconcileTasks } from "./reconcile.ts";

const task = (id, st, more = {}) => ({ id, kind: "convert", title: "t", pct: st === "run" ? 40 : 100, st, ...more });
const byId = (...list) => Object.fromEntries(list.map((x) => [x.id, x]));

test("快照里有的换成快照里的（进度、步骤以快照为准）", () => {
  const mine = byId(task(1, "run", { pct: 10 }));
  const now = task(1, "run", { pct: 80, note: "快好了" });
  const r = reconcileTasks(mine, [now]);
  assert.deepEqual(r.tasks, { 1: now });
  assert.deepEqual(r.gone, []);
});

test("页面记着还在跑、快照里已经没有的：去掉，放进 gone", () => {
  const stuck = task(1, "run");
  const r = reconcileTasks(byId(stuck, task(2, "run")), [task(2, "run", { pct: 55 })]);
  assert.deepEqual(Object.keys(r.tasks), ["2"]);
  assert.equal(r.tasks[2].pct, 55);
  assert.deepEqual(r.gone, [stuck]);
});

test("已经结束的记录（ok / err / cancel）照旧留着，快照里没有也不动", () => {
  const ok = task(1, "ok", { result: { path: "/a.mp4" } });
  const err = task(2, "err", { err: "坏了" });
  const cancel = task(3, "cancel", { err: "CANCELLED" });
  const r = reconcileTasks(byId(ok, err, cancel), []);
  assert.deepEqual(r.tasks, { 1: ok, 2: err, 3: cancel });
  assert.deepEqual(r.gone, []);
});

test("页面没见过、快照里在跑的（别处发起的、断开那阵子里开始的）：加进来", () => {
  const fresh = task(9, "run", { kind: "store", assetId: 5 });
  const r = reconcileTasks({}, [fresh]);
  assert.deepEqual(r.tasks, { 9: fresh });
  assert.deepEqual(r.gone, []);
});

test("旧后端的快照里没有 tasks：当空，记着在跑的去掉、结束的留着", () => {
  for (const none of [undefined, null]) {
    const r = reconcileTasks(byId(task(1, "run"), task(2, "ok")), none);
    assert.deepEqual(Object.keys(r.tasks), ["2"]);
    assert.deepEqual(r.gone.map((x) => x.id), [1]);
  }
});

test("不改传进来的那一份", () => {
  const mine = byId(task(1, "run"), task(2, "ok"));
  const copy = structuredClone(mine);
  reconcileTasks(mine, []);
  assert.deepEqual(mine, copy);
});
