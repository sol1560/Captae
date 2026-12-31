// 输入框里的链接识别：粘贴后马上告诉用户这是什么、会怎么下。只用来显示，真正的判断在后端（detect.rs）。
import { t, tAny } from "@/i18n";
import { host } from "./format";

export type LinkKind = "page" | "hls" | "file";
export type Detected = {
  /** 补全了 https:// 的网址，加任务时用它 */
  url: string;
  host: string;
  kind: LinkKind;
  /** 「YouTube 视频」「MP4 文件」（按当前语言，detect 时生成） */
  label: string;
  /** 一句说明：会怎么下 */
  note: string;
  /** 站点代号，给 SiteIcon 用 */
  site?: string;
  /** 这一次还不支持，不让提交 */
  unsupported?: boolean;
  /** 微信视频号的分享链接：第一次下之前要看一遍说明（会用元宝账号、画质是预览档） */
  channels?: boolean;
};

/** [域名, 显示名, 站点代号]。显示名是存下来的原文（中文站点名在 i18n/sites.ts 里标了），显示时 tAny */
const SITES: [string, string, string][] = [
  ["youtube.com", "YouTube", "youtube"],
  ["youtu.be", "YouTube", "youtube"],
  ["bilibili.com", "哔哩哔哩", "bilibili"],
  ["b23.tv", "哔哩哔哩", "bilibili"],
  ["douyin.com", "抖音", "douyin"],
  ["tiktok.com", "TikTok", "tiktok"],
  ["x.com", "X", "x"],
  ["twitter.com", "X", "x"],
  ["instagram.com", "Instagram", "instagram"],
  ["threads.com", "Threads", "threads"],
  ["threads.net", "Threads", "threads"],
  ["vimeo.com", "Vimeo", "vimeo"],
  ["xiaohongshu.com", "小红书", "xiaohongshu"],
  ["rednote.com", "小红书", "xiaohongshu"],
  ["weibo.com", "微博", "weibo"],
];

const NAMES: Record<string, string> = Object.fromEntries(SITES.map(([, n, k]) => [k, n]));

function siteOf(h: string) {
  return SITES.find(([d]) => h === d || h.endsWith("." + d));
}

/** 用户常常复制不带 https:// 的地址（youtube.com/watch?v=…），这里补上。不像网址时返回 null */
export function normalizeUrl(input: string): string | null {
  const s = input.trim();
  if (!s || /\s/.test(s)) return null;
  const full = /^[a-z][a-z0-9+.-]*:\/\//i.test(s) ? s : /^[\w-]+(\.[\w-]+)+([/:?#]|$)/.test(s) ? "https://" + s : null;
  if (!full) return null;
  try {
    const u = new URL(full);
    if (!/^(https?|ftp):$/.test(u.protocol) || !u.hostname.includes(".")) return null;
    return full;
  } catch {
    return null;
  }
}

/** 视频号的地址：分享链接 weixin.qq.com/sph/…，网页版 channels.weixin.qq.com（和 core 的 errors::is_wechat_channels 一致） */
const isChannels = (u: URL) =>
  u.hostname === "channels.weixin.qq.com" || u.hostname.endsWith(".channels.weixin.qq.com") || (u.hostname === "weixin.qq.com" && u.pathname.startsWith("/sph/"));

