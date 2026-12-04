// 播放器和剪辑的数据：和后端说话的结构、剪辑方案的几个算法、时间的写法。
// 1.0 设计稿（D1）的骨架：命令还没有真后端，结构是照 PLAN 第 3 节 D 定的，接 libmpv 和核心库时照这里的字段给。
import { t } from "@/i18n";

/** 字幕轨：内嵌在文件里的、Captae 生成的（语音识别、从网站下的）。lang 是后端按当前语言写好的名字（「英文」「中文」） */
export type SubTrack = { id: number; source: "embedded" | "captae"; lang: string };
/** 音轨：label 是后端写好的一句（「英语 · 立体声」） */
export type AudioTrack = { id: number; label: string };

/** player_open 的结果。status = cant：这台电脑上没法在这里播放（macOS 上没找到 libmpv、文件读不了） */
export type PlayerInfo = {
  status: "ready" | "cant";
  kind: "video" | "audio";
  dur: number;
  subs: SubTrack[];
  audio: AudioTrack[];
  sid: number | null;
  aid: number | null;
  /** 一秒几帧（逐帧前后、时间轴把手上按方向键挪一帧用）；纯音频或者读不到时没有，界面按 24 算 */
  fps?: number;
  /** 没有原生画面层的地方（演示构建、网页版的退路）用来顶替画面的静态图，按时间排 */
  stills?: { at: number; src: string }[];
};

/** 后端推过来的播放器状态（桌面端的事件 captae://player，`src-tauri/src/player/mod.rs` 的 Snapshot）。位置一秒最多推十次 */
export type PlayerPush = {
  /** 哪条素材 */
  id: number;
  dur: number;
  fps?: number;
  pos: number;
  paused: boolean;
  speed: number;
  /** 0–100 */
  volume: number;
  muted: boolean;
  sid: number | null;
  aid: number | null;
  subs: SubTrack[];
  audio: AudioTrack[];
  /** 跳转还没完成（等 mpv 的 playback-restart） */
  seeking: boolean;
  /** 播到头了，停在最后一帧 */
  ended: boolean;
  /** 第几次「画面到了」：靠它知道某一次跳转做完了 */
  restarts: number;
};

/** 发给后端的一条操作（命令 player_cmd） */
export type PlayerCmd =
  | { op: "pause"; on: boolean }
  | { op: "seek"; to: number; exact: boolean }
  | { op: "step"; frames: number }
  | { op: "speed"; v: number }
  | { op: "volume"; v: number }
  | { op: "mute"; on: boolean }
  | { op: "sid"; id: number | null }
  | { op: "aid"; id: number }
  | { op: "subLift"; frac: number }
  /** 主窗口进、出全屏（放大后的预览里的「全屏」） */
  | { op: "fullscreen"; on: boolean }
  /** 主窗口现在是不是全屏：回 off / entering / on / exiting */
  | { op: "fsState" }
  /** ⌘Z / ⇧⌘Z 归不归页面（剪辑页开着时归它；macOS 上这两个键先到菜单栏，由菜单转过来） */
  | { op: "undoKeys"; on: boolean };

// 剪辑方案的结构和算法在 edl.ts（和核心库同一套规则，两边用同一组例子核对）
export { cutLines, keepLines, lineKept, nextId, NO_EDL, restoreLine, sorted, subtract, total, type Edl, type Segment } from "./edl";

export type Cue = { start: number; end: number; text: string };

export type ExportOpts = {
  /** 无损：每段从最近的关键帧开始，不重新编码；精确：从选中的那一帧开始，重新编码 */
  lossless: boolean;
  /** 拼成一条，还是每段各自一个文件 */
  join: boolean;
  /** 只导出这一段（段列表里每段后面的「单独导出」） */
  only?: number;
};

export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2] as const;

/** 倍速的写法：1× / 1.25× */
export const speedLabel = (v: number) => `${String(v).replace(/\.0$/, "")}×`;

export const subLabel = (s: SubTrack) => (s.source === "embedded" ? t("内嵌 · {lang}", { lang: s.lang }) : t("Captae 生成 · {lang}", { lang: s.lang }));

/** 3:32 / 1:03:32（控制条、逐句列表、画面命中上的时间） */
export function mmss(s: number): string {
  const r = Math.max(0, Math.floor(s));
  const h = Math.floor(r / 3600);
  const m = Math.floor((r % 3600) / 60);
  const x = String(r % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${x}` : `${m}:${x}`;
}
/** 3:32.4（端点、段列表：到十分之一秒） */
export function mmssd(s: number): string {
  const ds = Math.round(Math.max(0, s) * 10);
  const whole = Math.floor(ds / 10);
  return `${mmss(whole)}.${ds % 10}`;
}

/** 离 x 最近的关键帧（无损导出时端点吸过去）；没有关键帧表就原样 */
export function snapTo(keys: number[] | null, x: number, within = Infinity): number {
  if (!keys?.length) return x;
  let best = keys[0];
  for (const k of keys) if (Math.abs(k - x) < Math.abs(best - x)) best = k;
  return Math.abs(best - x) <= within ? best : x;
}
/** x 前面最近的关键帧（无损导出实际开始的地方） */
export function keyBefore(keys: number[] | null, x: number): number {
  if (!keys?.length) return x;
  let best = keys[0];
  for (const k of keys) if (k <= x + 0.001) best = k;
  return best;
}

/** x 往 dir 方向（-1 往前、1 往后）的下一个关键帧；那边没有了就原样 */
export function keyNext(keys: number[] | null, x: number, dir: number): number {
  if (!keys?.length) return x;
  const L = dir < 0 ? keys.filter((k) => k < x - 0.0005) : keys.filter((k) => k > x + 0.0005);
  if (!L.length) return x;
  return dir < 0 ? Math.max(...L) : Math.min(...L);
}
