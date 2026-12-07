// 网页版：把这台设备上的文件拖进窗口 = 上传到服务器、放进素材库（桌面端是「文件留在原处，素材库只记路径」，服务器上读不到你电脑里的路径）。
// 拖进来时的蒙层和卡片用桌面端 DropZone 的那一套（theme.css 的 .cp-drop，MOTION.md 第 3 节 n），只换说法；
// 松手以后右下角浮出一张玻璃小卡：一共几个、每个文件的进度、取消，传不上去的写原因、能重试。
// 从地址栏、网页上拖来的链接还是开始下载（浏览器的 drop 事件里直接有链接，不用问后端）。
//
// 这张上传卡是自己写的：affectUI 的 Dropzone 是付费的（只看了它「进度、剩余时间、出错重试」的排法），
// affectUI 免费项、HeroUI 开源版、React Bits、BoardUI 的免费部分里都没有带进度的上传列表。写法照 parts 里现成的部件，进度条用 parts 的 ProgressBar。
// 真的上传用 XMLHttpRequest 发（fetch 没有上传进度）：POST /upload?name=<文件名>，请求体就是文件本身，
// 服务器那头限制单个文件的大小和同时在传的总量（crates/captae-server/src/upload.rs），传完回它在服务器上的路径和素材编号。
// 演示构建里没有服务器，进度是假的（&upload=drag 拖进来的样子、run 正在传、err 有一个没传上、done 传完了、store 正在转存到对象存储）。
// 保存位置是对象存储时（server_status 的 storage.kind 是 s3）：文件传到服务器、进了素材库以后，服务器还要把它转存过去（后台任务，kind 是 store）。
// 这一段卡片里那一行留着，进度条接着走，写「正在传到对象存储」；转存完才算传好。这时文件已经在素材库里，不能取消。
//
// 动效（docs/MOTION.md 第 3 节 q，数值和插件的进度卡片（配方 l）是同一组）：卡片从屏幕下边上来 200ms --ease-out-quart；
// 收走 150ms --ease-out-quint，往下 8px、缩到 .95（从右下角）、淡出。位移写成整条 transform 字符串，减少动态效果时只淡入淡出。
// 一行右边的那一颗（取消 → 对勾、再试一次 → 取消）用 IconSwap 互换（100ms，配方 c7）；进度条本身是 parts 的 ProgressBar（配方 c5，匀速）。
// 一行传完时进度条直接拿掉、下一行的同时出来（跟着进度变的数据，不做高度动画）。
import { Cancel01Icon, CheckmarkCircle02Icon, Download04Icon, RefreshIcon, Upload04Icon } from "@hugeicons/core-free-icons";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useState, useSyncExternalStore } from "react";
import { Button } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";
import { t } from "@/i18n";
import { errText } from "@/lib/bridge";
import { bare, bytes, etaText } from "@/lib/format";
import { notify } from "@/lib/notify";
import { go } from "@/lib/route";
import { addJob, getState, onEvent } from "@/lib/store";
import { Icon, IconSwap, ProgressBar } from "@/parts";
import { MOCK, webParam } from "./env";
import { serverNow, size } from "./server";
import type { UploadItem } from "./types";
import "./web.css";

type Drag = { kind: "files" } | { kind: "link"; url: string } | null;

/* ---------------- 上传的队列（组件外面，换页面不丢） ---------------- */

