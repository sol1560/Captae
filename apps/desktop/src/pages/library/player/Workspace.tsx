// 放大后的预览：素材库主区换成这一页。播放器和右栏的小预览是同一个（engine.ts），进来时接着原来的位置和状态。左边是画面，画面下面是时间轴；右边一栏是逐句字幕，
// 进了剪辑以后右边换成「片段 / 逐句」和导出栏。
//
// 版式为什么是「详情展开成一页」，不是「主区里盖一层」（两种都做了，as="layer" 是后一种，留给用户对照）：
// 1. 画面是原生层，在网页下面，网页要在那一块留一个不画底的洞（S1 第 7 节），而且这一块最好别在会滚动的容器里（第 6 节）。
//    整页是固定的版式，洞外面都是这一页自己画的底；盖一层的话，底下还压着会滚动的网格和遮罩，洞的四周要多画一圈底，窗口缩放时更容易露馅。
// 2. 剪辑要长时间待在这里（时间轴、逐句、导出），是一个干活的地方，不是看一眼就关的浮层；浮层上再放工具条、菜单、提示条，层数太多。
// 3. 沿用窗口骨架：侧栏不动，主区还是「左边内容 + 右边 356px 一栏」，右边那一栏从「详情」换成「字幕 / 片段」，位置和大小都不变，
//    主区不到 900px 时照样变成点开才出来的浮卡。回素材库是左上角的返回，或者 Esc。
//
// 键盘（照 mpv / IINA）：空格、←→、, .、[ ]、S 截一帧，剪辑里 I / O 标起止；? 弹出快捷键小抄；Esc 回素材库。
// 动效（docs/MOTION.md）：进出这一页将来照 e「右侧详情」的做法只做 120ms 透明度（键盘进来的不动）；窄窗口的浮卡照 e1 从右边滑进来。静态设计稿里都没加。
// 撤销、重做是键盘触发的，剪辑方案直接换成上一步的样子，不做动画。
import { ArrowLeft01Icon, HelpCircleIcon, SubtitleIcon } from "@hugeicons/core-free-icons";
import { useDeferredValue, useEffect, useRef, useState, type CSSProperties } from "react";
import { Button } from "@/components/ui/button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Tooltip } from "@/components/ui/tooltip";
import { t } from "@/i18n";
import { Icon, SiteIcon, TipIcon } from "@/parts";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { secs, siteKey, siteName, type Asset } from "../model";
import { exportEdl, useEdl, useKeyframes } from "./edit";
import { nextId, snapTo, subLabel, total, type Edl } from "./model";
import { playerKey, PlayerView } from "./Player";
import { Shortcuts } from "./Shortcuts";
import { ExportBar, Lines, Segments, type SideTab } from "./Side";
import { useCues, usePlayer } from "./state";
import { Timeline } from "./Timeline";

export type BigMode = "view" | "edit";

export type WorkspaceProps = {
  a: Asset;
  mode: BigMode;
  onMode: (m: BigMode) => void;
  tab: SideTab;
  onTab: (t: SideTab) => void;
  /** 从这一秒开始（搜台词、搜画面点进来的） */
  at?: number;
  /** 主区够宽：右边那一栏常驻；不够宽时是点开才出来的浮卡 */
  wide: boolean;
  onClose: () => void;
};

