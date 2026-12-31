// 订阅（2026-11-30，参考 sdown；直播间 2026-12-30）：关注 YouTube、哔哩哔哩的频道和播放列表、播客的 RSS，Captae 开着时每 6 小时查一次有没有新的。
// 左边是订阅的频道新出的（按天分组，「新的」页签只列还没处理的），右边是订阅列表和每一个的设置（只提醒 / 自动下载、保存成什么、取消订阅）。
// 新的：「下载」交给下载队列（和自己粘链接一样，带这个订阅选的格式）；「不要了」从「新的」里拿掉。自动下载的订阅查到就直接加进下载。
// 后端：crates/captae-core/src/subs.rs（subs、sub_items 两张表，和素材库同一个 SQLite），命令 subs_list / sub_add / sub_update / sub_remove / sub_check / sub_item。
// 直播间（kind = live，抖音、哔哩哔哩）：每分钟看一次有没有开播，条目是一场直播（断了再录的每段一条）；「自动录」的开播就录，「只提醒」的点了才录。做法在 live.rs。
// 动效：列表、页签、选中都不动画（高频）；订阅的设置展开收起用 Collapse（270ms / 200ms，配方 e）；新加的订阅、新查到的条目直接出现（跟着后台查到的结果变，和筛选、搜索结果一样不动画）。
import { Add01Icon, AlertCircleIcon, Cancel01Icon, Copy01Icon, Download04Icon, Globe02Icon, MoreHorizontalIcon, RecordIcon, RefreshIcon, RssIcon } from "@hugeicons/core-free-icons";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { DropdownMenu } from "@/components/ui/dropdown-menu";
import { EmptyState } from "@/components/ui/empty-state";
import { Popover } from "@/components/ui/popover";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Select } from "@/components/ui/select";
import { Spinner } from "@/components/ui/spinner";
import { TextField } from "@/components/ui/text-field";
import { Tooltip } from "@/components/ui/tooltip";
import { t, tAny } from "@/i18n";
import { errText, invoke, openUrl } from "@/lib/bridge";
import { isRoom, pickLinks, siteLabel } from "@/lib/detect";
import { bare, whenLabel } from "@/lib/format";
import { notify } from "@/lib/notify";
import { onEvent } from "@/lib/store";
import { go } from "@/lib/route";
import { Collapse, Icon, SiteIcon, Thumb } from "@/parts";
import { copyWithToast } from "@/shell/actions";
import { Topbar } from "@/shell/Topbar";
import { fmtLabel, MAIN_FMTS, type FmtChoice } from "./downloads/model";
import { setSubsNew } from "./subs/store";
import "./subs/subs.css";

export type Sub = {
  id: number;
  title: string;
  url: string;
  plat: string;
  kind: "channel" | "playlist" | "podcast" | "live";
  thumb?: string;
  mode: "notify" | "auto";
  fmt: FmtChoice | string;
  lastCheck: number;
  error?: string;
  /** 还没处理的新条目数 */
  fresh: number;
  /** 直播间：现在正在播 */
  live?: boolean;
};
export type SubItem = {
  id: number;
  sub: number;
  title: string;
  url: string;
  thumb?: string;
  dur?: string;
  at: number;
  /** over：直播间下播了，那一场没录 */
  state: "new" | "queued" | "done" | "failed" | "skipped" | "over";
  jobId?: number;
  assetId?: number;
  /** 直播间：是现在正在播的这一场（能录、能接着录） */
  onAir?: boolean;
};
type View = { subs: Sub[]; items: SubItem[]; every: number; checked?: { n: number; fresh: number; failed: number; error?: string } };

/** 订阅从哪个网站来（播客没有站点代号，写「播客」） */
const subSite = (s: Sub) => (s.kind === "podcast" ? t("播客") : tAny(siteLabel(s.plat, s.url)));
const modeText = (s: Sub) => (s.kind === "live" && s.mode === "auto" ? t("自动录 · {fmt}", { fmt: fmtLabel(s.fmt as FmtChoice) }) : s.mode === "auto" ? t("自动下载 · {fmt}", { fmt: fmtLabel(s.fmt as FmtChoice) }) : t("只提醒"));

