// 网页版的 bridge：和后端说话的唯一入口的 HTTP 实现。导出的东西和 lib/bridge.ts（桌面端，走 Tauri）一模一样，
// 网页版的构建（vite.web.config.ts）把所有落到 lib/bridge.ts 的引用换成这个文件，界面的其余部分不用知道自己在哪。
//   - invoke(命令, 参数)：POST /api/<命令>，参数和返回值照同名的 Tauri 命令；失败时服务器回一句话的 JSON 字符串，这里 reject 成 Error（errText 照旧用）
//   - 事件：一条 WebSocket（/events），什么时候连、什么时候断在 link.ts / events.ts；收到的事件交给 listenEvents 登记的函数
//   - 文件：/files?p=<服务器上的路径>
//   - 没登录（401）：整页重新打开，服务器这时给的是登录页
//   - 时间长的命令（转换、字幕、导出……）被中间的代理掐断了：不马上算失败，跟着后台任务把结果等回来（longcall.ts）
// 这个文件不引用 Tauri 的任何东西。
import { t } from "@/i18n";
import type { CaptaeEvent } from "@/lib/types";
import type { Opener } from "./events";
import { createLongCalls, fromProxy, LONG, type TaskLite } from "./longcall";

export const native = false;
/** 经 HTTP 连着自己部署的 Captae 服务器（桌面端的 lib/bridge.ts 里是 false）。播放器据此用浏览器的 <video>，不是演示用的假播放器 */
export const http = true;
export type Platform = "mac" | "win" | "linux";
// 浏览器所在的系统（快捷键的写法、「Mac 上的 Chrome」这类说法用）。网页版不画窗口按钮，和它无关
export const platform: Platform = /Mac|iPhone|iPad/.test(navigator.platform) ? "mac" : /Win/.test(navigator.platform) ? "win" : "linux";
document.documentElement.dataset.os = platform;

/** 网页版的正式构建里没有演示后端 */
export async function setupMock(): Promise<boolean> {
  return false;
}

let leaving = false;
/** 会话没了（过期、在别处退出了）：整页重新打开，服务器给登录页 */
function toLogin() {
  if (leaving) return;
  leaving = true;
  location.reload();
}

/** 时间长的命令被掐断以后跟着后台任务等结果（longcall.ts）。任务的状态从这里经过的 task 事件和启动快照里认，不引用 store */
const calls = createLongCalls({
  setTimeout: (fn, ms) => window.setTimeout(fn, ms),
  clearTimeout: (id) => window.clearTimeout(id as number),
  hidden: () => document.visibilityState === "hidden",
  // 素材库里最新的几条（新的在前）：任务做完以后按路径认刚入库的结果
  recent: (n) => invoke<{ items: { id: number; path: string }[] }>("library_query", { q: { limit: n } }).then((r) => r.items),
});
document.addEventListener("visibilitychange", () => calls.poke());

