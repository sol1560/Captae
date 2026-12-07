// 网页版：时间长的命令被中间的代理掐断以后，跟着后台任务把结果等回来。
// 转换、生成字幕、导出这类命令是一条到做完才回应的 HTTP 请求，期间一个字节都不发。Nginx 的 proxy_read_timeout 默认 60 秒，
// Cloudflare 的代理和 Tunnel 等源站回应最多 100 秒：到点就回 504 / 524，或者干脆把连接断了。服务器那头照常做完、放进素材库，
// 页面却当成失败，用户再点一次就多出一份。所以这类命令的请求不是被服务器明确拒绝时先不算失败：
//   - 找这次调用之后开始、种类和素材对得上的后台任务（任务事件和启动快照里的，和界面上的进度是同一批）；
//   - 还在跑：等它结束。成了用任务最后的 result 换成这条命令的返回值，没成用它的 err（被取消的是 CANCELLED，和原来一样）；
//   - 没有这样的任务、或者事件连接断着的那阵子里它结束了（重连以后的快照里没有它，结果不知道）：照原来的报错。
// 桌面端（Tauri 的 invoke）没有这回事，不走这里。
//
// 这个文件不碰浏览器的任何东西（定时器、查素材库都从外面传进来），所以能在 Node 里直接测：
//   node --test apps/desktop/src/web/longcall.test.mjs
// 怎么接在 bridge.ts 的 invoke 和 openEvents 里。写法上只用 Node 能直接去掉的类型标注（同 events.ts）。

/** 后台任务里这里用得到的几样（lib/types.ts 的 TaskStatus） */
export type TaskLite = { id: number; kind: string; assetId?: number | null; st: "run" | "ok" | "err" | "cancel"; result?: unknown; err?: string | null };

type Args = Record<string, unknown>;

/** 一条时间长的命令：它起的后台任务是哪一种、挂在哪条素材上，任务的 result 怎么换成命令的返回值 */
export type LongSpec = {
  /** 任务种类（task 事件的 kind） */
  kind: string;
  /** 任务挂在哪条素材上（从命令的参数里取）。没有这一项的是不带素材的任务 */
  asset?: (a: Args) => unknown;
  /** 命令的返回值比任务的 result 多了「放进素材库以后的素材编号」的：
   *  file = 任务给的是输出文件的路径，命令回 {path, assetId}；
   *  export = 任务给的是 {files: 路径[], secs, ranges}，命令回 {assetId, assetIds, path, paths, files: 个数, secs, ranges}。
   *  没有这一项的，任务的 result 就是命令的返回值 */
  shape?: "file" | "export";
};

const id = (a: Args) => a.id;

/** 时间长的命令。对着核心库 crates/captae-core/src/ops/ 里用 run_task 的命令核过（2026-12-08），只列网页版调得到的（captae-api 的 table.rs）：
 *
 *  | 命令               | ops 里的函数          | 任务种类    | 挂在哪条素材上    | 任务的 result → 命令的返回值                 |
 *  | install_whisper    | app::install_whisper  | setup       | 不带              | 一样                                         |
 *  | task_convert       | tasks::convert        | convert     | id                | 输出路径 → {path, assetId}（做完才入库）     |
 *  | task_subtitle      | tasks::subtitle       | subtitle    | id                | 一样（嵌字幕的新素材在任务里就入库了）       |
 *  | task_trim          | tasks::trim           | trim        | id                | 输出路径 → {path, assetId}                   |
 *  | task_cut_lines     | tasks::cut_lines      | trim        | 第一句的素材      | 输出路径 → {path, assetId}                   |
 *  | task_concat        | tasks::concat         | concat      | 第一段            | 输出路径 → {path, assetId}                   |
 *  | task_export_edl    | edit::export_edl      | export      | id                | {files, secs, ranges} → 加上素材编号那几样   |
 *  | categorize_propose | category::propose     | categorize  | 不带              | 一样                                         |
 *  | categorize_rest    | category::rest        | categorize  | 不带              | 一样                                         |
 *
 *  不在表里的：preset_trial 马上就回（任务在后台另起）；task_music_add、music_pack_install、library_share 只有桌面端有；
 *  sub_check、engine_update、llm_test、proxy_test 也可能慢，但它们不是后台任务，没有任务可以跟，被掐断了只能照原来的报错。 */
export const LONG: Record<string, LongSpec> = {
  install_whisper: { kind: "setup" },
  task_convert: { kind: "convert", asset: id, shape: "file" },
  task_subtitle: { kind: "subtitle", asset: id },
  task_trim: { kind: "trim", asset: id, shape: "file" },
  task_cut_lines: { kind: "trim", asset: (a) => (Array.isArray(a.lines) ? (a.lines[0] as { id?: unknown } | undefined)?.id : undefined), shape: "file" },
  task_concat: { kind: "concat", asset: (a) => (Array.isArray(a.ids) ? a.ids[0] : undefined), shape: "file" },
  task_export_edl: { kind: "export", asset: id, shape: "export" },
  categorize_propose: { kind: "categorize" },
  categorize_rest: { kind: "categorize" },
};

