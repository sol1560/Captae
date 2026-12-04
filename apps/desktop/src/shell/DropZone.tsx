// 把东西拖进窗口（2026-11-30，参考 sdown）：本机的视频、声音、图片（或者装着它们的文件夹）放进素材库；浏览器地址栏、网页上拖来的链接开始下载。
// 拖进来时整个窗口蒙一层浅色、中间一张玻璃卡片说松手会怎样；松手以后提示条说放进了几个、跳过了几个，带「查看」。
// 文件留在原来的位置（素材库记它的路径，和「导入」一样），不复制一份。
// 事件：Tauri 的 onDragDropEvent（它接管了窗口的系统拖放，网页自己收不到 drop）。拖链接进来时各平台不一样（src-tauri/src/drag_link.rs）：
// Linux 链接当成一条「路径」来；macOS 路径是空的，问后端 drag_link 读系统的拖放剪贴板；Windows 没有事件，只能拖文件。
// Linux 上从网页里（不是地址栏）拖来的链接没有 Tauri 的事件，WebKitGTK 要直接打开那个网页：后端拦下来发 captae://drop-link，这里接着下载。
// 演示：浏览器里 ?mock&drop=files|link 时一直显示。
// 动效（MOTION.md 第 3 节 n）：蒙层和卡片一起淡入 150ms --ease-out-quint，卡片从 .98 起；拖出窗口、松手时 120ms 淡出（过渡，淡出途中又拖回来时从当时的样子接着淡入，不闪）。
// 减少动效时只淡入淡出。
import { Download04Icon, FolderLibraryIcon } from "@hugeicons/core-free-icons";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useRef, useState } from "react";
import { t } from "@/i18n";
import { errText, invoke, native } from "@/lib/bridge";
import { bare } from "@/lib/format";
import { dismiss, notify } from "@/lib/notify";
import { go } from "@/lib/route";
import { addJob } from "@/lib/store";
import { Icon } from "@/parts";

export type DragKind = { kind: "files"; paths: string[] } | { kind: "link"; url: string } | null;

type ImportReport = { added: number[]; existed: number[]; skipped: number; unreadable: number; more: boolean };

const isLink = (p: string) => /^https?:\/\//i.test(p);

/** 拖进来的是什么：有本机文件就是放进素材库；只有链接（Linux）或者什么路径都没有（macOS，读拖放剪贴板）时是下载 */
async function classify(paths: string[]): Promise<DragKind> {
  const files = paths.filter((p) => !isLink(p));
  if (files.length) return { kind: "files", paths: files };
  const link = paths.find(isLink);
  if (link) return { kind: "link", url: link };
  const url = await invoke<string | null>("drag_link").catch(() => null);
  return url ? { kind: "link", url } : null;
}

/** 松手：文件放进素材库，链接开始下载（等于粘贴、回车） */
function drop(k: NonNullable<DragKind>) {
  if (k.kind === "link") {
    addJob({ url: k.url })
      .then((j) => go("downloads", { t: j.id }))
      .catch((e) => notify(t("没有开始下载"), errText(e)));
    return;
  }
  // 文件多时要一会儿（一个一个读信息、截封面）：过 600ms 还没好才出「正在放进素材库」，跟着后端的 import 事件写第几个
  let wait: string | number | undefined;
  let off: (() => void) | undefined;
  let total = 0;
  const shown = setTimeout(() => (wait = notify(t("正在放进素材库"), undefined, undefined, { duration: Infinity })), 600);
  listen<{ done: number; total: number }>("captae://import", (e) => {
    total = e.payload.total;
    if (wait != null && total > 1) notify(t("正在放进素材库"), `${e.payload.done} / ${total}`, undefined, { duration: Infinity, id: wait });
  })
    .then((u) => (off = u))
    .catch(() => undefined);
  const done = () => {
    clearTimeout(shown);
    off?.();
    if (wait != null) dismiss(wait);
  };
  invoke<ImportReport>("library_import", { paths: k.paths })
    .then((r) => {
      done();
      const n = r.added.length;
      const more = [
        n && r.existed.length ? t("{n}个已经在素材库里了", { n: r.existed.length }) : "",
        r.skipped ? t("{n}个不是视频、声音或图片，跳过了", { n: r.skipped }) : "",
        r.unreadable ? t("{n}个文件夹打不开", { n: r.unreadable }) : "",
        r.more ? t("一次最多放 500 个，剩下的再拖一次") : "",
      ].filter(Boolean);
      const desc = more.join(" · ") || undefined;
      const first = r.added[0] ?? r.existed[0];
      const view = first != null ? { label: t("查看"), run: () => go("library", n > 1 ? {} : { asset: first }) } : undefined;
      if (n) notify(t("放进素材库{n}个", { n }), desc, view);
      else if (r.existed.length) notify(t("已经在素材库里了"), desc, view);
      else notify(t("没有放进素材库"), desc ?? t("拖进来的东西里没有视频、声音或图片"));
    })
    .catch((e) => {
      done();
      notify(t("没有放进素材库"), errText(e));
    });
}

