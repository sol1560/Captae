// 播放器、剪辑方案、导出的状态。1.0 设计稿（D1）的骨架：
// - usePlayer：打开一条素材（player_open），记着播到哪、倍速、字幕轨和音轨。接 libmpv 以后，位置和暂停由后端的事件推过来
//   （不每帧发，S1 第 4 节），这里的 seek / toggle 改成先发命令、再等事件；现在只在本地记。
// - useEdl：剪辑方案读一次（edl_get），改了马上存（edl_set）。
// - useExport：导出的进度（task 事件，kind = export）。
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { notify } from "@/lib/notify";
import { onEvent } from "@/lib/store";
import { showAsset } from "../act";
import type { Asset } from "../model";
import { NO_EDL, type Cue, type Edl, type ExportOpts, type PlayerInfo } from "./model";

/* ---------------- 播放器 ---------------- */

export type Player = {
  /** loading：刚点开、还没出第一帧 */
  status: "loading" | "ready" | "cant";
  info: PlayerInfo | null;
  dur: number;
  pos: number;
  playing: boolean;
  speed: number;
  sid: number | null;
  aid: number | null;
  toggle: () => void;
  /** scrub = 正在拖（按关键帧跳，快）；松手时再精确跳一次 */
  seek: (to: number, scrub?: boolean) => void;
  step: (frames: number) => void;
  setSpeed: (v: number) => void;
  setSid: (id: number | null) => void;
  setAid: (id: number) => void;
  /** 截一帧存进素材库 */
  shot: () => void;
};

export function usePlayer(a: Asset, start?: { at?: number; play?: boolean }): Player {
  const [info, setInfo] = useState<PlayerInfo | null>(null);
  const [pos, setPos] = useState(start?.at ?? 0);
  const [playing, setPlaying] = useState(start?.play ?? false);
  const [speed, setSpeed] = useState(1);
  const [sid, setSid] = useState<number | null>(null);
  const [aid, setAid] = useState<number | null>(null);
  const d = info?.dur || a.durS || 0;
  const live = useRef({ pos, d, fps: info?.fps || 24 });
  live.current = { pos, d, fps: info?.fps || 24 };

  useEffect(() => {
    let on = true;
    setInfo(null);
    invoke<PlayerInfo>("player_open", { id: a.id })
      .then((r) => {
        if (!on) return;
        setInfo(r);
        setSid(r.sid);
        setAid(r.aid);
      })
      .catch(() => on && setInfo({ status: "cant", kind: a.type === "audio" ? "audio" : "video", dur: a.durS ?? 0, subs: [], audio: [], sid: null, aid: null }));
    return () => {
      on = false;
    };
  }, [a.id]); // eslint-disable-line react-hooks/exhaustive-deps

  const seek = useCallback((to: number) => setPos(Math.max(0, Math.min(live.current.d, to))), []);
  const shot = useCallback(() => {
    invoke<{ assetId: number }>("player_shot", { id: a.id, at: live.current.pos })
      .then((r) => notify(t("这一帧存进素材库了"), t("放在「{title}」下面", { title: a.title }), { label: t("去看"), run: () => showAsset(r.assetId) }))
      .catch((e) => notify(t("没有存成"), errText(e)));
  }, [a.id, a.title]);

  return {
    status: !info ? "loading" : info.status,
    info,
    dur: d,
    pos,
    playing,
    speed,
    sid,
    aid,
    toggle: useCallback(() => setPlaying((v) => !v), []),
    seek,
    // 逐帧：演示里按这条片子的帧率算（不知道就 24），真后端发 frame-step / frame-back-step
    step: useCallback((n: number) => setPos((p) => Math.max(0, Math.min(live.current.d, p + n / live.current.fps))), []),
    setSpeed,
    setSid,
    setAid,
    shot,
  };
}

/** 这一秒该显示的那张顶替画面（没有原生画面层时） */
export function stillAt(info: PlayerInfo | null, pos: number): string {
  const L = info?.stills;
  if (!L?.length) return "";
  let cur = L[0];
  for (const s of L) if (s.at <= pos) cur = s;
  return cur.src;
}

/* ---------------- 逐句字幕 ---------------- */

/** 这条素材的逐句字幕；null = 还在读，[] = 没有字幕 */
export function useCues(a: Asset): Cue[] | null {
  const [L, setL] = useState<Cue[] | null>(null);
  useEffect(() => {
    let on = true;
    setL(null);
    invoke<{ cues: Cue[] }>("library_cues", { id: a.id })
      .then((r) => on && setL(r.cues))
      .catch(() => on && setL([]));
    return () => {
      on = false;
    };
  }, [a.id]);
  return L;
}

/** 关键帧的位置（秒）；null = 还没读到 */
export function useKeyframes(a: Asset): number[] | null {
  const [L, setL] = useState<number[] | null>(null);
  useEffect(() => {
    let on = true;
    setL(null);
    if (a.type !== "video") return;
    invoke<number[]>("library_keyframes", { id: a.id })
      .then((r) => on && setL(r))
      .catch(() => undefined);
    return () => {
      on = false;
    };
  }, [a.id, a.type]);
  return L;
}

/* ---------------- 剪辑方案 ---------------- */

export function useEdl(a: Asset): { edl: Edl; ready: boolean; set: (next: Edl) => void } {
  const [edl, setEdl] = useState<Edl>(NO_EDL);
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let on = true;
    setReady(false);
    invoke<Edl>("edl_get", { id: a.id })
      .then((r) => on && (setEdl(r), setReady(true)))
      .catch(() => on && (setEdl(NO_EDL), setReady(true)));
    return () => {
      on = false;
    };
  }, [a.id]);
  const set = useCallback(
    (next: Edl) => {
      setEdl(next);
      invoke("edl_set", { id: a.id, edl: next }).catch(() => undefined);
    },
    [a.id],
  );
  return { edl, ready, set };
}

/* ---------------- 导出 ---------------- */

export type ExportState = { st: "run"; pct: number; seg: number; n: number; task?: number } | { st: "ok"; n: number; join: boolean; secs: number; assetId: number } | { st: "err"; err: string };

let exports: Record<number, ExportState> = {};
const subs = new Set<() => void>();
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
  const cur = exports[k.assetId];
  if (cur?.st === "run") put(k.assetId, { ...cur, pct: k.pct, seg: Number(k.note) || cur.seg, task: k.id });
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

export async function exportEdl(a: Asset, n: number, secs: number, opts: ExportOpts) {
  put(a.id, { st: "run", pct: 0, seg: 1, n });
  try {
    const r = await invoke<{ assetId: number }>("task_export_edl", { id: a.id, opts });
    put(a.id, { st: "ok", n, join: opts.join, secs, assetId: r.assetId });
  } catch (e) {
    const msg = errText(e);
    if (msg === "CANCELLED") put(a.id, null);
    else put(a.id, { st: "err", err: msg });
  }
}
export function cancelExport(a: Asset, s: ExportState) {
  if (s.st !== "run") return;
  if (s.task != null) invoke("task_cancel", { id: s.task }).catch(() => undefined);
  put(a.id, null);
  notify(t("已取消导出"), t("没导出完的文件已经删掉"));
}
