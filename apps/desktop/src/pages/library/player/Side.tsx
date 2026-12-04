// 放大后的预览右边那一栏（1.0 设计稿 D1 的骨架）：
// - 预览时：逐句字幕，点一句跳到那里，播到哪一句哪一句亮着。
// - 剪辑时：上面两个页签「片段 / 逐句」，是同一份剪辑方案的两种改法；下面是导出栏。
//   片段：标出来的每一段（起、止、时长，单独导出、删除）。逐句：勾几句，「删掉选中的」或者「只留选中的」，删掉的划掉、可以恢复。
// 版式照现有的右侧详情卡（.cp-dcard）和「字幕里说到的」那几行（CueHits.tsx）；逐句列表参考了 affectUI Voice Session（付费，只看版式：左边时间、右边一句话）。
// 状态行、导出栏用现成的 .cp-note、.lib-run；工具条是多选工具条（Batch.tsx）那种浮在列表底部的玻璃条。
// 动效（docs/MOTION.md）：行的悬停和选中即时（列表行，配方 a）；页签用 affectUI 分段控件自带的。
// 选了几句以后的工具条和素材库的多选工具条（Batch.tsx）同一种进出场：从下面 12px 上来、淡入，弹簧 0.3s、不回弹，原路退回去（课 03/06 的工具条）；
// 位移写成整条 transform 字符串（课 04/02），减少动效时只淡入淡出。「导出中」和平时的样子用 parts 的 Swap 互换（状态块，弹簧 0.3s）。
// 划掉、恢复、段的增删都直接变：跟着操作变的列表不做动画。
import { Delete02Icon, FileExportIcon, ScissorIcon } from "@hugeicons/core-free-icons";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { memo, useCallback, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Kbd } from "@/components/ui/kbd";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Select } from "@/components/ui/select";
import { t, tx } from "@/i18n";
import { go } from "@/lib/route";
import { Icon, ProgressBar, Swap, TipIcon } from "@/parts";
import { showAsset } from "../act";
import { secs, type Asset } from "../model";
import { cancelExport, clearExport, exportEdl, useExport } from "./edit";
import { cutLines, keepLines, lineKept, mmss, mmssd, restoreLine, sorted, total, type Cue, type Edl, type Segment } from "./model";
import type { Player } from "./state";
import { losslessStart } from "./Timeline";

export type SideTab = "segs" | "lines";

/* ---------------- 逐句字幕 ---------------- */

/** 没有字幕：说明 + 「生成字幕」（现有的功能，在详情的「处理 › 字幕」里） */
function NoCues({ a, edit }: { a: Asset; edit: boolean }) {
  return (
    <div className="lib-empty ws-nocues">
      <b>{t("这条素材还没有字幕")}</b>
      <span>{edit ? t("逐句剪要先有带时间的字幕。可以让 Captae 听一遍生成，在这台电脑上识别，不上传") : t("有了字幕，就能点一句跳到那里，也能按句子剪")}</span>
      <div className="acts">
        <Button variant="secondary" size="sm" className="cp-pill" onClick={() => go("library", { asset: a.id, tool: "subtitle" })}>
          {t("生成字幕")}
        </Button>
      </div>
    </div>
  );
}

const PADS = [0, 0.3, 0.5, 1];

/** 逐句列表里的一行。单独拆出来并记住（memo）：播放位置一秒变十次、拖时间轴上的段时每帧都在变，变的只是「哪一句亮着」「哪几句划掉了」，
 *  几百句里每次真要重画的只有一两行。不拆的话每次整张列表（每行一个复选框、两个按钮）全部重算一遍：真窗口里量（340 句，拖段的两端各 3 秒，
 *  一共量了三遍），180 帧里超过 20 毫秒的有 1–27 帧（2026-12-03 那一遍 27 帧、原生画面一秒只跟上 34 次；12-04 两遍是 1–6 帧）；拆开以后是 0–1 帧。
 *  三个回调都是不变的引用（Lines 里用 ref 取最新的），不然记了也白记 */