/** 这个状态码是不是「中间的代理回的」：服务器自己的回应都带着 X-Captae-Code（captae-api 的 Fail、captae-server 的 fail），
 *  不带这个头的 408 和 5xx（504 网关超时、Cloudflare 的 520–527、502、503）是代理等不及或者连不上源站。
 *  别的 4xx（400、403、404、409、413、415、429）不管谁回的都是没接这个请求，算拒绝 */
export function fromProxy(status: number, hasCode: boolean): boolean {
  return !hasCode && (status === 408 || status >= 500);
}

export type LongEnv = {
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(id: unknown): void;
  /** 页面现在看不看得见。看不见时事件连接是故意断开的（events.ts），等多久都正常，不计时 */
  hidden(): boolean;
  /** 素材库里最新的几条（library_query，新的在前），至少要 n 条：按路径认刚入库的结果 */
  recent(n: number): Promise<{ id: number; path: string }[]>;
};

export type LongCalls = {
  /** 调用之前叫一次：记下这一刻见过的最大任务编号（之后才出现的任务才可能是这次调用起的） */
  mark(): number;
  /** 请求没等到服务器自己的回应（网络错误、代理回的超时）：有对得上的任务就跟着它，没有就以 fail 结束 */
  recover<T>(cmd: string, args: Args, mark: number, fail: Error): Promise<T>;
  /** 收到一条 task 事件 */
  task(t: TaskLite): void;
  /** 要去取启动快照了：记下这一刻（回一个数，取到以后原样交给 snapshot）。
   *  快照的回应可能比这之后收到的事件旧（连着的时候事件一直在流入），那些事件说的不让快照盖掉 */
  stamp(): number;
  /** 取到了一份启动快照（boot 的 tasks：现在还在跑的后台任务；旧后端没有这一项，当空）。since 是去取之前 stamp() 回的数 */
  snapshot(list: TaskLite[] | null | undefined, since?: number): void;
  /** 启动快照没取到 */
  snapshotFailed(): void;
  /** 事件连接连上了、断了 */
  link(open: boolean): void;
  /** 页面看得见、看不见变了 */
  poke(): void;
  /** 还在等结果的调用有几个（测试用） */
  waiting(): number;
};

/** 没有对得上的任务、手上的任务状态又可能是旧的（事件连接没连着、刚连上还没对过快照）时，页面看得见的情况下最多等多久 */
export const NO_TASK_MS = 10_000;
/** 任务做完以后结果要入库（读文件信息、截封面）才有素材编号：隔多久看一次、最多看几次。一直没等到就不带编号（「查看」落到素材库，不选中） */
export const FIND_EVERY_MS = 700;
export const FIND_TRIES = 15;
/** 结束了的任务最多记多少条（还在跑的不丢） */
const KEEP = 200;

/** 记着的任务。at = 最后一次听说它是第几拍（每收到一条任务事件算一拍）；
 *  gone = 记着它在跑，后来的快照里没有它（没连着的那阵子里结束了，结果不知道） */
type Seen = TaskLite & { at: number; gone?: boolean };

type Waiter = {
  spec: LongSpec;
  want: unknown;
  mark: number;
  fail: Error;
  /** 开始等以后来过快照没有 */
  synced: boolean;
  timer: unknown;
  done(v: unknown): void;
  no(e: Error): void;
};

