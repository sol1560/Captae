// web/longcall.ts 的测试：时间长的命令被中间的代理掐断以后，跟着后台任务把结果等回来。
// 运行：node --test apps/desktop/src/web/longcall.test.mjs（Node 22.18 以上能直接读 .ts；不用装任何东西）
import assert from "node:assert/strict";
import { test } from "node:test";
import { createLongCalls, FIND_EVERY_MS, FIND_TRIES, fromProxy, LONG, NO_TASK_MS } from "./longcall.ts";

/** 假的世界：定时器手动拨，看不看得见能改，素材库里有什么能改 */
function world() {
  let now = 0;
  let seq = 0;
  const timers = new Map();
  const w = {
    hidden: false,
    /** 素材库里最新的几条（新的在前） */
    library: [],
    asked: 0,
    timers,
    env: {
      setTimeout: (fn, ms) => {
        const id = ++seq;
        timers.set(id, { at: now + ms, fn });
        return id;
      },
      clearTimeout: (id) => timers.delete(id),
      hidden: () => w.hidden,
      recent: async () => {
        w.asked++;
        return w.library;
      },
    },
    /** 往前拨 ms 毫秒，到点的定时器按时间顺序执行；每执行一个让等着的 Promise 先走完 */
    tick: async (ms) => {
      const end = now + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (!due) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].fn();
        await flush();
      }
      now = end;
    },
  };
  return w;
}

/** 让已经能走的 Promise 都走完 */
const flush = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

/** 一次调用的结果：还在等 / 成了 / 没成 */
function watch(p) {
  const r = { st: "wait", v: undefined, e: undefined };
  p.then(
    (v) => Object.assign(r, { st: "ok", v }),
    (e) => Object.assign(r, { st: "err", e }),
  );
  return r;
}

const FAIL = new Error("连不上 Captae 服务器");
const run = (id, kind, assetId, more = {}) => ({ id, kind, assetId, st: "run", pct: 10, ...more });

/** 连着、对过快照的一套 */
function online(w = world()) {
  const c = createLongCalls(w.env);
  c.link(true);
  c.snapshot([]);
  return { w, c };
}

test("表：命令、任务种类、挂在哪条素材上", () => {
  const got = Object.fromEntries(Object.entries(LONG).map(([k, v]) => [k, [v.kind, !!v.asset, v.shape ?? ""]]));
  assert.deepEqual(got, {
    install_whisper: ["setup", false, ""],
    task_convert: ["convert", true, "file"],
    task_subtitle: ["subtitle", true, ""],
    task_trim: ["trim", true, "file"],
    task_cut_lines: ["trim", true, "file"],
    task_concat: ["concat", true, "file"],
    task_export_edl: ["export", true, "export"],
    categorize_propose: ["categorize", false, ""],
    categorize_rest: ["categorize", false, ""],
  });
  assert.equal(LONG.task_convert.asset({ id: 7 }), 7);
  assert.equal(LONG.task_cut_lines.asset({ lines: [{ id: 3, start: 1, end: 2 }, { id: 9 }] }), 3, "剪出句子：挂在第一句的素材上");
  assert.equal(LONG.task_concat.asset({ ids: [5, 6] }), 5, "拼接：挂在第一段上");
  assert.equal(LONG.task_cut_lines.asset({}), undefined);
});

test("哪些回应算「中间的代理回的」：不带 X-Captae-Code 的 408 和 5xx", () => {
  for (const s of [408, 502, 503, 504, 520, 522, 524]) assert.equal(fromProxy(s, false), true, String(s));
  // 服务器自己带着代码回的，哪怕是 5xx，也是它明确的答复
  for (const s of [400, 403, 500, 503]) assert.equal(fromProxy(s, true), false, String(s));
  // 别的 4xx 不管谁回的都是没接这个请求
  for (const s of [400, 403, 404, 409, 413, 415, 429]) assert.equal(fromProxy(s, false), false, String(s));
});

test("不是时间长的命令：照原来的报错", async () => {
  const { c } = online();
  const r = watch(c.recover("library_count", {}, c.mark(), FAIL));
  await flush();
  assert.equal(r.e, FAIL);
});

test("有对得上、还在跑的任务：等它结束，成了用任务的 result 当返回值", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  const r = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  await flush();
  assert.equal(r.st, "wait");
  assert.equal(c.waiting(), 1);
  c.task(run(4, "subtitle", 7, { pct: 60 }));
  await flush();
  assert.equal(r.st, "wait");
  c.task({ id: 4, kind: "subtitle", assetId: 7, st: "ok", result: { path: "/data/a.srt", cues: 12 } });
  await flush();
  assert.equal(r.st, "ok");
  assert.deepEqual(r.v, { path: "/data/a.srt", cues: 12 });
  assert.equal(c.waiting(), 0);
});

