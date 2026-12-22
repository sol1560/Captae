// 全局状态：启动时从后端取一次快照（boot），之后靠后端事件更新。
// 下载进度事件很密（每个任务每秒好几次），这里把同一帧里的变化合并成一次通知，列表不会被反复重画。
import { useSyncExternalStore } from "react";
import { loadLang, parseLang, setLang, loadAndSetLang, t, type Lang } from "@/i18n";
import { errText, invoke, listenEvents } from "./bridge";
import type { AddRequest, AppUpdateStatus, Boot, CallRecord, CaptaeEvent, Category, DepStatus, Job, McpClient, Preset, Settings, Sniffed, TaskStatus } from "./types";
import { notify } from "./notify";
import { reconcileTasks } from "./reconcile";
import { WEB } from "@/web/env";

export type AppState = {
  /** 外部工具（yt-dlp、ffmpeg、aria2、语音识别……）装没装、什么版本；null = 还没查 */
  deps: DepStatus[] | null;
  /** 正在安装语音转文字（从点「安装」到装完，包括第一条进度到达之前） */
  setupBusy: boolean;
  /** 启动快照拿到了 */
  ready: boolean;
  /** 后端没有响应（启动失败） */
  offline: string | null;
  settings: Settings | null;
  jobs: Record<number, Job>;
  sniffed: Sniffed[];
  presets: Preset[];
  libraryCount: number;
  /** 素材库的分类（侧栏「分类」、素材库的筛选、详情里的「分类」），素材库一变就重新要 */
  categories: Category[];
  /** 未分类的条数 */
  uncategorized: number;
  /** 素材库现在按哪个分类筛着（"" 没筛、"none" 未分类、或分类 id）：侧栏据此标出选中的那一行 */
  libCat: string;
  /** 放大后的预览开着（素材库）：侧栏先收起来，回素材库时放回进去之前的样子（shell/Window.tsx） */
  bigView: boolean;
  tools: Boot["tools"];
  calls: CallRecord[];
  mcpCommand: unknown;
  /** null = 还不知道 */
  mcpClients: McpClient[] | null;
  /** 后台任务（转换、字幕、安装语音识别……），按 id */
  tasks: Record<number, TaskStatus>;
  /** 界面语言（词表已经加载好的）。变了以后整个界面重新挂一次（main.tsx） */
  lang: Lang;
  /** Captae 自己的更新；null = 还不知道（后端没有这个命令时一直是 null，界面不显示） */
  appUpdate: AppUpdateStatus | null;
};

let state: AppState = {
  deps: null,
  setupBusy: false,
  ready: false,
  offline: null,
  settings: null,
  jobs: {},
  sniffed: [],
  presets: [],
  libraryCount: 0,
  categories: [],
  uncategorized: 0,
  libCat: "",
  bigView: false,
  tools: [],
  calls: [],
  mcpCommand: null,
  mcpClients: null,
  tasks: {},
  lang: "zh-CN",
  appUpdate: null,
};

const subs = new Set<() => void>();
let pending: { raf: number; timer: number } | null = null;

function flush() {
  if (!pending) return;
  cancelAnimationFrame(pending.raf);
  clearTimeout(pending.timer);
  pending = null;
  subs.forEach((f) => f());
}

/** 改状态。默认等到下一帧再通知（合并密集的进度事件）；用户操作要立刻看到结果时传 now=true */
export function setState(patch: Partial<AppState> | ((s: AppState) => Partial<AppState>), now = false) {
  state = { ...state, ...(typeof patch === "function" ? patch(state) : patch) };
  if (now) {
    pending ??= { raf: 0, timer: 0 };
    flush();
    return;
  }
  if (pending) return;
  // 窗口被挡住时 WebKit 会暂停 requestAnimationFrame，所以同时设一个 200ms 的定时器，谁先到用谁
  pending = { raf: requestAnimationFrame(flush), timer: window.setTimeout(flush, 200) };
}

export const getState = () => state;

function subscribe(f: () => void) {
  subs.add(f);
  return () => {
    subs.delete(f);
  };
}

/** 选出状态里的一部分。选择函数要返回状态里原有的对象（不要在里面 new 数组），派生数据用 useMemo 算 */
export function useApp<T>(sel: (s: AppState) => T): T {
  return useSyncExternalStore(subscribe, () => sel(state));
}

