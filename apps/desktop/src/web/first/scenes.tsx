// 登录前那几页的头图：和桌面端上手引导同一个做法（dialogs/onboarding/scenes.tsx）：开放电影剧照 + 浮在上面的 Captae 真实界面片段。
// 剧照用的是已经随安装包发布的那几张（src/assets/img/onboarding/，出处见 src/assets/img/CREDITS.md）和安装包窗口背景用的两张
//（src/dmg-background/img/，同一批开放电影，CC BY），没有加新图。
// 片段只是画面（aria-hidden），文字是示例；日志那一段是服务器打出来的原样，不翻译。
// 片段不提前写结果：还没创建通行密钥时不打勾，还没测试代理时不写「代理能用」；状态变了片段跟着变（PasskeyScene、ProxyScene，页面经 Shell 的 scene 传进来）。
import { AlertCircleIcon, CheckmarkCircle02Icon, Globe02Icon, Key01Icon, SquareLock02Icon } from "@hugeicons/core-free-icons";
import sintel from "@/assets/img/onboarding/sintel-1.jpg";
import tos from "@/assets/img/onboarding/tos-01.jpg";
import { ART, type Art } from "@/dialogs/onboarding/scenes";
import sintelFly from "@/dmg-background/img/sintel-3.jpg";
import tosRobot from "@/dmg-background/img/tos-05.jpg";
import { t } from "@/i18n";
import { Icon } from "@/parts";
import { serverHost } from "../env";
import { maskProxy, PROXY_RE, type ProxyResult } from "./api";

export type { Art };

/** 认领：容器日志里打出认领码的那一行 */
const claim: Art = {
  image: tos,
  at: "center 36%",
  Scene: () => (
    <div className="cp-frag wb-f-log mono" data-nosnippet>
      <div>captae-server 1.0.0 · listening on :8787</div>
      <div className="hl">CAPTAE_CLAIM_CODE=7K2M-9XDQ-4HTP-W3RA</div>
    </div>
  ),
};

/** 通行密钥那一行。done：已经创建好了（恢复码那一页）才打勾；还没创建时只有这一行本身 */
export function PasskeyScene({ done }: { done?: boolean }) {
  return (
    <div className="cp-frag wb-f-key">
      <span className="tile">
        <Icon icon={Key01Icon} size={16} />
      </span>
      <div>
        <b>{t("这台设备上的通行密钥")}</b>
        <span>{done ? t("已经创建") : t("用指纹、面容或屏幕锁确认")}</span>
      </div>
      {done && <Icon icon={CheckmarkCircle02Icon} size={16} className="ok" />}
    </div>
  );
}

/** 通行密钥、恢复码：设置里「通行密钥」那一行 */
const passkey: Art = { image: tosRobot, at: "center 30%", Scene: () => <PasskeyScene /> };

/** 代理地址和测试结果那一行，跟着这一页现在的状态：没测是中性的一句，测完才写结果。
 *  地址没填（或者填得不对）时写示例地址，颜色淡一档；填了就写填的那个（密码遮住） */
export function ProxyScene({ r, url }: { r: ProxyResult; url: string }) {
  const v = url.trim();
  const typed = PROXY_RE.test(v);
  const line =
    r.st === "ok"
      ? { icon: CheckmarkCircle02Icon, tone: "ok", title: typed ? t("代理能用") : t("不用代理也读得到"), sub: t("出口在{place}", { place: r.place }) }
      : r.st === "connect"
        ? { icon: AlertCircleIcon, tone: "err", title: t("连不上这个代理"), sub: t("检查地址和端口") }
        : r.st === "verify"
          ? { icon: AlertCircleIcon, tone: "warn", title: t("YouTube 还是要验证"), sub: t("出口在{place}", { place: r.place }) }
          : r.st === "run"
            ? { icon: Globe02Icon, tone: "idle", title: t("正在测试…"), sub: t("读一条 YouTube 公开视频") }
            : { icon: Globe02Icon, tone: "idle", title: t("还没有测试"), sub: t("测了才知道出口在哪") };
  return (
    <>
      <div className="cp-frag wb-f-addr mono" data-example={!typed || undefined}>
        {typed ? maskProxy(v) : "socks5://proxy.example.net:1080"}
      </div>
      <div className="cp-frag wb-f-net">
        <Icon icon={line.icon} size={16} className={line.tone} />
        <div>
          <b>{line.title}</b>
          <span>{line.sub}</span>
        </div>
      </div>
    </>
  );
}

/** 代理：地址和测试结果那一行。剧照用 Sintel 里小龙飞过天空的那一张（浅色的天；原来那张 Elephants Dream 大半是黑的） */
const proxy: Art = { image: sintelFly, at: "center 34%", Scene: () => <ProxyScene r={{ st: "idle" }} url="" /> };

/** 登录、访问密码：登录窗口工具条上「锁 + 主机名」那一块 */
const login: Art = {
  image: sintelFly,
  at: "center 40%",
  Scene: () => (
    <div className="cp-frag wb-f-host">
      <Icon icon={SquareLock02Icon} size={14} />
      <span className="mono">{serverHost()}</span>
    </div>
  ),
};

/** 这个地址用不了通行密钥：地址栏里没加密的那个地址 */
const insecure: Art = {
  image: sintel,
  at: "center 26%",
  Scene: () => (
    <div className="cp-frag wb-f-host" data-tone="warn">
      <Icon icon={AlertCircleIcon} size={14} />
      <span className="mono">{`http://${serverHost()}`}</span>
    </div>
  ),
};

/** 好了：和上手引导第一页同一张（粘贴链接的输入框 + 正在下载的一行）；插件来连接：和第二页同一张（网页上的按钮组和清晰度菜单） */
export const WEB_ART = { claim, passkey, proxy, done: ART.save, login, insecure, extension: ART.browser };
