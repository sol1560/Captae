// 快捷键小抄：放大后的预览右上角「?」弹出来，也可以直接按 ?（1.0 设计稿 D1）。
// affectUI 的 Popover（小弹层）里一行一条，右边是 affectUI 的 Kbd。版式参考了 affectUI Command Menu（付费，只看版式：左边说法、右边键）。
// 键位照 mpv / IINA 的习惯（PLAN 第 3 节 D）。动效用 Popover 自带的（配方 f）。
import type { RefObject } from "react";
import { Kbd } from "@/components/ui/kbd";
import { Popover } from "@/components/ui/popover";
import { N_, t, type Key } from "@/i18n";
import { BACKEND } from "./engine";

type Row = { label: Key; keys: string[][]; edit?: boolean; shot?: boolean; video?: boolean };

const ROWS: Row[] = [
  { label: N_("播放、暂停"), keys: [["Space"]] },
  { label: N_("往回、往前跳 5 秒"), keys: [["←"], ["→"]] },
  { label: N_("音量大一点、小一点"), keys: [["↑"], ["↓"]] },
  { label: N_("静音"), keys: [["M"]] },
  { label: N_("上一帧、下一帧"), keys: [[","], ["."]] },
  { label: N_("慢一档、快一档"), keys: [["["], ["]"]] },
  { label: N_("截一帧，存进素材库"), keys: [["S"]], shot: true },
  { label: N_("全屏"), keys: [["F"]], video: true },
  { label: N_("标起点、标终点"), keys: [["I"], ["O"]], edit: true },
  { label: N_("撤销、重做"), keys: [["mod", "Z"], ["shift", "mod", "Z"]], edit: true },
  { label: N_("回到素材库"), keys: [["Esc"]] },
  { label: N_("看这张小抄"), keys: [["?"]] },
];

export function Shortcuts({ open, onClose, anchor, edit, video = true }: { open: boolean; onClose: () => void; anchor: RefObject<HTMLElement | null>; edit: boolean; video?: boolean }) {
  return (
    <Popover open={open} onClose={onClose} anchor={anchor} side="bottom" align="end" width={292} title={t("快捷键")} className="cp ws-keys">
      <dl>
        {/* 截一帧只有 libmpv 能（Windows、Linux 这一版是系统的 <video>，没有这一行） */}
        {/* 全屏只有视频有（纯音频没有画面可铺） */}
        {ROWS.filter((r) => (!r.shot || BACKEND !== "video") && (!r.video || video)).map((r) => (
          <div key={r.label} data-dim={(r.edit && !edit) || undefined}>
            <dt>
              {t(r.label)}
              {r.edit && !edit && <small>{t("剪辑时")}</small>}
            </dt>
            <dd>
              {r.keys.map((k) => (
                <Kbd key={k.join("+")} keys={k} size="sm" />
              ))}
            </dd>
          </div>
        ))}
      </dl>
    </Popover>
  );
}