/* ---------------- 一次性事件（剪贴板、下载完成……） ---------------- */

type Handler = (ev: CaptaeEvent) => void;
const bus = new Map<string, Set<Handler>>();

export function onEvent<K extends CaptaeEvent["type"]>(type: K, fn: (ev: Extract<CaptaeEvent, { type: K }>) => void): () => void {
  const set = bus.get(type) ?? new Set<Handler>();
  bus.set(type, set);
  set.add(fn as Handler);
  return () => {
    set.delete(fn as Handler);
  };
}

/** resync 取快照的那一会儿收到的事件，每一次 resync 记一份（见 resync） */
const holds = new Set<CaptaeEvent[]>();

function handle(ev: CaptaeEvent) {
  for (const h of holds) h.push(ev);
  apply(ev);
  bus.get(ev.type)?.forEach((f) => {
    try {
      f(ev);
    } catch (e) {
      console.error(e);
    }
  });
}

/** 事件对状态的改动（只改状态，不发给各页面） */
function apply(ev: CaptaeEvent) {
  switch (ev.type) {
    case "job":
      setState((s) => ({ jobs: { ...s.jobs, [ev.job.id]: ev.job } }));
      break;
    case "job_removed":
      setState((s) => {
        const jobs = { ...s.jobs };
        delete jobs[ev.id];
        return { jobs };
      });
      break;
    case "settings":
      setState({ settings: ev.settings });
      switchLang(effectiveLang(ev.settings));
      break;
    case "sniffed":
      setState((s) => ({ sniffed: [ev.item, ...s.sniffed.filter((x) => x.url !== ev.item.url)].slice(0, 50) }));
      break;
    case "library":
      invoke<number>("library_count")
        .then((n) => setState({ libraryCount: n }))
        .catch(() => undefined);
      loadCategories();
      break;
    case "agent_call":
      // 同一次调用的后续（进行中 → 完成）原地更新、时间留开始的那一刻（后端每次推送都带当时的时间；和旧界面一样）
      setState((s) => {
        const k = s.calls.findIndex((c) => c.id === ev.call.id);
        if (k < 0) {
          // 会改东西的和别的（只读的、没让做的）各留最近 200 条：后面查得再多，前面做过的事还在列表里
          const n = { did: 0, other: 0 };
          return { calls: [ev.call, ...s.calls].filter((c) => ++n[c.wrote ? "did" : "other"] <= 200) };
        }
        const calls = s.calls.slice();
        calls[k] = { ...ev.call, at: s.calls[k].at };
        return { calls };
      });
      break;
    case "task":
      setState((s) => ({ tasks: { ...s.tasks, [ev.task.id]: ev.task } }));
      break;
    case "app_update":
      setState({ appUpdate: ev.status });
      break;
  }
}

/** 重连以后对账去掉的任务（事件连接没连着的那阵子里结束了，结果不知道；见 lib/reconcile.ts）。
 *  只看 state.tasks 的地方（useOp、语音识别的安装状态、下载页的字幕任务、上传卡的转存行）任务一去掉自己就走出来了；
 *  自己另记着「在等某个任务的结束事件」的地方（预设试运行）那条事件再也不会来，靠这里知道 */
const goneSubs = new Set<(gone: TaskStatus[]) => void>();
export function onTasksGone(fn: (gone: TaskStatus[]) => void): () => void {
  goneSubs.add(fn);
  return () => {
    goneSubs.delete(fn);
  };
}

/* ---------------- 素材库的分类 ---------------- */

let catSeq = 0;
/** 重新要一遍分类和未分类的条数（素材库变了、改了分类以后） */
export function loadCategories(): Promise<void> {
  const seq = ++catSeq;
  return invoke<{ items: Category[]; none: number }>("library_categories")
    .then((r) => {
      if (seq === catSeq) setState({ categories: r.items, uncategorized: r.none });
    })
    .catch(() => undefined);
}

/* ---------------- 界面语言 ---------------- */

/** 后端告诉的系统语言（设置里选「跟随系统」时用） */
let systemLang: Lang | null = null;