export function createLongCalls(env: LongEnv): LongCalls {
  const seen = new Map<number, Seen>();
  let top = 0;
  let tick = 0;
  let linked = false;
  /** 事件连接这一次连上以后对过快照了：手上的任务状态是最新的 */
  let fresh = false;
  const waiters = new Set<Waiter>();

  const put = (t: Seen) => {
    seen.set(t.id, t);
    if (t.id > top) top = t.id;
    if (seen.size <= KEEP * 2) return;
    // 太多了：结束得早的丢掉一些
    const ended = [...seen.values()].filter((x) => x.st !== "run" || x.gone).sort((a, b) => a.id - b.id);
    for (const x of ended.slice(0, Math.max(0, ended.length - KEEP))) seen.delete(x.id);
  };

  /** 这次调用起的任务：调用之后才出现、种类和素材对得上的里面编号最小的那个（调用以后第一个出现的，和 act.ts 认自己任务的办法一样） */
  const find = (w: Waiter): Seen | undefined => {
    let hit: Seen | undefined;
    for (const t of seen.values()) {
      if (t.id <= w.mark || t.kind !== w.spec.kind) continue;
      if (w.spec.asset ? t.assetId !== w.want : t.assetId != null) continue;
      if (!hit || t.id < hit.id) hit = t;
    }
    return hit;
  };

  const end = (w: Waiter) => {
    waiters.delete(w);
    if (w.timer != null) env.clearTimeout(w.timer);
    w.timer = null;
  };

  const settle = (w: Waiter) => {
    if (!waiters.has(w)) return;
    const t = find(w);
    if (t) {
      if (w.timer != null) env.clearTimeout(w.timer);
      w.timer = null;
      if (t.gone) {
        end(w);
        w.no(w.fail);
      } else if (t.st === "ok") {
        end(w);
        w.done(t.result);
      } else if (t.st !== "run") {
        end(w);
        w.no(new Error(t.err || w.fail.message));
      }
      return;
    }
    // 没有对得上的任务。手上的状态是最新的（连着、对过快照），或者开始等以后已经来过一份快照：就是没有，照原来的报错
    if ((linked && fresh) || w.synced) {
      end(w);
      w.no(w.fail);
      return;
    }
    // 手上的状态可能是旧的：等下一份快照。页面看不见时连接是故意断开的，不计时；看得见了还一直等不到，就不等了
    if (env.hidden()) {
      if (w.timer != null) env.clearTimeout(w.timer);
      w.timer = null;
    } else if (w.timer == null)
      w.timer = env.setTimeout(() => {
        w.timer = null;
        if (!waiters.has(w) || find(w)) return;
        end(w);
        w.no(w.fail);
      }, NO_TASK_MS);
  };
  const settleAll = () => [...waiters].forEach(settle);

  /** 按路径认刚入库的素材（新的在前，同一个路径取最新的那条）。没认全就隔一会儿再看 */
  const assetIds = async (paths: string[]): Promise<(number | undefined)[]> => {
    let ids: (number | undefined)[] = paths.map(() => undefined);
    for (let k = 0; k < FIND_TRIES; k++) {
      if (k) await new Promise<void>((r) => env.setTimeout(r, FIND_EVERY_MS));
      const L = await env.recent(Math.max(60, paths.length + 20)).catch(() => []);
      ids = paths.map((p) => L.find((x) => x.path === p)?.id);
      if (ids.every((x) => x != null)) break;
    }
    return ids;
  };

  /** 任务的 result → 这条命令的返回值 */
  const shape = async (spec: LongSpec, r: unknown): Promise<unknown> => {
    if (spec.shape === "file" && typeof r === "string") {
      const [assetId] = await assetIds([r]);
      return { path: r, assetId };
    }
    if (spec.shape === "export" && r && typeof r === "object") {
      const o = r as { files?: unknown; secs?: unknown; ranges?: unknown };
      const files = Array.isArray(o.files) ? o.files.filter((x): x is string => typeof x === "string") : [];
      const ids = await assetIds(files);
      return { assetId: ids[0], assetIds: ids.filter((x) => x != null), path: files[0], paths: files, files: files.length, secs: o.secs, ranges: o.ranges };
    }
    return r;
  };

  return {
    mark: () => top,
    recover<T>(cmd: string, args: Args, mark: number, fail: Error): Promise<T> {
      const spec = LONG[cmd];
      if (!spec) return Promise.reject(fail);
      return new Promise<unknown>((done, no) => {
        const w: Waiter = { spec, want: spec.asset?.(args), mark, fail, synced: false, timer: null, done, no };
        waiters.add(w);
        settle(w);
      }).then((r) => shape(spec, r)) as Promise<T>;
    },
    task(t) {
      put({ ...t, at: ++tick });
      settleAll();
    },
    stamp: () => tick,
    snapshot(list, since = tick) {
      const live = new Set<number>();
      for (const t of list ?? []) {
        live.add(t.id);
        // 去取快照以后才收到的事件比快照新（快照里它可能还在跑，事件已经说它做完了）：以事件为准
        const cur = seen.get(t.id);
        if (!cur || cur.at <= since) put({ ...t, at: since });
      }
      // 记着在跑、快照里没有的：结束了，结果不知道。去取快照以后才听说的任务不算（快照生成的时候它可能还没开始）
      for (const t of seen.values()) if (t.st === "run" && !t.gone && !live.has(t.id) && t.at <= since) t.gone = true;
      if (linked) fresh = true;
      for (const w of waiters) w.synced = true;
      settleAll();
    },
    snapshotFailed() {
      // 连快照都取不到：没有任务可跟的不再等；跟着任务的接着等（任务也许还在跑，下一次连上再对）
      for (const w of [...waiters]) {
        if (find(w)) continue;
        end(w);
        w.no(w.fail);
      }
    },
    link(open) {
      linked = open;
      fresh = false;
      settleAll();
    },
    poke: settleAll,
    waiting: () => waiters.size,
  };
}
