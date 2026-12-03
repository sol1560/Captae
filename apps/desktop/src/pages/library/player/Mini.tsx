// 右栏的小预览：还没点播放时是封面 + 播放按钮 + 时长（原来的样子），旁边多一个「放大」；
// 点了播放换成播放器（libmpv 的画面 + 浮在上面的控制条，Player.tsx）。点了才打开播放器：方向键一条条翻素材时不该每条都去加载。
// 放大以后是同一个播放器换位置（engine.ts），从放大后的预览回来时这里接着显示它。
// macOS 桌面端用这个；网页版、Windows、Linux 的右栏还是系统的 <video controls>（Detail.tsx 的 LegacyPreview）。
import { ArrowExpand01Icon, PlayIcon } from "@hugeicons/core-free-icons";
import { useEffect, useRef, useState } from "react";
import { Tooltip } from "@/components/ui/tooltip";
import { t } from "@/i18n";
import { Icon } from "@/parts";
import { Cover } from "../Grid";
import { isAudio, isVideo, type Asset } from "../model";
import { PlayerView } from "./Player";
import { playerHas, playerNow, useCues, usePlayer } from "./state";

type Props = {
  a: Asset;
  /** 从某一秒开始播：n 每次不同，同一处再点一次也会再跳过去 */
  seek?: { at: number; n: number } | null;
  onSeeked?: () => void;
  onBig?: (a: Asset, at?: number) => void;
};

export function MiniPreview({ a, seek, onSeeked, onBig }: Props) {
  // 这条素材正在播放器里开着（刚从放大后的预览回来）：接着显示播放器，不动它的位置和播没播
  const [start, setStart] = useState<{ at: number; play: boolean; n: number } | null>(() => (playerHas(a.id) ? { at: playerNow(), play: false, n: 0 } : null));
  const first = useRef(true);
  useEffect(() => {
    if (first.current) first.current = false;
    else setStart(null);
  }, [a.id]);
  useEffect(() => {
    if (!seek) return;
    setStart({ at: seek.at, play: true, n: seek.n });
    onSeeked?.();
  }, [seek?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  const canPlay = a.exists && (isVideo(a) || isAudio(a));
  return (
    <div className="cp-preview lib-preview" data-kind={a.type} data-gone={!a.exists || undefined} data-playing={!!start || undefined}>
      {start ? (
        <Playing key={`${a.id}:${start.n}`} a={a} at={start.at} play={start.play} onBig={onBig} />
      ) : (
        <>
          <Cover a={a} bars={44} />
          {canPlay && (
            <button className="cp-play lib-play" aria-label={t("在这里播放")} title="" onClick={() => setStart({ at: 0, play: true, n: -1 })}>
              <Icon icon={PlayIcon} size={15} />
            </button>
          )}
          {canPlay && onBig && (
            <Tooltip content={t("放大")}>
              <button className="cp-play lib-play lib-bigbtn" aria-label={t("放大")} onClick={() => onBig(a)}>
                <Icon icon={ArrowExpand01Icon} size={15} />
              </button>
            </Tooltip>
          )}
          {a.dur && <span className="dur">{a.dur}</span>}
        </>
      )}
    </div>
  );
}

function Playing({ a, at, play, onBig }: { a: Asset; at: number; play: boolean; onBig?: (a: Asset, at?: number) => void }) {
  const p = usePlayer(a, { at, play });
  const cues = useCues(a);
  return <PlayerView a={a} p={p} size="mini" cues={cues} onExpand={onBig ? () => onBig(a, p.pos) : undefined} />;
}