/** 系统语言（设置里「跟随系统」那一项后面写着它） */
export const getSystemLang = (): Lang => systemLang ?? parseLang(navigator.language) ?? "en";

/** 设置里的语言，空 = 跟随系统；系统语言不支持时英文 */
export function effectiveLang(s: Settings | null): Lang {
  return parseLang(s?.language) ?? systemLang ?? parseLang(navigator.language) ?? "en";
}

let langSeq = 0;
/** 换语言：先加载词表，加载好了再换、再改 state.lang（界面跟着重画）。连着换几次时只认最后一次 */
function switchLang(l: Lang) {
  const seq = ++langSeq;
  if (l === state.lang) return;
  loadLang(l)
    .then(() => {
      if (seq !== langSeq) return;
      setLang(l);
      setState({ lang: l }, true);
    })
    .catch((e) => console.error(e));
}

/* ---------------- 启动 ---------------- */

export async function boot() {
  listenEvents(handle);
  try {
    const b = await invoke<Boot>("boot");
    // D2 网页版：「跟随系统」按浏览器的语言，不按服务器的（容器里没设 LANG，核心库会按英文算；验证 S3 5.1）
    systemLang = WEB ? parseLang(navigator.language) : parseLang(b.systemLang);
    // 先把词表加载好再画第一屏，不先闪一下中文
    const l = WEB ? effectiveLang(b.settings) : (parseLang(b.lang) ?? effectiveLang(b.settings));
    await loadAndSetLang(l).catch((e) => console.error(e));
    state = { ...state, lang: l };
    const jobs: Record<number, Job> = {};
    for (const j of b.jobs) jobs[j.id] = j;
    setState(
      (s) => ({
        ready: true,
        offline: null,
        settings: b.settings,
        // 启动快照到之前事件可能已经先到了，以事件里的为准
        jobs: { ...jobs, ...s.jobs },
        // 还在跑的后台任务（上次打开时开始的、别处发起的）：页面刚打开，记着的都是刚收到的事件，同样以事件里的为准
        tasks: { ...Object.fromEntries((b.tasks ?? []).map((x) => [x.id, x])), ...s.tasks },
        sniffed: b.sniffed,
        presets: b.presets,
        libraryCount: b.libraryCount,
        categories: b.categories ?? [],
        tools: b.tools,
        calls: b.calls,
        mcpCommand: b.mcpCommand,
      }),
      true,
    );
    // 未分类的条数不在启动快照里
    loadCategories();
  } catch (e) {
    const l = effectiveLang(null);
    await loadAndSetLang(l).catch(() => undefined);
    setState({ ready: true, offline: errText(e), lang: l }, true);
  }
  // 网页版没有本机的 AI 助手，也没有应用内更新：这两样不问（定时去问还会让按用量计费的服务器一直醒着）
  if (WEB) return;
  pollMcp();
  setInterval(() => {
    if (!document.hidden) pollMcp();
  }, 30000);
  invoke<AppUpdateStatus>("app_update_status")
    .then((st) => setState({ appUpdate: st }))
    .catch(() => undefined);
}

/** 网页版：事件连接连上了（第一次连上也算：启动快照到连上之间的事件没人收；标签页看不见时会断开，web/link.ts）。
 *  没连着那段时间的事件没收到，重新取一遍快照对上：
 *  任务整个换成快照里的（断开期间删掉的任务不会再留着），后台任务拿快照对一遍（reconcileTasks），素材库的数量和分类重新要，
 *  再告诉各页面「素材库变了」让它们自己刷新。取不到就算了，界面留着原来的样子，下一次连上再对。
 *  快照可能比已经收到的事件旧（连上以后事件已经在流入，快照的回应晚到）：取快照的那一会儿收到的事件照常处理，同时记下，
 *  快照放进状态以后把记下的再往状态里写一遍（只改状态，不再发给各页面），「做完了」不会被旧数据盖掉 */