const DEMO = webParam("upload");
const MB = 1e6;
let items: UploadItem[] =
  DEMO === "long"
    ? // 长标题专门拍一张：一条很长的中文名、一条很长的英文文件名（没有空格）
      [
        { id: 1, name: "【4K 修复版】Sintel 完整版短片：Blender 基金会第三部开放电影，中英双语字幕，附导演评论音轨和四十分钟的制作花絮.mkv", size: 1840 * MB, sent: 1840 * MB, st: "done" },
        { id: 2, name: "Tears.of.Steel.2012.Blender.Foundation.Mango.Open.Movie.2160p.UHD.HDR10.HEVC.10bit.DTS-HD.MA.5.1.Directors.Commentary.Remastered-OPENMOVIE.mkv", size: 2600 * MB, sent: 1170 * MB, st: "run", eta: 72 },
        { id: 3, name: "采访原片 2026-11-30 第二机位（未剪，含现场收音和备用机位的同期声，导出前先对一遍时间码）.mov", size: 6200 * MB, sent: 0, st: "err", err: "太大了：单个文件最多 4 GB" },
      ]
    : DEMO === "store"
    ? [
        { id: 1, name: "Sintel · 4K 母版.mkv", size: 1840 * MB, sent: 1840 * MB, st: "done" },
        { id: 2, name: "采访原片 2026-11-30 第二机位（未剪）.mov", size: 2600 * MB, sent: 2600 * MB, st: "store", stored: 0.42 },
        { id: 3, name: "片头音乐.wav", size: 48 * MB, sent: 0, st: "wait" },
      ]
    : DEMO === "run" || DEMO === "err" || DEMO === "done"
    ? [
        { id: 1, name: "Sintel · 4K 母版.mkv", size: 1840 * MB, sent: 1840 * MB, st: "done" },
        DEMO === "err"
          ? { id: 2, name: "采访原片 2026-11-30 第二机位（未剪）.mov", size: 6200 * MB, sent: 0, st: "err", err: "太大了：单个文件最多 4 GB" }
          : { id: 2, name: "采访原片 2026-11-30 第二机位（未剪）.mov", size: 2600 * MB, sent: DEMO === "done" ? 2600 * MB : 1170 * MB, st: DEMO === "done" ? "done" : "run", eta: 72 },
        { id: 3, name: "片头音乐.wav", size: 48 * MB, sent: DEMO === "done" ? 48 * MB : 0, st: DEMO === "done" ? "done" : "wait" },
      ]
    : [];
let seq = 10;
const subs = new Set<() => void>();
const set = (next: UploadItem[]) => {
  items = next;
  subs.forEach((f) => f());
};
const patch = (id: number, p: Partial<UploadItem>) => set(items.map((x) => (x.id === id ? { ...x, ...p } : x)));

/** 等着某一个文件传完的人（剪辑里「换一段声音」上传的那个）：传完告诉它文件在服务器上的路径；取消了、从卡片里清掉了就算了 */
const waiters = new Map<number, { ok: (r: { path: string; name: string }) => void; no: () => void }>();
function settle() {
  for (const [id, w] of waiters) {
    const x = items.find((i) => i.id === id);
    // 正在转存到对象存储的也算拿到了：文件已经在素材库里，路径是定的
    if (x && x.st !== "done" && x.st !== "store") continue;
    waiters.delete(id);
    // 演示里没有真的传，路径照服务器上音乐目录的样子编一个；正式版用服务器回的那个（放进素材库以后的路径）
    if (x) w.ok({ path: x.path ?? `/data/Music/${x.name}`, name: x.name });
    else w.no();
  }
}
subs.add(settle);

/** 排着队和正在传的文件本身、正在传的那个请求（取消时要中断它） */
const files = new Map<number, File>();
const xhrs = new Map<number, XMLHttpRequest>();