test("任务没成：用它的 err；被取消的是 CANCELLED（和服务器直接回的一样）", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  c.task(run(5, "setup", null));
  const a = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  const b = watch(c.recover("install_whisper", {}, mark, FAIL));
  c.task({ id: 4, kind: "subtitle", assetId: 7, st: "err", err: "这个视频没有字幕" });
  c.task({ id: 5, kind: "setup", st: "cancel", err: "CANCELLED" });
  await flush();
  assert.equal(a.e.message, "这个视频没有字幕");
  assert.equal(b.e.message, "CANCELLED");
});

test("请求断掉之前任务就已经做完了（事件先到）：直接用它的结果", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(4, "categorize", null));
  c.task({ id: 4, kind: "categorize", st: "ok", result: { filed: 3, none: 1 } });
  const r = watch(c.recover("categorize_rest", {}, mark, FAIL));
  await flush();
  assert.deepEqual(r.v, { filed: 3, none: 1 });
});

test("没有对得上的任务（连着、对过快照）：马上照原来的报错", async () => {
  const { w, c } = online();
  c.task(run(3, "convert", 7));
  const mark = c.mark();
  // 调用之前就在跑的同类任务（别处发起的）不算；别的素材、别的种类也不算
  c.task(run(3, "convert", 7, { pct: 50 }));
  c.task(run(4, "convert", 8));
  c.task(run(5, "trim", 7));
  c.task(run(6, "categorize", null));
  const r = watch(c.recover("task_convert", { id: 7 }, mark, FAIL));
  await flush();
  assert.equal(r.e, FAIL);
  assert.equal(w.timers.size, 0);
});

test("调用以后出现了两个对得上的：认先出现的那个（编号小的）", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(9, "subtitle", 7));
  c.task(run(8, "subtitle", 7));
  const r = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  c.task({ id: 9, kind: "subtitle", assetId: 7, st: "ok", result: "后一个" });
  await flush();
  assert.equal(r.st, "wait");
  c.task({ id: 8, kind: "subtitle", assetId: 7, st: "ok", result: "先一个" });
  await flush();
  assert.equal(r.v, "先一个");
});

test("事件连接断着（标签页看不见）：重连以后快照里还有它就接着等，等到结束事件", async () => {
  const { w, c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  w.hidden = true;
  c.link(false);
  const r = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  await flush();
  assert.equal(r.st, "wait");
  await w.tick(60 * 60_000);
  assert.equal(r.st, "wait", "看不见的时候等多久都不算");
  w.hidden = false;
  c.poke();
  c.link(true);
  c.snapshot([run(4, "subtitle", 7, { pct: 80 })]);
  await flush();
  assert.equal(r.st, "wait");
  c.task({ id: 4, kind: "subtitle", assetId: 7, st: "ok", result: 1 });
  await flush();
  assert.equal(r.v, 1);
});

test("事件连接断着的那阵子里任务结束了（重连以后的快照里没有它，结果不知道）：照原来的报错", async () => {
  const { w, c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  w.hidden = true;
  c.link(false);
  const r = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  await flush();
  assert.equal(r.st, "wait");
  w.hidden = false;
  c.link(true);
  c.snapshot([run(6, "convert", 2)]);
  await flush();
  assert.equal(r.e, FAIL);
});

test("快照里带着已经结束的任务（以后后端要是这样给）：当成它的结束事件", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  c.link(false);
  const r = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  c.link(true);
  c.snapshot([{ id: 4, kind: "subtitle", assetId: 7, st: "ok", result: "成了" }]);
  await flush();
  assert.equal(r.v, "成了");
});

test("任务开始的事件没收到（点完就切走了）：等下一份快照，里面有就跟着它", async () => {
  const w = world();
  const c = createLongCalls(w.env);
  c.link(true);
  c.snapshot([run(2, "convert", 1)]);
  const mark = c.mark();
  w.hidden = true;
  c.link(false);
  const r = watch(c.recover("task_export_edl", { id: 7 }, mark, FAIL));
  await flush();
  assert.equal(r.st, "wait");
  assert.equal(w.timers.size, 0, "看不见时不计时");
  w.hidden = false;
  c.poke();
  c.link(true);
  c.snapshot([run(2, "convert", 1), run(5, "export", 7)]);
  await flush();
  assert.equal(r.st, "wait");
  w.library = [{ id: 31, path: "/data/Movies/a 片段.mp4" }];
  c.task({ id: 5, kind: "export", assetId: 7, st: "ok", result: { files: ["/data/Movies/a 片段.mp4"], secs: 12.5, ranges: [[1, 13.5]] } });
  await flush();
  assert.deepEqual(r.v, { assetId: 31, assetIds: [31], path: "/data/Movies/a 片段.mp4", paths: ["/data/Movies/a 片段.mp4"], files: 1, secs: 12.5, ranges: [[1, 13.5]] });
});

test("没有对得上的任务、事件连接又一直连不上：看得见的时候最多等 NO_TASK_MS，然后照原来的报错", async () => {
  const w = world();
  const c = createLongCalls(w.env);
  const r = watch(c.recover("task_convert", { id: 7 }, c.mark(), FAIL));
  await flush();
  assert.equal(r.st, "wait");
  await w.tick(NO_TASK_MS - 1);
  assert.equal(r.st, "wait");
  await w.tick(1);
  assert.equal(r.e, FAIL);
  assert.equal(c.waiting(), 0);
});

test("等快照的时候来了一份、里面没有对得上的：不再等", async () => {
  const w = world();
  const c = createLongCalls(w.env);
  const r = watch(c.recover("task_convert", { id: 7 }, c.mark(), FAIL));
  c.link(true);
  await flush();
  assert.equal(r.st, "wait", "刚连上，还没对过快照");
  c.snapshot([]);
  await flush();
  assert.equal(r.e, FAIL);
  assert.equal(w.timers.size, 0);
});

test("快照取不到：没有任务可跟的不再等，跟着任务的接着等", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  c.link(false);
  const a = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  const b = watch(c.recover("task_convert", { id: 9 }, mark, FAIL));
  c.snapshotFailed();
  await flush();
  assert.equal(a.st, "wait");
  assert.equal(b.e, FAIL);
});

