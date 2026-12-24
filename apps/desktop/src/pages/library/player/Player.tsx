// 播放器的画面和控制条。右栏的小预览和放大后的预览用同一个部件，只是大小不同；底下是同一个播放器（engine.ts）。
// 画面：macOS 上是 libmpv 画的原生层，在网页下面（带 CAOpenGLLayer 的视图放在 webview 下面）。.pl-hole 就是那一块：网页在这里不画东西，
//       位置由 hole.ts 报给原生视图，挡着它的几层底色也由 hole.ts 开洞。Windows、Linux 这一版是系统的 <video>（同一套控制条，
//       没有换音轨和截一帧）。演示构建里用后端给的静态图顶替（.pl-still）。纯音频没有画面层，是波形。
// 字幕：macOS 上是 mpv 画在画面里的（内嵌的和 Captae 生成的都是），控制条出来时让它往上挪；别的后端由页面按逐句字幕画（.pl-cap）。
// 控制条：网页画的，浮在画面上。S1 实测磨砂糊得到底下的原生画面，所以就是平常的轻玻璃（docs/design/README.md 第 3 节）。
//       这四种时候显示：鼠标在画面上、键盘焦点在里面、暂停着、菜单开着；播放中鼠标移开就收起，只剩画面。
// 进度条：四套 UI 库的免费部分都没有滑块能直接用（affectUI 没有 Slider；HeroUI 开源版有，但要 Tailwind，项目里没装），
//       照 Trim.tsx 的做法用原生 range：1:1 跟手、方向键能调。拖的过程中按关键帧跳（画面跟得上），松手时再精确落到那一帧。
// 动效（docs/MOTION.md 的 l「视频上的按钮」，课程 Timing and purpose、Accessibility）：控制条出现和收起只动透明度，进 150ms、退 120ms，
//       `ease`（透明度这类小变化用它）；是过渡不是关键帧，移进移出来回晃时从当时的透明度接着走。菜单用 affectUI 自带的；
//       拖进度条不加缓动。只有透明度在变，「减少动态效果」时不用另外处理。
// 音量：一颗按钮（点一下静音 / 恢复，图标跟着音量大小和静音换）加一条滑块（原生 range，样子和进度条一套；样子参考 BoardUI Slider：细轨、小圆把手）。
//       控制条够宽（520px 以上，放大后的预览一般都够）时滑块一直在按钮右边；不够宽（右栏的小预览、竖屏的片子）时收着，
//       鼠标停到按钮上、键盘焦点走到按钮上才在按钮右边出来，盖在时间那里（时间先让开）。只动透明度，不挤别的按钮。
//       键盘 ↑ ↓ 一次调 5、M 静音（照 mpv / IINA）；键盘调的时候画面上方闪一下现在的音量（控制条多半收着，不然按了看不出有没有用）。
// 全屏：只在放大后的预览里有（按钮、F、双击画面、Esc 退出），版式怎么换、窗口怎么进全屏在 Workspace.tsx。
//       全屏时鼠标 2.5 秒不动，控制条和鼠标指针一起藏；动一下就回来。暂停着、菜单开着、键盘焦点在控制条里时不藏。
import { ArrowExpand01Icon, ArrowShrink01Icon, AudioWave01Icon, Camera01Icon, FullScreenIcon, MinimizeScreenIcon, PauseIcon, PlayIcon, SubtitleIcon, VolumeHighIcon, VolumeLowIcon, VolumeOffIcon } from "@hugeicons/core-free-icons";
import { useCallback, useEffect, useRef, useState, type CSSProperties, type FocusEvent as RFocusEvent, type KeyboardEvent as RKeyboardEvent } from "react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, type DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { IconButton } from "@/components/ui/icon-button";
import { ShimmerText } from "@/components/ui/shimmer-loader";
import { Tooltip } from "@/components/ui/tooltip";
import { t } from "@/i18n";
import { fileSrc } from "@/lib/bridge";
import { useDelayed } from "@/lib/hooks";
import { Icon, IconSwap, TipIcon } from "@/parts";
import { WEB } from "@/web/env";
import { CantPlay, saveAsset } from "@/web/MainParts";
import { usePlayable } from "@/web/playable";
import { convert, openFile } from "../act";
import { Wave } from "../Grid";
import type { Asset } from "../model";
import { bindMedia, MEDIA_PRELOAD, setSubLift, VOL_STEP } from "./engine";
import { mountHole } from "./hole";
import { mmss, speedLabel, SPEEDS, subLabel, type Cue } from "./model";
import { stillAt, type Player } from "./state";
import "./player.css";