/** 传一个文件：进度从 xhr.upload.onprogress 来，剩余时间按到现在的平均速度估 */
function send(id: number, f: File): void {
  // 太大的不发：服务器说过单个文件最多多大（它那头照样会拦，这里只是不用传到一半才知道）
  const max = serverNow()?.uploadMax;
  if (max && f.size > max) {
    patch(id, { st: "err", sent: 0, err: t("太大了：单个文件最多 {size}", { size: size(max) }) });
    next();
    return;
  }
  patch(id, { st: "run", sent: 0, eta: null });
  const x = new XMLHttpRequest();
  xhrs.set(id, x);
  const t0 = performance.now();
  x.open("POST", `/upload?name=${encodeURIComponent(f.name)}`);
  x.upload.onprogress = (e) => {
    const secs = (performance.now() - t0) / 1000;
    const speed = secs > 0.5 ? e.loaded / secs : 0;
    patch(id, { sent: Math.min(e.loaded, f.size), eta: speed > 0 ? Math.max(1, Math.round((f.size - e.loaded) / speed)) : null });
  };
  const end = (p: Partial<UploadItem>) => {
    xhrs.delete(id);
    // 没传上的把文件留着，「再试一次」还要用
    if (p.st === "done" || p.st === "store") files.delete(id);
    patch(id, p);
    next();
  };
  x.onload = () => {
    let v: unknown = null;
    try {
      v = JSON.parse(x.responseText);
    } catch {
      // 不是 JSON：按状态码说
    }
    // 会话没了：整页重新打开，服务器给登录页
    if (x.status === 401) return location.reload();
    if (x.status === 200 && v && typeof v === "object") {
      const r = v as { path?: string; name?: string; assetId?: number };
      // 保存位置是对象存储：服务器接着把它转存过去，这一行先不算传好
      const storing = serverNow()?.storage.kind === "s3" && typeof r.assetId === "number";
      end({ st: storing ? "store" : "done", stored: 0, sent: f.size, eta: 0, path: String(r.path ?? ""), name: String(r.name || f.name), assetId: r.assetId });
      if (storing) watchStore();
    }
    else end({ st: "err", sent: 0, err: typeof v === "string" && v ? v : t("没传上（{status}）", { status: x.status }) });
  };
  x.onerror = () => end({ st: "err", sent: 0, err: t("连不上 Captae 服务器") });
  // 取消的：那一行已经从卡片里拿掉了，这里只收尾
  x.onabort = () => {
    xhrs.delete(id);
    files.delete(id);
  };
  x.send(f);
}

/** 开始传排到的这一个。演示里没有服务器：每 300ms 走一点 */
function run(id: number): void {
  const f = files.get(id);
  if (!MOCK && f) return send(id, f);
  patch(id, { st: "run" });
  const timer = window.setInterval(() => {
    const x = items.find((i) => i.id === id);
    if (!x || x.st !== "run") return window.clearInterval(timer);
    const sent = Math.min(x.size, x.sent + Math.max(2 * MB, x.size / 20));
    if (sent >= x.size) {
      window.clearInterval(timer);
      patch(id, { sent, st: "done", eta: 0 });
      next();
    } else patch(id, { sent, eta: Math.round(((x.size - sent) / Math.max(2 * MB, x.size / 20)) * 0.3) });
  }, 300);
}
/* ---------------- 转存到对象存储的进度 ---------------- */

/** 开始转存以后多久还没见到服务器那个任务，就当它已经做完了（小文件一眨眼就转完，任务的事件可能在上传的回应之前就过去了） */
const STORE_GRACE = 6000;
const storeSince = new Map<number, number>();
let storeTimer = 0;

/** 对一遍：正在转存的每一行，看服务器那个任务（kind 是 store、assetId 对得上）走到哪了 */
function syncStore(): void {
  const tasks = Object.values(getState().tasks).filter((x) => x.kind === "store");
  let changed = false;
  for (const x of items) {
    if (x.st !== "store") continue;
    if (!storeSince.has(x.id)) storeSince.set(x.id, Date.now());
    // 同一条素材可能转存过不止一次（上次没成、后来补传）：看编号最大的那个任务
    const task = tasks.filter((k) => k.assetId === x.assetId).sort((a, b) => b.id - a.id)[0];
    const waited = Date.now() - (storeSince.get(x.id) ?? 0);
    // 转完了；没转成的也算传好了（文件在服务器上、在素材库里，服务器过几分钟自己再传）；一直没见到任务的也是
    if (task ? task.st !== "run" : waited > STORE_GRACE) {
      storeSince.delete(x.id);
      patch(x.id, { st: "done", stored: 1 });
      changed = true;
    } else if (task && task.pct / 100 > (x.stored ?? 0)) patch(x.id, { stored: task.pct / 100 });
  }
  if (!items.some((x) => x.st === "store")) {
    window.clearInterval(storeTimer);
    storeTimer = 0;
  }
  if (changed) next();
}

/** 有文件在转存时盯着：任务的事件来了马上对，另外每两秒对一遍（事件连接断着的时候靠它收尾） */
function watchStore(): void {
  if (MOCK) return;
  if (!storeTimer) storeTimer = window.setInterval(syncStore, 2000);
  syncStore();
}
if (!MOCK) onEvent("task", (ev) => ev.task.kind === "store" && items.some((x) => x.st === "store") && queueMicrotask(syncStore));

