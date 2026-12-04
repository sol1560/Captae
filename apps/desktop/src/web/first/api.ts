// 登录前那几页和服务器说话的地方（服务器这头在 crates/captae-server/src/lib.rs 的 /auth/*）。
// 不用登录就能调的只有 GET /auth/state 和认领、建第一把通行密钥、设访问密码、三种登录这八个；
// 测试代理、存代理、允许插件连接是登录以后的命令（POST /api/<命令>）。
// 演示构建（网址带 ?mock）里不连服务器：按网址里的 &st= 回对应的结果，点下去能把几页串起来走一遍。
// 不引用主界面的 bridge（登录前那一份构建不带主界面的东西）。
import { lang, t } from "@/i18n";
import { MOCK, passkeyEnv, WEB_ST } from "../env";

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

/* ---------------- 和服务器说话 ---------------- */

type Reply = { status: number; data: Record<string, unknown> | string | null };

/** 发一个请求，回状态码和 JSON。连不上时状态码是 0 */
async function call(path: string, body?: unknown, method = "POST"): Promise<Reply> {
  try {
    const r = await fetch(path, {
      method,
      headers: method === "POST" ? { "Content-Type": "application/json" } : undefined,
      body: method === "POST" ? JSON.stringify(body ?? {}) : undefined,
      credentials: "same-origin",
      cache: "no-store",
    });
    return { status: r.status, data: await r.json().catch(() => null) };
  } catch {
    return { status: 0, data: null };
  }
}
const obj = (r: Reply): Record<string, unknown> => (r.data && typeof r.data === "object" ? r.data : {});
const num = (v: unknown): number | undefined => (typeof v === "number" ? v : undefined);
/** 服务器给的那句话（/auth/* 回 {code, message}，/api/* 失败回一句话的字符串） */
const said = (r: Reply): string => (typeof r.data === "string" ? r.data : String(obj(r).message ?? "")) || (r.status === 0 ? t("连不上 Captae 服务器") : `HTTP ${r.status}`);

/** 服务器说的现在的状态（GET /auth/state） */
export type ServerState = {
  /** 有没有主人 */
  owned: boolean;
  /** 这个浏览器刚输对过认领码，正在设置 */
  setup: boolean;
  signedIn: boolean;
  /** 服务器这头这个地址能不能用通行密钥（对外地址是 IP 时不能） */
  webauthn: boolean;
  /** 这个地址下有没有设过通行密钥 */
  hasPasskey: boolean;
  /** 开着访问密码而且设过 */
  hasPassword: boolean;
  /** 部署的人打开了访问密码（CAPTAE_ALLOW_PASSWORD=1） */
  passwordAllowed: boolean;
  origin: string;
  version: string;
  claimLeft: number;
};

// 演示：&auth=password 当成这台服务器开着访问密码而且设过（登录页多一个「用访问密码登录」）
const DEMO_PW = MOCK && new URLSearchParams(location.search).get("auth") === "password";
const DEMO_STATE: ServerState = { owned: true, setup: false, signedIn: false, webauthn: true, hasPasskey: true, hasPassword: DEMO_PW, passwordAllowed: DEMO_PW, origin: "", version: "", claimLeft: 10 };
let state: ServerState = DEMO_STATE;

/** 问一次服务器现在的状态。连不上回 null */
export async function fetchState(): Promise<ServerState | null> {
  if (MOCK) return state;
  const r = await call("/auth/state", undefined, "GET");
  if (r.status !== 200 || !r.data || typeof r.data !== "object") return null;
  state = r.data as ServerState;
  return state;
}
export const serverState = () => state;

/** 登录前的页面的名字（和 index.tsx 的 FirstPage 一样，这里不引用它，免得两个文件互相引用） */
type Page = "claim" | "passkey" | "login" | "login-recovery" | "insecure" | "loopback" | "password-setup" | "password-login" | "approve";

/** 认领以后该到哪一页：这个地址能用通行密钥就设通行密钥；127.0.0.1 让换成 localhost；
 *  局域网 IP 这类不能用的：开了访问密码就设密码，没开就说明原因和三条路 */
export function setupPage(st: ServerState = state): Page {
  const env = passkeyEnv();
  if (env === "loopback") return "loopback";
  if (env === "ok" && st.webauthn) return "passkey";
  return st.passwordAllowed ? "password-setup" : "insecure";
}

/** 有主人了、还没登录：给哪一种登录页 */
export function loginPage(st: ServerState = state): Page {
  const env = passkeyEnv();
  if (env === "ok" && st.webauthn && st.hasPasskey) return "login";
  if (st.hasPassword) return "password-login";
  if (env === "loopback") return "loopback";
  // 设过通行密钥，但这个地址下用不了（换了域名、用 IP 打开的）：只剩恢复码
  return "login-recovery";
}