export type PlayerViewProps = {
  a: Asset;
  p: Player;
  size: "mini" | "big";
  /** 逐句字幕：画面不是 mpv 画的时候，选了字幕轨就由页面在画面下方显示播到的那一句 */
  cues?: Cue[] | null;
  /** 放大 / 缩回去 */
  onExpand?: () => void;
  onShrink?: () => void;
  /** 现在是不是全屏；onFull = 进、出全屏（给了才有「全屏」按钮，双击画面也是它） */
  full?: boolean;
  onFull?: () => void;
};

/** 全屏时鼠标多久不动就把控制条和指针藏起来 */
const IDLE_MS = 2500;
/** 键盘调了音量以后，画面上那一小块显示多久 */
const OSD_MS = 1100;

/** 空格本来就归它们自己的控件：按钮、开关、勾选框、页签（链接不算：链接认的是回车，空格在它上面是滚动页面） */
const TAKES_SPACE = "button, [role=button], summary, input[type=checkbox], input[type=radio], [role=switch], [role=checkbox], [role=radio], [role=tab]";

/** 现在的焦点是鼠标（或者手指）点出来的，还是别的办法过去的（键盘 Tab、方向键，脚本挪的）。
 *  不能问 :focus-visible：Chrome 里只要按下任何一个键，鼠标点出来的焦点也马上开始算 :focus-visible，
 *  按下空格的那一刻已经分不出来了（无界面 Chrome 里试过）。所以自己记：焦点换地方之前的半秒里有没有按下、松开过指针
 *  （点菜单里的一项、菜单收起时把焦点还给按钮，也算点出来的）；中间按过键就不算 */
let pointerAt = -Infinity;
let focusByPointer = false;
const notePointer = () => {
  pointerAt = performance.now();
};
addEventListener("pointerdown", notePointer, true);
addEventListener("pointerup", notePointer, true);
addEventListener(
  "focusin",
  () => {
    focusByPointer = performance.now() - pointerAt < 500;
  },
  true,
);

/** 用键盘走到了一个按钮（或者开关这一类）上：这时空格是按它，不是播放暂停。
 *  鼠标点过的按钮也留着焦点（Chrome、Firefox；macOS 的 WebKit 点按钮不给焦点），那时按空格要的还是播放暂停，照旧归播放器 */
function keyboardOnButton(target: EventTarget | null | undefined): boolean {
  return target instanceof Element && !!target.closest(TAKES_SPACE) && !focusByPointer;
}

/** 这一次按下的空格被播放器用掉了。Firefox 里按钮是空格「松开」时才算被按的，keydown 上的 preventDefault 拦不住：
 *  焦点正好在某个按钮上（鼠标点过它）时，播放暂停切完一次、按钮跟着又被按一次（焦点在播放按钮上就是连着切两次）。
 *  所以用掉了空格就把接下来那一次松开也拦下；每次重新按下先清掉，不会拦到别的 */
let spaceUsed = false;
addEventListener(
  "keydown",
  (e) => {
    // 按过键了：这以后焦点再换地方，就不是指针点出来的
    pointerAt = -Infinity;
    if (e.key === " " && !e.repeat) spaceUsed = false;
  },
  true,
);
addEventListener(
  "keyup",
  (e) => {
    if (e.key !== " " || !spaceUsed) return;
    spaceUsed = false;
    e.preventDefault();
  },
  true,
);

