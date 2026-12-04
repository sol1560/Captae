// 时间轴（1.0 设计稿 D1 的骨架）：刻度、胶片条、关键帧刻度、波形、播放头，上面叠着标出来的若干段（两端可拖），能放大缩小。
// 四套 UI 库里都没有视频时间轴（查过 affectUI 全目录、HeroUI、React Bits、BoardUI），这是 Captae 自己的东西，照 Trim.tsx 的写法自己写：
// 选区外淡下去、段的框和把手、1:1 跟手。版式参考了 affectUI Trace Waterfall（付费，只看版式）：上面一条刻度、一根贯穿的当前位置线。
// 交互参考 LosslessCut：拖一下标一段、I / O 标起止、无损时起点吸到关键帧；样子是 Captae 自己的。
// - 预览时：点或拖都是跳到那里。剪辑时：在刻度上点、拖是跳；在胶片条上拖是标一段，点是跳；拖段的两端改起止。
// - 无损（按关键帧）时：起点只能落在关键帧上，拖的时候直接吸过去；终点随意。
// - 放大以后下面多一条全长的小条：看得出现在看的是哪一截，点一下挪过去。
// - 键盘：段两端的把手能用 Tab 走到，←→ 挪一帧（按这条片子的帧率），按住 Shift 挪 1 秒；无损时起点照旧只落在关键帧上。
// 动效（docs/MOTION.md j）：拖动 1:1 跟手、不加缓动、松手不带惯性（标的是一个时间点，停在手停的地方）；
// 胶片条的帧第一次取到时从封面淡入 300ms（只动透明度，减少动效时也留着），这条素材淡入过就不再重播；
// 放大、挪动以后换上来的那一批直接换（跟着操作变的数据不做动画）。其余不动。
import { MinusSignIcon, PlusSignIcon } from "@hugeicons/core-free-icons";
import { useEffect, useMemo, useRef, useState, type KeyboardEvent as RKeyboardEvent, type PointerEvent as RPointerEvent } from "react";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { t } from "@/i18n";
import { fileSrc, invoke } from "@/lib/bridge";
import { TipIcon } from "@/parts";
import type { Asset } from "../model";
import type { SetOpts } from "./edit";
import { keyBefore, keyNext, mmss, mmssd, nextId, snapTo, sorted, type Cue, type Segment } from "./model";

/** edge 的 off：按下时鼠标离这一端差多少秒（把手挂在段的外侧，抓的地方不在端点上）。拖的时候一直减掉它，端点跟着手走、按下的那一下不跳 */
type Drag = { kind: "seek" } | { kind: "new"; from: number; id: number | null; x0: number } | { kind: "edge"; id: number; edge: "start" | "end"; off: number };

export type TimelineProps = {
  a: Asset;
  dur: number;
  pos: number;
  onSeek: (to: number, scrub?: boolean) => void;
  /** 剪辑：能标段、拖两端；预览时只看和跳 */
  edit: boolean;
  segments: Segment[];
  active: number | null;
  onActive: (id: number | null) => void;
  /** 改了段。拖的时候一路带 live（只换样子），松手时不带 live 再给一次（这才存、才算一步撤销） */
  onSegments: (next: Segment[], opts?: SetOpts) => void;
  keys: number[] | null;
  /** 现在看的是哪一截（关键帧多到分段给的片子，跟着这一截去要） */
  onView?: (from: number, to: number) => void;
  /** 无损导出：起点吸到关键帧 */
  lossless: boolean;
  /** 这条片子一秒几帧（把手上按方向键挪一帧用）；不知道时按 24 */
  fps?: number;
  /** 逐句字幕：时间轴最下面一行小横条，看得出哪里有人说话 */
  cues?: Cue[] | null;
  /** 按了 I、还没按 O：起点先画一条线 */
  markIn: number | null;
  onMarkIn: () => void;
  onMarkOut: () => void;
};

