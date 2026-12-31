// 选清晰度和格式：读这个链接有哪几路，一行一路，写清楚清晰度、格式、编码、码率、大小，点一下就用它。
// 从输入框右边「保存成」菜单里打开。读的是后端的 probe_link（结果在核心库里记 10 分钟，接着点下载不用再读一遍）。
import { AlertCircleIcon, CheckmarkCircle02Icon } from "@hugeicons/core-free-icons";
import { useEffect, useState, type RefObject } from "react";
import { Button } from "@/components/ui/button";
import { Popover } from "@/components/ui/popover";
import { Spinner } from "@/components/ui/spinner";
import { decimal, t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { bytes } from "@/lib/format";
import type { LinkInfo, Stream } from "@/lib/types";
import { Icon } from "@/parts";

/** 选好的一路：label 写在输入框的按钮上，req 是加任务时带的那几项 */
export type Picked = { url: string; id: string; label: string; req: { quality: string; format: string; stream: string; audio_only: false } };

/** 「推荐」和插件的清晰度菜单一样：1080p 及以下最高的一档里兼容性最好的那一路（后端排好了，MP4 的 H.264 在最前） */
const REC_MAX = 1080;
const rate = (k?: number | null) => (k ? (k >= 1000 ? `${decimal(k / 1000, 1)} Mbps` : `${k} kbps`) : "");
const about = (b?: number | null) => (b ? t("约{size}", { size: bytes(b) }) : "");

const toPick = (url: string, s: Stream): Picked => ({
  url,
  id: s.id,
  label: [s.label, s.fmt, s.codec].filter(Boolean).join(" · "),
  req: { quality: `${s.height}p`, format: s.fmt, stream: s.id, audio_only: false },
});

type Props = { open: boolean; anchor: RefObject<HTMLDivElement | null>; url: string; picked: Picked | null; onClose: () => void; onPick: (p: Picked) => void; onAudio: () => void };

export function StreamPopover({ open, anchor, url, picked, onClose, onPick, onAudio }: Props) {
  // 读的结果跟着链接走：换了链接，前一条的不显示
  const [got, setGot] = useState<{ url: string; info?: LinkInfo; err?: string } | null>(null);
  const [again, setAgain] = useState(0);
  const now = got?.url === url ? got : null;
  const ready = !!now?.info;
  useEffect(() => {
    if (!open || ready) return;
    let gone = false;
    setGot(null);
    invoke<LinkInfo>("probe_link", { url })
      .then((info) => !gone && setGot({ url, info }))
      .catch((e) => !gone && setGot({ url, err: errText(e) }));
    return () => {
      gone = true;
    };
  }, [open, url, again, ready]);

  const info = now?.info;
  const list = info?.streams ?? [];
  const rec = list.find((s) => s.height <= REC_MAX && !s.hdr) ?? list.filter((s) => !s.hdr).pop();
  const row = (key: string, on: boolean, name: string, fmt: string, tag: string, kbps: string, size: string, pick: () => void) => (
    <li key={key}>
      <button
        type="button"
        aria-pressed={on}
        onClick={() => {
          pick();
          onClose();
        }}
      >
        <span className="q">
          {name}
          {tag && <small>{tag}</small>}
        </span>
        <span className="f">{fmt}</span>
        <span className="n">{kbps}</span>
        <span className="n">{size}</span>
        {on ? <Icon icon={CheckmarkCircle02Icon} size={14} /> : <i />}
      </button>
    </li>
  );

  return (
    <Popover open={open} onClose={onClose} anchor={anchor} side="top" align="end" offset={8} width={460} title={t("选清晰度和格式")} description={info?.title || undefined} className="cp cp-streams">
      {!now ? (
        <p className="cp-streams-note" role="status">
          <Spinner size={14} />
          {t("正在读取这个视频有哪几档…")}
        </p>
      ) : now.err != null ? (
        <div className="cp-streams-note" role="alert">
          <Icon icon={AlertCircleIcon} size={16} />
          <span>{now.err}</span>
          <Button variant="secondary" size="sm" onClick={() => setAgain((n) => n + 1)}>
            {t("再试一次")}
          </Button>
        </div>
      ) : info?.choose ? (
        <p className="cp-streams-note">{t("这个链接里有{n}个视频。先点下载，选好要下哪几个；清晰度用「保存成」里选的", { n: info.entries?.length ?? 0 })}</p>
      ) : !list.length ? (
        <p className="cp-streams-note">{t("这个链接没有别的清晰度可选，直接下载就行")}</p>
      ) : (
        <ul>
          {list.map((s) =>
            row(
              s.id,
              picked?.id === s.id,
              s.label,
              [s.fmt, s.codec].filter(Boolean).join(" · "),
              [s.hdr ? "HDR" : "", s.premium ? "Premium" : "", s === rec ? t("推荐") : ""].filter(Boolean).join(" · "),
              rate(s.kbps),
              about(s.bytes),
              () => onPick(toPick(url, s)),
            ),
          )}
          {row("audio", false, t("只要声音"), "MP3", "", "", "", onAudio)}
        </ul>
      )}
    </Popover>
  );
}