export function Workspace({ a, mode, onMode, tab, onTab, at, wide, onClose }: WorkspaceProps) {
  const p = usePlayer(a, { at });
  const cues = useCues(a);
  const { keys, need: needKeys } = useKeyframes(a);
  const { edl, set: setEdl, undo, redo } = useEdl(a);
  // 右边那一栏晚一拍跟上：拖时间轴上的段时一路在变，先顾时间轴跟手，列表（可能几百句）随后再画
  const sideEdl = useDeferredValue(edl);
  const [active, setActive] = useState<number | null>(null);
  const [lossless, setLossless] = useState(true);
  const [markIn, setMarkIn] = useState<number | null>(null);
  const [help, setHelp] = useState(false);
  const [panel, setPanel] = useState(false);
  const helpBtn = useRef<HTMLButtonElement>(null);
  const edit = mode === "edit";
  const video = a.type === "video";
  // 画面的宽高比：视频用它自己的（不知道就按 16:9），声音是一条扁的波形
  const ratio = video ? (a.width && a.height ? Math.max(0.4, Math.min(3, a.width / a.height)) : 16 / 9) : 3.2;

  // 进来以后又点了别的一句、别的一张小图：跳过去。刚进来那一次不用（打开播放器时已经带着这一秒，usePlayer 的第二个参数）
  const firstAt = useRef(true);
  useEffect(() => {
    if (firstAt.current) firstAt.current = false;
    else if (at != null) p.seek(at);
  }, [at]); // eslint-disable-line react-hooks/exhaustive-deps

  const doMarkIn = () => setMarkIn(lossless && video ? snapTo(keys, p.pos) : p.pos);
  const doMarkOut = () => {
    if (markIn == null || p.pos - markIn < 0.2) return;
    const id = nextId(edl.segments);
    setEdl({ ...edl, segments: [...edl.segments, { id, start: markIn, end: p.pos }] });
    setActive(id);
    setMarkIn(null);
  };

  // 整页的快捷键
  const live = useRef({ p, edit, doMarkIn, doMarkOut, help, panel, wide, undo, redo });
  live.current = { p, edit, doMarkIn, doMarkOut, help, panel, wide, undo, redo };
  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (el?.closest("input:not([type=range]):not([type=checkbox]), textarea, select, [contenteditable], dialog, [role=menu], [role=listbox]")) return;
      const L = live.current;
      // 撤销 / 重做（⌘Z / ⇧⌘Z，Windows、Linux 上是 Ctrl，Ctrl+Y 也认）：只在剪辑里，管这次打开期间对剪辑方案的改动
      if (L.edit && (e.metaKey || e.ctrlKey) && !e.altKey && (e.key === "z" || e.key === "Z" || e.key === "y" || e.key === "Y")) {
        e.preventDefault();
        if (e.shiftKey || e.key === "y" || e.key === "Y") L.redo();
        else L.undo();
        return;
      }
      if (e.key === "?") {
        e.preventDefault();
        setHelp((v) => !v);
      } else if (e.key === "Escape" && !e.defaultPrevented) {
        if (L.help) setHelp(false);
        else if (L.panel && !L.wide) setPanel(false);
        else onClose();
      } else if (L.edit && (e.key === "i" || e.key === "I") && !e.metaKey && !e.ctrlKey) {
        e.preventDefault();
        L.doMarkIn();
      } else if (L.edit && (e.key === "o" || e.key === "O") && !e.metaKey && !e.ctrlKey) {
        e.preventDefault();
        L.doMarkOut();
      } else if (playerKey(e, L.p)) e.preventDefault();
    };
    addEventListener("keydown", f);
    return () => removeEventListener("keydown", f);
  }, [onClose]);

  const n = edl.segments.length;
  const track = p.info?.subs.find((s) => s.id === p.sid) ?? p.info?.subs.find((s) => s.source === "captae") ?? null;

  const side = (
    <div className="cp-dcard ws-side" data-mode={mode}>
      {!wide && (
        <div className="cp-dclose">
          <TipIcon size="sm" variant="secondary" icon={Cancel01Icon} label={t("关上")} onClick={() => setPanel(false)} />
        </div>
      )}
      {edit ? (
        <SegmentedControl
          aria-label={t("怎么剪")}
          size="sm"
          fullWidth
          className="ws-tabs"
          value={tab}
          onChange={(v) => onTab(v as SideTab)}
          options={[
            { value: "segs", label: t("片段"), count: n || undefined },
            { value: "lines", label: t("逐句") },
          ]}
        />
      ) : (
        <div className="ws-side-h">
          <b>{t("字幕")}</b>
          {track && cues?.length ? <span>{subLabel(track)}</span> : null}
        </div>
      )}
      <div className="ws-side-b">
        {edit && tab === "segs" ? (
          <Segments a={a} p={p} edl={sideEdl} onEdl={setEdl} keys={keys} lossless={lossless} active={active} onActive={setActive} />
        ) : (
          <Lines a={a} p={p} cues={cues} edit={edit} edl={sideEdl} onEdl={setEdl} onActive={setActive} />
        )}
      </div>
      {edit && <ExportBar a={a} edl={edl} lossless={lossless} onLossless={setLossless} />}
    </div>
  );

  return (
    <>
      <div className="cp-listwrap ws-wrap">
        <div className="ws-col" data-mode={mode}>
          <header className="cp-topbar ws-top" data-tauri-drag-region>
            <Tooltip content={t("回到素材库")} shortcut="Esc">
              <button className="cp-round ws-backbtn" aria-label={t("回到素材库")} onClick={onClose}>
                <Icon icon={ArrowLeft01Icon} size={16} />
              </button>
            </Tooltip>
            <h1 data-tauri-drag-region title={a.title}>
              {a.title}
            </h1>
            <span className="sub" data-tauri-drag-region>
              <SiteIcon site={siteKey(a)} size={12} />
              {siteName(a)} · {a.fmt}
            </span>
            <div className="end" data-tauri-drag-region>
              <SegmentedControl
                aria-label={t("预览还是剪辑")}
                size="sm"
                value={mode}
                onChange={(v) => onMode(v as BigMode)}
                options={[
                  { value: "view", label: t("预览") },
                  { value: "edit", label: t("剪辑") },
                ]}
              />
              {!wide && (
                <Tooltip content={edit ? t("片段和导出") : t("字幕")}>
                  <button className="cp-round" aria-label={edit ? t("片段和导出") : t("字幕")} aria-pressed={panel} onClick={() => setPanel((v) => !v)}>
                    <Icon icon={SubtitleIcon} size={16} />
                  </button>
                </Tooltip>
              )}
              <Tooltip content={t("快捷键")} shortcut="?">
                <button ref={helpBtn} className="cp-round" aria-label={t("快捷键")} aria-expanded={help} onClick={() => setHelp((v) => !v)}>
                  <Icon icon={HelpCircleIcon} size={16} />
                </button>
              </Tooltip>
              <Shortcuts open={help} onClose={() => setHelp(false)} anchor={helpBtn} edit={edit} />
            </div>
          </header>

          {/* 画面：按片子自己的宽高比摆在这一块的正中，四周是主区的底色，不垫一大块黑（竖屏的视频也不会两边各一条黑边）。
              正式版里原生画面层的位置就是 .ws-screen 这一块（S1 第 6 节：网页量好位置报给原生视图），圆角由网页在四个角上补 */}
          <div className="ws-stage">
            <div className="ws-screen" style={{ "--ar": ratio } as CSSProperties}>
              <PlayerView a={a} p={p} size="big" cues={cues} onShrink={onClose} />
            </div>
          </div>

          {p.status !== "cant" && (
            <Timeline
              a={a}
              dur={p.dur}
              pos={p.pos}
              onSeek={p.seek}
              edit={edit}
              segments={edl.segments}
              active={active}
              onActive={setActive}
              onSegments={(segments, opts) => setEdl({ ...edl, segments }, opts)}
              keys={keys}
              onView={needKeys}
              lossless={lossless}
              fps={p.info?.fps}
              cues={cues}
              markIn={markIn}
              onMarkIn={doMarkIn}
              onMarkOut={doMarkOut}
            />
          )}

          {edit && !wide && (
            <div className="ws-brief">
              <span className="note num">{n ? t("{n}段 · 共 {time}", { n, time: secs(Math.round(total(edl.segments))) }) : t("还没有标出片段")}</span>
              <Button variant="ghost" size="sm" onClick={() => setPanel(true)}>
                {t("片段和导出")}
              </Button>
              <Button size="sm" className="cp-pill" disabled={!n} onClick={() => exportEdl(a, n, total(edl.segments), { lossless: lossless && video, join: true })}>
                {n ? t("导出{n}段", { n }) : t("导出")}
              </Button>
            </div>
          )}
        </div>
      </div>

      {wide ? (
        <aside className="cp-detail ws-detail" aria-label={edit ? t("片段和导出") : t("字幕")}>
          {side}
        </aside>
      ) : (
        panel && (
          <aside className="cp-detail float ws-detail" aria-label={edit ? t("片段和导出") : t("字幕")}>
            {side}
          </aside>
        )
      )}
    </>
  );
}

export type { Edl };