/** 刻度的间隔（秒）：这一屏里大约 8 格 */
const STEPS = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800];
const stepFor = (span: number) => STEPS.find((s) => span / s <= 9) ?? 3600;

/** 每条时间轴一个名字：后端按它认「同一条时间轴又来了新的请求」，上一次里还没取的小图就不取了 */
let laneSeq = 0;

/** 这一截的胶片条（按缩放分级、按需要取）。帧没到之前留着上一批，不闪。
 *  换了一截（放大、挪动）马上要新的，上一次还没取的那几张后端不再取；离开时说一声不要了 */
function useStrip(a: Asset, from: number, to: number, n: number): string[] {
  const [L, setL] = useState<string[]>([]);
  const [lane] = useState(() => `tl-${++laneSeq}`);
  const on = a.type === "video" && a.exists;
  useEffect(() => {
    if (!on) return setL([]);
    let live = true;
    invoke<string[]>("library_frames_at", { id: a.id, from, to, n, lane })
      .then((r) => live && setL(r))
      // 被新的请求顶掉（CANCELLED）、取不出来：留着上一批
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [a.id, on, from, to, n, lane]);
  useEffect(() => {
    if (!on) return;
    return () => {
      invoke("library_frames_at", { id: a.id, n: 0, lane }).catch(() => undefined);
    };
  }, [a.id, on, lane]);
  return L;
}
function usePeaks(a: Asset, from: number, to: number, n: number): number[] | null {
  const [L, setL] = useState<number[] | null>(null);
  useEffect(() => {
    if (!a.exists) return;
    let on = true;
    invoke<number[]>("library_waveform", { id: a.id, n, from, to })
      .then((r) => on && setL(r))
      .catch(() => undefined);
    return () => {
      on = false;
    };
  }, [a.id, a.exists, from, to, n]);
  return L;
}

export function Timeline(p: TimelineProps) {
  const { a, dur, pos, segments, keys } = p;
  const video = a.type === "video";
  const [view, setView] = useState<[number, number]>([0, dur]);
  const [drag, setDrag] = useState<Drag | null>(null);
  /** 正在拖的那一端旁边的小字：时间，和吸没吸到关键帧 */
  const [tip, setTip] = useState<{ at: number; snapped: boolean; len?: number } | null>(null);
  const track = useRef<HTMLDivElement>(null);
  /** 拖的时候最后给出去的那一份：松手时照它记一步 */
  const dragged = useRef<Segment[] | null>(null);
  useEffect(() => setView([0, dur]), [a.id, dur]);

  const [from, to] = view;
  const span = Math.max(0.001, to - from);
  const zoomed = span < dur - 0.01;
  const { onView } = p;
  useEffect(() => onView?.(from, to), [onView, from, to]);
  /** 拖动中：只换样子 */
  const drawing = (next: Segment[]) => {
    dragged.current = next;
    p.onSegments(next, { live: true });
  };
  const x = (s: number) => ((s - from) / span) * 100;
  const inView = (s: number) => s >= from - 0.001 && s <= to + 0.001;

  const frames = useStrip(a, from, to, 12);
  const peaks = usePeaks(a, from, to, 150);
  const step = stepFor(span);
  const ticks = useMemo(() => {
    const out: number[] = [];
    for (let s = Math.ceil(from / step) * step; s <= to + 0.0001; s += step) out.push(Math.round(s * 10) / 10);
    return out;
  }, [from, to, step]);
  const keysIn = useMemo(() => (keys ?? []).filter(inView), [keys, from, to]); // eslint-disable-line react-hooks/exhaustive-deps
  // 波形的 150 根条、字幕的小横条（可能几百条）：拖段、拖进度时这个部件每帧都重画，这两排只跟着数据和看的是哪一截变，
  // 记住以后每帧不用再把几百个元素重新比一遍（同上面逐句列表的那一条，2026-12-03 实测）
  const waveBars = useMemo(
    () => Array.from({ length: 150 }, (_, i) => <i key={i} style={{ transform: `scaleY(${Math.max(0.06, Math.min(1, peaks?.[i] ?? 0.08)).toFixed(3)})` }} />),
    [peaks],
  );
  const cueMarks = useMemo(
    () =>
      (p.cues ?? [])
        .filter((c) => c.end >= from && c.start <= to)
        .map((c) => <i key={c.start} style={{ left: `${Math.max(0, x(c.start))}%`, width: `${Math.max(0.25, Math.min(100, x(c.end)) - Math.max(0, x(c.start)))}%` }} />),
    [p.cues, from, to], // eslint-disable-line react-hooks/exhaustive-deps
  );
  // 关键帧刻度太密就不画（全长时几百根挤成一条线，看不出东西）
  const showKeys = video && keysIn.length > 0 && keysIn.length <= 90;

  /* ---------------- 放大缩小 ---------------- */

  const zoom = (f: number) => {
    const next = Math.max(Math.min(dur, 12), Math.min(dur, span * f));
    // 围着播放头放大（它在这一屏里时），不然围着中间
    const c = inView(pos) ? pos : from + span / 2;
    const k = (c - from) / span;
    const a0 = Math.max(0, Math.min(dur - next, c - next * k));
    setView([a0, a0 + next]);
  };
  const moveTo = (center: number) => {
    const a0 = Math.max(0, Math.min(dur - span, center - span / 2));
    setView([a0, a0 + span]);
  };

  /* ---------------- 指针：跳、标一段、拖两端 ---------------- */

  /** 鼠标对着第几秒，不夹在片头片尾之间：把手挂在段的外侧，段顶着片头、片尾时把手在时间轴外面 */
  const rawAt = (clientX: number) => {
    const r = track.current!.getBoundingClientRect();
    return from + ((clientX - r.left) / r.width) * span;
  };
  const timeAt = (clientX: number) => Math.max(0, Math.min(dur, rawAt(clientX)));
  /** 起点：无损时落到最近的关键帧上 */
  const startAt = (s: number) => (p.lossless && video ? snapTo(keys, s) : s);

  const down = (e: RPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const el = e.target as HTMLElement;
    const at = timeAt(e.clientX);
    const edge = el.closest<HTMLElement>("[data-edge]");
    const seg = el.closest<HTMLElement>("[data-seg]");
    e.currentTarget.setPointerCapture(e.pointerId);
    if (p.edit && edge && seg) {
      const id = Number(seg.dataset.seg);
      const which = edge.dataset.edge as "start" | "end";
      const cur = segments.find((s) => s.id === id);
      p.onActive(id);
      // 差距按没夹过的位置算：段顶着片尾时把手在时间轴右边外面，夹过以后差距成了 0，一拖端点又会先跳过去
      setDrag({ kind: "edge", id, edge: which, off: cur ? rawAt(e.clientX) - (which === "start" ? cur.start : cur.end) : 0 });
      return;
    }
    if (p.edit && seg) {
      p.onActive(Number(seg.dataset.seg));
      p.onSeek(at);
      setDrag({ kind: "seek" });
      return;
    }
    if (p.edit && !el.closest(".tl-ruler")) {
      // 胶片条上：先当成点一下（跳过去），拖出 4px 才算标一段
      p.onSeek(at);
      setDrag({ kind: "new", from: at, id: null, x0: e.clientX });
      return;
    }
    p.onSeek(at, true);
    setDrag({ kind: "seek" });
  };
  const move = (e: RPointerEvent<HTMLDivElement>) => {
    if (!drag) return;
    const at = timeAt(e.clientX);
    if (drag.kind === "seek") return p.onSeek(at, true);
    if (drag.kind === "new") {
      if (drag.id == null && Math.abs(e.clientX - drag.x0) < 4) return;
      const s0 = startAt(Math.min(drag.from, at));
      const e0 = Math.max(drag.from, at, s0 + 0.2);
      const id = drag.id ?? nextId(segments);
      drawing(drag.id == null ? [...segments, { id, start: s0, end: e0 }] : segments.map((s) => (s.id === id ? { ...s, start: s0, end: e0 } : s)));
      if (drag.id == null) {
        setDrag({ ...drag, id });
        p.onActive(id);
      }
      p.onSeek(at, true);
      setTip({ at, snapped: false, len: e0 - s0 });
      return;
    }
    const cur = segments.find((s) => s.id === drag.id);
    if (!cur) return;
    // 端点 = 手现在的位置减去按下时差的那一点：1:1 跟手，没有缓动
    const edgeAt = Math.max(0, Math.min(dur, rawAt(e.clientX) - drag.off));
    if (drag.edge === "start") {
      const s0 = Math.min(startAt(edgeAt), cur.end - 0.2);
      drawing(segments.map((s) => (s.id === cur.id ? { ...s, start: s0 } : s)));
      p.onSeek(s0, true);
      setTip({ at: s0, snapped: p.lossless && video && !!keys?.length, len: cur.end - s0 });
    } else {
      const e0 = Math.max(edgeAt, cur.start + 0.2);
      drawing(segments.map((s) => (s.id === cur.id ? { ...s, end: e0 } : s)));
      // 画面跟着端点走（靠 libmpv 的精确跳转）
      p.onSeek(e0, true);
      setTip({ at: e0, snapped: false, len: e0 - cur.start });
    }
  };
  const up = () => {
    if (drag) p.onSeek(pos);
    // 松手：拖出来的这一份记成一步（存、能撤销）
    if (dragged.current) p.onSegments(dragged.current);
    dragged.current = null;
    setDrag(null);
    setTip(null);
  };

  /* ---------------- 键盘：把手上按方向键 ---------------- */

  /** ←→ 挪一帧，按住 Shift 挪 1 秒，画面跟着端点走。无损时起点的规则和拖的时候一样，只能落在关键帧上：
   *  挪完吸到最近的关键帧；吸回了原地（一帧、一秒都够不到下一个关键帧）就直接到这个方向上的下一个关键帧 */
  const nudge = (e: RKeyboardEvent<HTMLSpanElement>, id: number, edge: "start" | "end") => {
    if ((e.key !== "ArrowLeft" && e.key !== "ArrowRight") || e.metaKey || e.ctrlKey || e.altKey) return;
    // 不让整页的 ←→（快退、快进 5 秒）再跳一次
    e.preventDefault();
    e.stopPropagation();
    const cur = segments.find((x) => x.id === id);
    if (!cur) return;
    const dir = e.key === "ArrowLeft" ? -1 : 1;
    const d = dir * (e.shiftKey ? 1 : 1 / Math.max(1, p.fps || 24));
    let v: number;
    if (edge === "start") {
      v = Math.max(0, cur.start + d);
      const snap = p.lossless && video && !!keys?.length;
      if (snap) {
        v = snapTo(keys, v);
        if (Math.abs(v - cur.start) < 0.0005) v = keyNext(keys, cur.start, dir);
        // 下一个关键帧已经到终点了：不动（不能为了留出最短的一段把起点放到关键帧外面）
        if (v > cur.end - 0.2) return;
      } else v = Math.min(v, cur.end - 0.2);
      p.onSegments(segments.map((x) => (x.id === id ? { ...x, start: v } : x)), { tag: `${id}:start` });
      setTip({ at: v, snapped: snap, len: cur.end - v });
    } else {
      v = Math.max(cur.start + 0.2, Math.min(dur, cur.end + d));
      p.onSegments(segments.map((x) => (x.id === id ? { ...x, end: v } : x)), { tag: `${id}:end` });
      setTip({ at: v, snapped: false, len: v - cur.start });
    }
    p.onSeek(v);
    // 挪出了现在看的这一截：这一截跟过去，把手还在屏幕上（不然它被卸掉，焦点就丢了）
    if (!inView(v)) moveTo(v);
  };
  /** 把手的属性：读屏按滑块念，Tab 走到时那一段先选上（把手只在选着的那段上显示） */
  const handle = (s: Segment, i: number, edge: "start" | "end") => ({
    className: edge === "start" ? "h l" : "h r",
    "data-edge": edge,
    role: "slider" as const,
    "aria-label": edge === "start" ? t("第 {n} 段的起点", { n: i + 1 }) : t("第 {n} 段的终点", { n: i + 1 }),
    "aria-valuetext": mmssd(s[edge]),
    "aria-valuenow": Math.round(s[edge] * 1000) / 1000,
    "aria-valuemin": edge === "start" ? 0 : Math.round(s.start * 1000) / 1000,
    "aria-valuemax": edge === "start" ? Math.round(s.end * 1000) / 1000 : Math.round(dur * 1000) / 1000,
    tabIndex: 0,
    onFocus: () => p.onActive(s.id),
    onBlur: () => setTip(null),
    onKeyDown: (e: RKeyboardEvent<HTMLSpanElement>) => nudge(e, s.id, edge),
  });

  const L = sorted(segments);
  // 段外面淡下去：把没标的那几截盖上一层
  const gaps: [number, number][] = [];
  if (L.length) {
    let c = from;
    for (const s of L) {
      if (s.start > c) gaps.push([c, Math.min(to, s.start)]);
      c = Math.max(c, s.end);
    }
    if (c < to) gaps.push([c, to]);
  }

  return (
    <section className="tl" data-edit={p.edit || undefined} data-kind={a.type} data-dragging={drag?.kind} aria-label={t("时间轴")}>
      <div className="tl-head">
        {p.edit ? (
          <div className="tl-marks">
            <Button variant="ghost" size="sm" onClick={p.onMarkIn}>
              {t("标起点")}
              <Kbd keys="I" size="sm" />
            </Button>
            <Button variant="ghost" size="sm" disabled={p.markIn == null} onClick={p.onMarkOut}>
              {t("标终点")}
              <Kbd keys="O" size="sm" />
            </Button>
          </div>
        ) : (
          <span className="tl-now num">{mmssd(pos)}</span>
        )}
        <span className="tl-zoom">
          {zoomed && (
            <Button variant="ghost" size="sm" onClick={() => setView([0, dur])}>
              {t("看全长")}
            </Button>
          )}
          <TipIcon size="sm" variant="ghost" icon={MinusSignIcon} label={t("缩小时间轴")} disabled={!zoomed} onClick={() => zoom(2)} />
          <TipIcon size="sm" variant="ghost" icon={PlusSignIcon} label={t("放大时间轴")} disabled={span <= Math.min(dur, 12) + 0.01} onClick={() => zoom(0.5)} />
        </span>
      </div>

      <div className="tl-track" ref={track} onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
        <div className="tl-ruler" aria-hidden>
          {ticks.map((s) => (
            <span key={s} style={{ left: `${x(s)}%` }}>
              {step < 1 ? mmssd(s) : mmss(s)}
            </span>
          ))}
        </div>
        <div className="tl-lanes">
          <div className="tl-clip">
          {video && (
            <div className="tl-film" aria-hidden>
              {a.thumb && <span className="tl-film-cover" style={{ backgroundImage: `url("${fileSrc(a.thumb)}")` }} />}
              {frames.length > 0 && <FilmFrames key={a.id} id={a.id} L={frames} />}
            </div>
          )}
          {video && (
            <div className="tl-keys" data-on={showKeys || undefined} aria-hidden>
              {showKeys && keysIn.map((k) => <i key={k} style={{ left: `${x(k)}%` }} />)}
            </div>
          )}
          <div className="tl-wave" data-ready={peaks ? "" : undefined} aria-hidden>
            {waveBars}
          </div>
          {!!p.cues?.length && (
            <div className="tl-cues" aria-hidden>
              {cueMarks}
            </div>
          )}

          {gaps.map(([g0, g1]) => (
            <i key={`${g0}-${g1}`} className="tl-wash" style={{ left: `${x(g0)}%`, width: `${x(g1) - x(g0)}%` }} />
          ))}
          </div>
          {L.map((s, i) => {
            if (s.end < from || s.start > to) return null;
            const l = Math.max(0, x(s.start));
            const r = Math.min(100, x(s.end));
            return (
              <div key={s.id} className="tl-seg" data-seg={s.id} data-on={p.active === s.id || undefined} data-cut-l={s.start < from || undefined} data-cut-r={s.end > to || undefined} style={{ left: `${l}%`, width: `${Math.max(0.3, r - l)}%` }}>
                {p.edit && s.start >= from && <span {...handle(s, i, "start")} />}
                {p.edit && s.end <= to && <span {...handle(s, i, "end")} />}
              </div>
            );
          })}
          {p.markIn != null && inView(p.markIn) && <i className="tl-in" style={{ left: `${x(p.markIn)}%` }} />}
        </div>

        {L.length > 0 && (
          <div className="tl-nums" aria-hidden>
            {L.map((s, i) => {
              const c = (Math.max(from, s.start) + Math.min(to, s.end)) / 2;
              return s.end < from || s.start > to ? null : (
                <b key={s.id} className="num" data-on={p.active === s.id || undefined} style={{ left: `${x(c)}%` }}>
                  {i + 1}
                </b>
              );
            })}
          </div>
        )}

        {inView(pos) && (
          <div className="tl-play" style={{ left: `${x(pos)}%` }} aria-hidden>
            <i />
          </div>
        )}
        {tip && inView(tip.at) && (
          <div className="tl-tip num" style={{ left: `${x(tip.at)}%` }}>
            <b>{mmssd(tip.at)}</b>
            {tip.snapped ? <span>{t("吸到关键帧")}</span> : tip.len != null && <span>{t("这一段 {len}", { len: mmssd(tip.len) })}</span>}
          </div>
        )}
      </div>

      {showKeys && p.edit && <p className="tl-note">{p.lossless ? t("细线是关键帧。无损导出时，每段从起点前面最近的那一条开始") : t("细线是关键帧。精确导出从你标的那一帧开始，不用管它")}</p>}

      {zoomed && (
        <div
          className="tl-over"
          role="scrollbar"
          aria-label={t("现在看的是哪一截")}
          aria-orientation="horizontal"
          aria-valuemin={0}
          aria-valuemax={Math.round(dur)}
          aria-valuenow={Math.round(from)}
          aria-controls=""
          onPointerDown={(e) => {
            const r = e.currentTarget.getBoundingClientRect();
            moveTo(((e.clientX - r.left) / r.width) * dur);
          }}
        >
          {L.map((s) => (
            <i key={s.id} className="s" style={{ left: `${(s.start / dur) * 100}%`, width: `${Math.max(0.4, ((s.end - s.start) / dur) * 100)}%` }} />
          ))}
          <i className="at" style={{ left: `${(pos / dur) * 100}%` }} />
          <i className="win" style={{ left: `${(from / dur) * 100}%`, width: `${(span / dur) * 100}%` }} />
        </div>
      )}
    </section>
  );
}

/** 这次打开以来胶片条已经淡入过的素材：再打开、换一截都直接显示（同 Trim.tsx 的 Strip） */
const shownFilms = new Set<number>();

/** 胶片条的那一排小图。第一批取到时从封面淡入；要不要淡入在挂上的那一刻定下来，之后不变（中途改掉会把正在播的淡入截断） */
function FilmFrames({ id, L }: { id: number; L: string[] }) {
  const [fade] = useState(() => !shownFilms.has(id));
  useEffect(() => {
    shownFilms.add(id);
  }, [id]);
  return (
    <span className="tl-frames" data-fade={fade || undefined}>
      {L.map((src, i) => (
        <img key={i} src={fileSrc(src)} alt="" draggable={false} />
      ))}
    </span>
  );
}

/** 无损导出时这一段实际从哪开始（起点前面最近的关键帧）：段列表里起点后面的小字用 */
export const losslessStart = (keys: number[] | null, s: Segment) => keyBefore(keys, s.start);
