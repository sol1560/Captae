// 之后每次打开的登录页，和通行密钥用不了的地址下的几页。
// 设计稿编号：W5-login、W5-login-failed、W5-recovery、W5-recovery-wrong；W6-insecure、W6-loopback、W6-password-setup、W6-password-login；X1-approve。
//
// 通行密钥用不了的地址（验证 S3 第 4 节）：用局域网 IP 打开时浏览器里通行密钥的接口干脆不存在，也没有一句能引用的报错，
// 所以页面自己先看是不是安全环境（env.ts 的 passkeyEnv）再决定画哪一页；127.0.0.1 是另一种，换成 localhost 就行。
import { Album02Icon, ArrowRight02Icon, BrowserIcon, Download04Icon, FingerPrintIcon, RefreshIcon, SquareLock02Icon } from "@hugeicons/core-free-icons";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { TextField } from "@/components/ui/text-field";
import { t } from "@/i18n";
import { Icon } from "@/parts";
import { serverHost, serverOrigin, WEB_ST } from "../env";
import { approveExtension, connecting, fmtRecovery, loginPage, loginPasskey, loginSecret, RECOVERY_LEN, setupPassword, STILL, type LoginResult } from "./api";
import type { Go } from "./index";
import { WEB_ART } from "./scenes";
import { CopyButton } from "../CopyButton";
import { Note, Points, Shell, StatusRow } from "./Shell";

/** 部署文档里讲 https 的三节（文档 1.0 发版前写，这里先把位置定下来） */
const DOCS = {
  proxy: "https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.md#reverse-proxy",
  tunnel: "https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.md#cloudflare-tunnel",
  tailscale: "https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.md#tailscale",
};

const Doc = ({ href, children }: { href: string; children: string }) => (
  <a className="cp-link" href={href} target="_blank" rel="noreferrer">
    {children}
  </a>
);

/* ---------------- W5 登录 ---------------- */

export function Login({ go }: { go: Go }) {
  const [st, setSt] = useState<"idle" | "wait" | "failed">(WEB_ST === "failed" ? "failed" : WEB_ST === "wait" ? "wait" : "idle");
  // 试太多次被锁了：要等多少秒
  const [wait, setWait] = useState(0);
  const login = async () => {
    if (st === "wait") return;
    setSt("wait");
    const r = await loginPasskey();
    if (r.ok) return go("main");
    setWait(r.why === "locked" ? (r.wait ?? 60) : 0);
    setSt("failed");
  };
  return (
    <Shell
      art={WEB_ART.login}
      title={t("登录 Captae")}
      lead={t("用你设过的通行密钥登录。")}
      onSubmit={login}
      back={
        <button type="button" className="cp-link wb-alt" onClick={() => go("login-recovery")}>
          {t("用恢复码登录")}
        </button>
      }
      next={
        <Button type="submit" className="cp-pill cp-ob-next" loading={st === "wait"}>
          {st === "wait" ? t("等你确认") : t("用通行密钥登录")}
        </Button>
      }
    >
      {st === "failed" ? (
        <StatusRow
          icon={FingerPrintIcon}
          title={t("没有登录成功")}
          tone="warn"
          sub={wait ? t("试的次数太多了，{n}秒后再试", { n: wait }) : t("你点了取消，或者这台设备上没有这台服务器的通行密钥。换一台设过的设备，或者用恢复码登录")}
        />
      ) : (
        <StatusRow
          icon={FingerPrintIcon}
          title={st === "wait" ? t("正在等你确认") : t("这台服务器只有主人能进")}
          sub={st === "wait" ? t("在浏览器弹出的窗口里确认。没看到的话，看看是不是被别的窗口挡住了") : t("点「用通行密钥登录」以后浏览器会弹出窗口，用指纹、面容或屏幕锁确认")}
        />
      )}
    </Shell>
  );
}

/** 输错、试太多次时文本框下面的一句 */
function secretError(r: LoginResult | null, kind: "recovery" | "password"): string | undefined {
  if (!r || r.ok) return undefined;
  if (r.why === "locked") return t("试的次数太多了，{n}秒后再试", { n: r.wait ?? 60 });
  return kind === "recovery" ? t("这个恢复码不对，或者已经用过了") : t("密码不对");
}

