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
// 键盘（照 mpv / IINA）：空格、←→、↑↓ 音量、M 静音、, .、[ ]、S 截一帧、F 全屏，剪辑里 I / O 标起止；? 弹出快捷键小抄；Esc 回素材库。
//
// 全屏（F、控制条上的按钮、双击画面；Esc 或者再按一次 F 退出，再按一次 Esc 才是回素材库）：只剩画面和控制条，四周是黑的。
// - 两件事分开：这一页的版式（full，<html> 上的 data-pfull，样式在 player.css）和窗口本身是不是全屏（engine.ts 的 setFullscreen，
//   macOS 上是系统的全屏空间）。进：版式先换、同时让窗口进全屏；出：窗口先退出全屏，等它退完（系统的过渡有半秒）版式才换回来。
//   这样窗口大小在变的那半秒里，页面上始终是「只有画面」的版式，原生画面层钉在整个窗口上（hole.ts 的 fill），不会露出窗口的底色。
// - 窗口本来就全屏着（用户自己点了绿色按钮、菜单里的「进入全屏幕」）：只换版式，退出时窗口照旧全屏。
// - 全屏期间窗口被别的办法退出了全屏（绿色按钮、菜单、调度中心）：版式跟着换回来。
// - 剪辑时也能全屏：剪到一半想放大看一眼是常事，不该先切回「预览」。全屏时只是看，I / O、撤销重做这些不响应
//   （时间轴看不见，改了也看不到）；退出全屏回到剪辑，段都还在。
// - 只有视频能全屏，纯音频没有画面可铺。
// 动效（docs/MOTION.md 第 3 节 o）：进出这一页不做过渡（画面是原生层，没法跟着网页一起淡；侧栏的自动收起这时也是直接到位，见 shell/Window.tsx）。
// 窄窗口里点开的那张浮卡（字幕 / 片段和导出）和素材库、下载页的详情浮卡同一组数（配方 e）：从右边滑进来 200ms --ease-out-quart，收起 150ms；
// 位移写成整条 transform 字符串，减少动态效果时只淡入淡出。
// 撤销、重做是键盘触发的，剪辑方案直接换成上一步的样子，不做动画。
import { ArrowLeft01Icon, HelpCircleIcon, SubtitleIcon } from "@hugeicons/core-free-icons";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useCallback, useDeferredValue, useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { Button } from "@/components/ui/button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Tooltip } from "@/components/ui/tooltip";
import { t } from "@/i18n";
import { Icon, SiteIcon, TipIcon } from "@/parts";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { secs, siteKey, siteName, type Asset } from "../model";
import { exportEdl, useEdl, useKeyframes } from "./edit";
import { claimUndoKeys, fullscreenState, onFullscreen, setFullscreen } from "./engine";
import { refitHole } from "./hole";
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