/** 播放器里的快捷键（放大后整页都认，小预览只在焦点在里面时认）。返回 true = 这个键用掉了。
 *  照 mpv / IINA 的习惯：空格播放暂停，←→ 跳 5 秒，↑↓ 调音量，M 静音，, . 逐帧，[ ] 调速；I O 标段、F 全屏在 Workspace.tsx */
export function playerKey(e: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; target?: EventTarget | null }, p: Player): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey || p.status !== "ready") return false;
  const i = SPEEDS.indexOf(p.speed as (typeof SPEEDS)[number]);
  switch (e.key) {
    case " ":
      // 用键盘走到按钮上时，空格留给按钮自己（它本来就认空格），不然一按既切了播放又按了按钮
      if (keyboardOnButton(e.target)) return false;
      p.toggle();
      spaceUsed = true;
      return true;
    case "ArrowLeft":
      p.seek(p.pos - 5);
      return true;
    case "ArrowRight":
      p.seek(p.pos + 5);
      return true;
    // 音量调不了的浏览器里（iPhone、iPad 的 Safari，触屏）↑ ↓ 不归这里：照旧是页面自己的（滚动）
    case "ArrowUp":
      if (!p.volSlider) return false;
      p.nudgeVolume(VOL_STEP);
      return true;
    case "ArrowDown":
      if (!p.volSlider) return false;
      p.nudgeVolume(-VOL_STEP);
      return true;
    case "m":
    case "M":
      p.toggleMute();
      return true;
    case ",":
      p.step(-1);
      return true;
    case ".":
      p.step(1);
      return true;
    case "[":
      p.setSpeed(SPEEDS[Math.max(0, i - 1)]);
      return true;
    case "]":
      p.setSpeed(SPEEDS[Math.min(SPEEDS.length - 1, i < 0 ? SPEEDS.indexOf(1) : i + 1)]);
      return true;
    case "s":
    case "S":
      if (p.canShot && p.info?.kind === "video") p.shot();
      return true;
  }
  return false;
}