export function LoginRecovery({ go }: { go: Go }) {
  const preset: LoginResult | null = WEB_ST === "wrong" ? { ok: false, why: "wrong" } : WEB_ST === "locked" ? { ok: false, why: "locked", wait: 60 } : null;
  const [v, setV] = useState(preset ? "7KQ2M-9XD4J" : "");
  const [r, setR] = useState<LoginResult | null>(preset);
  const [busy, setBusy] = useState(false);
  const full = v.replace(/-/g, "").length === RECOVERY_LEN;
  const submit = async () => {
    if (!full || busy) return;
    setBusy(true);
    const x = await loginSecret("recovery", v);
    setBusy(false);
    if (x.ok) go("main");
    else setR(x);
  };
  return (
    <Shell
      art={WEB_ART.login}
      title={t("用恢复码登录")}
      lead={t("输入你存下来的任意一个恢复码。")}
      onSubmit={submit}
      back={
        // 这个地址下用不了通行密钥、也没有访问密码时，登录页就是这一页自己，没有可返回的
        loginPage() === "login-recovery" ? undefined : (
          <Button type="button" variant="secondary" className="cp-pill" onClick={() => go(loginPage())}>
            {t("返回")}
          </Button>
        )
      }
      next={
        <Button type="submit" className="cp-pill cp-ob-next" disabled={!full || (r != null && !r.ok && r.why === "locked")} loading={busy}>
          {t("登录")}
        </Button>
      }
    >
      <div className="wb-field">
        <TextField
          size="lg"
          label={t("恢复码")}
          placeholder="XXXXX-XXXXX"
          value={v}
          inputClassName="mono wb-code"
          autoFocus={!STILL}
          autoComplete="off"
          autoCapitalize="characters"
          spellCheck={false}
          error={secretError(r, "recovery")}
          onChange={(e) => {
            setV(fmtRecovery(e.target.value));
            setR(null);
          }}
        />
      </div>
      <Note>{t("登录以后这个恢复码就作废了。进去后到「设置 › 通行密钥」里，给这台设备加一把通行密钥。")}</Note>
    </Shell>
  );
}

/* ---------------- W6 这个地址用不了通行密钥 ---------------- */

/** 局域网 IP：说明原因，给三条路 */
export function Insecure() {
  const url = `http://${serverHost()}`;
  const port = serverHost().split(":")[1] ?? "8787";
  const local = `http://localhost:${port}`;
  return (
    <Shell
      art={WEB_ART.insecure}
      step={1}
      low
      title={t("这个地址用不了通行密钥")}
      lead={t("浏览器只在 https 或 localhost 的地址下提供通行密钥。你现在打开的是 {url}，没有加密，所以这里设不了。有三条路：", { url })}
      next={
        <Button type="button" variant="secondary" className="cp-pill" icon={<Icon icon={RefreshIcon} size={14} />} onClick={() => location.reload()}>
          {t("重新检查")}
        </Button>
      }
    >
      <ol className="wb-ways">
        <li>
          <b>{t("配一个 https 的地址")}</b>
          <p>{t("之后用 https 的地址打开，就能照常设通行密钥。三种做法挑一种：")}</p>
          <ul>
            <li>
              <Doc href={DOCS.proxy}>{t("反向代理")}</Doc>
              {t("已经有域名和证书的话，最直接")}
            </li>
            <li>
              <Doc href={DOCS.tunnel}>Cloudflare Tunnel</Doc>
              {t("免费，不用在路由器上开端口")}
            </li>
            <li>
              <Doc href={DOCS.tailscale}>Tailscale</Doc>
              {t("只有你自己的设备连得上")}
            </li>
          </ul>
        </li>
        <li>
          <b>{t("改用访问密码")}</b>
          <p>{t("要部署的人自己打开：给服务器加上下面这个环境变量，重启以后回到这一页设密码。这个地址不加密，密码只适合在自己家的网络里用。")}</p>
          <div className="wb-env">
            <code className="mono">CAPTAE_ALLOW_PASSWORD=1</code>
            <CopyButton text="CAPTAE_ALLOW_PASSWORD=1" />
          </div>
        </li>
        <li>
          <b>{t("在装着 Captae 的那台机器上打开")}</b>
          <p>
            {t("在那台机器的浏览器里打开下面这个地址，那里可以设通行密钥。")}
            <code className="mono wb-inline">{local}</code>
          </p>
        </li>
      </ol>
    </Shell>
  );
}

