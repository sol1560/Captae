// 播放器的状态。剪辑方案、关键帧、导出的状态在 edit.ts。
// - usePlayer：订阅播放器（engine.ts）。整个窗口只有一个播放器，这个 hook 只是「我要用这条素材」：挂上时打开（已经开着就接着用），
//   摘掉时放手。位置、暂停、轨道由后端的事件推过来（macOS：libmpv，一秒最多十次），toggle / seek 这些是先在本地记上、再发命令。
//   演示构建没有后端，还是只在本地记（useMockPlayer）。
// - playerSeek / playerNow：给不走 React 的地方用（剪辑的时间轴拖动时让画面跟着走）。
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { notify } from "@/lib/notify";
import { showAsset } from "../act";
import type { Asset } from "../model";
import * as engine from "./engine";
import type { AudioTrack, Cue, PlayerInfo, SubTrack } from "./model";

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
  /** 用键盘改了几次音量、静音：每变一次，画面上闪一下现在的音量 */
  volKey: number;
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
  /** 音量滑块和 ↑ ↓ 管不管用（网页版在 iPhone、iPad 的 Safari 和触屏上不管用，只留静音；engine.ts 的 VOLUME_SLIDER） */
  volSlider: boolean;
  toggle: () => void;
  /** scrub = 正在拖（按关键帧跳，快）；松手时再不带 scrub 调一次，精确落到那一帧 */
  seek: (to: number, scrub?: boolean) => void;
  step: (frames: number) => void;
  setSpeed: (v: number) => void;
  setVolume: (v: number) => void;
  setMuted: (on: boolean) => void;
  /** 键盘 ↑ ↓：音量调一档（正数往上） */
  nudgeVolume: (d: number) => void;
  /** 键盘 M：静音 / 恢复 */
  toggleMute: () => void;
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
      volKey: live.volKey,
      sid: mine ? live.sid : null,
      aid: mine ? live.aid : null,
      subs: mine ? live.subs : [],
      audio: mine ? live.audio : [],
      seeking: mine && live.seeking,
      backend: engine.BACKEND,
      src: mine ? live.src : "",
      canShot: engine.BACKEND === "native",
      volSlider: engine.VOLUME_SLIDER,
      toggle: engine.toggle,
      seek: engine.seek,
      step: engine.step,
      setSpeed: engine.setSpeed,
      setVolume: engine.setVolume,
      setMuted: engine.setMuted,
      nudgeVolume: engine.nudgeVolume,
      toggleMute: engine.toggleMute,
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
  // 音量、静音和正式版一样记着（同一份界面偏好），演示构建里刷新页面也还在
  const [vol, setVol] = useState(engine.savedVolume);
  const [volKey, setVolKey] = useState(0);
  const { volume, muted } = vol;
  const change = useCallback((f: (v: { volume: number; muted: boolean }) => { volume: number; muted: boolean }, key = false) => {
    setVol((v) => {
      const n = f(v);
      engine.saveVolume(n.volume, n.muted);
      return n;
    });
    if (key) setVolKey((k) => k + 1);
  }, []);
  const clampVol = (v: number) => Math.max(0, Math.min(100, Math.round(v)));
  const setVolume = useCallback((v: number) => change((cur) => ({ volume: clampVol(v), muted: clampVol(v) > 0 ? false : cur.muted })), [change]);
  const setMuted = useCallback((on: boolean) => change((v) => (!on && v.volume === 0 ? { volume: 50, muted: false } : { ...v, muted: on })), [change]);
  const nudgeVolume = useCallback((d: number) => change((v) => ({ volume: clampVol(v.volume + d), muted: d > 0 && clampVol(v.volume + d) > 0 ? false : v.muted }), true), [change]);
  const toggleMute = useCallback(() => change((v) => (v.muted && v.volume === 0 ? { volume: 50, muted: false } : { ...v, muted: !v.muted }), true), [change]);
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
    volKey,
    sid,
    aid,
    subs: info?.subs ?? [],
    audio: info?.audio ?? [],
    seeking: false,
    backend: "mock",
    src: "",
    canShot: true,
    volSlider: true,
    toggle: useCallback(() => setPlaying((v) => !v), []),
    seek,
    // 逐帧：按这条片子的帧率算（不知道就 24）
    step: useCallback((n: number) => setPos((p) => Math.max(0, Math.min(live.current.d, p + n / live.current.fps))), []),
    setSpeed,
    setVolume,
    setMuted,
    nudgeVolume,
    toggleMute,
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