export function detect(input: string): Detected | null {
  const url = normalizeUrl(input);
  if (!url) return null;
  const u = new URL(url);
  const h = u.hostname.replace(/^www\./, "");
  const p = u.pathname.toLowerCase();
  // 视频号：只认分享链接 weixin.qq.com/sph/…（借元宝的登录解析，core channels.rs）；channels.weixin.qq.com 的网页版地址拿不到视频
  if (isChannels(u))
    return u.hostname === "weixin.qq.com" && u.pathname.length > 5
      ? { url, host: h, kind: "page", label: t("微信视频号"), note: t("用你登录的腾讯元宝解析，画质是预览档"), channels: true }
      : { url, host: h, kind: "page", label: t("微信视频号"), note: t("只认分享出来的链接（weixin.qq.com/sph/…）"), unsupported: true };
  const s = siteOf(h);
  if (s) return { url, host: h, kind: "page", label: t("{site} 视频", { site: tAny(s[1]) }), note: t("会自动选最清晰的版本"), site: s[2] };
  if (p.endsWith(".m3u8")) return { url, host: h, kind: "hls", label: t("在线视频（M3U8）"), note: t("读到以后可以选清晰度，下完存成 MP4") };
  const m = p.match(/\.(mp4|mov|webm|mkv|mp3|m4a|flac|wav|png|jpe?g|webp|avif|gif)$/);
  // X 的图片：格式写在参数里，路径没有扩展名（和后端 detect.rs 的 x_image_ext 一样）
  // 旧的写法把尺寸接在扩展名后面（….jpg:large）
  const xi = h === "pbs.twimg.com" ? (p.match(/^\/media\/[\w-]+\.(jpe?g|png|webp|avif|gif)(?::\w+)?$/) ?? (/^\/media\/[\w-]+(?::\w+)?$/.test(p) ? (u.searchParams.get("format") ?? "").match(/^(jpe?g|png|webp|avif|gif)$/i) : null)) : null;
  if (m ?? xi) return { url, host: h, kind: "file", label: t("{fmt} 文件", { fmt: (m ?? xi)![1].toUpperCase() }), note: t("直接下载，暂停后可以继续") };
  return { url, host: h, kind: "page", label: t("网页"), note: t("会找出网页里的视频") };
}

/** 直播间的链接（和后端 live.rs 的 maybe 一样）：抖音、哔哩哔哩的直播间。抖音的短链、个人主页要联网才知道是哪个直播间，也算（抖音别的都不能订阅） */
export function isRoom(input: string): boolean {
  const url = normalizeUrl(input);
  if (!url) return false;
  const u = new URL(url);
  if (u.hostname === "live.douyin.com" || u.hostname === "live.bilibili.com") return /^\/(h5\/|blanc\/)?\d+/.test(u.pathname);
  return u.hostname === "v.douyin.com" || (/(^|\.)douyin\.com$/.test(u.hostname) && u.pathname.startsWith("/user/"));
}

/** 一段文字里的链接（抖音、小红书、B 站、快手、微博这些 App 的「分享」复制出来的是「3.85 复制打开抖音，看看【某某的作品】… https://v.douyin.com/abc/ …」）。
 *  规则和后端 detect.rs 的 extract_links 一样：只认 http(s)://，链接到第一个空白或全角字符为止，去掉结尾的英文标点；重复的只留一个。
 *  一个 http 链接都没有、整段本身像链接（youtube.com/watch?v=… 不带 https://）时返回它自己 */
