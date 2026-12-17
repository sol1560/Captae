// 第一次打开的四步（顺序是用户定的）：认领 → 设通行密钥（设好给一组恢复码）→ 填代理并测试 → 好了，进主界面。
// 每一页的版式和上手引导一样：标题、导语、内容（要点、输入、一行状态）、注脚，底栏右边一个主按钮。
// 设计稿编号：W1-claim、W1-claim-wrong、W2-passkey、W2-passkey-failed、W2-recovery、W3-proxy、W3-proxy-ok、W3-proxy-bad、W4-done。
import {
  ComputerTerminal01Icon,
  Download04Icon,
  FingerPrintIcon,
  Key01Icon,
  PuzzleIcon,
  Settings02Icon,
  Shield01Icon,
  SmartPhone01Icon,
} from "@hugeicons/core-free-icons";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { ShimmerText } from "@/components/ui/shimmer-loader";
import { TextField } from "@/components/ui/text-field";
import { t } from "@/i18n";
import { Icon } from "@/parts";
import { MOCK, serverOrigin, WEB_ST } from "../env";
import { PROXY_ICON, ProxyField, proxyText, proxyValid } from "../ProxyField";
import { claim, CLAIM_LEN, createPasskey, fmtClaim, hasPlatformKey, recoveryCodes, saveProxy, STILL, testProxy, type ClaimResult, type ProxyResult } from "./api";
import type { Go } from "./index";
import { PasskeyScene, ProxyScene, WEB_ART } from "./scenes";
import { CopyButton } from "../CopyButton";
import { PHONES_ENABLED } from "@/lib/phones";
import { Note, Points, Shell, StatusRow } from "./Shell";

/** 「继续」：和上手引导底栏的主按钮同一个（近黑胶囊） */
function Next({ label, ...p }: { label?: string; disabled?: boolean; loading?: boolean; onClick?: () => void; type?: "submit" | "button" }) {
  return (
    <Button type="button" className="cp-pill cp-ob-next" {...p}>
      {label ?? t("继续§上手引导翻到下一页")}
    </Button>
  );
}

/* ---------------- W1 认领 ---------------- */

export function Claim({ go }: { go: Go }) {
  const wrong = WEB_ST === "wrong";
  const [v, setV] = useState(wrong ? "7K2M-9XDQ-4HTP-W3RB" : "");
  const [bad, setBad] = useState<Exclude<ClaimResult, { ok: true }> | null>(wrong ? { ok: false, left: 7 } : null);
  const [busy, setBusy] = useState(false);
  const full = v.replace(/-/g, "").length === CLAIM_LEN;
  const submit = async () => {
    if (!full || busy) return;
    setBusy(true);
    const r = await claim(v);
    setBusy(false);
    if (r.ok) go("passkey");
    else setBad(r);
  };
  // 输错了：还能试几次；试太多了：等多少秒；别的（已经被认领了、连不上）：服务器给的那句话
  const error = !bad
    ? undefined
    : bad.wait
      ? t("试的次数太多了，{n}秒后再试", { n: bad.wait })
      : bad.left != null
        ? t("认领码不对。照日志里那一行原样输入，不分大小写。还能再试{n}次", { n: bad.left })
        : bad.message;
  return (
    <Shell
      art={WEB_ART.claim}
      step={0}
      title={t("认领这台 Captae")}
      lead={t("这台服务器刚装好，还没有主人。输入认领码，它就归你管。")}
      onSubmit={submit}
      next={<Next type="submit" disabled={!full} loading={busy} />}
    >
      <div className="wb-field">
        <TextField
          size="lg"
          label={t("认领码")}
          placeholder="XXXX-XXXX-XXXX-XXXX"
          value={v}
          inputClassName="mono wb-code"
          autoFocus={!STILL}
          autoComplete="off"
          autoCapitalize="characters"
          spellCheck={false}
          error={error}
          onChange={(e) => {
            setV(fmtClaim(e.target.value));
            setBad(null);
          }}
        />
      </div>
      <Points
        items={[
          { icon: ComputerTerminal01Icon, name: t("在服务器的日志里"), d: t("启动时打出的一行，CAPTAE_CLAIM_CODE= 后面那一串。Railway 在 Deployments › View Logs，Docker 用 docker logs") },
          { icon: Settings02Icon, name: t("或者是你部署时自己设的"), d: t("环境变量 CAPTAE_SETUP_TOKEN 的值") },
        ]}
      />
      <Note>{t("认领码只能用一次。认领以后，别人打开这个网址只会看到登录页。")}</Note>
    </Shell>
  );
}

/* ---------------- W2 通行密钥 ---------------- */