export function PlayerView({ a, p, size, cues, onExpand, onShrink, full = false, onFull }: PlayerViewProps) {
  /** 网页版：服务器说这台浏览器放不放得了（放不了时遮罩里写原因） */
  const verdict = usePlayable(a);
  /** 开着的菜单数：菜单开着时控制条不收 */
  const [menus, setMenus] = useState(0);
  const track = (open: boolean) => setMenus((n) => Math.max(0, n + (open ? 1 : -1)));
  /** 鼠标在画面上；键盘焦点在里面（鼠标点出来的焦点不算，不然点过一次按钮控制条就一直不收） */
  const [over, setOver] = useState(false);
  const [keyFocus, setKeyFocus] = useState(false);
  /** 原生画面层已经摆到这一块了（这之前还盖着封面） */
  const [placed, setPlaced] = useState(false);
  const stage = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLDivElement>(null);

  const ready = p.status === "ready";
  const audio = (p.info?.kind ?? (a.type === "audio" ? "audio" : "video")) === "audio";
  const native = p.backend === "native";
  const still = stillAt(p.info, p.pos);
  /** 画面是 mpv 画的：这一块不画东西，字幕也在画面里 */
  const holed = native && !audio && ready;
  const media = p.backend === "video" && !!p.src && p.status !== "cant";
  const poster = !audio && !still && !!a.thumb && (!ready || (holed && !placed));
  const cue = !holed && p.sid != null ? cues?.find((c) => p.pos >= c.start && p.pos < c.end) : undefined;
  // 还没出第一帧：超过 300ms 才写「正在打开」（配方 m：等待文字晚一拍出现，快的时候不闪）
  const slow = useDelayed(p.status === "loading", 300);
  const pct = p.dur > 0 ? (p.pos / p.dur) * 100 : 0;

  // 全屏：鼠标一直在窗口里，「鼠标在画面上就显示」不管用了，改成看它动没动。不动满 IDLE_MS 就藏（连指针一起），动一下回来；
  // 鼠标停在控制条上时不藏（正要点）。WebKit 在版式变了以后会自己补发位置没变的移动事件，那种不算动。
  // 键盘焦点在控制条里也照样藏，按任何一个键就回来：用过键盘再进全屏，窗口的焦点回来时浏览器把它算成键盘焦点，原来控制条就一直不收
  // （2026-12-18 Devin 的 Windows）
  const [rested, setStill] = useState(false);
  const idleTimer = useRef(0);
  const onBar = useRef(false);
  const lastXY = useRef("");
  useEffect(() => {
    if (!full) return;
    // 点控制条上的全屏按钮进来的：版式变了，鼠标多半已经不在控制条上，不一定有离开的事件；真还在上面，动一下就知道了
    onBar.current = false;
    const arm = () => {
      window.clearTimeout(idleTimer.current);
      idleTimer.current = window.setTimeout(() => !onBar.current && setStill(true), IDLE_MS);
    };
    const wake = (e?: Event) => {
      if (e instanceof PointerEvent && e.type === "pointermove") {
        const xy = `${e.screenX},${e.screenY}`;
        if (xy === lastXY.current) return;
        lastXY.current = xy;
      }
      setStill(false);
      arm();
    };
    arm();
    addEventListener("pointermove", wake);
    addEventListener("pointerdown", wake);
    addEventListener("keydown", wake);
    return () => {
      window.clearTimeout(idleTimer.current);
      removeEventListener("pointermove", wake);
      removeEventListener("pointerdown", wake);
      removeEventListener("keydown", wake);
      setStill(false);
    };
  }, [full]);
  /** 全屏、在播、没有菜单开着、鼠标和键盘好一会儿没动：控制条和指针都藏 */
  const idle = full && rested && ready && p.playing && menus === 0;
  const barShown = ready && (full ? !idle : over || keyFocus || !p.playing || menus > 0);

  // 键盘调了音量、静音（↑ ↓ M）：画面上方闪一下现在的音量。出现不做动画（键盘操作），过一秒淡掉
  const [osd, setOsd] = useState<string | null>(null);
  const [osdOn, setOsdOn] = useState(false);
  const seenKey = useRef(p.volKey);
  useEffect(() => {
    if (p.volKey === seenKey.current) return;
    seenKey.current = p.volKey;
    setOsd(p.muted || p.volume === 0 ? t("静音§画面上闪一下的音量") : t("音量 {n}%", { n: p.volume }));
    setOsdOn(true);
    const id = window.setTimeout(() => setOsdOn(false), OSD_MS);
    return () => window.clearTimeout(id);
  }, [p.volKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const holeRef = useCallback((node: HTMLDivElement | null) => {
    if (!node) return;
    const off = mountHole(node, () => setPlaced(true));
    return () => {
      off();
      setPlaced(false);
    };
  }, []);

  // mpv 画的字幕：控制条出来时让到它上面（控制条顶边以下那一截占画面高度的几分之几）
  useEffect(() => {
    if (!holed) return;
    const s = stage.current;
    const b = bar.current;
    setSubLift(barShown && s && b && s.clientHeight > 0 ? (s.clientHeight - b.offsetTop) / s.clientHeight : 0);
  }, [holed, barShown, size]);

  const onKey = (e: RKeyboardEvent<HTMLDivElement>) => {
    // 放大后由整页接键盘（Workspace.tsx）；菜单自己要用的键不抢。进度条上的方向键和整页的一样（跳 5 秒、调音量），音量滑块自己接走了
    if (size === "big" || (e.target as HTMLElement).closest("[role=menu], input:not([type=range])")) return;
    if (playerKey(e, p)) e.preventDefault();
  };
  const onFocus = (e: RFocusEvent<HTMLDivElement>) => setKeyFocus((e.target as HTMLElement).matches(":focus-visible"));
  const onBlur = (e: RFocusEvent<HTMLDivElement>) => {
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setKeyFocus(false);
  };

  // 进度条：按下到松手之间算在拖（按关键帧跳），松手时精确跳一次。松手可能不在滑块上，所以在窗口上等
  const drag = useRef({ on: false, v: 0 });
  const live = useRef(p);
  live.current = p;
  const endDrag = useCallback(() => {
    removeEventListener("pointerup", endDrag);
    removeEventListener("pointercancel", endDrag);
    if (!drag.current.on) return;
    drag.current.on = false;
    live.current.seek(drag.current.v);
  }, []);
  useEffect(() => endDrag, [endDrag]);
  const startDrag = () => {
    drag.current = { on: true, v: p.pos };
    addEventListener("pointerup", endDrag);
    addEventListener("pointercancel", endDrag);
  };
  const onSeek = (v: number) => {
    drag.current.v = v;
    p.seek(v, drag.current.on);
  };

  const subItems: DropdownMenuItem[] = [
    { label: t("关§字幕轨菜单里不显示字幕"), type: "radio", checked: p.sid == null, onSelect: () => p.setSid(null) },
    ...p.subs.map((s, i) => ({ label: subLabel(s), type: "radio" as const, checked: p.sid === s.id, divider: i === 0, onSelect: () => p.setSid(s.id) })),
  ];
  const audioItems: DropdownMenuItem[] = p.audio.map((x) => ({ label: x.label, type: "radio", checked: p.aid === x.id, onSelect: () => p.setAid(x.id) }));
  const speedItems: DropdownMenuItem[] = SPEEDS.map((v) => ({ label: v === 1 ? t("{speed}（正常）", { speed: speedLabel(v) }) : speedLabel(v), type: "radio", checked: p.speed === v, onSelect: () => p.setSpeed(v) }));

  return (
    <div
      className="pl"
      data-size={size}
      data-kind={audio ? "audio" : "video"}
      data-status={p.status}
      data-paused={(ready && !p.playing) || undefined}
      data-menu={menus > 0 || undefined}
      data-focus={keyFocus || undefined}
      data-hole={(holed && placed) || undefined}
      data-full={full || undefined}
      data-idle={idle || undefined}
      tabIndex={size === "mini" ? 0 : undefined}
      onKeyDown={onKey}
      onFocus={onFocus}
      onBlur={onBlur}
      onPointerEnter={() => setOver(true)}
      onPointerLeave={() => setOver(false)}
    >
      {/* 双击画面进、出全屏（放大后的预览里）。双击的两下各切一次播放暂停，正好抵消 */}
      <div className="pl-stage" ref={stage} onClick={() => ready && p.toggle()} onDoubleClick={() => ready && onFull?.()}>
        {audio ? (
          <>
            <Wave a={a} bars={size === "big" ? 120 : 56} className="lib-wave pl-wave" />
            {ready && <i className="pl-wave-at" style={{ left: `${8 + pct * 0.84}%` }} />}
            {media && <audio ref={bindMedia} src={p.src} preload={MEDIA_PRELOAD} />}
          </>
        ) : still ? (
          // 演示构建：静态图顶替画面
          <img className="pl-still" src={still} alt="" draggable={false} />
        ) : (
          <>
            {/* data-fill：全屏时原生层钉在整个窗口上（黑边由 mpv 自己画），不跟着这一块的位置走（hole.ts） */}
            {holed && <div className="pl-hole" ref={holeRef} data-fill={full || undefined} />}
            {media && <video className="pl-still pl-video" ref={bindMedia} src={p.src} playsInline preload={MEDIA_PRELOAD} />}
            {/* 还没出第一帧、放不了、原生层还没摆到位：垫着封面 */}
            {poster && <img className="pl-still pl-poster" src={fileSrc(a.thumb)} alt="" draggable={false} />}
          </>
        )}
        {cue && ready && (
          <div className="pl-cap" aria-live="off">
            <span>{cue.text}</span>
          </div>
        )}
      </div>

      {p.status === "loading" && <div className="pl-veil">{slow && <ShimmerText className="cp-wait">{t("正在打开…")}</ShimmerText>}</div>}
      {p.status === "cant" &&
        (WEB ? (
          // 网页版：服务器看过编码说放不了的，写原因、给「下载到这台设备」「转一份能放的」；别的原因放不了的（文件坏了、读到一半停住）只给下载
          verdict && !verdict.ok ? (
            <CantPlay a={a} p={verdict} cls="pl-veil" onConvert={() => void convert(a, "MP4", null, null)} />
          ) : (
            <div className="pl-veil" data-cant>
              <span>{t("这台浏览器放不了这个文件")}</span>
              <Button size="sm" variant="secondary" className="cp-pill" onClick={() => saveAsset(a)}>
                {t("下载到这台设备")}
              </Button>
            </div>
          )
        ) : (
          <div className="pl-veil" data-cant>
            <span>{t("这台电脑上没法在这里播放")}</span>
            <Button size="sm" variant="secondary" className="cp-pill" onClick={() => openFile(a)}>
              {t("用默认程序打开")}
            </Button>
          </div>
        ))}

      {/* 键盘调音量时闪一下的那一小块。一直挂着（读屏靠它念出新的音量），字只在按键时换 */}
      {ready && (
        <div className="pl-osd" data-on={osdOn || undefined} role="status" aria-live="polite">
          {osd && <Icon icon={volumeIcon(p)} size={15} />}
          <span className="num">{osd}</span>
        </div>
      )}

      {ready && (
        <div
          className="pl-bar"
          ref={bar}
          role="group"
          aria-label={t("播放控制")}
          onPointerEnter={() => (onBar.current = true)}
          onPointerMove={() => (onBar.current = true)}
          onPointerLeave={() => (onBar.current = false)}
        >
          <input
            type="range"
            className="pl-seek"
            aria-label={t("进度")}
            aria-valuetext={`${mmss(p.pos)} / ${mmss(p.dur)}`}
            min={0}
            max={p.dur || 1}
            step={0.1}
            value={p.pos}
            style={{ "--pl-at": `${pct}%` } as CSSProperties}
            onPointerDown={startDrag}
            onChange={(e) => onSeek(Number(e.target.value))}
          />
          <div className="pl-row">
            <TipIcon
              size="sm"
              variant="ghost"
              label={p.playing ? t("暂停") : t("播放")}
              icon={<IconSwap k={p.playing ? "pause" : "play"}>{<Icon icon={p.playing ? PauseIcon : PlayIcon} size={16} />}</IconSwap>}
              onClick={p.toggle}
            />
            <Volume p={p} />
            <span className="pl-time num" data-long={p.dur >= 3600 || undefined}>
              {mmss(p.pos)}
              <i> / {mmss(p.dur)}</i>
            </span>
            <span className="pl-gap" />
            <DropdownMenu
              side="top"
              align="end"
              aria-label={t("播放速度")}
              title={t("播放速度")}
              items={speedItems}
              onOpenChange={track}
              trigger={({ triggerProps }) => (
                <Button variant="ghost" size="sm" className="pl-speed num" aria-label={t("播放速度：{speed}", { speed: speedLabel(p.speed) })} {...triggerProps}>
                  {speedLabel(p.speed)}
                </Button>
              )}
            />
            {subItems.length > 1 && (
              <DropdownMenu
                side="top"
                align="end"
                aria-label={t("字幕")}
                title={t("字幕")}
                items={subItems}
                onOpenChange={track}
                trigger={({ triggerProps }) => <TipIcon size="sm" variant="ghost" icon={SubtitleIcon} label={t("字幕")} pressed={p.sid != null} {...triggerProps} />}
              />
            )}
            {audioItems.length > 1 && (
              <DropdownMenu
                side="top"
                align="end"
                aria-label={t("音轨")}
                title={t("音轨")}
                items={audioItems}
                onOpenChange={track}
                trigger={({ triggerProps }) => <TipIcon size="sm" variant="ghost" icon={AudioWave01Icon} label={t("音轨")} {...triggerProps} />}
              />
            )}
            {!audio && p.canShot && <TipIcon size="sm" variant="ghost" icon={Camera01Icon} label={t("截一帧，存进素材库")} onClick={p.shot} />}
            {onExpand && <TipIcon size="sm" variant="ghost" icon={ArrowExpand01Icon} label={t("放大")} onClick={onExpand} />}
            {onFull && (
              <Tooltip content={full ? t("退出全屏") : t("全屏")} shortcut={full ? "Esc" : "F"}>
                <IconButton size="sm" variant="ghost" title="" icon={full ? MinimizeScreenIcon : FullScreenIcon} label={full ? t("退出全屏") : t("全屏")} onClick={onFull} />
              </Tooltip>
            )}
            {onShrink && !full && <TipIcon size="sm" variant="ghost" icon={ArrowShrink01Icon} label={t("缩回去")} onClick={onShrink} />}
          </div>
        </div>
      )}
    </div>
  );
}

/** 音量按钮上的图标：静音或者音量是 0 → 划掉的喇叭；一半以下 → 小声；其余 → 大声 */
const volumeIcon = (p: Pick<Player, "volume" | "muted">) => (p.muted || p.volume === 0 ? VolumeOffIcon : p.volume < 50 ? VolumeLowIcon : VolumeHighIcon);

/** 音量：按钮点一下静音 / 恢复；滑块 1:1 跟手，不加缓动。静着音时滑块在 0，拖它就取消静音。
 *  图标直接换、不做互换动画：拖滑块时跨过一半会来回换，每次都弹一下太吵 */
function Volume({ p }: { p: Player }) {
  const quiet = p.muted || p.volume === 0;
  const shown = quiet ? 0 : p.volume;
  /** 正在拖：鼠标拖出了这一小块滑块也留着（data-drag），松手才收 */
  const [drag, setDrag] = useState(false);
  const end = useCallback(() => {
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", end);
    setDrag(false);
  }, []);
  useEffect(() => end, [end]);
  const start = () => {
    setDrag(true);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
  };
  const label = quiet ? t("取消静音") : t("静音");
  return (
    <span className="pl-vol" data-drag={drag || undefined}>
      <Tooltip content={label} shortcut="M">
        <IconButton size="sm" variant="ghost" title="" icon={volumeIcon(p)} label={label} onClick={() => p.setMuted(!quiet)} />
      </Tooltip>
      {/* 音量调不了的浏览器里只留上面的静音按钮（iPhone、iPad 的 Safari，触屏） */}
      {p.volSlider && (
      <input
        type="range"
        className="pl-volbar"
        aria-label={t("音量")}
        aria-valuetext={quiet ? t("静音§画面上闪一下的音量") : `${p.volume}%`}
        min={0}
        max={100}
        step={1}
        value={shown}
        style={{ "--pl-vol": `${shown}%` } as CSSProperties}
        onPointerDown={start}
        onChange={(e) => p.setVolume(Number(e.target.value))}
        // 滑块上的方向键归它自己：和整页的 ↑ ↓ 是同一件事（一次调一档，原生的是一次 1），也不让整页的 ←→ 再跳 5 秒
        onKeyDown={(e) => {
          const d = e.key === "ArrowUp" || e.key === "ArrowRight" ? VOL_STEP : e.key === "ArrowDown" || e.key === "ArrowLeft" ? -VOL_STEP : 0;
          if (!d || e.metaKey || e.ctrlKey || e.altKey) return;
          e.preventDefault();
          e.stopPropagation();
          p.nudgeVolume(d);
        }}
      />
      )}
    </span>
  );
}