/** 这一次打开该画哪一页，由服务器的状态决定。null：已经登录了，该去主界面 */
export function pageFor(st: ServerState): Page | null {
  // 浏览器插件来连接（/connect?challenge=…）：登录过的问一句「允许吗」
  if (location.pathname === "/connect" && st.signedIn) return "approve";
  if (st.signedIn) return null;
  if (!st.owned) return st.setup ? setupPage(st) : "claim";
  return loginPage(st);
}

/* ---------------- 认领 ---------------- */

export type ClaimResult = { ok: true } | { ok: false; /** 还能试几次 */ left?: number; /** 试太多了，等多少秒 */ wait?: number; /** 别的原因的一句话 */ message?: string };
/** 认领：对了进下一步；错了说还能试几次（输错 10 次服务器换一个新的认领码） */
export async function claim(code: string): Promise<ClaimResult> {
  if (MOCK) {
    await sleep(STILL ? 0 : 500);
    return code.replace(/-/g, "") === "7K2M9XDQ4HTPW3RA" ? { ok: true } : { ok: false, left: 7 };
  }
  const r = await call("/auth/claim", { code });
  if (r.status === 200) {
    await fetchState();
    return { ok: true };
  }
  const d = obj(r);
  if (d.code === "CLAIM_WRONG") return { ok: false, left: num(d.left), wait: num(d.wait) };
  if (d.code === "LOCKED") return { ok: false, wait: num(d.wait) ?? 60 };
  return { ok: false, message: said(r) };
}

/* ---------------- 通行密钥 ---------------- */