export function Passkey({ go }: { go: Go }) {
  const [st, setSt] = useState<"idle" | "wait" | "failed">(WEB_ST === "failed" ? "failed" : WEB_ST === "wait" ? "wait" : "idle");
  // 这台设备有没有能直接用的屏幕锁：没有的话说明换成「用手机扫码或安全密钥」
  const [local, setLocal] = useState(true);
  useEffect(() => {
    hasPlatformKey().then(setLocal);
  }, []);
  // 不是取消的那种失败（这台设备不支持、服务器说不行）：把原因写出来
  const [reason, setReason] = useState("");
  const create = async () => {
    if (st === "wait") return;
    setSt("wait");
    const r = await createPasskey();
    if (r.ok) return go("recovery");
    setReason(r.why === "none" ? t("这个浏览器不支持通行密钥，换一个新一些的浏览器") : r.why === "other" ? (r.message ?? "") : "");
    setSt("failed");
  };
  return (
    <Shell
      art={WEB_ART.passkey}
      step={1}
      title={t("设一把通行密钥")}
      lead={t("以后用这台设备的指纹、面容或屏幕锁登录，不用记密码。")}
      onSubmit={create}
      next={<Next type="submit" loading={st === "wait"} label={st === "wait" ? t("等你确认") : st === "failed" ? t("再试一次") : t("创建通行密钥")} />}
    >
      <Points
        items={[
          { icon: Shield01Icon, name: t("服务器上不存密码"), d: t("没有密码可猜，网址被别人知道了也进不来") },
          { icon: FingerPrintIcon, name: t("存在你自己的设备里"), d: t("用这台设备的屏幕锁，或者用手机扫码") },
          { icon: Key01Icon, name: t("之后还能再加"), d: t("换了电脑或手机，在设置里再加一把") },
        ]}
      />
      {/* 一行状态：等你点 → 正在等确认 → 没成功，是同一行，内容互换（StatusRow 的 k） */}
      {st === "failed" ? (
        <StatusRow
          k="failed"
          icon={FingerPrintIcon}
          title={t("没有创建成功")}
          tone="warn"
          sub={reason || t("你在弹出的窗口里点了取消，或者等得太久。再点一次试试；这台设备不行的话，在弹出的窗口里选用手机扫码")}
        />
      ) : st === "wait" ? (
        <StatusRow k="wait" icon={FingerPrintIcon} title={t("正在等你确认")} sub={t("在浏览器弹出的窗口里确认。没看到的话，看看是不是被别的窗口挡住了")} />
      ) : (
        <StatusRow
          k="idle"
          icon={FingerPrintIcon}
          title={local ? t("这台设备可以直接用") : t("这台设备没有屏幕锁")}
          sub={local ? t("点「创建通行密钥」以后浏览器会弹出窗口，用指纹、面容或屏幕锁确认") : t("点「创建通行密钥」以后浏览器会弹出窗口，选用手机扫码，或者插上安全密钥")}
        />
      )}
      <Note>{t("下一步会给你一组恢复码，通行密钥丢了的时候用。")}</Note>
    </Shell>
  );
}

/* ---------------- W2 恢复码 ---------------- */

export function Recovery({ go, codes = recoveryCodes() }: { go: Go; codes?: string[] }) {
  const [saved, setSaved] = useState(WEB_ST === "saved");
  const text = codes.join("\n");
  const download = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([`Captae ${serverOrigin()}\n\n${text}\n`], { type: "text/plain" }));
    a.download = "captae-recovery-codes.txt";
    a.click();
    URL.revokeObjectURL(a.href);
  };
  return (
    <Shell
      art={WEB_ART.passkey}
      // 到这一页通行密钥已经创建好了：片段上才打勾
      scene={<PasskeyScene done />}
      step={1}
      low
      title={t("存好恢复码")}
      lead={t("通行密钥设好了。它丢了、或者给服务器换了域名时，用恢复码进来；每个只能用一次。")}
      onSubmit={() => saved && go("proxy")}
      next={<Next type="submit" disabled={!saved} />}
    >
      <div className="wb-codes">
        <ol className="mono" aria-label={t("恢复码")}>
          {codes.map((c) => (
            <li key={c}>{c}</li>
          ))}
        </ol>
        <div className="acts">
          <CopyButton text={text} />
          <Button type="button" variant="ghost" size="sm" icon={<Icon icon={Download04Icon} size={14} />} onClick={download}>
            {t("下载成文件")}
          </Button>
        </div>
      </div>
      <div className="wb-check">
        <Checkbox label={t("我已经把恢复码存好了")} description={t("这一页关掉以后不会再显示。之后可以在设置里重新生成一组")} checked={saved} onChange={(e) => setSaved(e.target.checked)} />
      </div>
    </Shell>
  );
}