/** 一个一个传；都传完了（保存位置是对象存储时：也都转存完了）说一声，带「查看」 */
function next(): void {
  if (items.some((x) => x.st === "run")) return;
  const w = items.find((x) => x.st === "wait");
  if (w) return run(w.id);
  if (items.some((x) => x.st === "store")) return;
  const done = items.filter((x) => x.st === "done").length;
  if (done && !items.some((x) => x.st === "err")) {
    notify(t("放进素材库{n}个", { n: done }), undefined, { label: t("查看"), run: () => go("library") });
    // 先让等着的人拿到结果（清空以后就找不到那一条了）
    settle();
    set([]);
  }
}
export function startUpload(list: File[]) {
  const added = list.map((f) => ({ id: ++seq, name: f.name, size: f.size, sent: 0, st: "wait" as const, f }));
  for (const a of added) files.set(a.id, a.f);
  set([...items, ...added.map(({ f: _f, ...x }) => x)]);
  next();
}
/** 传一个文件，传完给出它在服务器上的路径。进度、取消、没传上的原因都在右下角那张上传卡里，和拖进来的文件排同一个队。
 *  取消了就不再有下文（返回的 Promise 以 CANCELLED 结束） */
export function uploadOne(file: File): Promise<{ path: string; name: string }> {
  const id = ++seq;
  const p = new Promise<{ path: string; name: string }>((ok, no) => waiters.set(id, { ok, no: () => no(new Error("CANCELLED")) }));
  files.set(id, file);
  set([...items, { id, name: file.name, size: file.size, sent: 0, st: "wait" }]);
  next();
  return p;
}
/** 取消：正在传的中断请求（服务器那头把半成品删掉），从卡片里拿掉 */
const cancel = (id: number) => {
  xhrs.get(id)?.abort();
  files.delete(id);
  set(items.filter((x) => x.id !== id));
  next();
};
/** 没传完的全部取消，传好的、正在转存到对象存储的留着（后面这种已经在素材库里了） */
const cancelAll = () => {
  const keep = (x: UploadItem) => x.st === "done" || x.st === "store";
  for (const x of items) if (!keep(x)) xhrs.get(x.id)?.abort();
  for (const x of items) if (!keep(x)) files.delete(x.id);
  set(items.filter(keep));
  next();
};
/** 没传上的再试一次。文件本身留着才能重传（传不上时不丢，见 send 的 end：那里只在传好以后才用不着它） */
const retry = (id: number) => {
  patch(id, { st: "wait", err: undefined, sent: 0 });
  next();
};

/* ---------------- 拖进窗口 ---------------- */

/** 浏览器的拖放：带着文件进来是上传，带着链接进来是下载。有弹窗开着时不接（蒙层在弹窗下面，看不见）。
 *  不接归不接，带着文件的拖动这时照样要拦下来（不显示蒙层、不上传）：不拦的话一松手，浏览器就离开应用去打开那个文件，
 *  正在上传的全部中断（「设置 › 已登录的网站」里有上传 cookies.txt 的按钮，往弹窗上拖很自然） */