/** 按天分组：今天、昨天、更早 */
function dayOf(ms: number) {
  const d0 = new Date();
  d0.setHours(0, 0, 0, 0);
  return ms >= d0.getTime() ? t("今天") : ms >= d0.getTime() - 864e5 ? t("昨天") : t("更早");
}

export function Subscriptions() {
  const [v, setV] = useState<View | null>(null);
  const [tab, setTab] = useState<"new" | "all">("new");
  const [only, setOnly] = useState<number | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [adding, setAdding] = useState(false);
  const [checking, setChecking] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);

  const apply = (x: View) => {
    setV(x);
    setSubsNew(x.subs.reduce((n, s) => n + s.fresh, 0));
  };
  /** 调命令、换上新的整份；成功了返回它，没成返回 null（已经弹过提示） */
  const call = (cmd: string, args?: Record<string, unknown>, fail = t("没办成")) =>
    invoke<View>(cmd, args)
      .then((x) => (apply(x), x))
      .catch((e) => (notify(fail, errText(e)), null));
  useEffect(() => {
    void call("subs_list");
    // 后台查出新的、订阅来的任务下完了 / 没下成 / 被取消了：重新拿一次
    return onEvent("subs", () => void call("subs_list"));
  }, []);
  /** 「现在查一遍」：查全部可能要几分钟，按钮一直转着；查完说一句（有新的另有提示条） */
  const checkAll = () => {
    if (checking) return;
    setChecking(true);
    void call("sub_check")
      .then((x) => {
        const c = x?.checked;
        if (!c) return;
        if (c.failed) notify(t("{n}个订阅没查成", { n: c.failed }), c.error);
        else if (!c.fresh) notify(t("没有新的"));
      })
      .finally(() => setChecking(false));
  };

  if (!v) return <main className="cp-main cp-subs" />;
  const subs = v.subs;
  const byId = new Map(subs.map((s) => [s.id, s]));
  const fresh = subs.reduce((n, s) => n + s.fresh, 0);
  const shown = v.items.filter((i) => (tab === "new" ? i.state === "new" : true) && (only == null || i.sub === only) && byId.has(i.sub));
  const groups: [string, SubItem[]][] = [];
  for (const it of shown) {
    const d = dayOf(it.at);
    const g = groups[groups.length - 1];
    if (g && g[0] === d) g[1].push(it);
    else groups.push([d, [it]]);
  }
  // 直播间每分钟都查，不算在「多久以前查过」里（只有直播间时才看它们的）
  const lists = subs.filter((s) => s.kind !== "live");
  const last = Math.max(0, ...(lists.length ? lists : subs).map((s) => s.lastCheck));
  // 正在播的这一场最新的那一条：停了以后「接着录」只给它
  const newest = new Map<number, number>();
  for (const i of v.items) if (i.onAir && i.id > (newest.get(i.sub) ?? 0)) newest.set(i.sub, i.id);

  const topbar = (
    <Topbar
      title={t("订阅")}
      sub={subs.length ? t("{n}个 · {when}查过", { n: subs.length, when: whenLabel(last, "") }) : undefined}
      mid={
        subs.length ? (
          <SegmentedControl
            aria-label={t("看哪些")}
            size="sm"
            value={tab}
            onChange={(x) => setTab(x as "new" | "all")}
            options={[
              { value: "new", label: fresh ? t("新的 · {n}", { n: fresh }) : t("新的") },
              { value: "all", label: t("全部") },
            ]}
          />
        ) : undefined
      }
      end={
        <>
          {subs.length > 0 && (
            <Tooltip content={t("现在查一遍")}>
              <button className="cp-round" aria-label={t("现在查一遍")} aria-busy={checking || undefined} disabled={checking} onClick={checkAll}>
                {checking ? <Spinner size={16} /> : <Icon icon={RefreshIcon} size={16} />}
              </button>
            </Tooltip>
          )}
          <Tooltip content={t("订阅频道或直播间…")}>
            <button ref={addRef} className="cp-round" aria-label={t("订阅频道或直播间…")} aria-haspopup="dialog" aria-expanded={adding} onClick={() => setAdding((o) => !o)}>
              <Icon icon={Add01Icon} size={16} />
            </button>
          </Tooltip>
        </>
      }
    />
  );

  return (
    <main className={`cp-main cp-subs${subs.length ? "" : " solo"}`}>
      <div className="cp-listwrap">
        <div className="cp-col sb-col">
          {topbar}
          {!subs.length ? (
            <div className="cp-listempty">
              <EmptyState
                bare
                tall
                icon={RssIcon}
                title={t("订阅频道，有新视频时告诉你")}
                text={t("YouTube、哔哩哔哩的频道和播放列表、播客的 RSS 每 6 小时查一次；抖音、哔哩哔哩的直播间每分钟看一次，开播了可以自动录")}
                action={
                  <Button variant="secondary" size="sm" className="cp-pill" icon={<Icon icon={Add01Icon} size={14} />} onClick={() => setAdding(true)}>
                    {t("订阅频道或直播间…")}
                  </Button>
                }
              />
            </div>
          ) : !shown.length ? (
            <div className="cp-listempty">
              <EmptyState bare icon={RssIcon} title={t("没有新的")} text={t("有新视频时这里会列出来，侧栏「订阅」旁边也会写几个")} />
            </div>
          ) : (
            groups.map(([day, L]) => (
              <section key={day} className="sb-day">
                <h2 className="sb-dayh">{day}</h2>
                <ul className="cp-jobs">
                  {L.map((it) => (
                    <Item key={it.id} it={it} s={byId.get(it.sub)!} last={newest.get(it.sub) === it.id} act={(act) => call("sub_item", { id: it.id, act })} />
                  ))}
                </ul>
              </section>
            ))
          )}
        </div>
      </div>
      {subs.length > 0 && (
        <aside className="cp-detail sb-side" aria-label={t("订阅的频道")}>
          <div className="sb-side-h">
            <b>{t("订阅的频道")}</b>
            {only != null && (
              <button className="cp-link" onClick={() => setOnly(null)}>
                {t("看全部")}
              </button>
            )}
          </div>
          <ul className="sb-subs">
            {subs.map((s) => (
              <SubRow
                key={s.id}
                s={s}
                open={open === s.id}
                only={only === s.id}
                onToggle={() => setOpen((o) => (o === s.id ? null : s.id))}
                onOnly={() => setOnly((o) => (o === s.id ? null : s.id))}
                onUpdate={(p) => call("sub_update", { id: s.id, ...p })}
                onRemove={() => {
                  if (only === s.id) setOnly(null);
                  void call("sub_remove", { id: s.id }).then(() => notify(t("取消订阅了"), s.title));
                }}
              />
            ))}
          </ul>
          {lists.length > 0 && <p className="sb-foot">{t("Captae 开着时每{n}小时查一次；关着时不查，打开后补查", { n: v.every })}</p>}
          {lists.length < subs.length && <p className="sb-foot">{t("直播间每分钟看一次。Captae 关着、电脑睡着时看不到开播，也录不了")}</p>}
        </aside>
      )}
      <AddPopover
        open={adding}
        anchor={addRef}
        onClose={() => setAdding(false)}
        onAdd={(url, mode) =>
          call("sub_add", { url, mode, fmt: "best" }, t("没订阅上")).then((x) => {
            if (x) setAdding(false);
            return !!x;
          })
        }
      />
    </main>
  );
}

