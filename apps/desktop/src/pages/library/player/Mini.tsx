// 右栏的小预览（1.0 设计稿 D1 的骨架）：还没点播放时是封面 + 播放按钮 + 时长（原来的样子），旁边多一个「放大」；
// 点了播放换成播放器（libmpv 的画面 + 浮在上面的控制条，Player.tsx）。点了才打开播放器：方向键一条条翻素材时不该每条都去加载。
// 以前这里是系统的 <video controls>（Detail.tsx 的 LegacyPreview，网页版和原生播放器不可用时还用）。
import { ArrowExpand01Icon, PlayIcon } from "@hugeicons/core-free-icons";
import { useEffect, useState } from "react";
import { Tooltip } from "@/components/ui/tooltip";
import { t } from "@/i18n";
import { Icon } from "@/parts";
import { Cover } from "../Grid";
import { isAudio, isVideo, type Asset } from "../model";
import { PlayerView } from "./Player";
import { useCues, usePlayer } from "./state";

type Props = {
  a: Asset;
  /** 从某一秒开始播：n 每次不同，同一处再点一次也会再跳过去 */
  seek?: { at: number; n: number } | null;
  onSeeked?: () => void;
  onBig?: (a: Asset, at?: number) => void;
};

export function MiniPreview({ a, seek, onSeeked, onBig }: Props) {
  const [start, setStart] = useState<{ at: number } | null>(null);
  useEffect(() => setStart(null), [a.id]);
  useEffect(() => {
    if (!seek) return;
    setStart({ at: seek.at });
    onSeeked?.();
  }, [seek?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  const canPlay = a.exists && (isVideo(a) || isAudio(a));
  return (
    <div className="cp-preview lib-preview" data-kind={a.type} data-gone={!a.exists || undefined} data-playing={!!start || undefined}>
      {start ? (
        <Playing key={`${a.id}:${start.at}`} a={a} at={start.at} onBig={onBig} />
      ) : (
        <>
          <Cover a={a} bars={44} />
          {canPlay && (
            <button className="cp-play lib-play" aria-label={t("在这里播放")} title="" onClick={() => setStart({ at: 0 })}>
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

function Playing({ a, at, onBig }: { a: Asset; at: number; onBig?: (a: Asset, at?: number) => void }) {
  const p = usePlayer(a, { at, play: true });
  const cues = useCues(a);
  return <PlayerView a={a} p={p} size="mini" cues={cues} onExpand={onBig ? () => onBig(a, p.pos) : undefined} />;
}
