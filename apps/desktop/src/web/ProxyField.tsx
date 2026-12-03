// 代理地址 + 「测试」：第一次打开的第三步和「设置 › 网络」用同一个。
// 地址里可以带用户名和密码；输入框不在输入时把密码遮住（「socks5://sol:••••@…」），旁边有人看屏幕也不会露出来。
// 测试的结果怎么画由用的地方定（第一次打开是状态行，设置里是按钮旁边的一句），这里只给出说法。
import { Globe02Icon } from "@hugeicons/core-free-icons";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { TextField } from "@/components/ui/text-field";
import { t } from "@/i18n";
import { maskProxy, PROXY_RE, type ProxyResult } from "./first/api";

export const PROXY_ICON = Globe02Icon;

export function proxyValid(v: string) {
  return PROXY_RE.test(v.trim());
}

export function ProxyField({ value, onChange, busy, onTest, size = "lg", onCommit }: { value: string; onChange: (v: string) => void; busy: boolean; onTest: () => void; size?: "sm" | "lg"; onCommit?: () => void }) {
  const [focus, setFocus] = useState(false);
  const v = value.trim();
  const bad = !!v && !proxyValid(v);
  return (
    <div className="wb-proxy" data-size={size}>
      <TextField
        size={size}
        label={t("代理地址")}
        placeholder="socks5://proxy.example.net:1080"
        hint={bad ? undefined : t("支持 http://、https:// 和 socks5://；要用户名和密码的写成 协议://用户名:密码@地址:端口")}
        error={bad && !focus ? t("要写成 协议://地址:端口，比如 socks5://proxy.example.net:1080") : undefined}
        value={focus ? value : maskProxy(value)}
        inputClassName="mono"
        spellCheck={false}
        autoComplete="off"
        autoCapitalize="none"
        inputMode="url"
        onFocus={() => setFocus(true)}
        onBlur={() => {
          setFocus(false);
          onCommit?.();
        }}
        onChange={(e) => onChange(e.target.value)}
      />
      <Button type="button" variant="secondary" size={size === "lg" ? "md" : "sm"} className="cp-pill" disabled={bad || busy} onClick={onTest}>
        {busy ? t("正在测试") : t("测试§测试代理的按钮")}
      </Button>
    </div>
  );
}

/** 测试结果的说法：一句标题、一句说明、什么色。empty：地址是空的（不填也能测，看这台服务器直连读不读得到） */
export function proxyText(r: ProxyResult, empty: boolean): { title: string; sub: string; tone?: "ok" | "warn" | "err" } {
  switch (r.st) {
    case "run":
      return { title: t("正在测试…"), sub: empty ? t("正在不经代理读一条 YouTube 公开视频") : t("正在经这个代理读一条 YouTube 公开视频") };
    case "ok":
      return {
        title: empty ? t("不用代理也读得到") : t("代理能用"),
        sub: t("出口在{place}（{ip}）· 读到了 YouTube 的一条公开视频 · 用了{s}秒", { place: r.place, ip: r.ip, s: (r.ms / 1000).toFixed(1) }),
        tone: "ok",
      };
    case "connect":
      return { title: t("连不上这个代理"), sub: t("{host} 没有回应。检查地址、端口、用户名和密码", { host: r.why }), tone: "err" };
    case "verify":
      return {
        title: empty ? t("直连读 YouTube 要验证") : t("代理连上了，YouTube 还是要验证"),
        sub: r.datacenter
          ? t("出口在{place}（{ip}），是机房的 IP。换一个家用宽带出口的代理，或者之后把 YouTube 的登录状态交给服务器", { place: r.place, ip: r.ip })
          : t("出口在{place}（{ip}）。换一个代理，或者之后把 YouTube 的登录状态交给服务器", { place: r.place, ip: r.ip }),
        tone: "warn",
      };
    default:
      return { title: t("还没有测试"), sub: empty ? t("不填也可以点「测试」，看这台服务器直连读不读得到 YouTube") : t("点「测试」，经这个代理读一条 YouTube 公开视频") };
  }
}