export function useWebDrop(): Drag {
  const [drag, setDrag] = useState<Drag>(DEMO === "drag" ? { kind: "files" } : DEMO === "link" ? { kind: "link", url: "https://www.youtube.com/watch?v=eRsGyueVLvQ" } : null);
  useEffect(() => {
    let depth = 0;
    const kind = (e: DragEvent): Drag => {
      const types = e.dataTransfer?.types ?? [];
      if (document.querySelector("dialog[open]")) return null;
      if (types.includes("Files")) return { kind: "files" };
      // 拖动途中读不到链接本身（浏览器只在松手时给），先当成链接，松手再看
      if (types.includes("text/uri-list")) return { kind: "link", url: "" };
      return null;
    };
    /** 弹窗开着时拖进来的是文件：拦下来，告诉浏览器这里放不了（指针变成禁止），什么都不做 */
    const refused = (e: DragEvent): boolean => {
      if (!e.dataTransfer?.types.includes("Files") || !document.querySelector("dialog[open]")) return false;
      e.preventDefault();
      e.dataTransfer.dropEffect = "none";
      return true;
    };
    const enter = (e: DragEvent) => {
      if (refused(e)) return;
      const k = kind(e);
      if (!k) return;
      e.preventDefault();
      depth++;
      setDrag(k);
    };
    const over = (e: DragEvent) => refused(e) || (kind(e) && e.preventDefault());
    const leave = () => {
      depth = Math.max(0, depth - 1);
      if (!depth) setDrag(null);
    };
    const drop = (e: DragEvent) => {
      // 有的浏览器不看 dropEffect、照样把 drop 发过来：一样拦下，不上传
      const no = refused(e);
      const k = no ? null : kind(e);
      depth = 0;
      setDrag(null);
      if (!k) return;
      e.preventDefault();
      const files = [...(e.dataTransfer?.files ?? [])];
      if (files.length) return startUpload(files);
      const url = (e.dataTransfer?.getData("text/uri-list") || "").split("\n").find((l) => /^https?:\/\//i.test(l));
      if (url)
        addJob({ url })
          .then((j) => go("downloads", { t: j.id }))
          .catch((err) => notify(t("没有开始下载"), errText(err)));
    };
    addEventListener("dragenter", enter);
    addEventListener("dragover", over);
    addEventListener("dragleave", leave);
    addEventListener("drop", drop);
    return () => {
      removeEventListener("dragenter", enter);
      removeEventListener("dragover", over);
      removeEventListener("dragleave", leave);
      removeEventListener("drop", drop);
    };
  }, []);
  return drag;
}

/** 蒙层和卡片：和桌面端同一块，文件那种的说法换成上传。
 *  拖走、松手时留 120ms 淡出再卸掉，和桌面端的 DropZone 一样（配方 n；用定时器，不等 animationend：标签页在后台时浏览器可能不跑动画） */
export function WebDropZone({ drag: now }: { drag: Drag }) {
  const [drag, setShown] = useState<Drag>(now);
  if (now && now !== drag) setShown(now);
  const out = !now && !!drag;
  useEffect(() => {
    if (!out) return;
    const id = window.setTimeout(() => setShown(null), 120);
    return () => window.clearTimeout(id);
  }, [out]);
  if (!drag) return null;
  const files = drag.kind === "files";
  return (
    <div className="cp-drop" data-out={out || undefined} aria-live="polite">
      <div className="cp-drop-card">
        <span className="ico">
          <Icon icon={files ? Upload04Icon : Download04Icon} size={22} />
        </span>
        <b>{files ? t("松手上传到服务器") : t("松手开始下载")}</b>
        <span data-say={files || !drag.url || undefined}>{files ? t("视频、声音和图片；传完放进素材库") : drag.url ? bare(drag.url) : t("拖进来的链接")}</span>
      </div>
    </div>
  );
}

/* ---------------- 右下角的上传卡 ---------------- */

/** 最多列几个文件，其余的写「还有 N 个」 */
const SHOW = 4;

export function UploadTray({ offset = 24 }: { offset?: number }) {
  const list = useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => {
        subs.delete(f);
      };
    },
    () => items,
  );
  // 位移写成整条 transform 字符串（交给浏览器跑）；它不归 MotionConfig 管，减少动态效果时自己换成只淡入淡出
  const reduce = useReducedMotion();
  return (
    // 传完了、全部取消了：列表空了，卡片照着最后一次的样子收走（AnimatePresence 留着它上一次画的内容）
    <AnimatePresence>
      {list.length > 0 && (
        <motion.section
          key="tray"
          className="cp glass wb-up"
          style={{ bottom: offset }}
          aria-label={t("上传")}
          initial={reduce ? { opacity: 0 } : { opacity: 0, transform: "translateY(calc(100% + 20px)) scale(1)" }}
          animate={reduce ? { opacity: 1 } : { opacity: 1, transform: "translateY(0px) scale(1)" }}
          exit={reduce ? { opacity: 0, transition: { duration: 0.15, ease: EASE_OUT_QUINT } } : { opacity: 0, transform: "translateY(8px) scale(0.95)", transition: { duration: 0.15, ease: EASE_OUT_QUINT } }}
          transition={{ duration: 0.2, ease: EASE_OUT_QUART }}
        >
          <Tray list={list} />
        </motion.section>
      )}
    </AnimatePresence>
  );
}

