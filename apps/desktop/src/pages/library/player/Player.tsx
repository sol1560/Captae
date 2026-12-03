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
import { ArrowExpand01Icon, ArrowShrink01Icon, AudioWave01Icon, Camera01Icon, PauseIcon, PlayIcon, SubtitleIcon } from "@hugeicons/core-free-icons";
import { useCallback, useEffect, useRef, useState, type CSSProperties, type FocusEvent as RFocusEvent, type KeyboardEvent as RKeyboardEvent } from "react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, type DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { ShimmerText } from "@/components/ui/shimmer-loader";
import { t } from "@/i18n";
import { fileSrc } from "@/lib/bridge";
import { useDelayed } from "@/lib/hooks";
import { Icon, IconSwap, TipIcon } from "@/parts";
import { openFile } from "../act";
import { Wave } from "../Grid";
import type { Asset } from "../model";
import { bindMedia, setSubLift } from "./engine";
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
};

/** 播放器里的快捷键（放大后整页都认，小预览只在焦点在里面时认）。返回 true = 这个键用掉了。
 *  照 mpv / IINA 的习惯：空格播放暂停，←→ 跳 5 秒，, . 逐帧，[ ] 调速；I O 标段在剪辑里（Workspace.tsx） */
export function playerKey(e: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean }, p: Player): boolean {
  if (e.metaKey || e.ctrlKey || e.altKey || p.status !== "ready") return false;
  const i = SPEEDS.indexOf(p.speed as (typeof SPEEDS)[number]);
  switch (e.key) {
    case " ":
      p.toggle();
      return true;
    case "ArrowLeft":
      p.seek(p.pos - 5);
      return true;
    case "ArrowRight":
      p.seek(p.pos + 5);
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

export function PlayerView({ a, p, size, cues, onExpand, onShrink }: PlayerViewProps) {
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
  const barShown = ready && (over || keyFocus || !p.playing || menus > 0);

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
    // 放大后由整页接键盘（Workspace.tsx）；菜单、按钮自己要用的键不抢
    if (size === "big" || (e.target as HTMLElement).closest("[role=menu], input")) return;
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
      tabIndex={size === "mini" ? 0 : undefined}
      onKeyDown={onKey}
      onFocus={onFocus}
      onBlur={onBlur}
      onPointerEnter={() => setOver(true)}
      onPointerLeave={() => setOver(false)}
    >
      <div className="pl-stage" ref={stage} onClick={() => ready && p.toggle()}>
        {audio ? (
          <>
            <Wave a={a} bars={size === "big" ? 120 : 56} className="lib-wave pl-wave" />
            {ready && <i className="pl-wave-at" style={{ left: `${8 + pct * 0.84}%` }} />}
            {media && <audio ref={bindMedia} src={p.src} preload="auto" />}
          </>
        ) : still ? (
          // 演示构建：静态图顶替画面
          <img className="pl-still" src={still} alt="" draggable={false} />
        ) : (
          <>
            {holed && <div className="pl-hole" ref={holeRef} />}
            {media && <video className="pl-still pl-video" ref={bindMedia} src={p.src} playsInline preload="auto" />}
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
      {p.status === "cant" && (
        <div className="pl-veil" data-cant>
          <span>{t("这台电脑上没法在这里播放")}</span>
          <Button size="sm" variant="secondary" className="cp-pill" onClick={() => openFile(a)}>
            {t("用默认程序打开")}
          </Button>
        </div>
      )}

      {ready && (
        <div className="pl-bar" ref={bar} role="group" aria-label={t("播放控制")}>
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
            <span className="pl-time num">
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
            {onShrink && <TipIcon size="sm" variant="ghost" icon={ArrowShrink01Icon} label={t("缩回去")} onClick={onShrink} />}
          </div>
        </div>
      )}
    </div>
  );
}
