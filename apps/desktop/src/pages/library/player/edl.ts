// 剪辑方案（EDL）和按字幕改方案的换算。结构和规则同核心库 crates/captae-core/src/edl.rs（docs/DESIGN.md 6.2）：
// 这里算的和核心库算的要一样，两边用同一组例子核对（crates/captae-core/src/edl_cases.json；这边的测试是同目录的 edl.test.mjs）。
// 这个文件不引别的模块：测试直接用 node 读它。
//
// 规则：
// - 删一句：从留下的段里减去这一句自己的时间，句子之间的画面留着（电影里两句话中间常常是动作，不是空白）。还没标过段时从整条开始减。
// - 留白：紧挨着的前一句、后一句要是还留着，给它们各留 pad 秒，这一句要减的范围相应缩一点（字幕的时间卡得紧，不留会吞字）。
// - 紧挨着的那一句已经删了：它要减的范围按现在的情况重算一遍再减（当初给这一句留的那一点不用留了）；
//   两句中间隔着不到 JOIN 秒的空也减掉。所以一句一句删和一次删几句，结果一样。
// - 只留几句：每句前后各多留 pad 秒，留白重叠的并成一段。
// - 恢复一句：把这一句自己的时间加回去，和挨着的段并起来。

/** 留下的一段：[start, end)，秒。id 只是界面上认它用的（选中、拖动），同一份方案里不重复 */
export type Segment = { id: number; start: number; end: number };

/** 剪辑方案：这条素材留下哪几段、按什么顺序（数组的先后就是导出的先后；空的 = 还没标过，整条都在）。
 *  cut 是按字幕删掉的那几句（记句子的开始秒）：只用来在逐句列表里划掉、可以恢复，导出看的是 segments。
 *  pad 是按字幕剪时留下的句子前后各多留的秒数。v 是结构的版本号。存在素材库里，不动原文件；桌面、网页、iPad 用同一份 */
export type Edl = { v: number; segments: Segment[]; cut: number[]; pad: number };

/** 一句字幕的起止（秒）。句子用开始秒认 */
export type Line = { start: number; end: number };

export const EDL_VERSION = 1;
export const DEFAULT_PAD = 0.3;
export const NO_EDL: Edl = { v: EDL_VERSION, segments: [], cut: [], pad: DEFAULT_PAD };

/** 两个时间差不到这么多就当成挨着（秒） */
const EPS = 0.05;
/** 减完剩下不到这么长的一小截不要（秒）：时间轴上拖出来的段最短也是这么长 */
export const MIN_PIECE = 0.2;
/** 前后两句都删了、中间隔着不到这么久（秒）：中间这一点也删掉，留着只是画面一闪 */
const JOIN = 0.5;

export const total = (L: Segment[]) => L.reduce((n, x) => n + Math.max(0, x.end - x.start), 0);
export const sorted = (L: Segment[]) => [...L].sort((a, b) => a.start - b.start);
export const nextId = (L: Segment[]) => L.reduce((n, x) => Math.max(n, x.id), 0) + 1;
const renumber = (L: Segment[]): Segment[] => L.map((s, i) => ({ ...s, id: i + 1 }));

/** 从几段里去掉 [from, to) 这一截。剩下不到 MIN_PIECE 的一小截不要 */
export function subtract(L: Segment[], from: number, to: number): Segment[] {
  if (to <= from) return sorted(L);
  const out: Segment[] = [];
  for (const s of sorted(L)) {
    if (to <= s.start || from >= s.end) {
      out.push(s);
      continue;
    }
    if (from - s.start >= MIN_PIECE) out.push({ id: s.id, start: s.start, end: from });
    if (s.end - to >= MIN_PIECE) out.push({ id: 0, start: to, end: s.end });
  }
  return out;
}

/** 第 i 句要减的范围：前一句、后一句还留着的，给它留 pad 秒 */
function rangeOf(i: number, all: Line[], gone: number[], pad: number): [number, number] {
  const c = all[i];
  let from = c.start;
  let to = c.end;
  if (i > 0 && !gone.includes(all[i - 1].start)) from = Math.max(c.start, all[i - 1].end + pad);
  if (i + 1 < all.length && !gone.includes(all[i + 1].start)) to = Math.min(c.end, all[i + 1].start - pad);
  return [from, to];
}

/** 删掉几句（lines 是要删的句子的开始秒，all 是这条素材全部的句子，按时间排）。回新的方案 */
export function cutLines(dur: number, edl: Edl, lines: number[], all: Line[]): Edl {
  const picked: number[] = [];
  all.forEach((c, i) => {
    if (lines.includes(c.start)) picked.push(i);
  });
  if (!picked.length) return edl;
  const gone = [...new Set([...edl.cut, ...picked.map((i) => all[i].start)])].sort((a, b) => a - b);
  const blank = !edl.segments.length;
  let L: Segment[] = blank ? [{ id: 1, start: 0, end: dur }] : edl.segments;
  const sub = (i: number) => {
    const [from, to] = rangeOf(i, all, gone, edl.pad);
    if (to - from > EPS) L = subtract(L, from, to);
  };
  for (const i of picked) {
    const c = all[i];
    // 前一句已经删了：它的范围重算一遍（当初给这一句留的那一点不用留了），中间很短的空也减掉
    if (i > 0 && gone.includes(all[i - 1].start)) {
      sub(i - 1);
      if (c.start - all[i - 1].end < JOIN) L = subtract(L, all[i - 1].end, c.start);
    }
    sub(i);
    if (i + 1 < all.length && gone.includes(all[i + 1].start)) {
      sub(i + 1);
      if (all[i + 1].start - c.end < JOIN) L = subtract(L, c.end, all[i + 1].start);
    }
  }
  L = sorted(L);
  // 本来没标过段、减完还是整条（留白把要删的句子占满了）：照旧算没标过
  const whole = blank && L.length === 1 && L[0].start <= 0 && L[0].end >= dur;
  return { v: EDL_VERSION, segments: whole ? [] : renumber(L), cut: gone, pad: edl.pad };
}