export async function resync() {
  const got: CaptaeEvent[] = [];
  holds.add(got);
  try {
    const b = await invoke<Boot>("boot");
    const jobs: Record<number, Job> = {};
    for (const j of b.jobs) jobs[j.id] = j;
    const { tasks, gone } = reconcileTasks(state.tasks, b.tasks);
    setState({ offline: null, settings: b.settings, jobs, tasks, sniffed: b.sniffed, presets: b.presets, libraryCount: b.libraryCount, tools: b.tools, calls: b.calls }, true);
    holds.delete(got);
    // 「素材库变了」这一类没有可重放的状态（下面反正会整个重新要一遍）
    for (const ev of got) if (ev.type !== "library") apply(ev);
    switchLang(effectiveLang(state.settings));
    handle({ type: "library" } as CaptaeEvent);
    // 对账去掉的任务里，取快照的那一会儿才开始的（快照生成时它还没开始）上面重放时已经放回来了，不算
    const lost = gone.filter((x) => !state.tasks[x.id]);
    // 断开那阵子里装完了语音识别：装没装要重新查，不然「正在安装」一去掉，界面会退回「还没装」
    if (state.deps && lost.some((x) => x.kind === "setup")) void loadDeps();
    if (lost.length)
      goneSubs.forEach((f) => {
        try {
          f(lost);
        } catch (e) {
          console.error(e);
        }
      });
  } catch (e) {
    console.error(e);
  } finally {
    holds.delete(got);
  }
}

/** AI 助手的连接状态：MCP 进程写的状态文件，30 秒看一次 */
export function pollMcp() {
  invoke<{ clients?: McpClient[] }>("mcp_status")
    .then((r) => {
      const next = r.clients ?? [];
      const prev = state.mcpClients;
      const key = (L: McpClient[] | null) => JSON.stringify((L ?? []).map((c) => [c.name, c.connected]));
      if (!prev || key(prev) !== key(next)) setState({ mcpClients: next });
    })
    .catch(() => undefined);
}

/** 重新查一次外部工具（打开设置、装完语音识别之后） */
export function loadDeps(): Promise<void> {
  return invoke<DepStatus[]>("deps_status")
    .then((d) => setState({ deps: d }, true))
    .catch(() => undefined);
}

/* ---------------- 常用操作 ---------------- */

/** 只发改动的字段，后端合并后返回完整设置 */
export function setSettings(patch: Partial<Settings>): Promise<void> {
  if (state.settings) setState({ settings: { ...state.settings, ...patch } as Settings }, true);
  if (patch.language !== undefined) switchLang(effectiveLang(state.settings));
  return invoke<Settings>("set_settings", { patch })
    .then((s) => setState({ settings: s }, true))
    .catch((e) => void notify(t("设置没有保存"), errText(e)));
}

export function setPresets(presets: Preset[]): Promise<void> {
  setState({ presets }, true);
  return invoke<void>("set_presets", { presets }).catch((e) => void notify(t("预设没有保存"), errText(e)));
}

/** 加一个下载任务。后端一加进来就开始跑，事件常常比返回值先到：收到过事件就以事件为准 */
export async function addJob(req: AddRequest): Promise<Job> {
  const j = await invoke<Job>("add_job", { req: { origin: "ui", ...req } });
  setState((s) => (s.jobs[j.id] ? {} : { jobs: { ...s.jobs, [j.id]: j } }), true);
  return state.jobs[j.id] ?? j;
}

export type JobAction = "toggle" | "pause" | "resume" | "now" | "up" | "down" | "cancel" | "remove" | "retry" | "segretry" | "pickgo";

/** 成功返回 true；失败时已经提示过了，返回 false */
export function jobAction(id: number, action: JobAction): Promise<boolean> {
  return invoke<void>("job_action", { id, action })
    .then(() => true)
    .catch((e) => {
      notify(t("没有完成"), errText(e));
      return false;
    });
}

export function setVariant(id: number, idx: number): Promise<void> {
  return invoke<void>("set_variant", { id, idx }).catch((e) => void notify(t("没有换成这个清晰度"), errText(e)));
}

/** 从「浏览器里发现的」拿走一条（侧栏里点了它，交给下载） */
export function takeSniffed(url: string): Sniffed | undefined {
  const s = state.sniffed.find((x) => x.url === url);
  setState((st) => ({ sniffed: st.sniffed.filter((x) => x.url !== url) }), true);
  invoke("take_sniffed", { url }).catch(() => undefined);
  return s;
}

export const isActive = (j: Job) => j.state === "run" || j.state === "queue" || j.state === "pause";