const EASE_OUT_QUINT = [0.23, 1, 0.32, 1] as const;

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
  // 浮卡的位移是 transform 字符串，不归 MotionConfig 管：减少动态效果时自己换成只淡入淡出
  const reduce = useReducedMotion();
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

  /* ---------------- 全屏 ---------------- */
  const [full, setFull] = useState(false);
  /** 窗口的全屏是这里弄出来的（本来就全屏着的，退出时不动窗口） */
  const ownFs = useRef(false);
  /** 已经让窗口退出全屏了，在等它退完 */
  const leaving = useRef(0);
  const fullNow = useRef(false);
  fullNow.current = full;
  const leftFull = useCallback(() => {
    window.clearTimeout(leaving.current);
    leaving.current = 0;
    ownFs.current = false;
    setFull(false);
  }, []);
  const enterFull = useCallback(() => {
    if (fullNow.current || leaving.current) return;
    setHelp(false);
    setPanel(false);
    ownFs.current = fullscreenState() === "off";
    setFull(true);
    if (ownFs.current) setFullscreen(true);
  }, []);
  const exitFull = useCallback(() => {
    if (!fullNow.current || leaving.current) return;
    if (!ownFs.current || fullscreenState() === "off") return leftFull();
    setFullscreen(false);
    // 等窗口退完（听到 off）再换版式；万一一直没等到（系统没让退），2.5 秒后照样换回来
    leaving.current = window.setTimeout(leftFull, 2500);
  }, [leftFull]);
  // 窗口退出了全屏（这里让它退的，或者用户用绿色按钮、菜单退的）：版式换回来
  // 窗口进完了全屏（on）：让画面那一块马上再报一次（原生层这时该钉上了；平常每帧都报，这是给窗口没在画的时候兜底）
  useEffect(
    () =>
      onFullscreen((s) => {
        refitHole();
        if (s === "off" && fullNow.current) leftFull();
      }),
    [leftFull],
  );
  // 版式的开关挂在 <html> 上（要管到这一页外面的侧栏、窗口骨架）。和这次渲染同一帧生效
  useLayoutEffect(() => {
    if (!full) return;
    document.documentElement.dataset.pfull = "";
    refitHole();
    return () => {
      delete document.documentElement.dataset.pfull;
      refitHole();
    };
  }, [full]);
  // 全屏着就离开了这一页（素材被删、从别处跳走）：窗口放回去
  useEffect(
    () => () => {
      window.clearTimeout(leaving.current);
      if (fullNow.current && ownFs.current) setFullscreen(false);
    },
    [],
  );

  const doMarkIn = () => setMarkIn(lossless && video ? snapTo(keys, p.pos) : p.pos);
  const doMarkOut = () => {
    if (markIn == null || p.pos - markIn < 0.2) return;
    const id = nextId(edl.segments);
    setEdl({ ...edl, segments: [...edl.segments, { id, start: markIn, end: p.pos }] });
    setActive(id);
    setMarkIn(null);
  };

  // 整页的快捷键
  const pageKey = useRef<((e: KeyboardEvent) => void) | null>(null);
  const live = useRef({ p, edit, doMarkIn, doMarkOut, help, panel, wide, undo, redo, full, video, enterFull, exitFull });
  live.current = { p, edit, doMarkIn, doMarkOut, help, panel, wide, undo, redo, full, video, enterFull, exitFull };
  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (el?.closest("input:not([type=range]):not([type=checkbox]), textarea, select, [contenteditable], dialog, [role=menu], [role=listbox]")) return;
      const L = live.current;
      const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
      // 全屏：只是看。Esc、F 退出全屏（再按一次 Esc 才是回素材库），其余只认播放器的键；剪辑的键、小抄都不响应
      if (L.full) {
        if (e.key === "Escape" || (plain && (e.key === "f" || e.key === "F"))) {
          e.preventDefault();
          L.exitFull();
        } else if (playerKey(e, L.p)) e.preventDefault();
        return;
      }
      if (plain && L.video && (e.key === "f" || e.key === "F")) {
        e.preventDefault();
        L.enterFull();
        return;
      }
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
    pageKey.current = f;
    addEventListener("keydown", f);
    return () => removeEventListener("keydown", f);
  }, [onClose]);
  // 按钮的悬停提示开着时（鼠标停在按钮上，或者键盘焦点在按钮上），提示会把第一下 Esc 拿去关自己：看着就是按了 Esc 没反应
  // （2026-12-18 Devin 的 Windows）。只有提示、没有别的浮层开着时（消息提示那一层一直在，不算），抢在它前面照平常处理。
  // 提示是打开时才开始听的，这里进页面时就听、中途不重挂，所以总是先轮到这里
  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || !document.querySelector("[role=tooltip]") || document.querySelector("[popover]:not([role=tooltip], .cp-toast-layer), dialog[open]")) return;
      pageKey.current?.(e);
      e.preventDefault();
      e.stopPropagation();
    };
    addEventListener("keydown", f, true);
    return () => removeEventListener("keydown", f, true);
  }, []);

  // macOS：⌘Z、⇧⌘Z 先到菜单栏的「撤销」「重做」，页面收不到 keydown（上面那一段只在 Windows、Linux、演示构建里轮得到）。
  // 剪辑时把这两个键要过来：菜单把它们转成事件发到这里。输入框里有焦点、弹窗开着时撤销的还是文字（和 keydown 那边的规矩一样）；全屏时不响应
  useEffect(() => {
    if (!edit) return;
    return claimUndoKeys((redo) => {
      const el = document.activeElement as HTMLElement | null;
      if (el?.closest("input:not([type=range]):not([type=checkbox]), textarea, select, [contenteditable]") || document.querySelector("dialog[open]")) {
        document.execCommand(redo ? "redo" : "undo");
        return;
      }
      const L = live.current;
      if (L.full) return;
      if (redo) L.redo();
      else L.undo();
    });
  }, [edit]);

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
              <Shortcuts open={help} onClose={() => setHelp(false)} anchor={helpBtn} edit={edit} video={video} />
            </div>
          </header>

          {/* 画面：按片子自己的宽高比摆在这一块的正中，四周是主区的底色，不垫一大块黑（竖屏的视频也不会两边各一条黑边）。
              正式版里原生画面层的位置就是 .ws-screen 这一块（S1 第 6 节：网页量好位置报给原生视图），圆角由网页在四个角上补 */}
          <div className="ws-stage">
            <div className="ws-screen" style={{ "--ar": ratio } as CSSProperties}>
              <PlayerView a={a} p={p} size="big" cues={cues} onShrink={onClose} full={full} onFull={video ? (full ? exitFull : enterFull) : undefined} />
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
        <AnimatePresence>
          {panel && (
            <motion.aside
              key="panel"
              className="cp-detail float ws-detail"
              aria-label={edit ? t("片段和导出") : t("字幕")}
              initial={reduce ? { opacity: 0 } : { transform: "translateX(110%)", opacity: 0 }}
              animate={{ transform: "translateX(0%)", opacity: 1, transition: { duration: 0.2, ease: [0.165, 0.84, 0.44, 1] } }}
              exit={reduce ? { opacity: 0, transition: { duration: 0.15, ease: EASE_OUT_QUINT } } : { transform: "translateX(110%)", opacity: 0, transition: { duration: 0.15, ease: EASE_OUT_QUINT } }}
            >
              {side}
            </motion.aside>
          )}
        </AnimatePresence>
      )}
    </>
  );
}

export type { Edl };
