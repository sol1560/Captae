// 播放器、剪辑方案、导出的状态。
// - usePlayer：订阅播放器（engine.ts）。整个窗口只有一个播放器，这个 hook 只是「我要用这条素材」：挂上时打开（已经开着就接着用），
//   摘掉时放手。位置、暂停、轨道由后端的事件推过来（macOS：libmpv，一秒最多十次），toggle / seek 这些是先在本地记上、再发命令。
//   演示构建没有后端，还是只在本地记（useMockPlayer）。
// - playerSeek / playerNow：给不走 React 的地方用（剪辑的时间轴拖动时让画面跟着走）。
// - useEdl：剪辑方案读一次（edl_get），改了马上存（edl_set）。
// - useExport：导出的进度（task 事件，kind = export）。
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { notify } from "@/lib/notify";
import { onEvent } from "@/lib/store";
import { showAsset } from "../act";
import type { Asset } from "../model";
import * as engine from "./engine";
import { NO_EDL, type AudioTrack, type Cue, type Edl, type ExportOpts, type PlayerInfo, type SubTrack } from "./model";

/* ---------------- 播放器 ---------------- */

export type Player = {
  /** loading：刚点开、还没出第一帧 */
  status: "loading" | "ready" | "cant";
  info: PlayerInfo | null;
  dur: number;
  pos: number;
  playing: boolean;
  speed: number;
  /** 0–100 */
  volume: number;
  muted: boolean;
  sid: number | null;
  aid: number | null;
  subs: SubTrack[];
  audio: AudioTrack[];
  /** 跳转还没完成（画面还没到） */
  seeking: boolean;
  /** native：macOS 上的 libmpv（画面是网页下面的原生层）；video：Windows、Linux 上系统的 <video>；mock：演示构建 */
  backend: engine.Backend;
  /** video 后端：<video> 要读的地址 */
  src: string;
  /** 能不能截一帧（只有 libmpv 能） */
  canShot: boolean;
  toggle: () => void;
  /** scrub = 正在拖（按关键帧跳，快）；松手时再不带 scrub 调一次，精确落到那一帧 */
  seek: (to: number, scrub?: boolean) => void;
  step: (frames: number) => void;
  setSpeed: (v: number) => void;
  setVolume: (v: number) => void;
  setMuted: (on: boolean) => void;
  setSid: (id: number | null) => void;
  setAid: (id: number) => void;
  /** 截一帧存进素材库 */
  shot: () => void;
};

/** 跳到某一秒（不走 React 的地方用，比如时间轴拖动）。scrub = 正在拖 */
export const playerSeek = (to: number, scrub?: boolean) => engine.seek(to, scrub);
/** 现在播到哪（秒） */
export const playerNow = () => engine.now();
/** 这条素材是不是正在播放器里开着（小预览挂上时用：从放大后的预览回来，接着显示播放器） */
export const playerHas = (id: number) => {
  const s = engine.snapshot();
  return s.id === id && (s.status === "ready" || s.status === "loading");
};

function useRealPlayer(a: Asset, start?: { at?: number; play?: boolean }): Player {
  const live = useSyncExternalStore(engine.subscribe, engine.snapshot);
  useEffect(() => {
    engine.acquire(a, start);
    return engine.release;
  }, [a.id]); // eslint-disable-line react-hooks/exhaustive-deps
  const shot = useCallback(() => engine.shot(a), [a]);
  // 还没轮到这条素材（上一条还开着）时按「正在打开」算
  const mine = live.id === a.id;
  return useMemo(
    () => ({
      status: !mine || live.status === "idle" ? "loading" : live.status,
      info: mine ? live.info : null,
      dur: (mine && live.dur) || a.durS || 0,
      pos: mine ? live.pos : (start?.at ?? 0),
      playing: mine && live.playing,
      speed: live.speed,
      volume: live.volume,
      muted: live.muted,
      sid: mine ? live.sid : null,
      aid: mine ? live.aid : null,
      subs: mine ? live.subs : [],
      audio: mine ? live.audio : [],
      seeking: mine && live.seeking,
      backend: engine.BACKEND,
      src: mine ? live.src : "",
      canShot: engine.BACKEND === "native",
      toggle: engine.toggle,
      seek: engine.seek,
      step: engine.step,
      setSpeed: engine.setSpeed,
      setVolume: engine.setVolume,
      setMuted: engine.setMuted,
      setSid: engine.setSid,
      setAid: engine.setAid,
      shot,
    }),
    [live, mine, a.durS, shot], // eslint-disable-line react-hooks/exhaustive-deps
  );
}

/** 演示构建：没有后端推位置，只在本地记；画面是 player_open 给的剧照 */
function useMockPlayer(a: Asset, start?: { at?: number; play?: boolean }): Player {
  const [info, setInfo] = useState<PlayerInfo | null>(null);
  const [pos, setPos] = useState(start?.at ?? 0);
  const [playing, setPlaying] = useState(start?.play ?? false);
  const [speed, setSpeed] = useState(1);
  const [volume, setVolume] = useState(100);
  const [muted, setMuted] = useState(false);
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
    volume,
    muted,
    sid,
    aid,
    subs: info?.subs ?? [],
    audio: info?.audio ?? [],
    seeking: false,
    backend: "mock",
    src: "",
    canShot: true,
    toggle: useCallback(() => setPlaying((v) => !v), []),
    seek,
    // 逐帧：按这条片子的帧率算（不知道就 24）
    step: useCallback((n: number) => setPos((p) => Math.max(0, Math.min(live.current.d, p + n / live.current.fps))), []),
    setSpeed,
    setVolume,
    setMuted,
    setSid,
    setAid,
    shot,
  };
}

/** 后端是启动时就定了的，不会中途换，所以这里按它挑一个 hook */
export const usePlayer: (a: Asset, start?: { at?: number; play?: boolean }) => Player = engine.BACKEND === "mock" ? useMockPlayer : useRealPlayer;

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