const EASE_OUT_QUART = [0.165, 0.84, 0.44, 1] as const;
const EASE_OUT_QUINT = [0.23, 1, 0.32, 1] as const;

function Tray({ list }: { list: UploadItem[] }) {
  const done = list.filter((x) => x.st === "done").length;
  const bad = list.filter((x) => x.st === "err").length;
  const busy = list.some((x) => x.st === "run" || x.st === "wait");
  // 都传到服务器了，只剩转存到对象存储
  const storing = !busy && list.some((x) => x.st === "store");
  const left = list.reduce((n, x) => n + (x.st === "run" || x.st === "wait" ? x.size - x.sent : 0), 0);
  const cur = list.find((x) => x.st === "run");
  // 剩余时间：按现在这个文件的速度估整队的
  const eta = cur?.eta && cur.size > cur.sent ? Math.round((cur.eta * left) / (cur.size - cur.sent)) : null;
  const shown = list.slice(0, SHOW);
  return (
    <>
      <header>
        <b>{busy ? t("正在上传 {done} / {total}", { done: Math.min(done + list.filter((x) => x.st === "store").length + 1, list.length), total: list.length }) : storing ? t("正在传到对象存储") : bad ? t("{n}个没传上", { n: bad }) : t("传完了")}</b>
        {busy && eta ? <span className="num">{etaText(eta)}</span> : null}
        <span className="end">
          {busy ? (
            <Button variant="ghost" size="sm" onClick={cancelAll}>
              {t("全部取消")}
            </Button>
          ) : (
            <IconButton
              icon={Cancel01Icon}
              label={t("关闭")}
              size="sm"
              onClick={() => {
                files.clear();
                set([]);
              }}
            />
          )}
        </span>
      </header>
      <ul>
        {shown.map((x) => (
          <li key={x.id} data-st={x.st}>
            <div className="row">
              <span className="name" title={x.name}>
                {x.name}
              </span>
              {/* 右边那一颗跟着这一行的状态换：在传、排着 → 取消；传好了 → 对勾；没传上 → 再试一次；正在转存 → 空着 */}
              <IconSwap k={x.st === "done" ? "ok" : x.st === "store" ? "none" : x.st === "err" ? "retry" : "cancel"}>
                {x.st === "done" ? (
                  <Icon icon={CheckmarkCircle02Icon} size={16} className="ok" />
                ) : x.st === "store" ? null : x.st === "err" ? (
                  <IconButton icon={RefreshIcon} label={t("再试一次")} size="sm" onClick={() => retry(x.id)} />
                ) : (
                  <IconButton icon={Cancel01Icon} label={t("取消上传「{name}」", { name: x.name })} size="sm" onClick={() => cancel(x.id)} />
                )}
              </IconSwap>
            </div>
            {x.st === "run" && <ProgressBar p={x.sent / x.size} tick={300} label={t("上传「{name}」", { name: x.name })} />}
            {x.st === "store" && <ProgressBar p={x.stored ?? 0} tick={300} label={t("把「{name}」传到对象存储", { name: x.name })} />}
            <div className="meta num">
              {x.st === "err" ? (
                <span className="bad">{x.err}</span>
              ) : x.st === "run" ? (
                <>
                  <span>{`${Math.round((x.sent / x.size) * 100)}%`}</span>
                  <span>{`${bytes(x.sent)} / ${bytes(x.size)}`}</span>
                </>
              ) : x.st === "store" ? (
                <>
                  <span>{`${Math.round((x.stored ?? 0) * 100)}%`}</span>
                  <span>{t("已经在素材库里，正在传到对象存储")}</span>
                </>
              ) : x.st === "wait" ? (
                <span>{t("等着上传 · {size}", { size: bytes(x.size) })}</span>
              ) : (
                <span>{t("传好了 · {size}", { size: bytes(x.size) })}</span>
              )}
            </div>
          </li>
        ))}
      </ul>
      {list.length > SHOW && <footer>{t("还有{n}个", { n: list.length - SHOW })}</footer>}
    </>
  );
}
