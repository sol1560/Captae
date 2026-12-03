// 网页版的「浏览器插件」页（1.0 设计稿 D2）。桌面端的这一页讲的是这台电脑上的连接程序（登记、修复、各家浏览器），
// 服务器上没有这回事（验证 S3 5.3）：换成「把插件连到这台服务器」——这台服务器的地址、三步怎么连、已经连上来的浏览器（能撤销）。
// 「浏览器里发现的」和「插件能做什么」照旧用桌面端的那两块（插件连上服务器以后发现的也会报上来）。
// 版式和桌面端这一页一样：同一套顶栏、白卡分节、右列（pages/agent/agent.css、pages/extension/extension.css）。
import { BrowserIcon, Unlink03Icon } from "@hugeicons/core-free-icons";
import { useEffect, useState } from "react";
import "@/pages/agent/agent.css";
import "@/pages/extension/extension.css";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { dayLabel, whenLabel } from "@/lib/format";
import { notify } from "@/lib/notify";
import { Features, Found } from "@/pages/extension/Found";
import { Icon } from "@/parts";
import { Topbar } from "@/shell/Topbar";
import { serverOrigin } from "./env";
import { CopyButton } from "./first/Setup";
import type { ExtDevice } from "./types";
import "./web.css";

export function WebExtension() {
  const [list, setList] = useState<ExtDevice[] | null>(null);
  useEffect(() => {
    invoke<ExtDevice[]>("ext_devices")
      .then(setList)
      .catch(() => setList([]));
  }, []);
  const on = (list ?? []).filter((d) => d.online).length;
  const revoke = (d: ExtDevice) =>
    invoke<ExtDevice[]>("ext_revoke", { id: d.id })
      .then((x) => {
        setList(x);
        notify(t("已撤销 {os} 上的 {browser}", { os: d.os, browser: d.browser }), t("那个浏览器里的插件要重新连接才能用"));
      })
      .catch((e) => notify(t("没有撤销"), errText(e)));
  const origin = serverOrigin();
  return (
    <main className="cp-main solo">
      <div className="cp-col cp-page">
        <Topbar
          title={t("浏览器插件")}
          sub={
            <span className="cp-page-status">
              <span className="cp-live" data-off={!on || undefined} />
              {list == null ? "" : on ? t("{n}个浏览器连着", { n: on }) : list.length ? t("现在没有浏览器连着") : t("还没有浏览器连上来")}
            </span>
          }
        />
        <div className="cp-page-in">
          <div className="cp-page-grid">
            <div className="cp-page-main">
              <section className="cp-sec">
                <div className="cp-sec-h">
                  <h2>{t("把插件连到这台服务器")}</h2>
                  <p>{t("连上以后，网页上的视频点一下就发到这里下载")}</p>
                </div>
                <div className="cp-pane cp-install">
                  <ol className="cp-how">
                    <li>
                      <span className="n num">1</span>
                      <div>
                        <b>{t("在浏览器里装上 Captae 插件")}</b>
                        <p>{t("电脑上装了 Captae 的话已经有了；没装的话从 Captae 的发布页下载插件")}</p>
                      </div>
                    </li>
                    <li>
                      <span className="n num">2</span>
                      <div>
                        <b>{t("点工具栏里的 Captae，选「连接我的 Captae 服务器」")}</b>
                        <p>{t("填这台服务器的地址")}</p>
                        <div className="cp-path">
                          <span className="mono" title={origin}>
                            {origin}
                          </span>
                          <CopyButton text={origin} />
                        </div>
                      </div>
                    </li>
                    <li>
                      <span className="n num">3</span>
                      <div>
                        <b>{t("在弹出的页面里用通行密钥登录，点「允许」")}</b>
                        <p>{t("每个浏览器只要做一次，之后在下面能看到它，也能撤销")}</p>
                      </div>
                    </li>
                  </ol>
                </div>
              </section>
              <Found />
            </div>
            <div className="cp-page-side">
              <section className="cp-sec">
                <div className="cp-sec-h">
                  <h2>{t("连上来的浏览器")}</h2>
                </div>
                <div className="cp-pane cp-group">
                  {list && !list.length && <div className="wb-none">{t("还没有。照左边的三步连一次")}</div>}
                  {(list ?? []).map((d) => (
                    <div className="cp-set-row cp-site cp-phone" key={d.id}>
                      <div className="who">
                        <span className="ico" aria-hidden>
                          <Icon icon={BrowserIcon} size={16} />
                        </span>
                        <div>
                          <b>
                            {t("{os} 上的 {browser}", { os: d.os, browser: d.browser })}
                            {d.online && <span className="st on">{t("连着")}</span>}
                          </b>
                          <small>
                            {[d.online ? "" : d.lastSeen ? t("上次连接：{when}", { when: whenLabel(d.lastSeen) }) : "", t("{day}连上的", { day: dayLabel(d.addedAt) })].filter(Boolean).join(" · ")}
                          </small>
                        </div>
                      </div>
                      <Button variant="ghost" size="sm" icon={<Icon icon={Unlink03Icon} size={14} />} onClick={() => revoke(d)}>
                        {t("撤销§撤销一个连上来的浏览器")}
                      </Button>
                    </div>
                  ))}
                </div>
              </section>
              <Features />
            </div>
          </div>
        </div>
      </div>
    </main>
  );
}