/** 左边的一条：封面、标题、哪个订阅 · 什么时候出的、状态和按钮 */
function Item({ it, s, last, act }: { it: SubItem; s: Sub; last: boolean; act: (a: "download" | "skip" | "new" | "again") => void }) {
  const live = s.kind === "live";
  /** 能不能点下载：直播间的要那一场还在播 */
  const can = (it.state === "new" || it.state === "failed") && (!live || !!it.onAir);
  return (
    <li className="cp-job sb-item" data-state={it.state}>
      <Thumb src={it.thumb} dur={it.dur} site={s.plat || it.url} />
      <div className="cp-job-body">
        <div className="cp-job-title" title={it.title}>
          {it.state === "new" && <span className="cp-dot-new sb-dot" role="img" aria-label={t("新的")} />}
          {it.title}
        </div>
        <div className="cp-meta">
          {s.kind === "podcast" ? <Icon icon={RssIcon} size={13} /> : <SiteIcon site={s.plat || it.url} />}
          <span>{s.title}</span>
          <span>·</span>
          <span>{whenLabel(it.at, "")}</span>
        </div>
        <div className="cp-stats">
          {it.state === "new" && (live ? <span className="sb-live">{t("正在直播")}</span> : <span>{t("新出的")}</span>)}
          {it.state === "over" && <span>{t("下播了，没有录")}</span>}
          {it.state === "queued" && (
            <>
              <span className={live ? "sb-live" : undefined}>{live ? t("正在录") : t("已加进下载")}</span>
              <button className="cp-link" onClick={() => go("downloads", it.jobId ? { t: it.jobId } : undefined)}>
                {t("查看")}
              </button>
            </>
          )}
          {it.state === "done" && (
            <>
              <span className="ok">{live ? t("录好了") : t("已下载")}</span>
              {it.assetId != null && (
                <button className="cp-link" onClick={() => go("library", { asset: it.assetId! })}>
                  {t("在素材库查看")}
                </button>
              )}
            </>
          )}
          {it.state === "failed" && (
            <>
              <span className="warn">{live ? t("没录成") : t("没下成")}</span>
              <button className="cp-link" onClick={() => go("downloads", it.jobId ? { tab: "fail", t: it.jobId } : { tab: "fail" })}>
                {t("查看")}
              </button>
            </>
          )}
          {it.state === "skipped" && (
            <>
              <span>{t("不要了§订阅里不想下的那一条")}</span>
              {(!live || it.onAir) && (
                <button className="cp-link" onClick={() => act("new")}>
                  {t("改回新的")}
                </button>
              )}
            </>
          )}
        </div>
      </div>
      <div className="sb-act">
        {can && (
          <Button variant="secondary" size="sm" className="cp-pill" icon={<Icon icon={live ? RecordIcon : Download04Icon} size={14} />} onClick={() => act("download")}>
            {it.state === "failed" ? t("重试") : live ? t("从现在开始录") : t("下载")}
          </Button>
        )}
        {live && it.state === "done" && it.onAir && last && (
          <Button variant="secondary" size="sm" className="cp-pill" icon={<Icon icon={RecordIcon} size={14} />} onClick={() => act("again")}>
            {t("接着录")}
          </Button>
        )}
        <DropdownMenu
          align="end"
          aria-label={t("这一条的更多操作")}
          items={[
            ...(it.state === "new" ? [{ label: t("不要了§订阅里不想下的那一条"), description: t("从「新的」里拿掉"), icon: Cancel01Icon, onSelect: () => act("skip") }] : []),
            { label: t("在浏览器里打开"), icon: Globe02Icon, divider: it.state === "new", onSelect: () => openUrl(it.url).catch(() => undefined) },
            { label: t("复制链接"), icon: Copy01Icon, onSelect: () => copyWithToast(it.url, t("链接已复制")) },
          ]}
          trigger={({ triggerProps }) => (
            <button className="cp-round sm" aria-label={t("更多")} {...triggerProps}>
              <Icon icon={MoreHorizontalIcon} size={16} />
            </button>
          )}
        />
      </div>
    </li>
  );
}

