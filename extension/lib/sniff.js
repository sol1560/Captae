/* 判断一个网络请求是不是值得下载的媒体，以及解析 M3U8 清晰度。
 * 只看响应头和链接，不改请求，也不读正文（M3U8 除外，要读列表才知道有哪些清晰度）。 */

import { tr, decimal } from './i18n.js';

const VIDEO_EXT = ['mp4', 'm4v', 'webm', 'mov', 'mkv', 'flv', 'avi', 'ogv'];
const AUDIO_EXT = ['mp3', 'm4a', 'aac', 'flac', 'wav', 'ogg', 'oga', 'opus'];
const IMAGE_EXT = ['jpg', 'jpeg', 'png', 'webp', 'avif', 'gif'];
const HLS_EXT = ['m3u8'];
/* 分片和分段清单：单独下载没有意义，由 M3U8 或整页下载负责 */
const SKIP_EXT = ['ts', 'm4s', 'mpd', 'key', 'vtt', 'srt'];
/* 这些站点的视频是切成很多段的直链，交给 yt-dlp 按整页下载更稳，嗅探到的分段不列出来 */
const SEGMENT_HOSTS = [/googlevideo\.com$/, /bilivideo\.(com|cn)$/, /akamaized\.net$/, /douyinvod\.com$/, /(^|\.)zjcdn\.com$/, /tiktokcdn/, /twimg\.com$/, /cdninstagram\.com$/, /fbcdn\.net$/, /vimeocdn\.com$/];