/** 127.0.0.1：只要一句「换成 localhost 打开」和可点的地址 */
export function Loopback() {
  const port = serverHost().split(":")[1] ?? "8787";
  const local = `http://localhost:${port}`;
  return (
    <Shell
      art={WEB_ART.insecure}
      step={1}
      title={t("换成 localhost 打开")}
      lead={t("127.0.0.1 这个地址下浏览器不给用通行密钥。同一台机器上换成 localhost 就可以，别的都不用改。")}
      next={
        <a className="wb-next-link" href={local}>
          <Button type="button" className="cp-pill cp-ob-next" tabIndex={-1} iconRight={<Icon icon={ArrowRight02Icon} size={15} />}>
            {t("用 localhost 打开")}
          </Button>
        </a>
      }
    >
      <a className="wb-open" href={local}>
        <span className="mono">{local}</span>
        <Icon icon={ArrowRight02Icon} size={16} />
      </a>
      <Note>{t("换了地址要重新输入一次认领码，还是原来那个。")}</Note>
    </Shell>
  );
}

/** 打开的地址和服务器认的对外地址对不上（部署时配的是另一个地址，或者在反向代理后面没配对外地址）：
 *  这时登录的请求都会被服务器的来源核对拒掉。先把话说清楚：用哪个地址打开，或者让部署的人改哪个环境变量 */
export function Elsewhere({ origin }: { origin: string }) {
  const env = `CAPTAE_ORIGIN=${location.origin}`;
  return (
    <Shell
      art={WEB_ART.insecure}
      title={t("换一个地址打开")}
      lead={t("这台服务器认的对外地址是 {origin}，你现在打开的是 {here}。两个对不上时登录不了。", { origin, here: location.origin })}
      next={
        <a className="wb-next-link" href={origin}>
          <Button type="button" className="cp-pill cp-ob-next" tabIndex={-1} iconRight={<Icon icon={ArrowRight02Icon} size={15} />}>
            {t("用这个地址打开")}
          </Button>
        </a>
      }
    >
      <a className="wb-open" href={origin}>
        <span className="mono">{origin}</span>
        <Icon icon={ArrowRight02Icon} size={16} />
      </a>
      <Note>{t("现在这个地址才是对的话，让部署的人给服务器加上下面这个环境变量，重启以后再打开。")}</Note>
      <div className="wb-env">
        <code className="mono">{env}</code>
        <CopyButton text={env} />
      </div>
    </Shell>
  );
}

/** 开了访问密码（CAPTAE_ALLOW_PASSWORD=1）时第二步设密码 */
export function PasswordSetup({ go }: { go: Go }) {
  const short = WEB_ST === "short";
  const [a, setA] = useState(short ? "captae" : "");
  const [b, setB] = useState("");
  const ok = a.length >= 12 && a === b;
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const submit = async () => {
    if (!ok || busy) return;
    setBusy(true);
    const r = await setupPassword(a);
    setBusy(false);
    if (r.ok) go("proxy");
    else setErr(r.message);
  };
  return (
    <Shell
      art={WEB_ART.login}
      step={1}
      title={t("设一个访问密码")}
      lead={t("这台服务器打开了访问密码。这个地址没有加密，密码在网络上是明文传的，只在你信得过的网络里用。")}
      onSubmit={submit}
      next={
        <Button type="submit" className="cp-pill cp-ob-next" disabled={!ok} loading={busy}>
          {t("继续§上手引导翻到下一页")}
        </Button>
      }
    >
      <div className="wb-field wb-stack">
        <TextField
          size="lg"
          type="password"
          label={t("访问密码")}
          hint={t("至少 12 位。用密码管理器生成一个最省事")}
          error={err || (a && a.length < 12 ? t("太短了，至少 12 位") : undefined)}
          value={a}
          autoComplete="new-password"
          onChange={(e) => setA(e.target.value)}
        />
        <TextField size="lg" type="password" label={t("再输一次")} error={b && a !== b ? t("两次输入的不一样") : undefined} value={b} autoComplete="new-password" onChange={(e) => setB(e.target.value)} />
      </div>
      {/* 访问密码这条路没有恢复码（恢复码是跟着通行密钥给的）：在设的时候就说清楚忘了怎么办 */}
      <Note>{t("访问密码没有恢复码。忘了的话这里找不回来，只能到部署这台服务器的地方改环境变量，重新设一个。")}</Note>
      <Note>{t("以后配上 https，可以在设置里换成通行密钥。")}</Note>
    </Shell>
  );
}

