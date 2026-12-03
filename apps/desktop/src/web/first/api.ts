// 登录前那几页和服务器说话的地方。设计稿阶段只有演示实现：按网址里的 &st= 回对应的结果，点下去能把几页串起来走一遍。
// 正式版换成 fetch（验证 S3 的原型里不用登录就能调的只有 /auth/state 和注册、登录那四个，见 spikes/s3/RESULT.md 第 4 节），
// 这里的函数名和返回的形状就是界面要的全部，照着接就行。不引用主界面的 bridge（那里带着 Tauri 的接口）。
import { WEB_ST } from "../env";

const q = new URLSearchParams(location.search);
/** 截图用：带 &still 时等待的状态停住不往下走 */
export const STILL = q.has("still");
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** 认领码：16 位，四个一组（CAPTAE_CLAIM_CODE=XXXX-XXXX-XXXX-XXXX）。输入时自动转大写、补横线 */
export const CLAIM_LEN = 16;
export const fmtClaim = (s: string) =>
  s
    .toUpperCase()
    .replace(/[^A-Z0-9]/g, "")
    .slice(0, CLAIM_LEN)
    .replace(/(.{4})(?=.)/g, "$1-");

/** 恢复码：10 位，五个一组 */
export const RECOVERY_LEN = 10;
export const fmtRecovery = (s: string) =>
  s
    .toUpperCase()
    .replace(/[^A-Z0-9]/g, "")
    .slice(0, RECOVERY_LEN)
    .replace(/(.{5})(?=.)/g, "$1-");

export type ClaimResult = { ok: true } | { ok: false; left: number };
/** 认领：对了进下一步；错了说还能试几次（输错 10 次服务器换一个新的认领码） */
export async function claim(code: string): Promise<ClaimResult> {
  await sleep(STILL ? 0 : 500);
  return code.replace(/-/g, "") === "7K2M9XDQ4HTPW3RA" ? { ok: true } : { ok: false, left: 7 };
}

export type PasskeyResult = { ok: true; recovery: string[] } | { ok: false; why: "cancel" | "none" | "other"; message?: string };
/** 演示用的一组恢复码 */
export const DEMO_RECOVERY = ["7KQ2M-9XD4H", "TPW3R-A6CEN", "B8FJ5-LZUY2", "QH4VS-G7MK9", "D3XN6-RW8PT", "J9CA2-E5LBF", "M6YU7-K4HZQ", "S2GR8-V3DNX"];
/** 创建通行密钥：浏览器弹系统的窗口（navigator.credentials.create），成功以后服务器回一组恢复码 */
export async function createPasskey(): Promise<PasskeyResult> {
  await sleep(STILL ? 0 : 1400);
  return WEB_ST === "failed" ? { ok: false, why: "cancel" } : { ok: true, recovery: DEMO_RECOVERY };
}

/** 这台设备有没有能直接用的屏幕锁（指纹、面容、系统密码）；没有的话要用手机扫码或安全密钥 */
export async function hasPlatformKey(): Promise<boolean> {
  try {
    return (await window.PublicKeyCredential?.isUserVerifyingPlatformAuthenticatorAvailable?.()) ?? true;
  } catch {
    return true;
  }
}

/** 测试代理的结果。ok：读到了一条 YouTube 公开视频；connect：连不上代理；verify：连上了，YouTube 还是要验证 */
export type ProxyResult =
  | { st: "idle" }
  | { st: "run" }
  | { st: "ok"; ip: string; place: string; ms: number }
  | { st: "connect"; why: string }
  | { st: "verify"; ip: string; place: string; datacenter: boolean };

/** 代理地址的写法：http(s):// 或 socks5(h)://，可以带用户名和密码 */
export const PROXY_RE = /^(https?|socks5h?):\/\/([^\s:@/]+(:[^\s@/]*)?@)?[^\s:@/]+:\d{2,5}\/?$/i;

/** 把地址里的密码遮住再显示（「socks5://sol:••••@proxy.example.net:1080」） */
export const maskProxy = (u: string) => u.replace(/(:\/\/[^\s:@/]+):[^\s@/]*@/, "$1:••••@");

export async function testProxy(url: string): Promise<ProxyResult> {
  await sleep(STILL ? 0 : 1800);
  const host = url.replace(/^.*@/, "").replace(/^\w+:\/\//, "").replace(/\/$/, "");
  if (WEB_ST === "bad" || WEB_ST === "connect") return { st: "connect", why: host };
  if (WEB_ST === "verify") return { st: "verify", ip: "198.51.100.42", place: "美国 · 阿什本", datacenter: true };
  return { st: "ok", ip: "203.0.113.24", place: "日本 · 东京", ms: 1800 };
}

export type LoginResult = { ok: true } | { ok: false; why: "cancel" | "wrong" | "locked"; wait?: number };
/** 用通行密钥登录（navigator.credentials.get） */
export async function loginPasskey(): Promise<LoginResult> {
  await sleep(STILL ? 0 : 1200);
  return WEB_ST === "failed" ? { ok: false, why: "cancel" } : { ok: true };
}
/** 用恢复码、访问密码登录 */
export async function loginSecret(_kind: "recovery" | "password", _value: string): Promise<LoginResult> {
  await sleep(STILL ? 0 : 500);
  return WEB_ST === "wrong" ? { ok: false, why: "wrong" } : WEB_ST === "locked" ? { ok: false, why: "locked", wait: 60 } : { ok: true };
}

/** 来连接的浏览器插件（服务器从请求里看出来的） */
export const DEMO_EXTENSION = { browser: "Chrome", os: "Mac", version: "1.0.0" };
