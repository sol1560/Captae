// 工具栏面板里的「我的 Captae 服务器」（1.0 设计稿 D2；后台那一半在 extension/lib/server.js 和 background.js）。
// 插件原来只认这台电脑上的 Captae；1.0 加上连自己部署的服务器：填地址 → 面板上显示配对码 → 打开服务器的页面登录、核对配对码、点「允许」→ 回来。
// 连上以后下载可以交给「这台电脑」或「我的服务器」；电脑上没装 Captae 时只有服务器。还能把某个网站的登录状态交给服务器。
// 设计稿编号：X1-none（一行入口）、X1-add（填地址）、X1-connected（服务器的名字和状态、去向）、X1-offline（连不上）、X3-cookies（交登录状态前的确认）。
// 设计稿以后加的两块：配对码（ServerPending：浏览器一打开新标签页面板就关了，所以先把配对码显示出来、再让用户点「打开服务器的页面」；
// 再点开面板还是这一块）和「服务器上撤销了这个浏览器」（ServerCard 的 revoked）。
//
// 定下来的做法（网页上的清晰度菜单不放去向的选择）：去向在面板里选一次、记住，网页上的按钮和菜单照它走；
// 菜单最下面有一行小字写着这次会下到哪（extension/lib/ui.css 的 .cx-dest，设计稿 X2-menu）。
// 面板不做打开动画（配方 l4）；这里几块之间也是直接换，不做过渡。
import { ArrowLeft01Icon, ArrowRight01Icon, MoreHorizontalIcon, RefreshIcon, Unlink03Icon } from "@hugeicons/core-free-icons";
import { useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { DropdownMenu } from "@/components/ui/dropdown-menu";
import { IconButton } from "@/components/ui/icon-button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { TextField } from "@/components/ui/text-field";
import { t } from "@/i18n";
import { dayLabel } from "@/lib/format";
import { Icon } from "@/parts";
import type { Dest, ServerLink } from "./model";

/** 面板现在画的是哪一块（正在连服务器时画哪一块由后台的状态定，不在这里） */
export type View = "main" | "add" | "cookies";

/** 地址像不像样：要 http(s):// 开头；没写协议的按 https 补上（和 extension/lib/server.js 的 normalizeServer 一样） */
export function normalizeServer(v: string): string | null {
  const s = v.trim();
  if (!s) return null;
  try {
    const u = new URL(/^https?:\/\//i.test(s) ? s : `https://${s}`);
    if (!/^https?:$/.test(u.protocol) || u.username || u.password) return null;
    return u.hostname.includes(".") || u.hostname === "localhost" || u.hostname.startsWith("[") ? u.origin : null;
  } catch {
    return null;
  }
}

/** 小标题那一行：返回 + 名字（填地址、交登录状态这两块用） */
function Sub({ title, onBack, children }: { title: string; onBack: () => void; children: ReactNode }) {
  return (
    <section className="xp-sub" aria-label={title}>
      <div className="xp-sub-h">
        <IconButton icon={ArrowLeft01Icon} label={t("返回§插件面板里回到上一块")} size="sm" onClick={onBack} />
        <b>{title}</b>
      </div>
      {children}
    </section>
  );
}

/* ---------------- X1-none：还没连服务器时的一行入口 ---------------- */

export function ServerEntry({ onAdd }: { onAdd: () => void }) {
  return (
    <button type="button" className="xp-entry" onClick={onAdd}>
      <span>
        <b>{t("连接我的 Captae 服务器")}</b>
        <small>{t("自己部署了 Captae 的话，网页上的视频可以直接发到那里下")}</small>
      </span>
      <Icon icon={ArrowRight01Icon} size={14} />
    </button>
  );
}

/* ---------------- X1-add：填服务器地址 ---------------- */

export function ServerAdd({ initial = "", error, busy, onBack, onConnect }: { initial?: string; error?: string; busy?: boolean; onBack: () => void; onConnect: (origin: string) => void }) {
  const [v, setV] = useState(initial);
  const origin = normalizeServer(v);
  return (
    <Sub title={t("我的 Captae 服务器")} onBack={onBack}>
      <div className="xp-form">
        <TextField
          label={t("服务器地址")}
          placeholder="https://captae.example.com"
          value={v}
          inputClassName="mono"
          spellCheck={false}
          autoComplete="off"
          autoFocus
          error={error ?? (v.trim() && !origin ? t("这不像一个网址§插件面板里填服务器地址") : undefined)}
          onChange={(e) => setV(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && origin && onConnect(origin)}
        />
        <p className="xp-p">{t("点「连接」以后这里会显示一个配对码，再打开服务器的页面：登录一次，核对配对码，点「允许」。")}</p>
        {origin?.startsWith("http:") && <p className="xp-p">{t("这个地址没有加密（http）：只在自己家的网络里这样连。")}</p>}
        <Button className="cp-pill" disabled={!origin} loading={busy} onClick={() => origin && onConnect(origin)}>
          {busy ? t("正在找这台服务器…") : t("连接§连接我的 Captae 服务器的按钮")}
        </Button>
      </div>
    </Sub>
  );
}

/* ---------------- 配对码：正在连，等主人在服务器的页面上点「允许」 ---------------- */

/** 配对码先显示在这里，用户再点「打开服务器的页面」（浏览器一打开新标签页，面板就关了；再点开面板还是这一块）。
 *  服务器的页面上显示同一个码，一样才点「允许」：别人发来的 /connect 链接，这里没有码，或者是另一个 */
export function ServerPending({ srv, busy, onOpen, onCancel }: { srv: Extract<ServerLink, { st: "pending" }>; busy?: boolean; onOpen: () => void; onCancel: () => void }) {
  return (
    <Sub title={t("我的 Captae 服务器")} onBack={onCancel}>
      <div className="xp-form">
        <h2 className="xp-ask">{srv.opened ? t("在服务器的页面上点「允许」") : t("记下这个配对码，再打开服务器的页面")}</h2>
        <div className="xp-pair" role="group" aria-label={t("配对码")}>
          <span>{t("配对码")}</span>
          <code className="mono num">{srv.code}</code>
        </div>
        <p className="xp-p">{t("服务器（{host}）的页面上会显示同一个配对码。两边一样才点「允许」。", { host: srv.host })}</p>
        <div className="xp-acts">
          <Button variant="secondary" className="cp-pill" onClick={onCancel}>
            {t("取消")}
          </Button>
          <Button className="cp-pill" loading={busy} onClick={onOpen}>
            {srv.opened ? t("再打开一次") : t("打开服务器的页面")}
          </Button>
        </div>
        {srv.opened && <p className="xp-p">{t("点了「允许」以后这里会自己连上，最多等 10 分钟。")}</p>}
      </div>
    </Sub>
  );
}

/* ---------------- X1-connected / X1-offline：服务器的名字和状态、下载去向 ---------------- */

export function ServerCard({
  srv,
  dest,
  local,
  onDest,
  onRetry,
  onOpen,
  onReconnect,
  onForget,
}: {
  srv: Extract<ServerLink, { st: "ok" | "offline" | "revoked" }>;
  dest: Dest;
  /** 这台电脑上的 Captae 用不用得了（没装时去向只有服务器） */
  local: boolean;
  onDest: (d: Dest) => void;
  onRetry: () => void;
  onOpen: () => void;
  /** 服务器上撤销了这个浏览器：再连一次（同一个地址） */
  onReconnect: () => void;
  /** 不再用这台服务器：令牌从这个浏览器里删掉 */
  onForget: () => void;
}) {
  const ok = srv.st === "ok";
  const revoked = srv.st === "revoked";
  return (
    <section className="xp-srv" aria-label={t("我的 Captae 服务器")}>
      <div className="xp-srv-h">
        <span className="cp-live" data-off={!ok || undefined} data-tone={ok ? undefined : "warn"} />
        <span className="who">
          <b className="mono" title={srv.url}>
            {srv.host}
          </b>
          <small>
            {ok
              ? [t("我的服务器"), srv.free ? t("还剩{size}", { size: srv.free }) : ""].filter(Boolean).join(" · ")
              : revoked
                ? t("服务器上撤销了这个浏览器的连接。要接着用，重新连接一次")
                : t("连不上。服务器可能关着，或者这台电脑断网了")}
          </small>
        </span>
        {/* 右边那一组包在一起：这一行放不下主机名时整组折到下一行（popup.css 的 .xp-srv-h） */}
        <span className="acts">
          {ok ? (
            <button type="button" className="xp-link" onClick={onOpen}>
              {t("打开")}
              <Icon icon={ArrowRight01Icon} size={13} />
            </button>
          ) : revoked ? (
            <Button size="sm" variant="secondary" onClick={onReconnect}>
              {t("重新连接")}
            </Button>
          ) : (
            <Button size="sm" variant="secondary" icon={<Icon icon={RefreshIcon} size={14} />} onClick={onRetry}>
              {t("再试一次")}
            </Button>
          )}
          {/* 不再用这台服务器：收在「更多」里，不占一个常驻的按钮 */}
          <DropdownMenu
            align="end"
            aria-label={t("这台服务器的更多操作")}
            items={[{ label: t("断开这台服务器"), description: t("这个浏览器不再把下载交给它"), icon: Unlink03Icon, danger: true, onSelect: onForget }]}
            trigger={({ triggerProps }) => <IconButton icon={MoreHorizontalIcon} label={t("更多")} size="sm" {...triggerProps} />}
          />
        </span>
      </div>
      {local ? (
        <div className="xp-dest">
          <span id="xp-dest-l">{t("下载到")}</span>
          <SegmentedControl<Dest>
            aria-labelledby="xp-dest-l"
            size="sm"
            value={ok ? dest : "local"}
            onChange={onDest}
            options={[
              { value: "local", label: t("这台电脑") },
              { value: "server", label: t("我的服务器"), disabled: !ok },
            ]}
          />
        </div>
      ) : ok ? (
        <p className="xp-dest-only">{t("这台电脑上没有 Captae，下载都交给服务器")}</p>
      ) : (
        // 只有服务器、它又连不上（或者被撤销了）：写清楚是哪台，现在哪边都下不了
        <p className="xp-dest-only">{revoked ? t("这台电脑上没有 Captae，重新连上 {host} 以前下载不了", { host: srv.host }) : t("这台电脑上没有 Captae，{host} 连上以前下载不了", { host: srv.host })}</p>
      )}
    </section>
  );
}

/* ---------------- X3-cookies：把这个网站的登录状态交给服务器 ---------------- */

/** 开关那一组里的一行：交没交过、点了去确认 */
export function CookiesRow({ given, onAsk }: { site: string; given?: number | null; onAsk: () => void }) {
  return (
    <div className="cp-set-row xp-ck">
      <div>
        <b>{t("把这个网站的登录状态交给服务器")}</b>
        <small>{given ? t("{day}交过，再交一次会换成新的", { day: dayLabel(given) }) : t("服务器下载要登录才能看的视频时用")}</small>
      </div>
      <Button size="sm" variant="secondary" onClick={onAsk}>
        {given ? t("再交一次") : t("交上去…")}
      </Button>
    </div>
  );
}

/** 交之前问一句：交的是什么、只给谁、之后怎么删 */
export function CookiesAsk({ site, count, host, busy, onBack, onSend }: { site: string; count: number; host: string; busy?: boolean; onBack: () => void; onSend: () => void }) {
  return (
    <Sub title={t("交登录状态")} onBack={onBack}>
      <div className="xp-form">
        <h2 className="xp-ask">{t("把 {site} 的登录状态交给你的服务器？", { site })}</h2>
        <ul className="xp-points">
          <li>
            <b>{t("交的是什么")}</b>
            {t("这个网站存在浏览器里的登录信息（cookies），一共{n}条。别的网站的不交", { n: count })}
          </li>
          <li>
            <b>{t("交给谁")}</b>
            {t("只发给 {host}，不经过别的地方", { host })}
          </li>
          <li>
            <b>{t("拿去做什么")}</b>
            {t("服务器下载这个网站要登录才能看的视频时带上。在服务器的「设置 › 已登录的网站」里随时能删")}
          </li>
        </ul>
        <div className="xp-acts">
          <Button variant="secondary" className="cp-pill" onClick={onBack}>
            {t("取消")}
          </Button>
          <Button className="cp-pill" loading={busy} onClick={onSend}>
            {t("交给服务器")}
          </Button>
        </div>
      </div>
    </Sub>
  );
}