/** 只留这几句：每句前后各多留 pad 秒，留白重叠的并成一段；其余的句子都记成删掉的 */
export function keepLines(dur: number, edl: Edl, lines: number[], all: Line[]): Edl {
  const out: Segment[] = [];
  for (const c of all) {
    if (!lines.includes(c.start)) continue;
    const s = Math.max(0, c.start - edl.pad);
    const e = Math.min(dur, c.end + edl.pad);
    // 整句都在片子结束以后（字幕比片子长）：留不出东西，不算一段（和核心库 edl.rs 的 keep_lines 一样）
    if (e <= s + EPS) continue;
    const last = out[out.length - 1];
    if (last && s <= last.end + EPS) last.end = Math.max(last.end, e);
    else out.push({ id: 0, start: s, end: e });
  }
  return { v: EDL_VERSION, segments: renumber(out), cut: all.map((c) => c.start).filter((x) => !lines.includes(x)), pad: edl.pad };
}

/** 恢复一句：把这一句自己的时间加回去，和挨着的段并起来。都恢复了、又回到整条，算作没标过 */
export function restoreLine(dur: number, edl: Edl, line: Line): Edl {
  const out: Segment[] = [];
  // 整句都在片子结束以后的加不回东西（同 keepLines）
  const [ls, le] = [Math.max(0, line.start), Math.min(dur, line.end)];
  const add: Segment[] = le > ls + EPS ? [{ id: 0, start: ls, end: le }] : [];
  for (const s of sorted([...edl.segments, ...add])) {
    const last = out[out.length - 1];
    if (last && s.start <= last.end + EPS) last.end = Math.max(last.end, s.end);
    else out.push({ ...s });
  }
  const cut = edl.cut.filter((x) => x !== line.start);
  const whole = out.length === 1 && out[0].start <= EPS && out[0].end >= dur - EPS;
  return { v: EDL_VERSION, segments: whole && !cut.length ? [] : renumber(out), cut, pad: edl.pad };
}

/** 这一句还在不在留下的段里（按字幕删了的、或者不在标出的段里的） */
export const lineKept = (L: Segment[], c: Line) => !L.length || L.some((s) => c.start < s.end && c.end > s.start);

/** 两份方案是不是一样（撤销、自动保存用：没变就不记、不存） */
export function sameEdl(a: Edl, b: Edl): boolean {
  if (a === b) return true;
  if (a.pad !== b.pad || a.segments.length !== b.segments.length || a.cut.length !== b.cut.length) return false;
  return a.segments.every((s, i) => s.id === b.segments[i].id && s.start === b.segments[i].start && s.end === b.segments[i].end) && a.cut.every((x, i) => x === b.cut[i]);
}

/* ---------------- 撤销 / 重做 ----------------
 * 只管这次打开期间的改动（不存进素材库）。拖动时一路在变，松手才算一步：live 的改动只换「现在的样子」，不进历史。
 * tag：连着几次同一种小改动（把手上按方向键一帧一帧挪）并成一步。 */

export type History = { now: Edl; base: Edl; undo: Edl[]; redo: Edl[]; tag: string | null; at: number };

export const newHistory = (e: Edl): History => ({ now: e, base: e, undo: [], redo: [], tag: null, at: 0 });

/** 一次最多记多少步 */
const MAX_UNDO = 200;
/** 同一个 tag 的改动隔不到这么久（毫秒）并成一步 */
const MERGE_MS = 800;

/** 改一下。live = 还在拖（不进历史）；松手时再不带 live 调一次，才记成一步 */
export function change(h: History, next: Edl, opts: { live?: boolean; tag?: string; at?: number } = {}): History {
  if (opts.live) return { ...h, now: next };
  if (sameEdl(next, h.base)) return { ...h, now: h.base };
  const at = opts.at ?? 0;
  const merge = !!opts.tag && opts.tag === h.tag && at - h.at < MERGE_MS && h.undo.length > 0;
  const undo = merge ? h.undo : [...h.undo, h.base].slice(-MAX_UNDO);
  return { now: next, base: next, undo, redo: [], tag: opts.tag ?? null, at };
}

export function undo(h: History): History {
  if (!h.undo.length) return h;
  const prev = h.undo[h.undo.length - 1];
  return { now: prev, base: prev, undo: h.undo.slice(0, -1), redo: [...h.redo, h.base], tag: null, at: 0 };
}

export function redo(h: History): History {
  if (!h.redo.length) return h;
  const next = h.redo[h.redo.length - 1];
  return { now: next, base: next, undo: [...h.undo, h.base], redo: h.redo.slice(0, -1), tag: null, at: 0 };
}