/** 开了访问密码时的登录页 */
export function PasswordLogin({ go }: { go: Go }) {
  const preset: LoginResult | null = WEB_ST === "wrong" ? { ok: false, why: "wrong" } : null;
  const [v, setV] = useState(preset ? "correct horse" : "");
  const [r, setR] = useState<LoginResult | null>(preset);
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    if (!v || busy) return;
    setBusy(true);
    const x = await loginSecret("password", v);
    setBusy(false);
    if (x.ok) go("main");
    else setR(x);
  };
  return (
    <Shell
      art={WEB_ART.login}
      title={t("登录 Captae")}
      lead={t("输入这台服务器的访问密码。")}
      onSubmit={submit}
      next={
        <Button type="submit" className="cp-pill cp-ob-next" disabled={!v} loading={busy}>
          {t("登录")}
        </Button>
      }
    >
      <div className="wb-field">
        <TextField
          size="lg"
          type="password"
          label={t("访问密码")}
          value={v}
          autoFocus={!STILL}
          autoComplete="current-password"
          error={secretError(r, "password")}
          onChange={(e) => {
            setV(e.target.value);
            setR(null);
          }}
        />
      </div>
      <Note>{t("这个地址没有加密（http）。配上 https 以后可以换成通行密钥。")}</Note>
    </Shell>
  );
}

/* ---------------- X1-approve 浏览器插件来连接 ---------------- */

/** 插件里填了这台服务器的地址以后跳到这一页（已经用通行密钥登录过）：问一句让不让它连 */
export function Approve() {
  const [st, setSt] = useState<"ask" | "ok" | "no">(WEB_ST === "done" ? "ok" : "ask");
  const x = connecting();
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const allow = async () => {
    if (busy) return;
    setBusy(true);
    const r = await approveExtension();
    setBusy(false);
    if (r.ok) setSt("ok");
    else setErr(r.message);
  };
  if (st !== "ask")
    return (
      <Shell art={WEB_ART.extension} title={st === "ok" ? t("插件连上了") : t("没有让它连接")} lead={st === "ok" ? t("可以关掉这个标签页，回到刚才的网页接着用。") : t("可以关掉这个标签页。想连的话，在插件里再点一次「连接」。")}>
        <StatusRow
          icon={BrowserIcon}
          title={t("{os} 上的 {browser}", x)}
          tone={st === "ok" ? "ok" : undefined}
          sub={st === "ok" ? t("已经连到 {host}。在「设置」里随时能撤销", { host: serverHost() }) : t("这个浏览器的插件没有拿到任何权限")}
        />
      </Shell>
    );
  return (
    <Shell
      art={WEB_ART.extension}
      title={t("让这个浏览器的插件连接吗？")}
      lead={t("{browser} 里的 Captae 插件想连到这台服务器。地址是你刚才自己在插件里填的，就点「允许」。", { browser: x.browser })}
      onSubmit={allow}
      back={
        <Button type="button" variant="secondary" className="cp-pill" onClick={() => setSt("no")}>
          {t("不允许")}
        </Button>
      }
      next={
        <Button type="submit" className="cp-pill cp-ob-next" loading={busy}>
          {t("允许")}
        </Button>
      }
    >
      <Points
        items={[
          { icon: Download04Icon, name: t("把视频发到这里下载"), d: t("在网页上点下载，由这台服务器去下、存在服务器上") },
          { icon: Album02Icon, name: t("看进度、查有没有下过"), d: t("下载过的会在网页上标出来") },
          { icon: SquareLock02Icon, name: t("登录状态要你点了才交"), d: t("每个网站单独问你一次，交上来的在设置里能删") },
        ]}
      />
      <StatusRow
        icon={BrowserIcon}
        title={t("{os} 上的 {browser}", x)}
        tone={err ? "err" : undefined}
        sub={err || t("Captae 插件 {version} · 连到 {origin}", { version: x.version, origin: serverOrigin() })}
      />
    </Shell>
  );
}
