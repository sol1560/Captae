// web/events.ts 的测试：标签页看不见时断开事件连接，看得见了再连。
// 运行：node --test apps/desktop/src/web/events.test.mjs（Node 22.18 以上能直接读 .ts；不用装任何东西）
import assert from "node:assert/strict";
import { test } from "node:test";
import { createEventLink, DEFAULT_RETRY } from "./events.ts";

/** 假的世界：能改看不看得见，定时器手动拨 */
function world({ visible = true } = {}) {
  let vis = visible;
  let now = 0;
  let seq = 0;
  const timers = new Map();
  const listeners = new Set();
  /** 开过的每一条连接：{ h, closed } */
  const conns = [];
  const env = {
    visible: () => vis,
    onVisibility: (fn) => {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    setTimeout: (fn, ms) => {
      const id = ++seq;
      timers.set(id, { at: now + ms, fn });
      return id;
    },
    clearTimeout: (id) => timers.delete(id),
  };
  const open = (h) => {
    const c = { h, closed: false };
    conns.push(c);
    return {
      close: () => {
        c.closed = true;
      },
    };
  };
  return {
    env,
    open,
    conns,
    last: () => conns[conns.length - 1],
    live: () => conns.filter((c) => !c.closed).length,
    timers,
    listeners,
    show: () => {
      vis = true;
      [...listeners].forEach((f) => f());
    },
    hide: () => {
      vis = false;
      [...listeners].forEach((f) => f());
    },
    /** 往前拨 ms 毫秒，到点的定时器按时间顺序执行 */
    tick: (ms) => {
      const end = now + ms;
      for (;;) {
        const due = [...timers.entries()].filter(([, t]) => t.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
        if (!due) break;
        timers.delete(due[0]);
        now = due[1].at;
        due[1].fn();
      }
      now = end;
    },
  };
}

function setup(opts = {}, w = world(opts.world)) {
  const states = [];
  let resumes = 0;
  const link = createEventLink({
    open: w.open,
    env: w.env,
    onState: (s) => states.push(s),
    onOpen: () => resumes++,
    hideGrace: opts.hideGrace,
    retry: opts.retry,
  });
  return { w, link, states, resumes: () => resumes };
}

test("看得见时一开始就连，连上了是 open，第一次连上也叫 onOpen（启动快照到连上之间的事件没人收，要重新取一遍）", () => {
  const { w, link, states, resumes } = setup();
  link.start();
  assert.equal(link.state(), "connecting");
  assert.equal(w.conns.length, 1);
  w.last().h.onOpen();
  assert.equal(link.state(), "open");
  assert.deepEqual(states, ["connecting", "open"]);
  assert.equal(resumes(), 1);
});

test("看不见了马上断开，状态是 paused，不留连接也不留定时器", () => {
  const { w, link } = setup();
  link.start();
  w.last().h.onOpen();
  w.hide();
  assert.equal(link.state(), "paused");
  assert.equal(w.last().closed, true);
  assert.equal(w.live(), 0);
  assert.equal(w.timers.size, 0);
});

test("看得见了再连，连上以后再叫一次 onOpen", () => {
  const { w, link, resumes } = setup();
  link.start();
  w.last().h.onOpen();
  w.hide();
  w.show();
  assert.equal(link.state(), "connecting");
  assert.equal(w.conns.length, 2);
  assert.equal(resumes(), 1, "还没连上，不该再叫");
  w.last().h.onOpen();
  assert.equal(link.state(), "open");
  assert.equal(resumes(), 2);
  assert.equal(w.live(), 1, "同一时间只有一条连接");
});

test("一开始就看不见：先不连，看得见了才连，这是第一次连上、也叫 onOpen（在后台标签页里打开，过一阵才回来）", () => {
  const { w, link, resumes } = setup({ world: { visible: false } });
  link.start();
  assert.equal(link.state(), "paused");
  assert.equal(w.conns.length, 0);
  w.show();
  assert.equal(w.conns.length, 1);
  assert.equal(resumes(), 0, "还没连上，不该叫");
  w.last().h.onOpen();
  assert.equal(link.state(), "open");
  assert.equal(resumes(), 1);
});

test("看不见的那段时间不重连：过多久都没有新连接", () => {
  const { w, link } = setup();
  link.start();
  w.last().h.onOpen();
  w.hide();
  w.tick(10 * 60_000);
  assert.equal(w.conns.length, 1);
  assert.equal(link.state(), "paused");
});

test("故意断开的那条连接晚到的 onClose、onOpen 不理", () => {
  const { w, link, states } = setup();
  link.start();
  const first = w.last();
  first.h.onOpen();
  w.hide();
  first.h.onClose();
  first.h.onOpen();
  assert.equal(link.state(), "paused");
  assert.equal(w.timers.size, 0, "不该因为它安排重试");
  assert.deepEqual(states, ["connecting", "open", "paused"]);
});

test("看得见时连接自己断了：按间隔重试，间隔越来越长，用完了一直用最后一个", () => {
  const { w, link } = setup({ retry: [100, 200, 400] });
  link.start();
  w.last().h.onOpen();
  w.last().h.onClose();
  assert.equal(link.state(), "waiting");
  w.tick(99);
  assert.equal(w.conns.length, 1, "还没到点");
  w.tick(1);
  assert.equal(w.conns.length, 2);
  assert.equal(link.state(), "connecting");
  // 没连上又断了：第二次等 200
  w.last().h.onClose();
  w.tick(199);
  assert.equal(w.conns.length, 2);
  w.tick(1);
  assert.equal(w.conns.length, 3);
  // 第三次 400，第四次还是 400
  w.last().h.onClose();
  w.tick(400);
  assert.equal(w.conns.length, 4);
  w.last().h.onClose();
  w.tick(399);
  assert.equal(w.conns.length, 4);
  w.tick(1);
  assert.equal(w.conns.length, 5);
});

test("重试连上了：叫 onOpen，间隔从头算", () => {
  const { w, link, resumes } = setup({ retry: [100, 200, 400] });
  link.start();
  w.last().h.onOpen();
  w.last().h.onClose();
  w.tick(100);
  w.last().h.onClose();
  w.tick(200);
  w.last().h.onOpen();
  assert.equal(link.state(), "open");
  assert.equal(resumes(), 2, "第一次连上一次，重试连上一次");
  // 又断了：等的是第一个间隔 100，不是 400
  w.last().h.onClose();
  const n = w.conns.length;
  w.tick(100);
  assert.equal(w.conns.length, n + 1);
});

test("等着重试的时候看不见了：重试取消；回来马上连，不等间隔", () => {
  const { w, link } = setup({ retry: [5000] });
  link.start();
  w.last().h.onOpen();
  w.last().h.onClose();
  assert.equal(link.state(), "waiting");
  w.hide();
  assert.equal(link.state(), "paused");
  assert.equal(w.timers.size, 0);
  w.tick(60_000);
  assert.equal(w.conns.length, 1);
  w.show();
  assert.equal(w.conns.length, 2, "回来马上连");
  assert.equal(link.state(), "connecting");
});

test("等着重试的时候本来就看得见、又收到一次「看得见」：马上连，原来的重试不再多连一条", () => {
  const { w, link } = setup({ retry: [5000] });
  link.start();
  w.last().h.onOpen();
  w.last().h.onClose();
  w.show();
  assert.equal(w.conns.length, 2);
  w.tick(5000);
  assert.equal(w.conns.length, 2);
});

test("看不见时连接是服务器那头断的：算 paused，不重试", () => {
  // 先收到断开、后收到「看不见」的顺序也可能反过来：这里是页面已经看不见、但 onVisibility 还没通知到
  const w = world();
  const { link } = setup({}, w);
  link.start();
  w.last().h.onOpen();
  // 只改看不看得见，不通知
  w.env.visible = () => false;
  w.last().h.onClose();
  assert.equal(link.state(), "paused");
  assert.equal(w.timers.size, 0);
});

test("hideGrace：看不见以后等一会儿才断；这一会儿之内回来，连接不动、不再叫 onOpen", () => {
  const { w, link, resumes } = setup({ hideGrace: 3000 });
  link.start();
  w.last().h.onOpen();
  w.hide();
  assert.equal(link.state(), "open", "还在宽限里");
  w.tick(2000);
  w.show();
  w.tick(10_000);
  assert.equal(link.state(), "open");
  assert.equal(w.conns.length, 1);
  assert.equal(resumes(), 1, "只有第一次连上那一次");
  // 这次等够了
  w.hide();
  w.tick(3000);
  assert.equal(link.state(), "paused");
  assert.equal(w.last().closed, true);
});

test("stop：断开，不再听，不再重试；之后的事件都不理", () => {
  const { w, link } = setup({ retry: [100] });
  link.start();
  const c = w.last();
  c.h.onOpen();
  c.h.onClose();
  link.stop();
  assert.equal(link.state(), "idle");
  assert.equal(w.timers.size, 0);
  assert.equal(w.listeners.size, 0);
  w.tick(1000);
  w.show();
  c.h.onOpen();
  assert.equal(w.conns.length, 1);
  assert.equal(link.state(), "idle");
});

test("stop 以后能重新 start，重新开始的第一次连上也叫 onOpen", () => {
  const { w, link, resumes } = setup();
  link.start();
  w.last().h.onOpen();
  link.stop();
  link.start();
  w.last().h.onOpen();
  assert.equal(link.state(), "open");
  assert.equal(resumes(), 2);
});

test("同一条连接的 onOpen 晚到两次、断开以后才到：都不多叫", () => {
  const { w, link, resumes } = setup();
  link.start();
  const c = w.last();
  c.h.onOpen();
  w.hide();
  c.h.onOpen();
  assert.equal(resumes(), 1);
  assert.equal(link.state(), "paused");
});

test("start 叫两次只连一条", () => {
  const { w, link } = setup();
  link.start();
  link.start();
  assert.equal(w.conns.length, 1);
  assert.equal(w.listeners.size, 1);
});

test("默认的重试间隔从 1 秒起，最长 30 秒", () => {
  assert.equal(DEFAULT_RETRY[0], 1000);
  assert.equal(DEFAULT_RETRY[DEFAULT_RETRY.length - 1], 30_000);
});
