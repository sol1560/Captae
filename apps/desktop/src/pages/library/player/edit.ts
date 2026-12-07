// 剪辑的状态（1.0 第 2 阶段，接上真后端）：剪辑方案、关键帧、导出。播放器自己的状态在 state.ts（归播放器那一块），这里不碰它。
// - useEdl：剪辑方案读一次（edl_get）；改了自动存（edl_set，停手 400ms 以后；换素材、离开这一页、导出之前马上存）；
//   撤销 / 重做管这次打开期间的改动。拖动时一路在变的不存、不进历史，松手才算一步。
// - useKeyframes：关键帧的位置（library_keyframes）。一般整条一次给完；多到分段给的（十来个小时的片子），跟着时间轴看的那一截要。
// - useExport / exportEdl / cancelExport：按方案导出（task_export_edl），进度走 task 事件（kind = export，step 是第几段 / 共几段）。
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { notify } from "@/lib/notify";
import { onEvent } from "@/lib/store";
import type { Asset } from "../model";
import { change, newHistory, NO_EDL, redo as redoIn, sameEdl, undo as undoIn, type Edl, type History } from "./edl";
import type { ExportOpts } from "./model";

/* ---------------- 剪辑方案 ---------------- */

export type SetOpts = {
  /** 还在拖：只换界面上的样子，不存、不进历史。松手时再不带它调一次 */
  live?: boolean;
  /** 连着几次同一种小改动（把手上按方向键）并成一步撤销 */
  tag?: string;
};

export type EdlState = {
  edl: Edl;
  /** 读到了（没读到之前的改动不收：不然会被读回来的盖掉） */
  ready: boolean;
  set: (next: Edl, opts?: SetOpts) => void;
  undo: () => void;
  redo: () => void;
  canUndo: boolean;
  canRedo: boolean;
};

/** 停手多久以后存（毫秒） */
const SAVE_MS = 400;

/** 一条素材这次打开的存盘状态。saving = 正在路上的那一次保存 */
type Box = { id: number; ready: boolean; h: History; saved: Edl; timer: ReturnType<typeof setTimeout> | null; failed: boolean; saving: Promise<void> | null };

/** 还没存进去的改动：导出之前先存（后端按存着的那一份导出） */
const boxes = new Map<number, Box>();

/** 存一次。存上了、本来就没有要存的：完成；没存上：以那个错误结束（导出要知道，见 exportEdl）。
 *  一次只发一条：上一次还在路上就等它回来再看要不要再存。发出去的那一刻 saved 就记成新的了，不等的话，
 *  紧跟着的一次（导出之前的那一次）会因为「内容一样」马上算完成，导出的请求和这条保存谁先到服务器就没有保证；
 *  连着两条保存同时在路上也一样，后发的可能先到、被先发的盖掉 */
function save(b: Box): Promise<void> {
  if (b.timer) clearTimeout(b.timer);
  b.timer = null;
  if (!b.ready) return Promise.resolve();
  if (b.saving) {
    const again = () => save(b);
    return b.saving.then(again, again);
  }
  const e = b.h.base;
  if (sameEdl(e, b.saved)) return Promise.resolve();
  const before = b.saved;
  b.saved = e;
  const p: Promise<void> = invoke("edl_set", { id: b.id, edl: e })
    .then(
      () => {
        b.failed = false;
      },
      (err) => {
        // 没存上：下次改动再试；同一个毛病只说一次
        if (b.saved === e) b.saved = before;
        if (!b.failed) notify(t("剪辑方案没有存上"), errText(err));
        b.failed = true;
        throw err;
      },
    )
    .finally(() => {
      if (b.saving === p) b.saving = null;
    });
  b.saving = p;
  return p;
}

/** 顺手存一次（停手以后、换素材、离开这一页）：没存上 save 里已经说过了，这里不用再管 */
const autosave = (b: Box) => void save(b).catch(() => undefined);