const Line = memo(function Line({
  c,
  edit,
  now,
  on,
  gone,
  out,
  onToggle,
  onSeek,
  onRestore,
}: {
  c: Cue;
  edit: boolean;
  now: boolean;
  on: boolean;
  gone: boolean;
  out: boolean;
  onToggle: (c: Cue) => void;
  onSeek: (at: number) => void;
  onRestore: (c: Cue) => void;
}) {
  return (
    <li className="ws-cue" data-at={c.start} data-now={now || undefined} data-on={on || undefined} data-gone={gone || undefined} data-out={out || undefined}>
      {edit && (gone ? <span className="box" /> : <Checkbox aria-label={t("选这一句")} checked={on} onChange={() => onToggle(c)} />)}
      <button className="go" onClick={() => onSeek(c.start)} title={t("跳到这一句")}>
        <span className="at num">{mmss(c.start)}</span>
        <span className="tx">{c.text}</span>
      </button>
      {edit && gone && (
        <button className="cp-link ws-back" onClick={() => onRestore(c)}>
          {t("恢复")}
        </button>
      )}
    </li>
  );
});

export function Lines({
  a,
  p,
  cues,
  edit,
  edl,
  onEdl,
  onActive,
}: {
  a: Asset;
  p: Player;
  cues: Cue[] | null;
  edit: boolean;
  edl: Edl;
  onEdl: (next: Edl) => void;
  onActive: (id: number | null) => void;
}) {
  const [picked, setPicked] = useState<number[]>([]);
  const list = useRef<HTMLUListElement>(null);
  // 给每一行的回调：引用一直不变，里面用到的东西（剪辑方案、播放器）从 ref 里取当时最新的
  const latest = useRef({ p, edl, cues, onEdl, dur: a.durS ?? p.dur });
  latest.current = { p, edl, cues, onEdl, dur: a.durS ?? p.dur };
  const toggle = useCallback((c: Cue) => setPicked((L) => (L.includes(c.start) ? L.filter((x) => x !== c.start) : [...L, c.start])), []);
  const seekTo = useCallback((at: number) => latest.current.p.seek(at), []);
  /** 恢复一句：把这一句的时间加回去，和前后挨着的段并起来 */
  const restore = useCallback((c: Cue) => {
    const L = latest.current;
    L.onEdl(restoreLine(L.dur, L.edl, c));
  }, []);
  const reduce = useReducedMotion();
  // 工具条从哪进、退到哪：整条 transform 字符串交给浏览器跑；减少动效时只淡入淡出（字符串 transform 不归 MotionConfig 管）
  const barOff = reduce ? { opacity: 0 } : { opacity: 0, transform: "translateY(12px)" };
  useEffect(() => setPicked([]), [a.id, edit]);
  // 播到哪一句，哪一句滚进来（只在它不在可视范围里时）
  const now = cues?.find((c) => p.pos >= c.start && p.pos < c.end)?.start ?? null;
  useEffect(() => {
    if (now == null) return;
    list.current?.querySelector<HTMLElement>(`[data-at="${now}"]`)?.scrollIntoView({ block: "nearest" });
  }, [now]);

  if (!cues) return <div className="ws-lines" />;
  if (!cues.length) return <NoCues a={a} edit={edit} />;

  const sel = cues.filter((c) => picked.includes(c.start));
  const selSecs = sel.reduce((n, c) => n + (c.end - c.start), 0);
  // 换算在 edl.ts（和核心库同一套规则）：删就是从留下的段里减，只留就是每句前后各多留一点、挨着的并成一段
  const dur = a.durS ?? p.dur;
  const starts = sel.map((c) => c.start);
  const remove = () => {
    onEdl(cutLines(dur, edl, starts, cues));
    onActive(null);
    setPicked([]);
  };
  const keepOnly = () => {
    onEdl(keepLines(dur, edl, starts, cues));
    onActive(null);
    setPicked([]);
  };
  return (
    <div className="ws-lines" data-edit={edit || undefined}>
      {edit && (
        <div className="ws-pad">
          <span>{t("留下的句子前后各多留")}</span>
          <Select
            size="sm"
            aria-label={t("留下的句子前后各多留")}
            className="ws-pad-select"
            value={String(edl.pad)}
            onChange={(v) => onEdl({ ...edl, pad: Number(v) })}
            options={PADS.map((v) => ({ value: String(v), label: v ? secs(v) : t("不留") }))}
          />
        </div>
      )}
      <ul ref={list} className="ws-cues" aria-label={t("逐句字幕")}>
        {cues.map((c) => {
          const gone = edl.cut.includes(c.start);
          const out = !gone && !lineKept(edl.segments, c);
          const on = picked.includes(c.start);
          return <Line key={c.start} c={c} edit={edit} now={now === c.start} on={on} gone={gone} out={out} onToggle={toggle} onSeek={seekTo} onRestore={restore} />;
        })}
      </ul>
      <AnimatePresence>
        {edit && sel.length > 0 && (
          <motion.div
            key="linebar"
            className="ws-linebar"
            role="toolbar"
            aria-label={t("选中的句子")}
            title={t("这几句一共 {time}", { time: secs(Math.round(selSecs * 10) / 10) })}
            initial={barOff}
            animate={{ opacity: 1, transform: "translateY(0px)" }}
            exit={barOff}
            transition={{ type: "spring", duration: 0.3, bounce: 0 }}
          >
            <span className="n">{tx("选中<b>{n}</b>句", { n: sel.length, b: (s) => <b>{s}</b> })}</span>
            {/* 两颗按钮包成一组：一行放不下时整组折到「选中 N 句」下面（player.css） */}
            <span className="acts">
              <Button variant="ghost" size="sm" icon={<Icon icon={Delete02Icon} size={14} />} onClick={remove}>
                {t("删掉选中的")}
              </Button>
              <Button variant="ghost" size="sm" icon={<Icon icon={ScissorIcon} size={14} />} onClick={keepOnly}>
                {t("只留选中的")}
              </Button>
            </span>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/* ---------------- 片段 ---------------- */

export function Segments({
  a,
  p,
  edl,
  onEdl,
  keys,
  lossless,
  active,
  onActive,
}: {
  a: Asset;
  p: Player;
  edl: Edl;
  onEdl: (next: Edl) => void;
  keys: number[] | null;
  lossless: boolean;
  active: number | null;
  onActive: (id: number | null) => void;
}) {
  const L = sorted(edl.segments);
  if (!L.length)
    return (
      <div className="lib-empty ws-nosegs">
        <b>{t("还没有标出片段")}</b>
        <span>{tx("在时间轴上拖一下标出一段；或者播到想要的地方，按 {i} 标起点、{o} 标终点。可以标很多段", { i: <Kbd keys="I" size="sm" />, o: <Kbd keys="O" size="sm" /> })}</span>
      </div>
    );
  const one = (s: Segment) => exportEdl(a, 1, s.end - s.start, { lossless, join: false, only: s.id });
  return (
    <ol className="ws-segs" aria-label={t("标出的片段")}>
      {L.map((s, i) => {
        const real = lossless && a.type === "video" ? losslessStart(keys, s) : s.start;
        return (
          <li key={s.id} className="ws-seg" data-on={active === s.id || undefined}>
            <button
              className="go"
              onClick={() => {
                onActive(s.id);
                p.seek(s.start);
              }}
              title={t("跳到这一段")}
            >
              <b className="k num">{i + 1}</b>
              <span className="r num">
                {mmssd(s.start)} – {mmssd(s.end)}
                {real < s.start - 0.05 && <small>{t("从关键帧 {time} 开始", { time: mmssd(real) })}</small>}
              </span>
              <span className="d num">{secs(Math.round((s.end - s.start) * 10) / 10)}</span>
            </button>
            <TipIcon size="sm" variant="ghost" icon={FileExportIcon} label={t("单独导出这一段")} onClick={() => one(s)} />
            <TipIcon
              size="sm"
              variant="ghost"
              icon={Delete02Icon}
              label={t("删掉这一段")}
              onClick={() => {
                onEdl({ ...edl, segments: edl.segments.filter((x) => x.id !== s.id) });
                if (active === s.id) onActive(null);
              }}
            />
          </li>
        );
      })}
    </ol>
  );
}

/* ---------------- 导出栏 ---------------- */

export function ExportBar({ a, edl, lossless, onLossless }: { a: Asset; edl: Edl; lossless: boolean; onLossless: (v: boolean) => void }) {
  const [join, setJoin] = useState(true);
  const ex = useExport(a.id);
  const n = edl.segments.length;
  const all = total(edl.segments);
  const video = a.type === "video";

  const run = ex?.st === "run" ? ex : null;

  return (
    <div className="ws-export" data-st={ex?.st}>
      {/* 「导出中」和平时的样子互换（弹簧 0.3s，减少动效时只淡入淡出）；刚打开时不播 */}
      <Swap k={run ? "run" : "idle"} className="ws-export-in">
        {run ? (
          <>
            <div className="ws-exp-h">
              <span aria-live="polite">{run.n > 1 ? t("正在导出第 {k} 段，共 {n} 段", { k: run.seg, n: run.n }) : t("正在导出")}</span>
              <Button variant="ghost" size="sm" onClick={() => cancelExport(a, run)}>
                {t("取消")}
              </Button>
            </div>
            <div className="cp-tprog">
              <ProgressBar p={run.pct / 100} tick={300} label={t("导出进度")} />
              <span className="num">{Math.round(run.pct)}%</span>
            </div>
          </>
        ) : (
          <>
            {ex?.st === "ok" && (
              <div className="cp-note ws-done">
                <svg width="16" height="16" viewBox="0 0 18 18" fill="none" aria-hidden>
                  <circle cx="9" cy="9" r="7.25" stroke="currentColor" strokeWidth="1.5" />
                  <path d="M5.8 9.3l2.2 2.2 4.2-4.6" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
                <div className="grow">
                  {ex.n > 1 && ex.join
                    ? t("导出好了 · {n} 段拼成一条，{time}", { n: ex.n, time: secs(Math.round(ex.secs)) })
                    : ex.files > 1
                      ? t("导出好了 · {n} 段，各自一个文件", { n: ex.files })
                      : t("导出好了 · {time}", { time: secs(Math.round(ex.secs)) })}
                  <small>{t("放进素材库了，挂在原素材下面")}</small>
                </div>
                <Button
                  variant="secondary"
                  size="sm"
                  className="cp-pill"
                  onClick={() => {
                    clearExport(a.id);
                    showAsset(ex.assetId);
                  }}
                >
                  {t("去看")}
                </Button>
              </div>
            )}
            {ex?.st === "err" && (
              <div className="cp-note" data-tone="err">
                <svg width="16" height="16" viewBox="0 0 18 18" fill="none" aria-hidden>
                  <circle cx="9" cy="9" r="7.25" stroke="currentColor" strokeWidth="1.5" />
                  <path d="M9 5.6v4" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
                  <circle cx="9" cy="12.3" r="1" fill="currentColor" />
                </svg>
                <div className="grow">
                  {t("没有导出成")}
                  <small>{ex.err}</small>
                </div>
              </div>
            )}
            {video && (
              <div className="ws-opt">
                <span className="lib-flabel">{t("怎么切")}</span>
                <SegmentedControl
                  aria-label={t("怎么切")}
                  size="sm"
                  fullWidth
                  value={lossless ? "lossless" : "precise"}
                  onChange={(v) => onLossless(v === "lossless")}
                  options={[
                    { value: "lossless", label: t("无损") },
                    { value: "precise", label: t("精确") },
                  ]}
                />
                <small>
                  {/* 无损拼几段时每个接缝会顿 0.1 秒左右（照搬的包结尾多带两三帧，2026-12-03 实测），说在前面；要一帧不差用精确 */}
                  {!lossless
                    ? t("从你标的那一帧开始，要重新编码，慢一些")
                    : join && n > 1
                      ? t("从最近的关键帧开始，不重新编码，很快；接起来的地方会顿一下")
                      : t("从最近的关键帧开始，不重新编码，很快")}
                </small>
              </div>
            )}
            <div className="ws-opt">
              <span className="lib-flabel">{t("导出成")}</span>
              <SegmentedControl
                aria-label={t("导出成")}
                size="sm"
                fullWidth
                disabled={n < 2}
                value={join ? "join" : "each"}
                onChange={(v) => setJoin(v === "join")}
                options={[
                  { value: "join", label: t("拼成一条") },
                  { value: "each", label: t("各自导出") },
                ]}
              />
            </div>
            <div className="lib-run">
              <span className="note num">{n ? t("共 {time}", { time: secs(Math.round(all)) }) : t("先标出要留的片段，或者按字幕删几句")}</span>
              <Button
                size="sm"
                className="cp-pill"
                icon={<Icon icon={ScissorIcon} size={14} />}
                disabled={!n}
                onClick={() => exportEdl(a, n, all, { lossless: lossless && video, join: join || n < 2 })}
              >
                {n ? t("导出{n}段", { n }) : t("导出")}
              </Button>
            </div>
          </>
        )}
      </Swap>
    </div>
  );
}