test("快照比事件旧：去取快照以后才收到的「做完了」不被快照盖掉；那以后才开始的任务不算「不见了」", async () => {
  const { c } = online();
  const mark = c.mark();
  c.task(run(4, "subtitle", 7));
  const a = watch(c.recover("task_subtitle", { id: 7 }, mark, FAIL));
  const since = c.stamp();
  // 快照在路上的时候：4 做完了，5 才开始
  c.task({ id: 4, kind: "subtitle", assetId: 7, st: "ok", result: "成了" });
  c.task(run(5, "convert", 9));
  const b = watch(c.recover("task_convert", { id: 9 }, mark, FAIL));
  // 快照是这两件事之前生成的：4 还在跑，没有 5
  c.snapshot([run(4, "subtitle", 7)], since);
  await flush();
  assert.equal(a.v, "成了");
  assert.equal(b.st, "wait", "5 是去取快照以后才开始的，不能当成已经结束");
});

test("转换、剪片段、拼接：任务给的是输出路径，等它入库以后按路径认素材编号", async () => {
  const { w, c } = online();
  const mark = c.mark();
  c.task(run(4, "convert", 7));
  const r = watch(c.recover("task_convert", { id: 7, format: "MP4" }, mark, FAIL));
  c.task({ id: 4, kind: "convert", assetId: 7, st: "ok", result: "/data/Movies/a.mp4" });
  await flush();
  assert.equal(r.st, "wait", "还没入库");
  assert.equal(w.asked, 1);
  w.library = [{ id: 40, path: "/data/Movies/b.mp4" }, { id: 39, path: "/data/Movies/a.mp4" }, { id: 12, path: "/data/Movies/a.mp4" }];
  await w.tick(FIND_EVERY_MS);
  assert.deepEqual(r.v, { path: "/data/Movies/a.mp4", assetId: 39 }, "同一个路径取最新的那条");
  assert.equal(w.asked, 2);
});

test("一直没等到入库：不带素材编号，照样算成了", async () => {
  const { w, c } = online();
  const mark = c.mark();
  c.task(run(4, "trim", 7));
  const r = watch(c.recover("task_cut_lines", { lines: [{ id: 7, start: 1, end: 2 }] }, mark, FAIL));
  c.task({ id: 4, kind: "trim", assetId: 7, st: "ok", result: "/data/Movies/c.mp4" });
  await flush();
  await w.tick(FIND_EVERY_MS * FIND_TRIES);
  assert.deepEqual(r.v, { path: "/data/Movies/c.mp4", assetId: undefined });
  assert.equal(w.asked, FIND_TRIES);
});

test("按方案导出几段：每段各认各的编号，没认到的不进 assetIds", async () => {
  const { w, c } = online();
  const mark = c.mark();
  c.task(run(4, "export", 7));
  const r = watch(c.recover("task_export_edl", { id: 7, opts: { join: false } }, mark, FAIL));
  w.library = [{ id: 51, path: "/d/2.mp4" }, { id: 50, path: "/d/1.mp4" }];
  c.task({ id: 4, kind: "export", assetId: 7, st: "ok", result: { files: ["/d/1.mp4", "/d/2.mp4", "/d/3.mp4"], secs: 30, ranges: [] } });
  await flush();
  await w.tick(FIND_EVERY_MS * FIND_TRIES);
  assert.deepEqual(r.v, { assetId: 50, assetIds: [50, 51], path: "/d/1.mp4", paths: ["/d/1.mp4", "/d/2.mp4", "/d/3.mp4"], files: 3, secs: 30, ranges: [] });
});