/** 把这条素材还没存的剪辑方案马上存进去（导出之前调）。没存上时以那个错误结束：调的人不能当成存好了 */
export const flushEdl = (id: number): Promise<void> => {
  const b = boxes.get(id);
  return b ? save(b) : Promise.resolve();
};

export function useEdl(a: Asset): EdlState {
  const [h, setH] = useState<History>(() => newHistory(NO_EDL));
  const [ready, setReady] = useState(false);
  const box = useRef<Box | null>(null);

  useEffect(() => {
    const b: Box = { id: a.id, ready: false, h: newHistory(NO_EDL), saved: NO_EDL, timer: null, failed: false, saving: null };
    box.current = b;
    boxes.set(a.id, b);
    setH(b.h);
    setReady(false);
    let on = true;
    invoke<Edl>("edl_get", { id: a.id })
      .then((r) => {
        const e: Edl = { ...NO_EDL, ...r };
        b.h = newHistory(e);
        b.saved = e;
        b.ready = true;
        if (on) {
          setH(b.h);
          setReady(true);
        }
      })
      // 读不出来（更新版本存的、素材库出了问题）：不让改，免得一改就把原来的盖掉
      .catch((err) => on && notify(t("剪辑方案没有读出来"), errText(err)));
    const bye = () => autosave(b);
    addEventListener("pagehide", bye);
    return () => {
      on = false;
      removeEventListener("pagehide", bye);
      autosave(b);
      if (boxes.get(a.id) === b) boxes.delete(a.id);
    };
  }, [a.id]);

  const apply = useCallback((f: (h: History) => History, later: boolean) => {
    const b = box.current;
    if (!b?.ready) return;
    b.h = f(b.h);
    setH(b.h);
    if (!later) return;
    if (b.timer) clearTimeout(b.timer);
    b.timer = setTimeout(() => autosave(b), SAVE_MS);
  }, []);

  return {
    edl: h.now,
    ready,
    set: useCallback((next: Edl, opts?: SetOpts) => apply((x) => change(x, next, { ...opts, at: performance.now() }), !opts?.live), [apply]),
    undo: useCallback(() => apply(undoIn, true), [apply]),
    redo: useCallback(() => apply(redoIn, true), [apply]),
    canUndo: h.undo.length > 0,
    canRedo: h.redo.length > 0,
  };
}

/* ---------------- 关键帧 ---------------- */

/** library_keyframes 的结果：keys 比 total 少就是只给了一截（from–to），要别的按范围再要 */
type KeyframesReply = { keys: number[]; total: number; from: number; to: number };

export type Keyframes = {
  /** 关键帧的位置（秒，升序）；null = 还没读到 */
  keys: number[] | null;
  /** 时间轴现在看的是哪一截。关键帧多到分段给的时候才真的去要 */
  need: (from: number, to: number) => void;
};

export function useKeyframes(a: Asset): Keyframes {
  const [keys, setKeys] = useState<number[] | null>(null);
  const st = useRef({ partial: false, seq: 0, timer: null as ReturnType<typeof setTimeout> | null });
  useEffect(() => {
    let on = true;
    setKeys(null);
    st.current.partial = false;
    if (a.type !== "video" || !a.exists) return;
    invoke<KeyframesReply>("library_keyframes", { id: a.id })
      .then((r) => {
        if (!on) return;
        st.current.partial = r.keys.length < r.total;
        setKeys(r.keys);
      })
      .catch(() => undefined);
    return () => {
      on = false;
      st.current.seq++;
      if (st.current.timer) clearTimeout(st.current.timer);
    };
  }, [a.id, a.type, a.exists]);

  const need = useCallback(
    (from: number, to: number) => {
      const s = st.current;
      if (!s.partial) return;
      if (s.timer) clearTimeout(s.timer);
      s.timer = setTimeout(() => {
        const seq = ++s.seq;
        // 两头各多要一屏：往旁边挪一点不用马上再要
        const span = to - from;
        invoke<KeyframesReply>("library_keyframes", { id: a.id, from: Math.max(0, from - span), to: to + span })
          .then((r) => seq === s.seq && setKeys(r.keys))
          .catch(() => undefined);
      }, 150);
    },
    [a.id],
  );
  return { keys, need };
}