/** 右边的一个订阅：点开是它的设置 */
function SubRow({ s, open, only, onToggle, onOnly, onUpdate, onRemove }: { s: Sub; open: boolean; only: boolean; onToggle: () => void; onOnly: () => void; onUpdate: (p: Partial<Pick<Sub, "mode" | "fmt">>) => void; onRemove: () => void }) {
  return (
    <li className="sb-sub" data-open={open || undefined} data-only={only || undefined}>
      <button className="sb-sub-h" aria-expanded={open} onClick={onToggle}>
        <Thumb src={s.thumb} site={s.plat || s.url} className="sb-av" />
        <span className="sb-sub-t">
          <b>{s.title}</b>
          <small>
            {s.error ? (
              <span className="warn">
                <Icon icon={AlertCircleIcon} size={12} />
                {t("查不了")}
              </span>
            ) : (
              <>
                {s.live ? <span className="sb-live">{t("正在直播")}</span> : subSite(s)} · {modeText(s)}
              </>
            )}
          </small>
        </span>
        {s.fresh > 0 && <span className="sb-n">{s.fresh}</span>}
      </button>
      <Collapse open={open}>
        <div className="sb-sub-set">
          {s.error && <p className="sb-err">{s.error}</p>}
          <SegmentedControl
            aria-label={s.kind === "live" ? t("开播时") : t("有新的时")}
            size="sm"
            fullWidth
            value={s.mode}
            onChange={(m) => onUpdate({ mode: m as Sub["mode"] })}
            options={[
              { value: "notify", label: t("只提醒") },
              { value: "auto", label: s.kind === "live" ? t("自动录") : t("自动下载") },
            ]}
          />
          <Select
            size="sm"
            label={t("保存成")}
            value={String(s.fmt)}
            onChange={(f) => onUpdate({ fmt: f })}
            options={MAIN_FMTS.map((k) => ({ value: k, label: fmtLabel(k) }))}
          />
          <div className="sb-sub-btns">
            <Button variant="ghost" size="sm" onClick={onOnly}>
              {only ? t("看全部") : t("只看它的")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => openUrl(s.url).catch(() => undefined)}>
              {t("打开网页")}
            </Button>
            <Button variant="ghost" size="sm" className="danger" onClick={onRemove}>
              {t("取消订阅")}
            </Button>
          </div>
          <small className="sb-url mono">{bare(s.url)}</small>
        </div>
      </Collapse>
    </li>
  );
}