export async function invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  // 启动快照：顺带把浏览器的语言告诉服务器（「跟随浏览器」时服务器生成的文字也用它）
  const boot = cmd === "boot";
  const body = boot ? { ...args, lang: navigator.language } : (args ?? {});
  // 时间长的命令：记下现在见过的最大任务编号，请求被掐断时好认出这次调用起的任务
  const mark = LONG[cmd] ? calls.mark() : null;
  const since = boot ? calls.stamp() : 0;
  let r: Response;
  try {
    r = await fetch(`/api/${encodeURIComponent(cmd)}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body), credentials: "same-origin" });
  } catch {
    const fail = new Error(t("连不上 Captae 服务器"));
    if (boot) calls.snapshotFailed();
    // 连接断了：请求也许已经到了服务器、那头还在做
    if (mark != null) return calls.recover<T>(cmd, args ?? {}, mark, fail);
    throw fail;
  }
  if (r.status === 401) {
    toLogin();
    throw new Error(t("还没有登录"));
  }
  const v: unknown = await r.json().catch(() => null);
  if (!r.ok) {
    const fail = new Error(typeof v === "string" && v ? v : `HTTP ${r.status}`);
    if (boot) calls.snapshotFailed();
    // 不是服务器自己回的（中间的代理等不及了：504、524、408……）：服务器那头多半还在做
    if (mark != null && fromProxy(r.status, r.headers.has("x-captae-code"))) return calls.recover<T>(cmd, args ?? {}, mark, fail);
    throw fail;
  }
  if (boot) calls.snapshot((v as { tasks?: TaskLite[] } | null)?.tasks, since);
  return v as T;
}

const listeners = new Set<(ev: CaptaeEvent) => void>();
/** 现在连着的那条事件连接 */
let linked: WebSocket | null = null;

/** 后端广播的事件（任务进度、设置、素材库变了……），返回取消订阅的函数。事件从 openEvents 开的那条连接来 */
export function listenEvents(fn: (ev: CaptaeEvent) => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

/** 开一条事件连接（给 link.ts 用，开合的时机在 events.ts）。服务器说落下了（resync）时叫 onResync，重新取一遍快照 */
export function openEvents(onResync: () => void): Opener {
  return (h) => {
    let closed = false;
    const ws = new WebSocket(`${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/events`);
    /** 这条连接不连着了：告诉等结果的那一头（只在它确实是现在连着的那一条时） */
    const down = () => {
      if (linked !== ws) return;
      linked = null;
      calls.link(false);
    };
    ws.onopen = () => {
      if (closed) return;
      linked = ws;
      calls.link(true);
      h.onOpen();
    };
    ws.onmessage = (m) => {
      if (closed || typeof m.data !== "string") return;
      let ev: { type?: string };
      try {
        ev = JSON.parse(m.data);
      } catch {
        return;
      }
      if (ev.type === "resync") return onResync();
      if (ev.type === "task") calls.task((ev as Extract<CaptaeEvent, { type: "task" }>).task);
      for (const fn of listeners) fn(ev as CaptaeEvent);
    };
    ws.onclose = () => {
      if (closed) return;
      closed = true;
      down();
      h.onClose();
    };
    return {
      close() {
        closed = true;
        down();
        ws.close();
      },
    };
  };
}

/** 桌面端原生播放器的状态事件：网页版没有原生播放器（用浏览器的 <video>），不听 */
export function listenPlayer<T>(_fn: (s: T) => void): () => void {
  return () => undefined;
}

/** 服务器上的文件路径 → <img>/<video> 能用的地址；网址原样返回 */
export function fileSrc(p?: string | null): string {
  if (!p) return "";
  if (/^(https?:|data:|blob:)/.test(p)) return p;
  return `/files?p=${encodeURIComponent(p)}`;
}

/** 页面里出错时写进服务器的日志，方便排查 */
export function reportError(msg: string) {
  console.error(msg);
  if (leaving) return;
  fetch("/api/js_log", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ level: "error", msg: msg.slice(0, 2000) }), credentials: "same-origin" }).catch(() => undefined);
}

// 「ResizeObserver loop…」不是错（见 lib/bridge.ts 同一处的说明），不写进服务器的日志
addEventListener("error", (e) => /^ResizeObserver loop/.test(e.message) || reportError(`${e.message} @ ${(e.filename || "").split("/").pop()}:${e.lineno}`));
addEventListener("unhandledrejection", (e) => reportError("promise: " + ((e.reason && (e.reason.stack || e.reason)) ?? "")));

/** 复制文字：浏览器的剪贴板接口（要 https 或 localhost） */
export function copyText(text: string): Promise<void> {
  return navigator.clipboard ? navigator.clipboard.writeText(text) : Promise.reject(new Error(t("剪贴板不可用")));
}

/** 读剪贴板里的文字（下载页的「粘贴」）：浏览器的剪贴板接口，要 https 或 localhost，浏览器还会问一次让不让读。
 *  读不了（http 的局域网地址、用户没同意）就是空的：输入框拿到焦点，自己粘贴就行。服务器看不到用户的剪贴板，不问它 */
export function readClipboard(): Promise<string> {
  return navigator.clipboard?.readText ? navigator.clipboard.readText().catch(() => "") : Promise.resolve("");
}

/** 在新标签页打开网址 */
export function openUrl(url: string): Promise<void> {
  window.open(url, "_blank", "noopener");
  return Promise.resolve();
}

/** 桌面端的「在访达中显示」在网页版里是「下载到这台设备」（lib/os.ts 的 REVEAL）：让浏览器把服务器上的这个文件存下来。
 *  先问一声在不在（HEAD）：文件夹（图集、复刻的整站）、已经不在了的，直接点下去浏览器只会存下一份报错的页面。
 *  对象存储下 /files 回的是跳到限时地址的 302（另一个源，这里不跟过去），算在 */
export async function reveal(path?: string | null): Promise<void> {
  if (!path) throw new Error(t("文件还没有生成"));
  const url = `/files?p=${encodeURIComponent(path)}&dl=1`;
  const r = await fetch(url, { method: "HEAD", credentials: "same-origin", redirect: "manual" }).catch(() => null);
  if (r?.status === 401) {
    toLogin();
    throw new Error(t("还没有登录"));
  }
  if (!r || !(r.ok || r.type === "opaqueredirect")) throw new Error(t("这个下载不了：它是一个文件夹，或者已经不在服务器上了"));
  const a = document.createElement("a");
  a.href = url;
  a.download = path.split(/[/\\]/).pop() || "";
  a.click();
}

/** 网页版没有窗口按钮 */
export function windowCtl(_action: "close" | "min" | "max") {}

/** 错误转成一句话 */
export function errText(e: unknown): string {
  if (e instanceof Error) return e.message;
  return String(e);
}