const b64 = (s: string) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
const unb64 = (b: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(b)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Json = any;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const PKC = () => window.PublicKeyCredential as any;

/** 服务器给的创建参数（JSON）→ 浏览器要的样子。新的浏览器有现成的 parseCreationOptionsFromJSON；没有的自己把 base64url 的几项转成字节 */
function creationOptions(pk: Json): PublicKeyCredentialCreationOptions {
  if (PKC()?.parseCreationOptionsFromJSON) return PKC().parseCreationOptionsFromJSON(pk);
  return { ...pk, challenge: b64(pk.challenge), user: { ...pk.user, id: b64(pk.user.id) }, excludeCredentials: (pk.excludeCredentials ?? []).map((c: Json) => ({ ...c, id: b64(c.id) })) };
}
function requestOptions(pk: Json): PublicKeyCredentialRequestOptions {
  if (PKC()?.parseRequestOptionsFromJSON) return PKC().parseRequestOptionsFromJSON(pk);
  return { ...pk, challenge: b64(pk.challenge), allowCredentials: (pk.allowCredentials ?? []).map((c: Json) => ({ ...c, id: b64(c.id) })) };
}
/** 浏览器交回来的凭据 → 发给服务器的 JSON */
function credentialJson(c: Json): Json {
  if (typeof c.toJSON === "function") return c.toJSON();
  const r = c.response;
  const response: Json = { clientDataJSON: unb64(r.clientDataJSON) };
  if (r.attestationObject) response.attestationObject = unb64(r.attestationObject);
  if (r.authenticatorData) response.authenticatorData = unb64(r.authenticatorData);
  if (r.signature) response.signature = unb64(r.signature);
  if (r.userHandle) response.userHandle = unb64(r.userHandle);
  if (r.getTransports) response.transports = r.getTransports();
  return { id: c.id, rawId: unb64(c.rawId), type: c.type, response, clientExtensionResults: c.getClientExtensionResults?.() ?? {}, authenticatorAttachment: c.authenticatorAttachment ?? undefined };
}

/** 在浏览器里建一把（弹系统的窗口）。options 是服务器回的 `{publicKey: …}` */
export async function createCredential(options: Json): Promise<Json> {
  const cred = await navigator.credentials.create({ publicKey: creationOptions(options.publicKey) });
  if (!cred) throw new DOMException("no credential", "NotAllowedError");
  return credentialJson(cred);
}

/** 这把通行密钥叫什么（设置里那一行的名字）：「Mac 上的 Chrome」 */
export function deviceName(): string {
  const ua = navigator.userAgent;
  const os = /iPhone/.test(ua) ? "iPhone" : /iPad/.test(ua) ? "iPad" : /Android/.test(ua) ? "Android" : /Mac/.test(ua) ? "Mac" : /Windows/.test(ua) ? "Windows" : /CrOS/.test(ua) ? "ChromeOS" : "Linux";
  // 用 includes 不用正则：正则里的「\/」后面跟斜杠，词表的扫描脚本会把这一行剩下的当成注释
  const has = (x: string) => ua.includes(x);
  const browser = has("Edg/") ? "Edge" : has("Firefox/") ? "Firefox" : has("OPR/") ? "Opera" : has("Chrome/") ? "Chrome" : has("Safari/") ? "Safari" : t("浏览器");
  return t("{os} 上的 {browser}", { os, browser });
}

/** 取消了、等太久：浏览器给的是 NotAllowedError；别的（这台设备不支持、已经建过）另算 */
const why = (e: unknown): "cancel" | "other" => (e instanceof DOMException && (e.name === "NotAllowedError" || e.name === "AbortError") ? "cancel" : "other");

export type PasskeyResult = { ok: true; recovery: string[] } | { ok: false; why: "cancel" | "none" | "other"; message?: string };
/** 演示用的一组恢复码 */
export const DEMO_RECOVERY = ["7KQ2M-9XD4H", "TPW3R-A6CEN", "B8FJ5-LZUY2", "QH4VS-G7MK9", "D3XN6-RW8PT", "J9CA2-E5LBF", "M6YU7-K4HZQ", "S2GR8-V3DNX"];
let recovery: string[] | null = null;
/** 刚建好第一把通行密钥时服务器给的那组恢复码（只给这一次，恢复码那一页显示它） */
export const recoveryCodes = (): string[] => recovery ?? DEMO_RECOVERY;

/** 创建第一把通行密钥：浏览器弹系统的窗口（navigator.credentials.create），成功以后服务器回一组恢复码，并且已经登录 */
export async function createPasskey(): Promise<PasskeyResult> {
  if (MOCK) {
    await sleep(STILL ? 0 : 1400);
    return WEB_ST === "failed" ? { ok: false, why: "cancel" } : { ok: true, recovery: DEMO_RECOVERY };
  }
  if (!navigator.credentials || !window.PublicKeyCredential) return { ok: false, why: "none" };
  const start = await call("/auth/passkey/register/start");
  if (start.status !== 200) return { ok: false, why: "other", message: said(start) };
  let credential: Json;
  try {
    credential = await createCredential(obj(start).options);
  } catch (e) {
    return { ok: false, why: why(e), message: e instanceof Error ? e.message : undefined };
  }
  const fin = await call("/auth/passkey/register/finish", { ticket: obj(start).ticket, credential, name: deviceName() });
  if (fin.status !== 200) return { ok: false, why: "other", message: said(fin) };
  recovery = (obj(fin).recovery as string[]) ?? [];
  return { ok: true, recovery };
}

/** 这台设备有没有能直接用的屏幕锁（指纹、面容、系统密码）；没有的话要用手机扫码或安全密钥 */
export async function hasPlatformKey(): Promise<boolean> {
  try {
    return (await window.PublicKeyCredential?.isUserVerifyingPlatformAuthenticatorAvailable?.()) ?? true;
  } catch {
    return true;
  }
}

/* ---------------- 访问密码 ---------------- */

/** 认领以后设访问密码（开了 CAPTAE_ALLOW_PASSWORD=1 才有）。设好就已经登录 */
export async function setupPassword(password: string): Promise<{ ok: true } | { ok: false; message: string }> {
  if (MOCK) return { ok: true };
  const r = await call("/auth/password/setup", { password });
  return r.status === 200 ? { ok: true } : { ok: false, message: said(r) };
}

/* ---------------- 代理 ---------------- */

/** 测试代理的结果。ok：读到了一条 YouTube 公开视频；connect：连不上（why 是连不上的那台）；verify：连上了，YouTube 还是要验证 */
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

/** 服务器回的测试结果里地点是「国家代码 · 城市」的原样（JP · Tokyo）：国家代码按界面的语言换成名字（日本 · Tokyo） */
export function placed<T>(r: T): T {
  const x = r as { country?: string; city?: string; place?: string };
  if (!x || typeof x !== "object" || !x.country) return r;
  let name = x.country;
  try {
    name = new Intl.DisplayNames([lang()], { type: "region" }).of(x.country) ?? x.country;
  } catch {
    // 不认识的代码照原样
  }
  return { ...r, place: [name, x.city].filter(Boolean).join(" · ") };
}

export async function testProxy(url: string): Promise<ProxyResult> {
  if (MOCK) {
    await sleep(STILL ? 0 : 1800);
    const host = url.replace(/^.*@/, "").replace(/^\w+:\/\//, "").replace(/\/$/, "");
    if (WEB_ST === "bad" || WEB_ST === "connect") return { st: "connect", why: host };
    if (WEB_ST === "verify") return { st: "verify", ip: "198.51.100.42", place: "美国 · 阿什本", datacenter: true };
    return { st: "ok", ip: "203.0.113.24", place: "日本 · 东京", ms: 1800 };
  }
  const r = await call("/api/proxy_test", { url });
  if (r.status !== 200 || !r.data || typeof r.data !== "object") return { st: "connect", why: said(r) };
  return placed(r.data as ProxyResult);
}

/** 把填的代理存进设置（第一次打开的第三步点「继续」时）。空的不存 */
export async function saveProxy(url: string): Promise<{ ok: true } | { ok: false; message: string }> {
  if (MOCK || !url.trim()) return { ok: true };
  const r = await call("/api/set_settings", { patch: { proxyMode: "manual", proxyUrl: url.trim() } });
  return r.status === 200 ? { ok: true } : { ok: false, message: said(r) };
}

/* ---------------- 登录 ---------------- */

export type LoginResult = { ok: true } | { ok: false; why: "cancel" | "wrong" | "locked"; wait?: number };
/** 用通行密钥登录（navigator.credentials.get） */
export async function loginPasskey(): Promise<LoginResult> {
  if (MOCK) {
    await sleep(STILL ? 0 : 1200);
    return WEB_ST === "failed" ? { ok: false, why: "cancel" } : { ok: true };
  }
  if (!navigator.credentials || !window.PublicKeyCredential) return { ok: false, why: "wrong" };
  const start = await call("/auth/passkey/login/start");
  if (start.status === 429) return { ok: false, why: "locked", wait: num(obj(start).wait) ?? 60 };
  if (start.status !== 200) return { ok: false, why: "wrong" };
  let credential: Json;
  try {
    const cred = await navigator.credentials.get({ publicKey: requestOptions((obj(start).options as Json).publicKey) });
    if (!cred) return { ok: false, why: "cancel" };
    credential = credentialJson(cred);
  } catch {
    return { ok: false, why: "cancel" };
  }
  const fin = await call("/auth/passkey/login/finish", { ticket: obj(start).ticket, credential });
  if (fin.status === 200) return { ok: true };
  return fin.status === 429 ? { ok: false, why: "locked", wait: num(obj(fin).wait) ?? 60 } : { ok: false, why: "wrong", wait: num(obj(fin).wait) };
}
/** 用恢复码、访问密码登录 */
export async function loginSecret(kind: "recovery" | "password", value: string): Promise<LoginResult> {
  if (MOCK) {
    await sleep(STILL ? 0 : 500);
    return WEB_ST === "wrong" ? { ok: false, why: "wrong" } : WEB_ST === "locked" ? { ok: false, why: "locked", wait: 60 } : { ok: true };
  }
  const r = kind === "recovery" ? await call("/auth/recovery", { code: value }) : await call("/auth/password/login", { password: value });
  if (r.status === 200) return { ok: true };
  // 这一次输错把这个来源锁上了（wait）：下一次要等
  if (r.status === 429 || num(obj(r).wait)) return { ok: false, why: "locked", wait: num(obj(r).wait) ?? 60 };
  return { ok: false, why: "wrong" };
}

/* ---------------- 浏览器插件来连接 ---------------- */

/** 来连接的浏览器插件：演示里是写死的；正式的从网址里来（/connect?challenge=…&browser=…&os=…&version=…，插件打开这一页时带上） */
export const DEMO_EXTENSION = { browser: "Chrome", os: "Mac", version: "1.0.0" };
const clip = (v: string | null, d: string) => (v ?? d).replace(/[^\w .()-]/g, "").slice(0, 40) || d;
export function connecting(): { browser: string; os: string; version: string; challenge: string } {
  if (MOCK) return { ...DEMO_EXTENSION, challenge: "" };
  return { browser: clip(q.get("browser"), "Chrome"), os: clip(q.get("os"), "?"), version: clip(q.get("version"), ""), challenge: q.get("challenge") ?? "" };
}
/** 演示用的配对码 */
export const DEMO_PAIR = "K7M-2QX";
/** 这一次连接的配对码（和插件面板上显示的是同一个，主人核对一样了再点「允许」）。问服务器要：用 http 的局域网地址打开时页面里没有 crypto.subtle，自己算不了。
 *  null：网址里的挑战值不对（不是从插件里打开的、链接被截断了） */
export async function pairCode(): Promise<string | null> {
  if (MOCK) return WEB_ST === "bad" ? null : DEMO_PAIR;
  const r = await call("/api/ext_pair", { challenge: connecting().challenge });
  const code = obj(r).code;
  return r.status === 200 && typeof code === "string" ? code : null;
}
/** 主人点了「允许」：服务器记下来，插件随后拿自己的验证值来取令牌 */
export async function approveExtension(): Promise<{ ok: true } | { ok: false; message: string }> {
  if (MOCK) return { ok: true };
  const r = await call("/api/ext_approve", connecting());
  return r.status === 200 ? { ok: true } : { ok: false, message: said(r) };
}
/** 主人点了「不允许」：告诉服务器，插件那头马上知道，不用等到超时。没说成也不要紧（插件等十分钟自己停） */
export async function denyExtension(): Promise<void> {
  if (MOCK) return;
  await call("/api/ext_deny", { challenge: connecting().challenge });
}