/** 「订阅频道或直播间…」：填链接，选有新的时只提醒还是自动下载。频道、播放列表、播客 RSS、直播间都认；直播间默认自动录；第一次查到的那些算看过，之后出的才算新的 */
function AddPopover({ open, anchor, onClose, onAdd }: { open: boolean; anchor: React.RefObject<HTMLElement | null>; onClose: () => void; onAdd: (url: string, mode: "notify" | "auto") => Promise<boolean> }) {
  const [url, setUrl] = useState("");
  // 没点过的话：直播间自动录，别的只提醒
  const [picked, setMode] = useState<"notify" | "auto" | null>(null);
  const link = pickLinks(url)[0] ?? url.trim();
  const live = isRoom(link);
  const mode = picked ?? (live ? "auto" : "notify");
  // 读频道要好几秒：这期间按钮转着、不能再点（双击不会订两次）；订上了清空，没订上留着改
  const [busy, setBusy] = useState(false);
  return (
    <Popover open={open} onClose={onClose} anchor={anchor} side="bottom" align="end" offset={8} width={340} title={t("订阅频道或直播间")} description={live ? t("每分钟看一次有没有开播。正在播的话，从现在开始录") : t("现在已经有的算看过，以后出的才提醒你")} className="cp sb-add">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!url.trim() || busy) return;
          setBusy(true);
          void onAdd(link, mode)
            .then((ok) => ok && (setUrl(""), setMode(null)))
            .finally(() => setBusy(false));
        }}
      >
        <TextField size="sm" label={t("链接")} placeholder={t("频道、播放列表、直播间或播客 RSS 的链接")} value={url} onChange={(e) => setUrl(e.target.value)} spellCheck={false} autoComplete="off" />
        <SegmentedControl
          aria-label={live ? t("开播时") : t("有新的时")}
          size="sm"
          fullWidth
          value={mode}
          onChange={(m) => setMode(m as "notify" | "auto")}
          options={[
            { value: "notify", label: t("只提醒") },
            { value: "auto", label: live ? t("自动录") : t("自动下载") },
          ]}
        />
        <div className="cp-secpop-foot">
          <Button type="submit" size="sm" className="cp-pill" disabled={!url.trim()} loading={busy}>
            {t("订阅§订阅页「订阅一个频道…」弹层里的提交按钮，动词")}
          </Button>
        </div>
      </form>
    </Popover>
  );
}
