// 演示后端：网页版多出来的命令。结构见 src/web/types.ts，和真后端（crates/captae-server/src/cmds.rs）回的是同一个形状。
// 只在网址带 &web 时装上（mock.ts 最后把这张表排到最前面），排在前面所以能盖掉桌面端同名的命令。
//
// 网址参数（和 ?mock&web 一起用）：
//   &store=r2        存储是对象存储（Cloudflare R2）；不带是服务器上的本地盘（/data）
//   &srv=low         空间快满了（还剩 1.8 GB）；&srv=down 连不上服务器
//   &auth=password   登录用的是访问密码（设置里多一行「访问密码」）
//   &deploy=docker|cloudflare   部署在哪（默认 railway），「关于」里「怎么更新」跟着换
//   &upd=available   镜像有新版
//   &cookies=none    服务器上还没有任何网站的登录状态
//   &extdev=none     还没有浏览器插件连到这台服务器
// 素材库：127 号是 HEVC（这台浏览器放不了画面）、126 号的声音是 AC3（放不了声音），看「放不了的编码」怎么说。
import type { ExtDevice, Passkey, Playable, RecoveryStatus, ServerAbout, ServerCookie, ServerStatus } from "@/web/types";
import { libraryHandlers } from "./mock-library";
import type { MockHandler } from "./mock";

const q = new URLSearchParams(location.search);
const T0 = Date.now();
const DAY = 86_400_000;
const MIN = 60_000;
const GB = 1e9;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const DEPLOY = (q.get("deploy") as ServerStatus["deploy"]) || "railway";
const R2 = q.get("store") === "r2";
const LOW = q.get("srv") === "low";

/** 演示里这台服务器的版本（「关于」那一行写的那个）。网页版里 Captae Engine 卡的版本号跟着它（mock-d1.ts） */
export const MOCK_SERVER_VERSION = "1.0.0";

const status = (): ServerStatus => ({
  origin: q.get("origin") || "https://captae.example.com",
  version: MOCK_SERVER_VERSION,
  deploy: DEPLOY,
  storage: R2
    ? { kind: "s3", path: "captae-media", provider: "Cloudflare R2", used: 86.4 * GB, free: null, total: null, scratchFree: 17.2 * GB, files: 130 }
    : { kind: "local", path: "/data", used: LOW ? 126.2 * GB : 86.4 * GB, free: LOW ? 1.8 * GB : 41.6 * GB, total: 128 * GB, files: 130 },
  auth: q.get("auth") === "password" ? "password" : "passkey",
  password: { allowed: q.get("auth") === "password", set: q.get("auth") === "password" },
  uploadMax: 4 * 1024 ** 3,
  // 默认镜像不带语音转文字；&whisper=on 是换成了带它的镜像
  whisper: q.get("whisper") === "on",
});

let passkeys: Passkey[] = [
  { id: "k1", name: "Mac 上的 Chrome", addedAt: T0 - 9 * DAY, lastUsed: T0 - 2 * MIN, current: true },
  { id: "k2", name: "iPhone", addedAt: T0 - 9 * DAY + 20 * MIN, lastUsed: T0 - 2 * DAY, current: false },
  { id: "k3", name: "Windows 上的 Edge", addedAt: T0 - 3 * DAY, lastUsed: null, current: false },
];
let recovery: RecoveryStatus = { left: 7, total: 8, at: T0 - 9 * DAY };

let cookies: ServerCookie[] =
  q.get("cookies") === "none"
    ? []
    : [
        { site: "youtube", name: "YouTube", host: "youtube.com", at: T0 - 2 * DAY, via: "extension", from: "Mac 上的 Chrome", count: 23, expires: T0 + 150 * DAY },
        { site: "bilibili", name: "哔哩哔哩", host: "bilibili.com", at: T0 - 6 * DAY, via: "file", count: 11, expires: T0 + 24 * DAY },
        { site: "x", name: "X", host: "x.com", at: T0 - 20 * DAY, via: "extension", from: "Mac 上的 Chrome", count: 9, expires: T0 - 1 * DAY },
      ];

let devices: ExtDevice[] =
  q.get("extdev") === "none"
    ? []
    : [
        { id: "d1", browser: "Chrome", os: "Mac", version: "1.0.0", addedAt: T0 - 9 * DAY, lastSeen: T0 - 20_000, online: true },
        { id: "d2", browser: "Edge", os: "Windows", version: "1.0.0", addedAt: T0 - 3 * DAY, lastSeen: T0 - 26 * 60 * MIN, online: false },
      ];

/** 服务器看过编码以后的结论：演示里按素材号给 */
const PLAY: Record<number, Playable> = {
  127: { ok: false, why: "video", vcodec: "HEVC", acodec: "AAC" },
  126: { ok: false, why: "audio", vcodec: "H.264", acodec: "AC3" },
};
// eslint-disable-next-line @typescript-eslint/no-explicit-any
const withPlay = (a: any) => (a && typeof a.id === "number" && PLAY[a.id] ? { ...a, play: PLAY[a.id], ...(a.id === 127 ? { fmt: "MKV" } : {}) } : a);