/* ---------------- 导出 ---------------- */

export type ExportState =
  | { st: "run"; pct: number; seg: number; n: number; task?: number }
  | { st: "ok"; n: number; join: boolean; secs: number; assetId: number; files: number }
  | { st: "err"; err: string };

/** task_export_edl 的结果 */
type ExportReply = { assetId: number; assetIds: number[]; files: number; secs: number };

let exports: Record<number, ExportState> = {};
const subs = new Set<() => void>();
/** 点了取消、可任务编号还没到（第一条进度事件还在路上）：编号一到就取消 */
const stopping = new Set<number>();
function put(id: number, s: ExportState | null) {
  const next = { ...exports };
  if (s) next[id] = s;
  else delete next[id];
  exports = next;
  subs.forEach((f) => f());
}
onEvent("task", (ev) => {
  const k = ev.task;
  if (k.kind !== "export" || k.assetId == null || k.st !== "run") return;
  if (stopping.delete(k.assetId)) {
    invoke("task_cancel", { id: k.id }).catch(() => undefined);
    return;
  }
  const cur = exports[k.assetId];
  if (cur?.st === "run") put(k.assetId, { ...cur, pct: k.pct, seg: k.step?.[0] ?? cur.seg, n: k.step?.[1] ?? cur.n, task: k.id });
});

export function useExport(id: number): ExportState | undefined {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => {
        subs.delete(f);
      };
    },
    () => exports[id],
  );
}
export const clearExport = (id: number) => put(id, null);

/** 每条素材现在是第几次导出：上一次（被取消的）晚回来时不动这一次的状态 */
const runs = new Map<number, number>();

/** 导出。n、secs 是界面上算的段数和总长（进度条出来之前先用着），以后端回来的为准 */
export async function exportEdl(a: Asset, n: number, secs: number, opts: ExportOpts) {
  if (exports[a.id]?.st === "run") return;
  const run = (runs.get(a.id) ?? 0) + 1;
  runs.set(a.id, run);
  const mine = () => runs.get(a.id) === run;
  stopping.delete(a.id);
  put(a.id, { st: "run", pct: 0, seg: 1, n });
  // 后端按存着的方案导出：刚改的先存进去。没存上就不导出：导出来的会是上一次存下的旧方案，界面还报成功
  const told = !boxes.get(a.id)?.failed;
  try {
    await flushEdl(a.id);
  } catch (e) {
    if (!mine()) return;
    // 「没存上」同一个毛病只说一次（save）；之前说过、这次没再说的，这里连原因补一句
    if (!told) notify(t("剪辑方案没有存上"), errText(e));
    put(a.id, { st: "err", err: t("剪辑方案没有存上") });
    return;
  }
  try {
    const r = await invoke<ExportReply>("task_export_edl", { id: a.id, opts });
    if (mine()) put(a.id, { st: "ok", n, join: opts.join && r.files === 1, secs: r.secs ?? secs, assetId: r.assetId, files: r.files });
  } catch (e) {
    if (!mine()) return;
    const msg = errText(e);
    if (msg === "CANCELLED") put(a.id, null);
    else put(a.id, { st: "err", err: msg });
  }
}

export function cancelExport(a: Asset, s: ExportState) {
  if (s.st !== "run") return;
  if (s.task != null) invoke("task_cancel", { id: s.task }).catch(() => undefined);
  else stopping.add(a.id);
  // 这一次作废：它晚一点回来（CANCELLED）时不再动状态
  runs.set(a.id, (runs.get(a.id) ?? 0) + 1);
  put(a.id, null);
  notify(t("已取消导出"), t("没导出完的文件已经删掉"));
}
