// 播放器和剪辑的数据：和后端说话的结构、剪辑方案的几个算法、时间的写法。
// 1.0 设计稿（D1）的骨架：命令还没有真后端，结构是照 PLAN 第 3 节 D 定的，接 libmpv 和核心库时照这里的字段给。
import { t } from "@/i18n";
import type { Asset } from "../model";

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
  | { op: "subLift"; frac: number };

/** 剪辑方案里的一段 */
export type Segment = { id: number; start: number; end: number };
/** 剪辑方案（EDL）：这条素材留下哪几段、按什么顺序。cut 是按字幕删掉的那几句（记句子的开始秒，逐句列表里划掉、可以恢复）；
 *  pad 是按字幕剪时每句前后多留的秒数。存在素材库里，不动原文件；桌面、网页、iPad 用同一份 */
export type Edl = { segments: Segment[]; cut: number[]; pad: number };
export const NO_EDL: Edl = { segments: [], cut: [], pad: 0.3 };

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

export const total = (L: Segment[]) => L.reduce((n, x) => n + Math.max(0, x.end - x.start), 0);
export const sorted = (L: Segment[]) => [...L].sort((a, b) => a.start - b.start);
export const nextId = (L: Segment[]) => L.reduce((n, x) => Math.max(n, x.id), 0) + 1;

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

/** 从几段里去掉 [from, to) 这一截（按字幕删一句） */
export function subtract(L: Segment[], from: number, to: number): Segment[] {
  const out: Segment[] = [];
  for (const s of sorted(L)) {
    if (to <= s.start || from >= s.end) out.push(s);
    else {
      if (from - s.start > 0.05) out.push({ ...s, end: from });
      if (s.end - to > 0.05) out.push({ id: 0, start: to, end: s.end });
    }
  }
  return out.map((s, i) => ({ ...s, id: i + 1 }));
}

/** 按字幕删掉几句以后留下的段：还没标过段时从整条开始减；已经标过的，在标好的段里减。
 *  只去掉这一句自己的时间，句子之间的画面留着（电影里两句话中间常常是动作，不是空白）。
 *  留白 pad：紧挨着的前后两句要是留着，各给它们留 pad 秒，删的范围相应缩一点（句子的时间卡得紧，不留会吞字）。
 *  all 是这条素材全部的句子（按时间排），cut 是已经删掉的那些句子的开始秒 */
export function cutLines(a: Asset, edl: Edl, lines: Cue[], all: Cue[]): Segment[] {
  const d = a.durS ?? 0;
  const gone = new Set([...edl.cut, ...lines.map((c) => c.start)]);
  let L: Segment[] = edl.segments.length ? edl.segments : [{ id: 1, start: 0, end: d }];
  for (const c of lines) {
    const i = all.findIndex((x) => x.start === c.start);
    const p = i > 0 ? all[i - 1] : null;
    const n = i >= 0 && i < all.length - 1 ? all[i + 1] : null;
    const from = p && !gone.has(p.start) ? Math.max(c.start, p.end + edl.pad) : c.start;
    const to = n && !gone.has(n.start) ? Math.min(c.end, n.start - edl.pad) : c.end;
    if (to - from > 0.05) L = subtract(L, from, to);
  }
  return L;
}
/** 只留这几句：每句前后各多留 pad 秒，挨着的并成一段 */
export function keepLines(a: Asset, pad: number, lines: Cue[]): Segment[] {
  const d = a.durS ?? 0;
  const out: Segment[] = [];
  for (const c of [...lines].sort((x, y) => x.start - y.start)) {
    const s = Math.max(0, c.start - pad);
    const e = Math.min(d, c.end + pad);
    const last = out[out.length - 1];
    if (last && s <= last.end) last.end = Math.max(last.end, e);
    else out.push({ id: out.length + 1, start: s, end: e });
  }
  return out;
}

/** 这一句还在不在留下的段里（按字幕删了的、或者不在标出的段里的） */
export const lineKept = (L: Segment[], c: Cue) => !L.length || L.some((s) => c.start < s.end && c.end > s.start);