/* ---------------- W3 代理 ---------------- */

const DEMO_PROXY = "socks5://sol:hunter2@proxy.example.net:1080";

export function ProxyStep({ go }: { go: Go }) {
  const preset: ProxyResult | null =
    WEB_ST === "testing"
      ? { st: "run" }
      : WEB_ST === "ok"
        ? { st: "ok", ip: "203.0.113.24", place: "日本 · 东京", ms: 1800 }
        : WEB_ST === "bad" || WEB_ST === "connect"
          ? { st: "connect", why: "proxy.example.net:1080" }
          : WEB_ST === "verify"
            ? { st: "verify", ip: "198.51.100.42", place: "美国 · 阿什本", datacenter: true }
            : null;
  const [url, setUrl] = useState(preset ? DEMO_PROXY : "");
  const [r, setR] = useState<ProxyResult>(preset ?? { st: "idle" });
  const empty = !url.trim();
  const test = async () => {
    setR({ st: "run" });
    setR(await testProxy(url.trim()));
  };
  const line = proxyText(r, empty);
  const [saving, setSaving] = useState(false);
  // 「继续」：把填的代理存进设置再往下走
  const save = async () => {
    if (!proxyValid(url) || saving) return;
    setSaving(true);
    const x = await saveProxy(url);
    setSaving(false);
    if (x.ok) go("done");
    else setR({ st: "connect", why: x.message });
  };
  return (
    <Shell
      art={WEB_ART.proxy}
      scene={<ProxyScene r={r} url={url} />}
      step={2}
      title={t("填一个代理")}
      lead={t("机房的 IP 读 YouTube，多半会被要求验证不是机器人，走代理能避开。服务器在自己家里的话可以先跳过。")}
      onSubmit={save}
      back={
        <Button type="button" variant="secondary" className="cp-pill" onClick={() => go("done")}>
          {t("先跳过")}
        </Button>
      }
      next={<Next type="submit" disabled={!proxyValid(url)} loading={saving} />}
    >
      <div className="wb-field">
        <ProxyField
          value={url}
          onChange={(v) => {
            setUrl(v);
            setR({ st: "idle" });
          }}
          busy={r.st === "run"}
          onTest={test}
        />
      </div>
      {/* 没测 → 正在测试 → 结果，同一行里互换。测试中没有进度数字，让那几个字自己扫光（配方 m；测一次要一两秒，不等 300ms） */}
      <StatusRow k={r.st} icon={PROXY_ICON} title={r.st === "run" ? <ShimmerText className="cp-wait">{line.title}</ShimmerText> : line.title} sub={line.sub} tone={line.tone} />
      <Note>{t("代理只用来读取和下载视频，之后在设置的「网络」里随时能改。")}</Note>
    </Shell>
  );
}

/* ---------------- W4 好了 ---------------- */

export function Done({ go }: { go: Go }) {
  const origin = serverOrigin();
  return (
    <Shell
      art={WEB_ART.done}
      step={3}
      title={t("好了，这台 Captae 归你了")}
      lead={t("下载的东西都存在这台服务器上，用哪台设备打开这个网址都看得到。")}
      onSubmit={() => go("main")}
      next={<Next type="submit" label={t("进入 Captae")} />}
    >
      <div className="wb-rows">
        <StatusRow icon={PuzzleIcon} title={t("把浏览器插件连到这里")} sub={t("在插件面板里点「连接我的 Captae 服务器」，填下面这个地址。网页上的视频点一下就发到服务器下")} />
        {/* 手机 App 发布以前不显示（lib/phones.ts）：「设置 › 手机」也藏着 */}
        {PHONES_ENABLED && (
          <StatusRow
            icon={SmartPhone01Icon}
            title={t("给手机配对")}
            sub={t("在「设置 › 手机」里出二维码，用手机上的 Captae 扫一下。不在同一个 Wi-Fi 也能用")}
            // 直接进主界面、打开「设置 › 手机」（shell/Window.tsx 认 ?open=phone）；演示里照常进主界面
            end={
              <Button variant="ghost" size="sm" onClick={() => (MOCK ? go("main") : location.replace("/?open=phone"))}>
                {t("现在去配")}
              </Button>
            }
          />
        )}
      </div>
      <div className="wb-addr">
        <span>{t("这台服务器的地址")}</span>
        <code className="mono">{origin}</code>
        <CopyButton text={origin} />
      </div>
    </Shell>
  );
}
