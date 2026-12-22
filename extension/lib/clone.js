/* 复刻整站：用 Chrome 的调试接口（CDP，chrome.debugger）把打开网页时浏览器真拿到的每一份响应原样录下来，交给 Captae（docs/DESIGN.md 第 8 节「复刻整站」）。
 * 在后台（background.js）里运行，网页部件（content.js 的 cloneSite）只管卡片。
 *
 * - 开一个录制窗口，在里面打开网页（开头那些请求要从头录），自动从头滚到尾再滚回来（懒加载的、滚到才取的文件），等网络安静下来；
 *   选了「也录链接到的同站网页」时，按第一页上链接出现的顺序一页一页打开（最多 30 页）。录完关掉窗口，回到原来的标签页。
 *   录制窗口是看得见、在最前面的：藏在后台的标签页不画画面，懒加载、滚动触发的内容出不来。
 * - 录到的：每个请求的方法、网址、请求体（只存 hash，回放时按它挑）、状态码、Content-Type、跳转去哪、响应原文（`Network.getResponseBody`，浏览器真拿到的那一份，
 *   POST、GraphQL 的返回也有）。不录：data:、blob:、插件自己的请求，WebSocket，超过 50 MB 的响应（视频之类，Captae 本来就能单独下）。总量到 1 GB 自动停下保存。
 *   录的时候绕过网站自己的 Service Worker；缓存照常用（关掉缓存时每个请求都带 no-cache，Cloudflare 会给人机验证页），从缓存拿的响应体也读得到。
 * - 边录边交：每个响应拿到就经插件宿主分块写进 Captae 的暂存文件夹（`files/<主机>/<路径>`），内存里只留清单；每页录完再存一份定格版（content.js 跑 lib/snapshot.js）
 *   和整页截图；最后写清单 `captae-site.json`，让 Captae 放进素材库（web.rs），回放见 crates/captae-core/src/site.rs。
 * - 录制时浏览器顶上会出现 Chrome 的横条「“Captae”已开始调试此浏览器」，录完就消失。用户点了横条上的「取消」、关掉录制窗口：当成「停止并保存」。
 * - 暂存只在用户点「取消」、或者什么都没录到时删。录完以后放进素材库没成（录的几分钟里 Captae 退出了、更新重启了……）暂存留着，
 *   卡片给「打开 Captae 并放进素材库」（retry 重发 web-import）、「不要了」（discard）；没人管的一天以后由宿主删。 */
import { tr } from './i18n.js';

const MAX_PAGES = 30;
const MAX_BODY = 50e6;
const MAX_TOTAL = 1e9;
const TEXT_CHUNK = 1e6;   // 一块多少个字（一个汉字 UTF-8 三个字节，宿主一条消息最多 8 MB）
const B64_CHUNK = 6e6;    // base64 一块多少个字符（4 的倍数）
/* 同站网页里不跟的：登录、退出、注册、退订、删除这类会改账号状态的，购物车、账号设置，和下载文件、图片。
 * 路径和参数一起看：退出写在参数里的也拦（MediaWiki 的 Special:UserLogout、phpBB 的 ucp.php?mode=logout、?action=logout）；链接文字另看 SKIP_TEXT */
const SKIP_LINK = /(log|sign)[-_]?(out|off)|(log|sign)[-_]?(in|up)(?![a-z])|unsubscribe|delete|remove|deactivate|\/(register|cart|checkout|account|settings|wp-admin|wp-login\.php|cdn-cgi)(?![a-z])/i;
const SKIP_TEXT = /(log|sign)\s*(out|off)|unsubscribe|delete|remove|deactivate|退出|登出|注销|退订|删除|移除|ログアウト|로그아웃/i;
const SKIP_EXT = /\.(pdf|zip|rar|7z|gz|tgz|dmg|exe|msi|pkg|deb|apk|ipa|iso|mp4|mov|webm|mkv|mp3|wav|flac|m4a|png|jpe?g|gif|webp|avif|svg|ico|xml|rss|atom|json|txt|csv|xlsx?|docx?|pptx?)$/i;
const EXT_OF = {
  'text/html': '.html', 'application/xhtml+xml': '.html', 'text/css': '.css', 'text/javascript': '.js', 'application/javascript': '.js', 'application/x-javascript': '.js',
  'application/json': '.json', 'text/plain': '.txt', 'text/xml': '.xml', 'application/xml': '.xml', 'image/png': '.png', 'image/jpeg': '.jpg', 'image/webp': '.webp',
  'image/gif': '.gif', 'image/avif': '.avif', 'image/svg+xml': '.svg', 'image/x-icon': '.ico', 'image/vnd.microsoft.icon': '.ico', 'font/woff2': '.woff2', 'font/woff': '.woff',
  'font/ttf': '.ttf', 'font/otf': '.otf', 'application/font-woff2': '.woff2', 'video/mp4': '.mp4', 'video/webm': '.webm', 'audio/mpeg': '.mp3', 'application/wasm': '.wasm',
};