export const webHandlers: Record<string, MockHandler> = {
  // &srv=down：连不上服务器（启动快照就取不到），主区画「连不上 Captae 服务器」
  ...(q.get("srv") === "down"
    ? {
        boot: () => {
          throw new Error("Failed to fetch");
        },
      }
    : {}),
  server_status: () => status(),

  passkey_list: () => passkeys.map((k) => ({ ...k })),
  // 再加一把是两步：先向服务器要创建参数，浏览器弹系统的窗口，交回凭据。演示里没有窗口（options 是 null），等一下就多一把
  passkey_add_start: () => ({ ticket: "demo", options: null }),
  passkey_add_finish: async ({ name }, ctx) => {
    await sleep(ctx.still ? 0 : 1200);
    passkeys = [...passkeys, { id: "k" + (passkeys.length + 1), name: String(name || "这台设备"), addedAt: Date.now(), lastUsed: null, current: false }];
    return passkeys.map((k) => ({ ...k }));
  },
  password_change: () => undefined,
  passkey_remove: ({ id }) => {
    if (passkeys.length <= 1) throw new Error("最后一把通行密钥不能删");
    passkeys = passkeys.filter((k) => k.id !== id);
    return passkeys.map((k) => ({ ...k }));
  },
  recovery_status: () => ({ ...recovery }),
  recovery_regen: async (_a, ctx) => {
    await sleep(ctx.still ? 0 : 400);
    recovery = { left: 8, total: 8, at: Date.now() };
    return { status: { ...recovery }, codes: ["H4QWZ-7MKD2", "PX9LT-3BNFC", "R6VJA-8YEU5", "C2SGM-K7DHX", "N5TBE-4WQ9R", "F8ZKD-2LJ6P", "U3YCH-9AVM7", "W7EXN-5RGT4"] };
  },
  session_logout: () => undefined,

  // 测试代理：出口在哪、能不能读一条 YouTube 公开视频（设置里用；第一次打开那页用的是 web/first/api.ts）。&proxy=connect|verify 看失败的两种
  proxy_test: async ({ url }, ctx) => {
    await sleep(ctx.still ? 0 : 1800);
    const host = String(url || "").replace(/^.*@/, "").replace(/^\w+:\/\//, "").replace(/\/$/, "");
    const mode = q.get("proxy");
    if (mode === "connect") return { st: "connect", why: host };
    // 真后端另外带 country（国家代码）和 city，界面按自己的语言把国家代码换成名字；演示里直接给写好的 place
    if (mode === "verify") return { st: "verify", ip: "198.51.100.42", place: "美国 · 阿什本", datacenter: true };
    return { st: "ok", ip: "203.0.113.24", place: "日本 · 东京", ms: 1800 };
  },

  cookies_list: () => cookies.map((c) => ({ ...c })),
  cookies_remove: ({ site }) => {
    cookies = cookies.filter((c) => c.site !== site);
    return cookies.map((c) => ({ ...c }));
  },
  // 上传 cookies.txt：页面把文件的内容（text）发给服务器，服务器读出里面有哪些网站。演示里只看文件名
  cookies_upload: async ({ name }, ctx) => {
    await sleep(ctx.still ? 0 : 600);
    if (!/\.txt$/i.test(String(name || ""))) throw new Error("这不是 cookies.txt（要 Netscape 格式的文本文件）");
    cookies = [{ site: "instagram", name: "Instagram", host: "instagram.com", at: Date.now(), via: "file", count: 14, expires: Date.now() + 80 * DAY }, ...cookies.filter((c) => c.site !== "instagram")];
    return cookies.map((c) => ({ ...c }));
  },

  server_about: (): ServerAbout => ({
    version: MOCK_SERVER_VERSION,
    image: `ghcr.io/sol1560/captae:${MOCK_SERVER_VERSION}`,
    arch: "linux/arm64",
    latest: q.get("upd") === "available" ? "1.0.1" : null,
    lastCheck: T0 - 47 * MIN,
    deploy: DEPLOY,
  }),
  server_check_update: async (_a, ctx) => {
    await sleep(ctx.still ? 0 : 900);
    return (webHandlers.server_about as () => ServerAbout)();
  },

  ext_devices: () => devices.map((d) => ({ ...d })),
  ext_revoke: ({ id }) => {
    devices = devices.filter((d) => d.id !== id);
    return devices.map((d) => ({ ...d }));
  },

  // 素材库：带上「这台浏览器放不放得了」
  library_get: async (a, ctx) => withPlay(await libraryHandlers.library_get(a, ctx)),
  library_query: async (a, ctx) => {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const r = (await libraryHandlers.library_query(a, ctx)) as any;
    return r && Array.isArray(r.items) ? { ...r, items: r.items.map(withPlay) } : r;
  },
  // 删文件：服务器上没有废纸篓，直接删（和「从素材库移除」一样把这一条去掉）
  library_delete: (a, ctx) => (libraryHandlers.library_trash ?? libraryHandlers.library_remove)(a, ctx),
  // 桌面端才有的几个命令：网页版界面不该再调。演示里留空实现，万一漏了也不会报错
  clip_check: () => undefined,
  extension_status: () => ({ connected: devices.some((d) => d.online), lastSeen: devices[0]?.lastSeen ?? null, version: devices[0]?.version ?? null, browser: "chrome" }),
};
