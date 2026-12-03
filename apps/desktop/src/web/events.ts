// 网页版的事件连接什么时候连、什么时候断（PLAN 第 3 节 A，验证 S6 的结论）。
// 界面靠一条 WebSocket 收服务器推来的事件（任务进度、素材库变了……）。在没人用就休眠、按用量计费的平台上（Cloudflare Containers），
// 页面开着这条连接，实例就一直不睡、一直计费。所以：
//   - 标签页看不见了（切到别的标签页、浏览器收起来、手机锁屏）就断开；
//   - 看得见了马上再连。断开那段时间的事件没收到，连上以后叫一次 onResume，让界面重新取一遍快照；
//   - 看得见的时候连接自己断了（服务器重启、网络抖了）：隔一会儿重试，间隔越来越长，连上了重新从短的开始；看不见的时候不重试。
// 下载在服务器上进行，和这条连接无关；有任务时实例不睡是服务器那头的事（Durable Object 的闹钟）。
//
// 这个文件不碰浏览器的任何东西（document、WebSocket、定时器都从外面传进来），所以能在 Node 里直接测：
//   node --test apps/desktop/src/web/events.test.mjs
// 浏览器里怎么接在 link.ts。第 1 阶段只有演示用的连接（link.ts 的 demoOpen）；真的 WebSocket 第 3 阶段接，换掉 open 就行，这里不用动。
// 写法上只用 Node 能直接去掉的类型标注（不用 enum、参数属性这类要编译的语法）。

/** 一条开着（或正在开）的连接：只要能关 */
export type Transport = { close(): void };

/** 开一条连接。连上了调 onOpen，断了（不管是谁断的）调 onClose。close() 以后不应该再调这两个；调了也会被忽略 */
export type Opener = (h: { onOpen(): void; onClose(): void }) => Transport;

/** 外面的世界：页面看不看得见、定时器。浏览器里是 document 和 window 的，测试里是假的 */
export type LinkEnv = {
  visible(): boolean;
  /** 看得见、看不见变了的时候叫一声；返回取消的函数 */
  onVisibility(fn: () => void): () => void;
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(id: unknown): void;
};

/** idle 还没开始 / 已经停了；connecting 正在连；open 连着；paused 页面看不见，故意断开的；waiting 连接断了，等着重试 */
export type LinkState = "idle" | "connecting" | "open" | "paused" | "waiting";

export type LinkOptions = {
  open: Opener;
  env: LinkEnv;
  /** 状态变了 */
  onState?: (s: LinkState) => void;
  /** 断过又连上了（不算第一次连上）：断开期间的事件没收到，该重新取一遍快照 */
  onResume?: () => void;
  /** 看不见以后等多久再断，毫秒。默认 0：马上断。手机上页面一到后台定时器就可能不走了，等一会儿再断不保险 */
  hideGrace?: number;
  /** 连接自己断了以后第几次重试等多久，毫秒；用完了一直用最后一个 */
  retry?: number[];
};

export type EventLink = {
  /** 开始：看得见就连，看不见就先不连 */
  start(): void;
  /** 停下：断开，不再听看不看得见，不再重试 */
  stop(): void;
  state(): LinkState;
};

export const DEFAULT_RETRY = [1000, 2000, 5000, 10_000, 30_000];

export function createEventLink(o: LinkOptions): EventLink {
  const retry = o.retry?.length ? o.retry : DEFAULT_RETRY;
  const grace = Math.max(0, o.hideGrace ?? 0);
  let state: LinkState = "idle";
  let conn: Transport | null = null;
  /** 每开一条连接换一个号：旧连接晚到的 onOpen / onClose 对不上号，不理 */
  let gen = 0;
  let tries = 0;
  /** 连上过没有：第一次连上不算「断过又连上」 */
  let opened = false;
  let retryTimer: unknown = null;
  let hideTimer: unknown = null;
  let offVisibility: (() => void) | null = null;
  let running = false;

  const set = (s: LinkState) => {
    if (s === state) return;
    state = s;
    o.onState?.(s);
  };
  const clear = (id: unknown) => {
    if (id != null) o.env.clearTimeout(id);
  };

  const drop = () => {
    gen++;
    const c = conn;
    conn = null;
    c?.close();
  };

  const connect = () => {
    clear(retryTimer);
    retryTimer = null;
    drop();
    const mine = gen;
    set("connecting");
    conn = o.open({
      onOpen: () => {
        if (mine !== gen || !running) return;
        tries = 0;
        set("open");
        const again = opened;
        opened = true;
        if (again) o.onResume?.();
      },
      onClose: () => {
        if (mine !== gen || !running) return;
        conn = null;
        gen++;
        // 看不见的时候断的：不重试，等看得见再连
        if (!o.env.visible()) return set("paused");
        set("waiting");
        const wait = retry[Math.min(tries, retry.length - 1)];
        tries++;
        retryTimer = o.env.setTimeout(() => {
          retryTimer = null;
          if (running && o.env.visible()) connect();
        }, wait);
      },
    });
  };

  const pause = () => {
    hideTimer = null;
    clear(retryTimer);
    retryTimer = null;
    drop();
    set("paused");
  };

  const onVisibility = () => {
    if (!running) return;
    if (o.env.visible()) {
      // 还没来得及断就回来了：当什么都没发生
      if (hideTimer != null) {
        clear(hideTimer);
        hideTimer = null;
        if (state === "open" || state === "connecting") return;
      }
      // 回来了：不等重试的间隔，马上连，间隔也从头算
      if (state === "open" || state === "connecting") return;
      tries = 0;
      connect();
      return;
    }
    if (state === "paused" || hideTimer != null) return;
    if (grace > 0) hideTimer = o.env.setTimeout(pause, grace);
    else pause();
  };

  return {
    start() {
      if (running) return;
      running = true;
      offVisibility = o.env.onVisibility(onVisibility);
      if (o.env.visible()) connect();
      else set("paused");
    },
    stop() {
      if (!running) return;
      running = false;
      offVisibility?.();
      offVisibility = null;
      clear(retryTimer);
      clear(hideTimer);
      retryTimer = hideTimer = null;
      drop();
      tries = 0;
      opened = false;
      set("idle");
    },
    state: () => state,
  };
}