export function extractLinks(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(/https?:\/\/[A-Za-z0-9\-._~:/?#[\]@!$&'()*+,;=%]+/gi)) {
    let u = m[0].replace(/[.,;:!?'"\])]+$/, "");
    // 括号是配对的（维基百科的 …_(film)）时把右括号还回去
    if ((u.match(/\(/g) ?? []).length > (u.match(/\)/g) ?? []).length && m[0].slice(u.length).startsWith(")")) u += ")";
    if (normalizeUrl(u) && !out.includes(u)) out.push(u);
  }
  if (!out.length) {
    const one = text.trim();
    if (normalizeUrl(one)) out.push(one);
  }
  return out;
}

/** 用户给的一段文字里要下载的链接：一整段就是一条干净的链接（没有空白、http(s):// 开头、没有中文标点）时原样就是它（路径里本来有中文的不截断）；
 *  否则从里面取（extractLinks）。和后端 detect.rs 的 pick_links、插件 sniff.js 的 mediaLinkIn 同一个规则 */
const CJK_PUNCT = /[\u3000-\u303f\uff00-\uff65\u2018-\u201f\u2026]/;
export function pickLinks(text: string): string[] {
  const t = text.trim();
  if (t && !/\s/.test(t) && /^https?:\/\//i.test(t) && !CJK_PUNCT.test(t)) return normalizeUrl(t) ? [t] : [];
  return extractLinks(t);
}

/** 链接里带的开始时间（秒）：YouTube 的 t= / start=（83、83s、1m23s、1h2m3s）、B 站的 t=83.5、Vimeo 等 #t=1m23s。没有或者是 0 时 null。
 *  只认平台视频页（上面那张表里的网站）：直链、M3U8 上的 t= 常是时间戳、start= 常是字节偏移；超过一天的也不算 */
export function linkTime(url: string): number | null {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  if (!siteOf(u.hostname.replace(/^www\./, "")) && !/(^|\.)vimeo\.com$/.test(u.hostname)) return null;
  const raw = u.searchParams.get("t") ?? u.searchParams.get("start") ?? new URLSearchParams(u.hash.slice(1)).get("t");
  if (!raw) return null;
  let s: number | null = null;
  if (/^\d+(\.\d+)?s?$/.test(raw)) s = parseFloat(raw);
  else {
    const m = raw.match(/^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s)?$/);
    if (m && (m[1] || m[2] || m[3])) s = (+(m[1] ?? 0)) * 3600 + (+(m[2] ?? 0)) * 60 + +(m[3] ?? 0);
  }
  return s && s > 0 && s < 86400 ? Math.floor(s) : null;
}

/** 后端 errors.rs 的 site_name 认得、上面那张表里没有的网站（只给 siteLabel 用：不改输入框的识别和网站图标） */
const MORE: [string, string][] = [
  ["iesdouyin.com", "抖音"],
  ["fb.watch", "Facebook"],
  ["facebook.com", "Facebook"],
  ["twitch.tv", "Twitch"],
  ["weibo.cn", "微博"],
  ["xhslink.com", "小红书"],
  ["rednote.com", "小红书"],
  ["kuaishou.com", "快手"],
  ["reddit.com", "Reddit"],
  ["soundcloud.com", "SoundCloud"],
  ["dailymotion.com", "Dailymotion"],
  ["weixin.qq.com", "微信"],
  ["v.qq.com", "腾讯视频"],
  ["iqiyi.com", "爱奇艺"],
  ["youku.com", "优酷"],
  ["nicovideo.jp", "niconico"],
  ["ixigua.com", "西瓜视频"],
  ["zhihu.com", "知乎"],
  ["acfun.cn", "AcFun"],
  ["mgtv.com", "芒果TV"],
  ["music.163.com", "网易云音乐"],
  ["ximalaya.com", "喜马拉雅"],
  ["patreon.com", "Patreon"],
  ["flickr.com", "Flickr"],
  ["pixiv.net", "pixiv"],
  ["9gag.com", "9GAG"],
  ["imgur.com", "Imgur"],
  ["lemon8-app.com", "Lemon8"],
];

/** 任务来自哪个网站：「YouTube」「哔哩哔哩」「芒果TV」，不认识的显示域名。
 *  返回的是存下来的原文（判断「是不是 YouTube」用它），显示时 tAny(…)。
 *  named：后端在失败信息里给的名字（Failure.site，和那句说法用的是同一个），有就用它。
 *  先按域名认、再按站点代号：后端给抖音的代号是 tiktok（和 TikTok 共用图标），先看代号会在读取时显示成「TikTok」 */
export function siteLabel(plat: string | null | undefined, url: string, named?: string | null): string {
  if (named) return named;
  const h = host(url);
  const s = siteOf(h);
  if (s) return s[1];
  if (plat && NAMES[plat]) return NAMES[plat];
  const m = MORE.find(([d]) => h === d || h.endsWith("." + d));
  return m ? m[1] : h;
}
