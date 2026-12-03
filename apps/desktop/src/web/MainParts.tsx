// 网页版主界面里和桌面端不一样的几小块（1.0 设计稿 D2，对照验证 S3 的 5.1、5.3）：
// - ServerRow：侧栏底部原来「AI 助手」那一行，换成这台服务器的状态（连没连着、还剩多少空间）
// - WebOffline：连不上服务器时主区里的说明（桌面端那句「退出 Captae 再打开」在这里不对）
// - SaveButton / CantPlay：素材详情里「在访达中显示」换成「下载到这台设备」；这台浏览器放不了的编码
// - AgentNote：AI 助手页里「连接」那几块换成一句说明
// 这些都是不透明的内容，照 docs/design/README.md：状态色只上小图标和小字。
import { Download04Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { whenLabel } from "@/lib/format";
import { Icon, TipIcon } from "@/parts";
import { openDialog } from "@/shell/actions";
import { fileName, type Asset } from "@/pages/library/model";
import { serverHost } from "./env";
import { lowSpace, saveToDevice, setWebSettingsAt, size, useServer } from "./server";
import type { Playable } from "./types";
import "./web.css";

/* ---------------- 侧栏底部：服务器 ---------------- */

/** 右边只写最要紧的一样：连不上 > 空间快满了 > 还剩多少。名字和完整的数字在鼠标停上去的提示里，点了去「设置 › 保存位置」 */
export function ServerRow() {
  const s = useServer();
  const low = !!s && lowSpace(s);
  const st = s?.storage;
  const text = s === undefined ? "" : !s ? t("连不上") : st!.free != null ? t("剩{size}", { size: size(st!.free) }) : t("已用{size}", { size: size(st!.used) });
  const tip = !s
    ? s === null
      ? t("连不上 {host}，正在重新连接", { host: serverHost() })
      : ""
    : st!.free != null
      ? t("{host} · Captae {version} · 用了{used}，还剩{free}", { host: serverHost(), version: s.version, used: size(st!.used), free: size(st!.free) })
      : t("{host} · Captae {version} · 对象存储里用了{used}", { host: serverHost(), version: s.version, used: size(st!.used) });
  return (
    <button
      className="cp-side-row"
      title={tip}
      onClick={() => {
        setWebSettingsAt("storage");
        openDialog("settings");
      }}
    >
      <span className="cp-live" data-off={s === null || undefined} data-tone={low ? "warn" : undefined} />
      <span className="t">{t("服务器§侧栏底部那一行的名字，后面跟着剩余空间，地方很窄，尽量短")}</span>
      <span className="trail num" data-tone={s === null || low ? "warn" : undefined}>
        {text}
      </span>
    </button>
  );
}

/* ---------------- 连不上服务器 ---------------- */

export function WebOffline({ detail }: { detail: string }) {
  return (
    <div className="cp-offline">
      <b>{t("连不上 Captae 服务器")}</b>
      <span>{t("服务器可能正在重启，或者这台设备断网了。连上以后这一页会自己恢复；一直不行的话，看看服务器的日志。")}</span>
      <code>{detail}</code>
      <Button variant="secondary" size="sm" className="cp-pill" onClick={() => location.reload()}>
        {t("再试一次")}
      </Button>
    </div>
  );
}

/* ---------------- 素材详情 ---------------- */

/** 素材存在服务器上的名字（下载到这台设备时用它当文件名） */
const nameOf = (a: Asset) => fileName(a.path) || a.title;

export function saveAsset(a: Asset) {
  saveToDevice(a.path, nameOf(a));
}

/** 「在访达中显示」的位置上：下载到这台设备 */
export function SaveButton({ a }: { a: Asset }) {
  return <TipIcon size="sm" variant="secondary" icon={Download04Icon} label={t("下载到这台设备")} onClick={() => saveAsset(a)} />;
}

/** 这条素材这台浏览器放不放得了（服务器看过编码以后给的；没给就当能放） */
export const playOf = (a: Asset): Playable => (a as Asset & { play?: Playable }).play ?? { ok: true };

/** 放不了的编码：盖在封面上的一块（和桌面端「这个文件在这里放不了」同一个位置和样子），一句话说明 + 两个出路 */
export function CantPlay({ a, onConvert }: { a: Asset; onConvert: () => void }) {
  const p = playOf(a);
  if (p.ok) return null;
  return (
    <div className="lib-unplayable wb-cantplay">
      <span>
        {p.why === "video"
          ? t("这台浏览器放不了 {codec} 的画面，只会有声音", { codec: p.vcodec })
          : t("这台浏览器放不了 {codec} 的声音，只会有画面", { codec: p.acodec })}
      </span>
      <div className="acts">
        <Button size="sm" variant="secondary" className="cp-pill" icon={<Icon icon={Download04Icon} size={14} />} onClick={() => saveAsset(a)}>
          {t("下载到这台设备")}
        </Button>
        <Button size="sm" variant="secondary" className="cp-pill" onClick={onConvert}>
          {t("转一份能放的")}
        </Button>
      </div>
    </div>
  );
}

/** 文件在服务器上的完整路径。演示数据里的路径是桌面端的（/Users/demo/Movies/Captae/…），换成服务器上的样子（/data/Movies/…） */
export function serverPath(path: string): string {
  const m = String(path).match(/[/\\](Movies|Music|Pictures|Documents)(?:[/\\]Captae)?([/\\].*)?$/);
  return m ? `/data/${m[1]}${m[2] ?? ""}` : String(path);
}

/** 「位置」那一行：在服务器的哪个目录里（本地盘是目录，对象存储是桶里的前缀） */
export function placeOnServer(path: string): string {
  return t("服务器 › {dir}", { dir: serverPath(path).replace(/[/\\][^/\\]*$/, "") });
}

/* ---------------- AI 助手页 ---------------- */

/** 「允许使用、连接你的 AI 助手、AI 最近做了什么、AI 可以用的功能」这几块在网页版里先换成一句说明：
 *  它们做的是改这台电脑上别的程序的配置文件，服务器上没有这回事（验证 S3 5.3：整页要重新想）。预设照旧能用 */
export function AgentNote() {
  return (
    <section className="cp-sec">
      <div className="cp-pane wb-agentnote">
        <b>{t("AI 助手还连不到这台服务器")}</b>
        <p>{t("桌面端是把 Captae 写进 Claude、Cursor 的设置里，让它们在这台电脑上直接调用。服务器上的做法还没有定，1.0 的网页版先不提供。右边的预设照常能用。")}</p>
      </div>
    </section>
  );
}

/** 「上次检查：…」这类时间的说法，设置里几处都用 */
export const when = (ms?: number | null) => whenLabel(ms) || t("还没有");