/** 同一条链接 3 秒内只下一次（万一 Tauri 的事件和 captae://drop-link 都来了） */
let lastDrop = { url: "", at: 0 };
function dropLink(url: string) {
  if (url === lastDrop.url && Date.now() - lastDrop.at < 3000) return;
  lastDrop = { url, at: Date.now() };
  drop({ kind: "link", url });
}

/** 从页面里面开始的拖动（选中一段文字、链接拖一下）：Tauri 一样当成拖进窗口，macOS 上拖放剪贴板里就是那段文字，不能当成要下载。
 *  dragstart 时记下时间，dragend、松手时清掉；万一没收到 dragend，一分钟后也不算了 */
let innerDrag = 0;
if (native) {
  addEventListener("dragstart", () => (innerDrag = Date.now()), true);
  addEventListener("dragend", () => (innerDrag = 0), true);
}
const fromInside = () => innerDrag > 0 && Date.now() - innerDrag < 60_000;

/** 窗口的拖放状态：拖进来时是要做什么，拖走、松手时变回 null */
export function useDrop(): DragKind {
  const [drag, setDrag] = useState<DragKind>(DEMO);
  const cur = useRef<DragKind>(null);
  useEffect(() => {
    if (!native) return;
    let off: (() => void) | null = null;
    let dead = false;
    let seq = 0; // 拖进来时要问后端（macOS），问回来之前又拖走了就不认
    const set = (k: DragKind) => {
      cur.current = k;
      setDrag(k);
    };
    getCurrentWebview()
      .onDragDropEvent(async (e) => {
        const p = e.payload;
        if (p.type === "over") return;
        const my = ++seq;
        if (p.type === "leave") return set(null);
        if (fromInside()) {
          if (p.type === "drop") innerDrag = 0;
          return set(null);
        }
        // 有弹窗开着时不接（设置、上手引导、拼接确认……蒙层在弹窗下面，看不见）
        if (document.querySelector("dialog[open]")) return set(null);
        const k = (await classify(p.paths)) ?? (p.type === "drop" ? cur.current : null);
        if (my !== seq) return;
        if (p.type === "enter") return set(k);
        set(null);
        if (k) (k.kind === "link" ? dropLink(k.url) : drop(k));
      })
      .then((u) => {
        if (dead) u();
        else off = u;
      })
      .catch(() => undefined);
    // 主窗口要跳去别的网站时后端拦下来的那条链接（Linux 上从网页里拖进来的）：页面里自己拖的、有弹窗开着时不接
    let offNav: (() => void) | null = null;
    listen<string>("captae://drop-link", (e) => {
      if (fromInside()) {
        innerDrag = 0;
        return;
      }
      if (document.querySelector("dialog[open]")) return;
      dropLink(e.payload);
    })
      .then((u) => {
        if (dead) u();
        else offNav = u;
      })
      .catch(() => undefined);
    return () => {
      dead = true;
      off?.();
      offNav?.();
    };
  }, []);
  return drag;
}

/** 蒙层和卡片。拖走、松手时留 120ms 淡出再卸掉（用定时器，不等 animationend：窗口在后台、被遮住时浏览器可能不跑动画，蒙层就一直挂着） */
export function DropZone({ drag }: { drag: DragKind }) {
  const [shown, setShown] = useState<DragKind>(drag);
  if (drag && drag !== shown) setShown(drag);
  const out = !drag && !!shown;
  useEffect(() => {
    if (!out) return;
    const id = setTimeout(() => setShown(null), 120);
    return () => clearTimeout(id);
  }, [out]);
  if (!shown) return null;
  return (
    <div className="cp-drop" data-out={out || undefined} aria-live="polite">
      <div className="cp-drop-card">
        <span className="ico">
          <Icon icon={shown.kind === "files" ? FolderLibraryIcon : Download04Icon} size={22} />
        </span>
        <b>{shown.kind === "files" ? t("松手放进素材库") : t("松手开始下载")}</b>
        <span data-say={shown.kind === "files" || undefined}>{shown.kind === "files" ? t("视频、声音和图片；文件留在原来的位置") : bare(shown.url)}</span>
      </div>
    </div>
  );
}

/** 设计稿：演示构建带 ?drop=files|link 时一直显示拖进来的样子 */
const DEMO: DragKind = native
  ? null
  : (() => {
      const d = new URLSearchParams(location.search).get("drop");
      return d === "files" ? { kind: "files", paths: ["/Users/demo/a.mp4"] } : d === "link" ? { kind: "link", url: "https://www.youtube.com/watch?v=eRsGyueVLvQ" } : null;
    })();