const sleep = ms => new Promise(r => setTimeout(r, ms));
const stripHash = u => { try { const x = new URL(u); x.hash = ''; return x.href; } catch { return u; } };
/** 字符串的短 hash（FNV-1a，十六进制 8 位）：同一路径不同参数的文件名区分开 */
function fnv(s) {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 0x01000193); }
  return (h >>> 0).toString(16).padStart(8, '0');
}
async function sha256(bytes) {
  const d = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return [...d].map(x => x.toString(16).padStart(2, '0')).join('');
}
function b64bytes(s) {
  const t = atob(s);
  const b = new Uint8Array(t.length);
  for (let i = 0; i < t.length; i++) b[i] = t.charCodeAt(i);
  return b;
}
/* Windows 的保留设备名：带扩展名也算（nul.js、aux.css、con/），看第一个点前面那段，和 crates/captae-core/src/util.rs 的 reserved_name 一样 */
const RESERVED = /^(con|prn|aux|nul|conin\$|conout\$|com[1-9¹²³]|lpt[1-9¹²³])$/i;
/** 路径里的一段 → 三个系统都能用的名字（文件可能拷到 Windows 上）。回放、AI 复刻都按清单里记的这个名字找文件 */
function SAFE(s) {
  const t = s.replace(/[<>:"\\|?*\u0000-\u001f]/g, '_').replace(/^\.+$/, '_').replace(/[. ]+$/, '_').slice(0, 100);
  return RESERVED.test(t.split('.')[0].trimEnd()) ? '_' + t : t;
}
function decodeSeg(s) { try { return decodeURIComponent(s); } catch { return s; } }
/** 交给宿主、写进文件的字符串先去掉孤立的代理项（截在 emoji 中间的、网页标题本身就带的）：JSON 里会写成 \ud83d 这种转义，Captae 读不了 */
const well = s => String(s ?? '').toWellFormed();
/** 按码点截到 n 个字，不切开代理对 */
function cut(s, n) {
  let out = '', k = 0;
  for (const ch of well(s)) { if (k++ >= n) break; out += ch; }
  return out;
}
/** JSON.stringify，里面的字符串都先 toWellFormed */
const wellJson = v => JSON.stringify(v, (k, x) => (typeof x === 'string' ? x.toWellFormed() : x));

/** 网址 → 文件夹里的路径：files/<主机>/<路径>。没有扩展名的（/docs、/）放成 <路径>/index<按类型的扩展名>，
 *  带参数的文件名后面加参数的 hash；三个系统都不许的字符换掉（文件可能拷到 Windows 上）；重名加 -2、-3 */
function filePath(u, mime, used) {
  const x = new URL(u);
  const segs = x.pathname.split('/').map(decodeSeg).map(SAFE);
  let last = segs.pop() || '';
  let ext = (last.match(/\.[a-z0-9]{1,8}$/i) || [])[0] || '';
  if (!last) last = 'index';
  else if (ext) last = last.slice(0, -ext.length) || '_';
  else { segs.push(last); last = 'index'; }
  if (!ext) ext = EXT_OF[mime] || '.bin';
  if (x.search) last += '__' + fnv(x.search);
  const base = ['files', SAFE(x.host.replace(/:/g, '_')), ...segs.filter(Boolean)].join('/') + '/' + last;
  let p = base + ext;
  for (let n = 2; used.has(p); n++) p = `${base}-${n}${ext}`;
  used.add(p);
  return p;
}

/** 同站网页里这个链接要不要跳过：路径加参数（解码后）、链接文字 */
export function skipLink(x, text = '') {
  const path = decodeSeg(x.pathname + x.search);
  return SKIP_LINK.test(path) || SKIP_EXT.test(x.pathname) || (!!text && SKIP_TEXT.test(text));
}

/** 是不是人机验证页：Cloudflare 的验证页有 window._cf_chl_opt，标题是「Just a moment…」「请稍候…」这类、页面里有 challenge-platform 的脚本 */
const CHALLENGE = `(() => !!window._cf_chl_opt || !!document.querySelector('#challenge-form, #challenge-stage, #cf-challenge-running')
  || (/just a moment|请稍候|attention required|checking your browser|verify you are human|one more step/i.test(document.title || '')
      && !!document.querySelector('script[src*="/cdn-cgi/challenge-platform/"], iframe[src*="challenges.cloudflare.com"]')))()`;

/** 在录制的网页里跑：从头滚到尾（每屏停一下，最多 25 屏、14 秒，只滚到开始时的高度，无限滚动的网页不会越滚越长），在底下停一会儿，再滚回顶上 */
const SCROLL = `(async () => {
  const se = document.scrollingElement || document.documentElement, h0 = se.scrollHeight, vh = innerHeight, t0 = Date.now();
  for (let y = 0, n = 0; y < h0 && n < 25 && Date.now() - t0 < 14000; y += vh * 0.9, n++) { scrollTo(0, y); await new Promise(r => setTimeout(r, 350)); }
  scrollTo(0, h0); await new Promise(r => setTimeout(r, 700));
  scrollTo(0, 0); await new Promise(r => setTimeout(r, 500));
  return se.scrollHeight;
})()`;

/** 响应头按名字找，不分大小写 */
const header = (h, name) => { const k = Object.keys(h || {}).find(k => k.toLowerCase() === name); return k ? String(h[k]) : ''; };
const extra = (r, id) => { if (!r.extra.has(id)) r.extra.set(id, {}); return r.extra.get(id); };

/** 别的域名的响应，网页自己的脚本读不读得到：照浏览器的跨域规矩（Access-Control-Allow-Origin）。'1' 读得到，'0' 读不到，自己域名的是 ''。
 *  调试接口连浏览器替网页加载的（图片、脚本、no-cors 的请求）、网页读不到的内容也给，回放时要照这个来，不然复刻的网站里的脚本能读到用户在别的网站的东西
 *  （2026-12-08 安全扫描 F5，site.rs 的 readable）。main：第一页的源；creds：这个请求带了登录状态，
 *  这时写 * 的不算：那一份是按登录的人给的，网页自己读只能读到没登录的 */
export function readable(main, url, headers, creds) {
  let o = '';
  try { o = new URL(url).origin; } catch { return '0'; }
  if (o === main) return '';
  const ao = header(headers, 'access-control-allow-origin').trim();
  if (ao === '*') return creds ? '0' : '1';
  return ao === main && (!creds || header(headers, 'access-control-allow-credentials').trim() === 'true') ? '1' : '0';
}

/**
 * native(type, payload, timeout)：background.js 里和插件宿主说话的那个函数；webImport(session, kind, meta, launch)：放进素材库（等后台挪完）。
 * 返回 { start, stop, busy }。start 立刻返回，进度和结果用 notify(msg) 发给原来的标签页（content.js 的卡片）：
 *   { t: 'clone-progress', page, pages, files, bytes }、{ t: 'clone-done', id, pages, files, bytes }、{ t: 'clone-failed', e, code }、{ t: 'clone-cancelled' }
 */
export function createCloner({ native, webImport }) {
  let run = null;
  const waiters = new Map();   // CDP 事件名 → [resolve]

  chrome.debugger.onEvent.addListener((src, method, params) => {
    if (!run || src.tabId !== run.recTab) return;
    for (const w of waiters.get(method) || []) w(params);
    waiters.delete(method);
    onNetwork(run, method, params);
  });
  // 用户点了横条上的「取消」、关掉了录制窗口：录到的照样存
  chrome.debugger.onDetach.addListener((src) => {
    if (run && src.tabId === run.recTab) { run.attached = false; if (!run.stop) run.stop = 'save'; }
  });

  const cdp = (method, params = {}) => chrome.debugger.sendCommand({ tabId: run.recTab }, method, params);
  const event = (name, ms) => new Promise((ok, no) => {
    const list = waiters.get(name) || [];
    list.push(ok);
    waiters.set(name, list);
    setTimeout(() => no(new Error('timeout ' + name)), ms);
  });

  function onNetwork(r, method, p) {
    if (method === 'Network.requestWillBeSent') {
      const { requestId, request, redirectResponse } = p;
      // 跳转：上一个网址回的是 3xx，记成一条只有「去哪」的
      const prev = r.pending.get(requestId);
      // 跳回自己的（Chrome 内部的 307：HSTS、绕过 Service Worker 时重发）不记：回放时会转圈
      if (redirectResponse && prev && stripHash(request.url) !== prev.u) r.entries.push({ m: prev.m, u: prev.u, b: prev.b || '', s: redirectResponse.status, t: '', loc: request.url, f: '' });
      if (!r.recording || !/^https?:/i.test(request.url)) { r.pending.delete(requestId); return; }
      r.pending.set(requestId, { m: request.method, u: stripHash(request.url), post: request.postData, parts: request.postDataEntries, hasPost: !!request.hasPostData, at: Date.now() });
      r.lastNet = Date.now();
    } else if (method === 'Network.requestWillBeSentExtraInfo') {
      // 真发出去的请求带没带登录状态（cookie、Authorization）；从缓存里拿的没有这个事件
      const x = extra(r, p.requestId);
      x.creds = x.creds || (p.associatedCookies || []).some(c => !(c.blockedReasons || []).length) || !!header(p.headers, 'authorization');
    } else if (method === 'Network.responseReceivedExtraInfo') {
      extra(r, p.requestId).head = p.headers;
    } else if (method === 'Network.responseReceived') {
      const q = r.pending.get(p.requestId);
      if (!q) return;
      const h = p.response.headers || {};
      q.h = h;
      const ct = Object.keys(h).find(k => k.toLowerCase() === 'content-type');
      q.s = p.response.status;
      q.t = (ct && h[ct]) || p.response.mimeType || '';
      // 206（视频分段读）记下 Content-Range：回放时看录下的是不是完整文件（site.rs 的 ranged）
      const cr = Object.keys(h).find(k => k.toLowerCase() === 'content-range');
      q.cr = (cr && h[cr]) || '';
      q.mime = (p.response.mimeType || q.t.split(';')[0] || '').toLowerCase().trim();
    } else if (method === 'Network.loadingFinished') {
      const q = r.pending.get(p.requestId);
      r.pending.delete(p.requestId);
      r.lastNet = Date.now();
      const x = r.extra.get(p.requestId);
      r.extra.delete(p.requestId);
      if (!q || !q.s) return;
      if (p.encodedDataLength > MAX_BODY) { r.skipped.push({ u: q.u, why: 'too large' }); return; }
      q.cx = readable(new URL(r.start).origin, q.u, { ...q.h, ...(x && x.head) }, !!(x && x.creds));
      const g = grab(r, q, p.requestId).catch(() => {});
      r.grabs.add(g);
      g.finally(() => r.grabs.delete(g));
    } else if (method === 'Network.loadingFailed') {
      r.pending.delete(p.requestId);
      r.extra.delete(p.requestId);
      r.lastNet = Date.now();
    }
  }

  /** 一个响应：取响应体、请求体的 hash，写进暂存文件夹，记进清单 */
  async function grab(r, q, requestId) {
    let body = null;
    try { body = await chrome.debugger.sendCommand({ tabId: r.recTab }, 'Network.getResponseBody', { requestId }); } catch { /* 没有响应体：204、HEAD、取不到的 */ }
    let post = q.post;
    if (q.hasPost && !post && !(q.parts && q.parts.length)) {
      try { post = (await chrome.debugger.sendCommand({ tabId: r.recTab }, 'Network.getRequestPostData', { requestId })).postData; } catch { post = ''; }
    }
    let b = '';
    if (q.parts && q.parts.length) {
      const chunks = q.parts.map(x => (x.bytes ? b64bytes(x.bytes) : new Uint8Array()));
      const all = new Uint8Array(chunks.reduce((n, c) => n + c.length, 0));
      let o = 0;
      for (const c of chunks) { all.set(c, o); o += c.length; }
      if (all.length) b = await sha256(all);
    } else if (post) b = await sha256(new TextEncoder().encode(post));
    const e = { m: q.m, u: q.u, b, s: q.s, t: q.t, loc: '', f: '' };
    if (q.cr) e.cr = q.cr;
    if (q.cx) e.cx = q.cx;
    // 同一个请求（几页共用的脚本、样式、图片）只存第一次的那一份：回放时也是按第一份回。
    // 别的域名的，网页读得到和读不到的各存一份：先当图片加载、后来又用 fetch 读的，回放时都给得出
    const key = `${q.m} ${q.u} ${b} ${q.cx || ''}`;
    if (r.keys.has(key)) return;
    r.keys.add(key);
    if (body && (body.body || '').length && !r.stop) {
      const size = body.base64Encoded ? body.body.length * 0.75 : body.body.length;
      if (r.bytes + size > MAX_TOTAL) { r.stop = r.stop || 'save'; r.full = true; }
      else {
        // 文字内容由浏览器解成了字符串，存的是它的 UTF-8：Content-Type 的 charset 跟着改成 utf-8（原来是 GBK、latin1 的照样显示对）
        if (!body.base64Encoded && /^(text\/|application\/(json|javascript|x-javascript|xml|xhtml\+xml)|image\/svg)/i.test(q.mime || '')) e.t = `${q.mime}; charset=utf-8`;
        const f = filePath(q.u, q.mime, r.used);
        try {
          await upload(r.session, f, body.body, body.base64Encoded);
          e.f = f;
          r.files++;
          r.bytes += size;
        } catch { /* 写不进去（路径和已有的文件夹冲突之类）：只记这一条请求 */ }
      }
    }
    r.entries.push(e);
  }

  /** 经宿主分块写进暂存文件夹；同一个文件的几块一块写完再写下一块。文字不在代理对中间切开，每块再 toWellFormed */
  async function upload(session, path, data, b64) {
    const step = b64 ? B64_CHUNK : TEXT_CHUNK;
    for (let i = 0, k = 0; i < data.length || k === 0; k++) {
      let j = Math.min(data.length, i + step);
      if (!b64 && j < data.length && /[\uD800-\uDBFF]/.test(data[j - 1])) j--;
      const part = data.slice(i, j);
      await native('web-put', { session, path, [b64 ? 'b64' : 'text']: b64 ? part : part.toWellFormed(), append: k > 0 }, 60000);
      i = j;
    }
  }

  /** 网络安静下来：quiet 毫秒里没有新请求、也没有还在等的（一直不结束的长连接不算，最多等 max） */
  async function idle(r, quiet = 1200, max = 12000) {
    const t0 = Date.now();
    while (Date.now() - t0 < max && !r.stop) {
      const busy = [...r.pending.values()].some(q => Date.now() - q.at < 8000);
      if (!busy && Date.now() - (r.lastNet || 0) > quiet) return;
      await sleep(200);
    }
  }

  async function settleGrabs(r) {
    const t0 = Date.now();
    while (r.grabs.size && Date.now() - t0 < 60000) await sleep(150);
  }

  /** 同站网页：同一个源的链接，去掉 # 后面，按出现的顺序，不要登录、退出、删除、下载文件这类（路径加参数、链接文字都看）。links：[[地址, 文字]] */
  function pickLinks(start, links) {
    const origin = new URL(start).origin, seen = new Set([stripHash(start)]), out = [];
    for (const l of links) {
      const [h, text] = Array.isArray(l) ? l : [l, ''];
      let x;
      try { x = new URL(h); } catch { continue; }
      if (x.origin !== origin || !/^https?:$/.test(x.protocol)) continue;
      x.hash = '';
      const u = x.href;
      if (seen.has(u) || skipLink(x, text)) continue;
      seen.add(u);
      out.push(u);
      if (out.length >= MAX_PAGES - 1) break;
    }
    return out;
  }

  async function shot(full) {
    if (!full) return (await cdp('Page.captureScreenshot', { format: 'jpeg', quality: 82 })).data;
    const m = await cdp('Page.getLayoutMetrics');
    const w = (m.cssLayoutViewport || m.layoutViewport).clientWidth;
    const h = Math.min((m.cssContentSize || m.contentSize).height, 16000);
    return (await cdp('Page.captureScreenshot', { format: 'jpeg', quality: 70, captureBeyondViewport: true, clip: { x: 0, y: 0, width: w, height: h, scale: 1 } })).data;
  }

  /** 录制窗口里是不是人机验证页（Cloudflare 的「Just a moment…」「请稍候…」） */
  async function challenged() {
    const v = await cdp('Runtime.evaluate', { expression: CHALLENGE, returnByValue: true }).catch(() => null);
    return !!(v && v.result && v.result.value);
  }
  /** 连上调试接口，打开要用的几块 */
  async function setupCdp(r) {
    try {
      await chrome.debugger.attach({ tabId: r.recTab }, '1.3');
    } catch {
      // 最常见的是这个浏览器正开着开发者工具连在这个窗口上，或者别的插件在调试
      throw new Error(tr('Chrome 不让 Captae 录制：关掉开发者工具和别的调试插件再试一次。'));
    }
    r.attached = true;
    await cdp('Network.enable', { maxTotalBufferSize: 400e6, maxResourceBufferSize: 60e6, maxPostDataSize: 1e6 });
    // 不关缓存：关了以后每个请求（包括打开网页那一个）都带 Cache-Control: no-cache，平常浏览不会这样。
    // 从缓存里拿的响应 getResponseBody 照样读得到原文。绕过网站自己的 Service Worker：它从自己的缓存回的响应不一定有原文
    await cdp('Network.setBypassServiceWorker', { bypass: true }).catch(() => {});
    await cdp('Page.enable');
  }
  /** 过人机验证：先断开调试接口（让验证在普通窗口里进行，不让网站看到调试连接），重新打开这一页，等用户完成验证
   *  （Cloudflare 的自动检查也常常过一会儿自己就过了），最多 2 分钟；过了以后网站给了通行的 cookie，再连上从头录这一页。
   *  判断还在不在验证页用网页部件看（断开以后没法用调试接口） */
  async function passChallenge(r) {
    r.verify = true;
    try {
      if (r.attached) { r.attached = false; await chrome.debugger.detach({ tabId: r.recTab }).catch(() => {}); }
      await chrome.windows.update(r.recWin, { focused: true }).catch(() => {});
      await chrome.tabs.reload(r.recTab).catch(() => {});
      const t0 = Date.now();
      let passed = false;
      while (Date.now() - t0 < 120000 && !r.stop) {
        await sleep(1000);
        const v = await chrome.tabs.sendMessage(r.recTab, { t: 'clone-challenge' }).catch(() => null);
        if (v && !v.challenged && v.ready) { passed = true; break; }
      }
      if (!r.stop) await setupCdp(r);
      return passed;
    } finally {
      r.verify = false;
    }
  }

  async function recordPage(r, url, n, retried = false) {
    const tag = 'p' + String(n).padStart(2, '0');
    const mark = r.entries.length;
    r.recording = true;
    const loaded = event('Page.loadEventFired', 30000).catch(() => {});
    await cdp('Page.navigate', { url });
    await loaded;
    await idle(r, 1000, 10000);
    if (r.stop) return null;
    // 人机验证页不录：等用户（或者 Cloudflare 自己）过了验证，这一页从头再录一遍
    if (await challenged()) {
      r.recording = false;
      await settleGrabs(r);
      if (retried || !(await passChallenge(r))) {
        if (r.stop) return null;
        throw Object.assign(new Error(tr('网站要人机验证，两分钟内没有完成，所以没有录下来。')), { code: 'CLONE_CHALLENGE' });
      }
      r.entries.length = mark;
      r.keys = new Set(r.entries.map(e => `${e.m} ${e.u} ${e.b} ${e.cx || ''}`));
      return recordPage(r, url, n, true);
    }
    await cdp('Runtime.evaluate', { expression: SCROLL, awaitPromise: true, returnByValue: true, timeout: 25000 }).catch(() => {});
    await idle(r, 1200, 12000);
    r.recording = false;
    await settleGrabs(r);
    const info = (await cdp('Runtime.evaluate', {
      expression: `({ title: document.title, url: location.href, links: [...document.querySelectorAll('a[href]')].map(a => [a.href, (a.innerText || a.textContent || a.title || '').trim().slice(0, 80)]), text: (document.querySelector('article, main') || document.body || {}).innerText || '' })`,
      returnByValue: true,
    }).catch(() => null))?.result?.value || { title: '', url, links: [], text: '' };
    const page = { url: info.url || url, title: (info.title || '').trim(), snapshot: '', shot: '', outline: '' };
    if (n === 1) {
      r.info = info;
      try { await upload(r.session, 'thumb.jpg', await shot(false), true); } catch { /* 没有缩略图 */ }
    }
    // 定格版：交给录制窗口里的网页部件跑存网页（lib/snapshot.js），它自己经宿主写进同一个暂存文件夹
    if (!r.stop) {
      try {
        const s = await chrome.tabs.sendMessage(r.recTab, { t: 'clone-snap', session: r.session, path: `snapshots/${tag}.html`, outline: `outline/${tag}.json` });
        if (s && s.ok) page.snapshot = `snapshots/${tag}.html`;
        if (s && s.outline) page.outline = `outline/${tag}.json`;
      } catch { /* 这一页没有定格版 */ }
    }
    if (!r.stop) {
      try { await upload(r.session, `shots/${tag}.jpg`, await shot(true), true); page.shot = `shots/${tag}.jpg`; } catch { /* 没有整页截图 */ }
    }
    return page;
  }

  async function main(r, notify) {
    const src = await chrome.tabs.get(r.srcTab);
    const srcWin = await chrome.windows.get(src.windowId);
    r.start = stripHash(src.url);
    // 录制窗口和原窗口一样大（网页按这个宽度排版）；不指定位置：Chrome 要求窗口至少一半在屏幕里，屏幕小、窗口贴边时指定了会被拒，拒了就让 Chrome 自己定大小
    let win;
    try {
      win = await chrome.windows.create({ url: 'about:blank', focused: true, type: 'normal', width: srcWin.width || 1280, height: srcWin.height || 900 })
        .catch(() => chrome.windows.create({ url: 'about:blank', focused: true, type: 'normal' }));
    } catch {
      throw new Error(tr('录制窗口没能打开。'));
    }
    r.recWin = win.id;
    r.recTab = win.tabs[0].id;
    let timer = 0;
    try {
      await setupCdp(r);
      timer = setInterval(() => notify({ t: 'clone-progress', page: r.page, pages: r.list.length, files: r.files, bytes: r.bytes, verify: !!r.verify }), 600);
      r.list = [r.start];
      for (let i = 0; i < r.list.length && !r.stop; i++) {
        r.page = i + 1;
        let p = null;
        // 停下、取消时调试连接断开了，正在进行的那一步会报错：不算失败。第一页以后的页没录成（人机验证没过之类）跳过这一页，前面录到的照样存
        try { p = await recordPage(r, r.list[i], i + 1); } catch (e) {
          if (r.stop) { /* 停下、取消 */ } else if (i === 0) throw e;
          else r.skipped.push({ u: r.list[i], why: e.code || e.message || 'failed' });
        }
        // 跳转到了已经录过的页（/old → /about.html）：跳转那一条已经记下了，这一页不再算一页
        if (p && !r.pages.some(x => stripHash(x.url) === stripHash(p.url))) r.pages.push(p);
        if (i === 0 && r.scope === 'site' && r.info) r.list.push(...pickLinks(r.start, r.info.links));
      }
    } finally {
      clearInterval(timer);
      if (r.attached) await chrome.debugger.detach({ tabId: r.recTab }).catch(() => {});
      await chrome.windows.remove(r.recWin).catch(() => {});
      await chrome.windows.update(src.windowId, { focused: true }).catch(() => {});
      await chrome.tabs.update(r.srcTab, { active: true }).catch(() => {});
    }
    if (r.stop === 'cancel') {
      await settleGrabs(r);
      await native('web-cancel', { session: r.session }).catch(() => {});
      return null;
    }
    await settleGrabs(r);
    if (!r.pages.length || !r.entries.some(e => e.f)) throw new Error(tr('什么都没录到：网页没打开，或者录制窗口一开始就被关掉了。'));
    // 收尾：写清单、放进素材库。从这里起失败了暂存都留着（卡片给重试），见 finish
    const title = cut(r.pages[0].title || src.title || new URL(r.start).host, 300);
    const manifest = { version: 1, origin: new URL(r.start).origin, start: r.start, title, pages: r.pages, entries: r.entries, skipped: r.skipped, recordedAt: new Date().toISOString() };
    const desc = cut((r.info?.text || '').replace(/\s+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim(), 2000);
    const job = { session: r.session, manifest: wellJson(manifest), uploaded: false, at: Date.now(),
      meta: { title, url: r.start, name: title, desc, pages: r.pages.length }, stats: { pages: r.pages.length, files: r.files, bytes: r.bytes, full: !!r.full } };
    jobs.set(job.session, job);
    return finish(job);
  }

  /* ---------- 收尾和重试 ----------
   * 清单写进暂存、让 Captae 放进素材库（webImport：桌面端先回话、后台挪文件，这里每秒问一次，挪得再久也不算失败）。
   * 失败了暂存不删：没交完的记在内存里（清单还没写进去时要重写），清单写进去了另记一份在 storage.local（后台被 Chrome 停掉再起来也能重试）。 */
  const jobs = new Map();
  const KEPT = 'cloneKept';
  async function keep(job) {
    const all = (await chrome.storage.local.get(KEPT))[KEPT] || {};
    for (const [k, v] of Object.entries(all)) if (Date.now() - (v.at || 0) > 864e5) delete all[k];
    all[job.session] = { meta: job.meta, stats: job.stats, at: job.at };
    await chrome.storage.local.set({ [KEPT]: all });
  }
  async function forget(session) {
    jobs.delete(session);
    const all = (await chrome.storage.local.get(KEPT))[KEPT] || {};
    if (all[session]) { delete all[session]; await chrome.storage.local.set({ [KEPT]: all }); }
  }
  async function finish(job, launch = false) {
    try {
      if (!job.uploaded) {
        await upload(job.session, 'captae-site.json', job.manifest, false);
        job.uploaded = true;
        await keep(job).catch(() => {});
      }
      const res = await webImport(job.session, 'site', job.meta, launch);
      await forget(job.session).catch(() => {});
      return { id: res.id, ...job.stats };
    } catch (e) {
      throw Object.assign(e instanceof Error ? e : new Error(String(e)), { keep: true });
    }
  }

  return {
    busy: () => !!run,
    /** 录制窗口里的网页部件交来的定格版、大纲收不收：正在录的这一次、录制的那个标签页、这两种文件，加起来不超过上限 */
    accepts(tabId, session, path, size) {
      const r = run;
      if (!r || r.recTab == null || tabId !== r.recTab || session !== r.session || !/^(snapshots\/p\d+\.html|outline\/p\d+\.json)$/.test(path)) return false;
      r.aside = (r.aside || 0) + size;
      if (r.aside > MAX_TOTAL) throw new Error('too big');
      return true;
    },
    /** 开始复刻 srcTab 正在看的网页。scope：'page' 只这一页，'site' 也录链接到的同站网页 */
    start({ srcTab, scope, notify }) {
      if (run) throw Object.assign(new Error(tr('已经在复刻一个网站了，等它录完再开始新的。')), { code: 'CLONE_BUSY' });
      const r = run = { session: crypto.randomUUID(), srcTab, scope, stop: null, recording: false, attached: false, pending: new Map(), extra: new Map(), grabs: new Set(),
        entries: [], skipped: [], used: new Set(), keys: new Set(), pages: [], list: [], page: 0, files: 0, bytes: 0, lastNet: 0, info: null };
      main(r, notify).then(
        v => notify(v ? { t: 'clone-done', ...v } : { t: 'clone-cancelled' }),
        async e => {
          // 录完了、放进素材库没成：暂存留着，卡片说清楚、给重试
          if (e.keep) return notify({ t: 'clone-failed', e: e.message, code: e.code, retry: r.session, pages: r.pages.length, files: r.files, bytes: r.bytes });
          // 录的时候就失败了（录制窗口打不开、人机验证没过、什么都没录到）：没有能放进素材库的，删掉暂存。
          // 先等还在写的块写完（不然后到的块又把文件夹建回来；宿主那边取消以后也不再写）
          r.stop = r.stop || 'fail';
          await settleGrabs(r);
          await native('web-cancel', { session: r.session }).catch(() => {});
          notify({ t: 'clone-failed', e: e.message, code: e.code });
        },
      ).finally(() => { if (run === r) run = null; });
    },
    /** 卡片上的「打开 Captae 并放进素材库」：再交一次（Captae 没开就打开它）。返回和 clone-done 一样的 { id, pages, files, bytes, full } */
    async retry(session) {
      let job = jobs.get(session);
      if (!job) {
        const kept = ((await chrome.storage.local.get(KEPT))[KEPT] || {})[session];
        if (!kept) throw new Error(tr('录到的东西已经不在了，再复刻一次吧。'));
        job = { session, uploaded: true, ...kept };
        jobs.set(session, job);
      }
      try { return await finish(job, true); } catch (e) { delete e.keep; throw e; }
    },
    /** 卡片上的「不要了」：删掉留着的暂存 */
    async discard(session) {
      await forget(session).catch(() => {});
      await native('web-cancel', { session }).catch(() => {});
      return true;
    },
    /** how：'save' 停止并保存录到的，'cancel' 不要了 */
    stop(how) {
      if (!run) return;
      run.stop = how === 'cancel' ? 'cancel' : (run.stop || 'save');
      // 取消：马上断开、关窗；停止并保存：等这一步做完（还在取的响应体要取完）
      if (run.stop === 'cancel' && run.attached) { run.attached = false; chrome.debugger.detach({ tabId: run.recTab }).catch(() => {}); }
    },
  };
}
