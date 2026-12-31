// 设置 › 下载 › 去掉赞助片段（核心库 sponsor.rs）。桌面端和网页版的设置共用这一块。
// 打开以后在下面选去掉哪几种；一种都不勾等于没开，所以最后一种不让取消。
import { Checkbox } from "@/components/ui/checkbox";
import { Switch } from "@/components/ui/switch";
import { N_, t } from "@/i18n";
import { openUrl } from "@/lib/bridge";
import { setSettings } from "@/lib/store";
import type { Settings } from "@/lib/types";
import { Collapse } from "@/parts";

/** SponsorBlock 的分类，顺序和核心库的 sponsor::KINDS 一样 */
const KINDS = [
  { k: "sponsor", label: N_("赞助广告§YouTube 视频里要去掉的一种片段") },
  { k: "selfpromo", label: N_("自我推广§YouTube 视频里要去掉的一种片段：推自己的频道、周边") },
  { k: "interaction", label: N_("求点赞、求订阅§YouTube 视频里要去掉的一种片段") },
  { k: "intro", label: N_("片头§YouTube 视频里要去掉的一种片段") },
  { k: "outro", label: N_("片尾§YouTube 视频里要去掉的一种片段") },
  { k: "music_offtopic", label: N_("音乐视频里不是歌的部分§YouTube 视频里要去掉的一种片段") },
];

export function SponsorSettings({ s }: { s: Settings }) {
  const on = !!s.skipSponsors;
  const kinds = s.sponsorKinds?.length ? s.sponsorKinds : ["sponsor"];
  const flip = (k: string, add: boolean) => setSettings({ sponsorKinds: KINDS.map((x) => x.k).filter((x) => (x === k ? add : kinds.includes(x))) });
  return (
    <div className="cp-set-sw">
      <Switch
        placement="end"
        label={t("去掉 YouTube 视频里的赞助片段")}
        description={t("下完以后剪掉，不重新编码，接缝处可能剩几秒没剪干净。只剪观众在 SponsorBlock 上标过的，没人标过的整个下载")}
        checked={on}
        onChange={(e) => setSettings({ skipSponsors: e.target.checked })}
      />
      <Collapse open={on}>
        <div className="cp-sponsor-kinds" role="group" aria-label={t("去掉哪几种")}>
          {KINDS.map(({ k, label }) => {
            const has = kinds.includes(k);
            return <Checkbox key={k} label={t(label)} checked={has} disabled={has && kinds.length === 1} onChange={(e) => flip(k, e.target.checked)} />;
          })}
        </div>
        <button className="cp-link" onClick={() => openUrl("https://sponsor.ajay.app").catch(() => undefined)}>
          {t("数据来自 SponsorBlock")}
        </button>
      </Collapse>
    </div>
  );
}
