// 登录前那几页的头图：和桌面端上手引导同一个做法（dialogs/onboarding/scenes.tsx）：开放电影剧照 + 浮在上面的 Captae 真实界面片段。
// 剧照用的是已经随安装包发布的那几张（src/assets/img/onboarding/，出处见 src/assets/img/CREDITS.md）和安装包窗口背景用的两张
//（src/dmg-background/img/，同一批开放电影，CC BY），没有加新图。
// 片段只是画面（aria-hidden），文字是示例；日志那一段是服务器打出来的原样，不翻译。
import { AlertCircleIcon, CheckmarkCircle02Icon, Key01Icon, SquareLock02Icon } from "@hugeicons/core-free-icons";
import edEmo from "@/assets/img/onboarding/ed-emo-proog.jpg";
import sintel from "@/assets/img/onboarding/sintel-1.jpg";
import tos from "@/assets/img/onboarding/tos-01.jpg";
import { ART, type Art } from "@/dialogs/onboarding/scenes";
import sintelFly from "@/dmg-background/img/sintel-3.jpg";
import tosRobot from "@/dmg-background/img/tos-05.jpg";
import { t } from "@/i18n";
import { Icon } from "@/parts";
import { serverHost } from "../env";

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

/** 通行密钥、恢复码：设置里「通行密钥」那一行 */
const passkey: Art = {
  image: tosRobot,
  at: "center 30%",
  Scene: () => (
    <div className="cp-frag wb-f-key">
      <span className="tile">
        <Icon icon={Key01Icon} size={16} />
      </span>
      <div>
        <b>{t("这台设备上的通行密钥")}</b>
        <span>{t("用指纹、面容或屏幕锁确认")}</span>
      </div>
      <Icon icon={CheckmarkCircle02Icon} size={16} className="ok" />
    </div>
  ),
};

/** 代理：测试结果那一行 */
const proxy: Art = {
  image: edEmo,
  at: "center 32%",
  Scene: () => (
    <>
      <div className="cp-frag wb-f-addr mono">socks5://proxy.example.net:1080</div>
      <div className="cp-frag wb-f-net">
        <Icon icon={CheckmarkCircle02Icon} size={16} className="ok" />
        <div>
          <b>{t("代理能用")}</b>
          <span>{t("出口在{place} · 读到了 YouTube", { place: t("日本") })}</span>
        </div>
      </div>
    </>
  ),
};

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