/* 这些网站整页交给 yt-dlp（和桌面端 detect.rs 的规则一致） */
export const PAGE_SITES = [
  { re: /^https?:\/\/(www\.|m\.)?youtube\.com\/(watch|shorts\/)|^https?:\/\/youtu\.be\//, site: 'YouTube' },
  // B 站从海外访问会跳到带语言前缀的地址：bilibili.com/zh-Hans/video/…（2026-11-24 实测）
  { re: /^https?:\/\/(www\.|m\.)?bilibili\.com\/([a-z]{2}(-[A-Za-z]{2,4})?\/)?(video|bangumi)\/|^https?:\/\/b23\.tv\//, site: '哔哩哔哩' },
  { re: /^https?:\/\/(www\.)?douyin\.com\/(video|note)\/|^https?:\/\/v\.douyin\.com\//, site: '抖音' },
  // 作者可以空着（插件在推荐流里只知道视频编号：tiktok.com/@/video/<编号>，yt-dlp 认）
  { re: /^https?:\/\/(www\.)?tiktok\.com\/@[^/]*\/video\//, site: 'TikTok' },
  { re: /^https?:\/\/(www\.)?(x|twitter)\.com\/[^/]+\/status\//, site: 'X' },
  { re: /^https?:\/\/(www\.)?instagram\.com\/(p|reel|reels)\//, site: 'Instagram' },
  { re: /^https?:\/\/(www\.)?threads\.(com|net)\/(@[^/]+\/post|t)\/[\w-]{5,}/, site: 'Threads' },
  { re: /^https?:\/\/(www\.)?vimeo\.com\/\d+/, site: 'Vimeo' },
  { re: /^https?:\/\/(www\.|web\.|m\.)?facebook\.com\/(reel\/\d|watch\/?\?v=\d|[^/]+\/videos\/\d)/, site: 'Facebook' },
  /* 大陆以外 xiaohongshu.com 会跳到 rednote.com；桌面端 detect.rs 的 canonical 会把链接换回 xiaohongshu.com 再交给 yt-dlp */
  { re: /^https?:\/\/(www\.)?(xiaohongshu|rednote)\.com\/(explore|discovery\/item)\//, site: '小红书' },
];

export function pageSite(url) {
  const hit = PAGE_SITES.find(s => s.re.test(url || ''));
  return hit ? hit.site : null;
}

/* 交给 Captae 之前把网址理顺：带语言前缀的 B 站地址下载引擎不认（只读得到标题、没有清晰度），去掉前缀 */
export function canonicalPage(url) {
  try {
    const u = new URL(url);
    if (/(^|\.)bilibili\.com$/.test(u.hostname)) {
      const p = u.pathname.replace(/^\/[a-z]{2}(?:-[A-Za-z]{2,4})?(?=\/(?:video|bangumi)\/)/, '');
      if (p !== u.pathname) {
        u.pathname = p;
        return u.href;
      }
    }
  } catch { /* 不是网址，原样返回 */ }
  return url;
}

export function extOf(url) {
  try {
    const p = new URL(url).pathname.toLowerCase();
    const m = p.match(/\.([a-z0-9]{2,5})$/);
    return m ? m[1] : '';
  } catch { return ''; }
}

export function fileName(url) {
  try {
    const p = decodeURIComponent(new URL(url).pathname);
    return p.split('/').filter(Boolean).pop() || new URL(url).hostname;
  } catch { return url; }
}

/* 请求 → {kind, ext} 或 null。kind: video / audio / image / hls */
export function classify({ url, type, contentType, length, status }) {
  if (status && status >= 400) return null;
  if (!/^https?:/.test(url)) return null;
  let host = '';
  try { host = new URL(url).hostname; } catch { return null; }
  const ext = extOf(url);
  const ct = (contentType || '').split(';')[0].trim().toLowerCase();
  if (SKIP_EXT.includes(ext) || ct === 'video/mp2t' || ct === 'video/iso.segment' || ct === 'application/dash+xml') return null;
  if (HLS_EXT.includes(ext) || ct === 'application/vnd.apple.mpegurl' || ct === 'application/x-mpegurl' || ct === 'audio/mpegurl') {
    return { kind: 'hls', ext: 'm3u8' };
  }
  if (SEGMENT_HOSTS.some(r => r.test(host))) return null;
  if (VIDEO_EXT.includes(ext) || ct.startsWith('video/')) {
    // 很小的视频一般是网站的动图、占位，没意义
    if (length && length < 300 * 1024) return null;
    return { kind: 'video', ext: VIDEO_EXT.includes(ext) ? ext : (ct.split('/')[1] || 'mp4').replace('quicktime', 'mov') };
  }
  if (AUDIO_EXT.includes(ext) || ct.startsWith('audio/')) {
    if (length && length < 200 * 1024) return null;
    return { kind: 'audio', ext: AUDIO_EXT.includes(ext) ? ext : (ct.split('/')[1] || 'mp3').replace('mpeg', 'mp3') };
  }
  if (type === 'image' || type === 'main_frame') {
    if (!(IMAGE_EXT.includes(ext) || ct.startsWith('image/'))) return null;
    // 只收大图：图标、头像、缩略图太多了，列出来反而找不到要的
    if (!length || length < 120 * 1024) return null;
    if (ct === 'image/svg+xml') return null;
    return { kind: 'image', ext: IMAGE_EXT.includes(ext) ? ext.replace('jpeg', 'jpg') : (ct.split('/')[1] || 'jpg').replace('jpeg', 'jpg') };
  }
  return null;
}

/* 下下来是花的 HLS：网站自己加了私有加密（不是标准的 EXT-X-KEY，下载引擎解不了），认出来就不列，返回是哪一家（'cctv'），不是就是 ''。
 *
 * 央视网（tv.cctv.com，GitHub issue #20，2026-12-17 实测《就是要跑》第 1 集）：网页播放器放的是视频信息接口（vdn.apps.cntv.cn/api/getHttpVideoInfo.do）
 * 给的 manifest.hls_h5e_url，dh5.cntv.cdn20.com/asp/h5e/hls/main/…/main.m3u8，主列表有 270p、360p、720p 两路；同一个接口还给 /asp/enc/hls/、/asp/enc2/hls/ 两种，清晰度一样。
 * 这三种的子列表都是普通的 VOD 列表（0.ts、1.ts…，没有 EXT-X-KEY、没有私有标签），分片是普通的 TS，H.264 的 SPS / PPS 是好的（读得出 1280×720），
 * 但画面数据被打乱了（网页播放器自己解开再放，它的统计请求里自称 HTML5_VOD_DRM_PLAYER；没看到单独的 .wasm 请求）：
 * ffmpeg 直接解一个分片，几乎每一帧都报 "error while decoding MB"，解出来是灰底马赛克。连 270p 那一路也一样。
 * 改之前插件把这几路列成 720p（推荐）、360p、270p，交给 Captae 自己的 HLS 下载器拼起来，就是 issue 里说的「视频是花的」。
 * 不加密的只有接口的 hls_url，hls.cntv.cdn20.com/asp/hls/main/…，只有 270p（解码零错误），yt-dlp 读网页链接用的就是它。
 * 解开等于绕开网站的保护（docs/DESIGN.md 第 5 节），不做；插件不列这几种，网页上的菜单按网页交给 Captae，说明一句。
 * 认法：主机名里有 cntv、cctv 这一段（dh5.cntv.cdn20.com、dhls.cntv.cdn20.com、dhls2.cntv.cdn20.com，换别的 CDN 也是 *.cntv.*），
 * 路径以 /asp/h5e/、/asp/enc/、/asp/enc2/ 开头（不加密的是 /asp/hls/） */
export function scrambledHls(url) {
  let u;
  try { u = new URL(url); } catch { return ''; }
  if (!/(^|\.)(cntv|cctv)\./i.test(u.hostname)) return '';
  return /^\/asp\/(?:h5e|enc\d*)\//i.test(u.pathname) ? 'cctv' : '';
}

/* M3U8 文本 → 主列表的清晰度，或者分段列表的总时长 */
export function parseM3U8(text, base) {
  // 太长的行不看（MAX_LINE）：正常的列表没有这么长的行
  const lines = text.split(/\r?\n/).filter(s => s.length <= MAX_LINE).map(s => s.trim()).filter(Boolean);
  if (!lines[0] || !lines[0].startsWith('#EXTM3U')) return null;
  const variants = [];
  let duration = 0, live = true, encrypted = false;
  /* 声音单独放在另一个列表里的组（EXT-X-MEDIA TYPE=AUDIO 带 URI）：直接下某一路画面会没有声音 */
  const audioGroups = new Set();
  for (const l of lines) if (l.startsWith('#EXT-X-MEDIA:')) { const a = attrs(l.slice(13)); if (a.TYPE === 'AUDIO' && a.URI && a['GROUP-ID']) audioGroups.add(a['GROUP-ID']); }
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    if (l.startsWith('#EXT-X-STREAM-INF:')) {
      const a = attrs(l.slice(18));
      const uri = lines[i + 1] && !lines[i + 1].startsWith('#') ? lines[i + 1] : null;
      if (!uri) continue;
      // 清晰度按短边叫：竖屏的 1080x1920 是 1080p，不是 1920p（和桌面端 hls.rs、probe.rs 一样）
      const [rw, rh] = a.RESOLUTION ? a.RESOLUTION.split('x').map(Number) : [0, 0];
      const h = rw && rh ? Math.min(rw, rh) : (rh || 0);
      const bw = +(a['AVERAGE-BANDWIDTH'] || a.BANDWIDTH) || 0;
      variants.push({ p: h ? `${h}p` : `${Math.round(bw / 1000)} kbps`, h, bw, uri: new URL(uri, base).href, audio: !!(a.AUDIO && audioGroups.has(a.AUDIO)) });
    }
    if (l.startsWith('#EXTINF:')) duration += parseFloat(l.slice(8)) || 0;
    if (l.startsWith('#EXT-X-ENDLIST')) live = false;
    if (l.startsWith('#EXT-X-KEY:') && !/METHOD=NONE/.test(l)) encrypted = true;
  }
  if (variants.length) {
    variants.sort((a, b) => b.h - a.h || b.bw - a.bw);
    /* 同一个清晰度只留码率最高的一路 */
    const seen = new Set();
    return { master: true, variants: variants.filter(v => !seen.has(v.p) && seen.add(v.p)) };
  }
  return { master: false, duration, live, encrypted };
}

/* `KEY="value",KEY2=value` 形式的属性列表。从左到右走一遍（和桌面端 hls.rs 的 attrs 一样）：
 * 原来用 /([A-Z0-9-]+)=(…)/g，在一长串没有「=」的大写字母上每个位置都要往后试到头，行长翻一倍时间翻四倍，
 * 几 MB 的一行能让后台卡死（2026-10 安全扫描 F12）。太长的行（MAX_LINE）parseM3U8 直接不看 */
function attrs(s) {
  const out = {};
  const n = s.length;
  let i = 0;
  while (i < n) {
    const eq = s.indexOf('=', i);
    if (eq < 0) break;
    const k = s.slice(i, eq).trim();
    let v, j = eq + 1;
    if (s[j] === '"') {
      const end = s.indexOf('"', j + 1);
      v = s.slice(j + 1, end < 0 ? n : end);
      j = end < 0 ? n : end + 1;
    } else {
      const end = s.indexOf(',', j);
      v = s.slice(j, end < 0 ? n : end);
      j = end < 0 ? n : end;
    }
    while (j < n && (s[j] === ',' || s[j] === ' ')) j++;
    if (k && k.length <= 64 && /^[A-Z0-9-]+$/.test(k)) out[k] = v;
    i = j;
  }
  return out;
}

/* 列表里一行最多看多长（带签名的地址实际 1–3 KB）、后台读列表正文最多读多少 */
const MAX_LINE = 8192;
export const MAX_LIST_BYTES = 4 * 1024 * 1024;

/* ---------------- 后台自己去读列表时，带不带登录状态、读不读（2026-10 安全扫描 F10） ---------------- */

/* 主机名（URL.hostname）是不是这台电脑自己或内网里的：回环、私网、链路本地（含云平台的元数据地址）、运营商级 NAT，
 * localhost、.local、.internal、.lan、.home.arpa，不带点的名字。只看写明的，插件里解析不了域名。和桌面端 net.rs 的 is_internal_host 一个意思 */
export function isInternalHost(hostname) {
  let h = String(hostname || '').toLowerCase().replace(/\.$/, '');
  // 十进制、十六进制、缺段写法的 IPv4（2130706433、0x7f.1）：照网址的规矩理成点分的再看
  try { h = new URL(`http://${h}/`).hostname; } catch { return true; }
  const v4 = s => {
    const p = s.split('.').map(Number);
    if (p.length !== 4 || p.some(x => !Number.isInteger(x) || x < 0 || x > 255)) return null;
    const [a, b] = p;
    return a === 0 || a === 10 || a === 127 || (a === 100 && b >= 64 && b <= 127) || (a === 169 && b === 254) || (a === 172 && b >= 16 && b <= 31)
      || (a === 192 && b === 168) || (a === 192 && b === 0 && p[2] === 0) || a >= 224;
  };
  if (h.startsWith('[')) {
    const ip = h.slice(1, -1);
    if (ip === '::' || ip === '::1') return true;
    // 映射、兼容 IPv4 的（::ffff:7f00:1、::7f00:1）：按里面的 IPv4 算
    const m = ip.match(/^::(?:ffff:)?([0-9a-f]{1,4}):([0-9a-f]{1,4})$/);
    if (m) {
      const hi = parseInt(m[1], 16), lo = parseInt(m[2], 16);
      return v4(`${hi >> 8}.${hi & 255}.${lo >> 8}.${lo & 255}`) === true;
    }
    const first = parseInt(ip.split(':')[0] || '0', 16);
    return (first & 0xfe00) === 0xfc00 || (first & 0xffc0) === 0xfe80 || (first & 0xffc0) === 0xfec0 || (first & 0xff00) === 0xff00;
  }
  const ip = v4(h);
  if (ip !== null) return ip;
  return !h.includes('.') || /\.(localhost|local|localdomain|internal|lan|home\.arpa)$/.test(h);
}

/* 两个主机是不是同一个网站：一样，或者一个是另一个的子域名（先去掉开头的 www.、m.）。
 * 故意从严，不按「最后两段一样」算：evil.github.io 和 victim.github.io、evil.co.uk 和 bank.co.uk 不是一家。
 * 认不出是一家时只是不带登录状态，列表照样读 */
function sameSite(a, b) {
  const base = h => h.toLowerCase().replace(/^(www|m)\./, '');
  a = base(a); b = base(b);
  return !!a && !!b && (a === b || a.endsWith('.' + b) || b.endsWith('.' + a));
}

const hostOf = u => { try { const x = new URL(u); return /^https?:$/.test(x.protocol) ? x.hostname : ''; } catch { return ''; } };

/* 交给 Captae 的请求头里的 Referer（防盗链要看它）：照浏览器自己的做法给（strict-origin-when-cross-origin）。
 * 同一个源给完整的网页地址，去掉 # 后面那段；别的源只给「协议://主机/」；从 https 的网页去读 http 的地址不给。
 * 原来一律给标签页的完整地址（连 # 后面的），等于把用户正在看的网页的完整地址告诉了页面里写的任何一个媒体地址（2026-10 安全扫描 F2 的后半条）。
 * 返回请求头对象：{ Referer } 或者 {} */
export function refererFor(pageUrl, targetUrl) {
  let p, t;
  try { p = new URL(pageUrl); t = new URL(targetUrl); } catch { return {}; }
  if (!/^https?:$/.test(p.protocol) || !/^https?:$/.test(t.protocol)) return {};
  if (p.protocol === 'https:' && t.protocol === 'http:') return {};
  if (p.origin === t.origin) { p.hash = ''; p.username = ''; p.password = ''; return { Referer: p.href }; }
  return { Referer: p.origin + '/' };
}

/* 嗅探到的列表（url），后台再读一次时带不带登录状态。initiator：发起那次请求的页面或框架（webRequest 的 initiator）。
 * 和它同一个网站才带（这种请求网页自己本来就带着 cookie）；别的网站发起的不带：
 * 插件有所有网站的权限，带上的话恶意网页、广告框架能借插件带着用户的登录状态去请求任何网站 */
export function listCreds(url, initiator) {
  const h = hostOf(url), from = hostOf(initiator);
  return h && from && sameSite(h, from) ? 'include' : 'omit';
}

/* 列表里写的清晰度地址（uri）读不读、带不带登录状态。null：不读（不是 http(s)，或者列表在外网、这个地址却指到内网和本机）。
 * 和列表同一个网站、列表本身带了登录状态才带 */
export function variantCreds(uri, listUrl, listCreds) {
  const h = hostOf(uri), lh = hostOf(listUrl);
  if (!h || !lh) return null;
  if (isInternalHost(h) && !isInternalHost(lh)) return null;
  return listCreds === 'include' && sameSite(h, lh) && isInternalHost(h) === isInternalHost(lh) && (!isInternalHost(h) || h === lh) ? 'include' : 'omit';
}

/* 复制的文字里能下载的那条链接：一整段就是链接，或者 App「分享」复制出来的一小段文字（500 字以内、里面正好一条链接，
 * 抖音网页版「分享 › 复制链接」复制出来的就是这种）。规则和 Captae 的 detect.rs extract_links、clipboard.rs is_media_link 一样。没有是 '' */
export function mediaLinkIn(text) {
  const t = (text || '').trim();
  if (!t || t.length > 2000) return '';
  // 一整段就是一条干净的链接（没有空白、http(s):// 开头、没有中文标点）原样就是它；否则从里面取（App 分享出来的一小段文字）
  const cjk = /[\u3000-\u303f\uff00-\uff65\u2018-\u201f\u2026]/;
  const valid = x => { try { return new URL(x).hostname.includes('.'); } catch { return false; } };
  let u = '';
  if (!/\s/.test(t) && /^https?:\/\//i.test(t) && !cjk.test(t)) u = valid(t) ? t : '';
  else {
    if (/\s/.test(t) && [...t].length > 500) return '';
    const L = [];
    for (const m of t.matchAll(/https?:\/\/[A-Za-z0-9\-._~:/?#[\]@!$&'()*+,;=%]+/gi)) {
      let x = m[0].replace(/[.,;:!?'"\])]+$/, '');
      if ((x.match(/\(/g) || []).length > (x.match(/\)/g) || []).length && m[0].slice(x.length).startsWith(')')) x += ')';
      if (valid(x) && !L.includes(x)) L.push(x);
    }
    if (L.length !== 1) return '';
    u = L[0];
  }
  if (!u) return '';
  if (pageSite(u)) return u;
  const ext = extOf(u);
  return VIDEO_EXT.includes(ext) || AUDIO_EXT.includes(ext) || HLS_EXT.includes(ext) ? u : '';
}
export const isMediaLink = text => !!mediaLinkIn(text);

export function clock(sec) {
  if (!sec || !isFinite(sec)) return '';
  sec = Math.round(sec);
  const h = Math.floor(sec / 3600), m = Math.floor(sec % 3600 / 60), s = sec % 60;
  return h ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}` : `${m}:${String(s).padStart(2, '0')}`;
}

/* 按码率和时长估算大小（字节） */
export function estBytes(bw, sec) {
  return bw && sec ? Math.round(bw / 8 * sec) : 0;
}

export function mbText(bytes) {
  if (!bytes) return '';
  if (bytes >= 1e9) return tr('约{size} GB', { size: decimal(bytes / 1e9, 1) });
  if (bytes >= 1e6) return tr('约{size} MB', { size: Math.round(bytes / 1e6) });
  return tr('约{size} KB', { size: Math.max(1, Math.round(bytes / 1e3)) });
}
