/* Captae 插件后台：
 * 1. 旁听网络请求，记下每个标签页里出现的视频、声音、大图和 M3U8（只看，不拦）
 * 2. 通过 Native Messaging 和电脑上的 Captae 说话（app.captae.bridge），每分钟打一次招呼
 * 3. 给工具栏面板（popup/，React 构建产物）和网页里的按钮提供数据
 * 4. 下载、读取信息时带上浏览器里这个网站的登录状态（cookies 和 User-Agent），见「登录状态」一节
 * 5. Captae 登录窗口里的「在浏览器里登录」：在浏览器里登录好，把这个网站的 cookies 交回 Captae，见「在浏览器里登录」一节
 * 6. 「我的 Captae 服务器」（1.0）：连到用户自己部署的服务器，下载可以交给它（lib/server.js，见下面「我的 Captae 服务器」一节）
 * 服务进程随时可能被浏览器停掉，标签页数据放在 storage.session 里。
 *
 * 失败的回复：{ok:false, e:一句话, code, fail?, reason?, login?}
 *   code 是宿主层面的（HOST_MISSING 没装 / HOST_BROKEN 装了但宿主起不来 / APP_NOT_RUNNING 没开 / HOST_GONE / TIMEOUT），
 *   或者桌面端分类过的错误码（need_login、drm……，这时 fail 里有 {code, message, raw, action}）。 */
import { createSaves, sizeOf } from './lib/saves.js';
import { classify, parseM3U8, pageSite, canonicalPage, fileName, mediaLinkIn, clock, estBytes, listCreds, variantCreds, isInternalHost, refererFor, scrambledHls, MAX_LIST_BYTES } from './lib/sniff.js';
import { MAX_ITEMS, isWhole, findItem, mergePosts, mergeSmall } from './lib/found.js';
import { tr, tAny, setLang, lang, parseLang, browserLang } from './lib/i18n.js';
import { createCloner } from './lib/clone.js';
import { createServer, isSrvJob, pickDest } from './lib/server.js';
import { DEF, settingsPatch } from './lib/settings.js';

/* chrome.storage.local 只给插件自己的页面和后台用，不让网页里的部件直接读写：里面有下载的去向（dest）、哪些网站不带登录状态（loginOff）、
 * 登录状态交给过哪台服务器（srvGiven）这些只该面板改的东西；网页部件要的几样设置一律经后台的消息拿（get-settings）。
 * Chrome 140 起才关得掉（更早的版本 storage.local 上没有这个方法，或者调了报错）：关不掉时照旧能用，
 * 所以服务器的地址和令牌不靠这一道，另外放在保险箱里（lib/vault.js）。每次服务进程起来都设一次 */
try { chrome.storage.local.setAccessLevel({ accessLevel: 'TRUSTED_CONTEXTS' }).catch(() => {}); } catch { /* 这个浏览器还没有这个接口 */ }

/* 界面语言：跟 Captae 实际用的语言（hello 回复的 lang：设置里选的，跟随系统时是系统语言）。插件里的错误说法、任务记录是 Captae 生成的，
 * 同一种语言才不混。电脑上没有 Captae、从没连上过时用浏览器的界面语言。
 * 记在 storage.local 的 lang 里：网页部件、面板打开时用（get-settings、lang），连不上 Captae 时沿用上次的 */
const langReady = (async () => {
  const { lang: l } = await chrome.storage.local.get('lang');
  await setLang(l || browserLang());
})();
async function syncLang(code) {
  await langReady;
  const l = parseLang(code) || browserLang();
  if (l === lang()) return;
  await setLang(l);
  await chrome.storage.local.set({ lang: l });
  menus();
  broadcastSettings();
  // 工具栏图标的提示也换成新的语言（不等下一次刷新）
  for (const tab of await chrome.tabs.query({})) badge(tab.id);
}

const HOST = 'app.captae.bridge';
const VERSION = chrome.runtime.getManifest().version;

/* ---------------- 标签页数据 ---------------- */
const key = tabId => `tab:${tabId}`;
async function getTab(tabId) {
  const k = key(tabId);
  const v = (await chrome.storage.session.get(k))[k];
  // scrambled：这一页嗅探到过下下来是花的 HLS（lib/sniff.js 的 scrambledHls，央视网是 'cctv'），没列出来，网页上的菜单据此说明一句
  return Object.assign({ url: '', title: '', items: [], small: [], dl: {}, qual: {}, scrambled: '' }, v || {});
}
/* 同一个标签页的写入排队，避免并发请求互相覆盖 */
const locks = new Map();
function withTab(tabId, fn) {
  const prev = locks.get(tabId) || Promise.resolve();
  const next = prev.then(async () => {
    const t = await getTab(tabId);
    const r = await fn(t);
    await chrome.storage.session.set({ [key(tabId)]: t });
    return r;
  }).catch(e => console.warn('captae', e));
  locks.set(tabId, next);
  return next;
}

/* ---------------- 工具栏图标：数量角标；Captae 没开时灰掉并加一个橙点，不显示数量 ---------------- */
/* ok 连着 / off 装了没开 / nohost 没装（找不到宿主清单）/ broken 装了但宿主起不来（reason 说明原因）；
 * 服务进程刚醒来时还不知道（null），先按连着处理，打完招呼再改 */
let conn = null, connReason = '';
const offline = () => conn === 'off' || conn === 'nohost' || conn === 'broken';
async function badge(tabId, t) {
  const n = (t || await getTab(tabId)).items.length;
  try {
    // 提示文字跟界面语言：服务进程刚醒来时先等词表读好
    await langReady;
    await chrome.action.setBadgeText({ tabId, text: !offline() && n ? String(n) : '' });
    await chrome.action.setBadgeBackgroundColor({ tabId, color: '#007aff' });
    await chrome.action.setBadgeTextColor?.({ tabId, color: '#ffffff' });
    await chrome.action.setTitle({ tabId, title: conn === 'nohost' ? tr('Captae：电脑上还没有 Captae') : conn === 'broken' ? tr('Captae：连不上，点开看看怎么修') : conn === 'off' ? tr('Captae：没有打开') : n ? tr('Captae：这个页面有{n}个可以下载', { n }) : tr('Captae：这个页面没有可下载的内容') });
  } catch { /* 标签页已经关了 */ }
}

let offIcon = null;
async function drawOffIcon() {
  const out = {};
  for (const size of [16, 32]) {
    const bmp = await createImageBitmap(await (await fetch(chrome.runtime.getURL(`icons/${size}.png`))).blob());
    const c = new OffscreenCanvas(size, size), g = c.getContext('2d');
    g.globalAlpha = 0.45; g.drawImage(bmp, 0, 0, size, size); g.globalAlpha = 1;
    // 右下角的橙点（第二版的状态色 --warn），外面一圈白边和图标分开
    const r = size * 0.22, x = size - r - size * 0.04, y = size - r - size * 0.04;
    g.beginPath(); g.arc(x, y, r + size * 0.06, 0, Math.PI * 2); g.fillStyle = '#ffffff'; g.fill();
    g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); g.fillStyle = '#c2660a'; g.fill();
    out[size] = g.getImageData(0, 0, size, size);
  }
  return out;
}
async function setConn(c) {
  if (c === conn) return;
  conn = c;
  try {
    if (c === 'ok') await chrome.action.setIcon({ path: { 16: 'icons/16.png', 32: 'icons/32.png' } });
    else await chrome.action.setIcon({ imageData: offIcon || (offIcon = await drawOffIcon()) });
  } catch (e) { console.warn('captae icon', e); }
  for (const tab of await chrome.tabs.query({})) badge(tab.id);
}

/* 换页面就清空（YouTube 这种单页应用切视频也会换网址） */
chrome.tabs.onUpdated.addListener((tabId, info, tab) => {
  if (info.url) {
    withTab(tabId, t => {
      if (t.url && sameDoc(t.url, info.url)) return;
      t.url = info.url; t.title = tab.title || ''; t.items = []; t.small = []; t.dl = {}; t.qual = {}; t.scrambled = '';
      const site = pageSite(info.url);
      if (site && failedNav.get(tabId) !== info.url) t.items.push(pageItem(info.url, tab.title, site));
    }).then(() => badge(tabId));
  }
  if (info.title) {
    withTab(tabId, t => {
      t.title = info.title;
      const p = t.items.find(i => i.src === 'page');
      if (p && !p.named) p.name = cleanTitle(info.title);
    });
  }
});
chrome.tabs.onRemoved.addListener(tabId => chrome.storage.session.remove(key(tabId)));

function sameDoc(a, b) {
  try { const x = new URL(a), y = new URL(b); return x.origin + x.pathname + x.search === y.origin + y.pathname + y.search; } catch { return a === b; }
}
/* 网页标题去掉网站名的尾巴：「… - YouTube」「…_哔哩哔哩_bilibili」 */
function cleanTitle(t) { return (t || '').replace(/\s*[-|–_]\s*(YouTube|哔哩哔哩.*|bilibili.*)$/i, '').trim(); }
/* 还不知道网页标题时，名字先用网站名（lib/sniff.js 的 PAGE_SITES，「哔哩哔哩」「抖音」「小红书」是中文原文）：按界面语言显示，
 * 词表里有它们（content.js 的 SITE_NAMES）。site 字段照旧存原文 */
function pageItem(url, title, site) {
  url = canonicalPage(url);
  return { id: 'page', src: 'page', kind: 'video', name: cleanTitle(title) || tAny(site), url, site, q: true, host: new URL(url).hostname };
}

/* 网页本身没打开（证书错误、被网络拦截、网站回 4xx / 5xx）：不把这一页算成能下载的，工具栏上也不显示数量。
 * 浏览器的事件先后不一定：出错先到就不建页面条目，页面条目先建了就删掉；之后同一个标签页正常打开了再补回来。 */
const failedNav = new Map(); // 标签页 → 出错的网址
function navFailed(tabId, url) {
  failedNav.set(tabId, url);
  withTab(tabId, t => { t.items = t.items.filter(i => i.src !== 'page' && i.src !== 'cover'); }).then(() => badge(tabId));
}
function navOk(tabId, url) {
  if (!failedNav.has(tabId)) return;
  failedNav.delete(tabId);
  const site = pageSite(url);
  if (!site) return;
  withTab(tabId, t => { if (!t.items.some(i => i.src === 'page')) t.items.unshift(pageItem(url, t.title, site)); }).then(() => badge(tabId));
}
chrome.webRequest.onErrorOccurred.addListener(d => {
  // ERR_ABORTED：用户自己停了、或者跳去下载 / 别的应用，不算网页坏了
  if (d.tabId >= 0 && !/ERR_ABORTED/.test(d.error || '')) navFailed(d.tabId, d.url);
}, { urls: ['<all_urls>'], types: ['main_frame'] });

/* ---------------- 嗅探 ---------------- */
chrome.webRequest.onHeadersReceived.addListener(d => {
  if (d.tabId < 0) return;
  if (d.type === 'main_frame') {
    if (d.statusCode >= 400) navFailed(d.tabId, d.url);
    else if (d.statusCode < 300) navOk(d.tabId, d.url);
  }
  const h = Object.fromEntries((d.responseHeaders || []).map(x => [x.name.toLowerCase(), x.value || '']));
  let length = +h['content-length'] || 0;
  const range = h['content-range'];
  if (range && /\/(\d+)$/.test(range)) length = +range.match(/\/(\d+)$/)[1];
  const c = classify({ url: d.url, type: d.type, contentType: h['content-type'], length, status: d.statusCode });
  if (!c) return;
  // 还在跳转的列表地址不收：跳完以后的那个地址会再来一次（后台读列表不跟跳转，见 fetchList）
  if (c.kind === 'hls' && d.statusCode >= 300 && d.statusCode < 400) return;
  onMedia(d.tabId, d.url, c, length, h['content-type'] || '', d.initiator || '');
}, { urls: ['<all_urls>'] }, ['responseHeaders']);

/* 后台自己读一份列表的正文（2026-10 安全扫描 F10、F12 以后的规矩）：
 * - 带不带登录状态由调用方按 lib/sniff.js 的 listCreds / variantCreds 定：插件有所有网站的权限，一律带上的话，
 *   恶意网页能借插件带着用户的登录状态去请求别的网站；
 * - 不跟跳转：嗅探到的已经是跳转完的地址，再跳的话目的地是对方定的（可以是内网、别的网站），读不到就算了，桌面端下载时会自己再读；
 * - 最多读 MAX_LIST_BYTES，不把一个发不完的回应整个读进来。 */
async function fetchList(url, credentials) {
  const r = await fetch(url, { credentials, redirect: 'error' });
  if (+r.headers.get('content-length') > MAX_LIST_BYTES) throw new Error('too big');
  const reader = r.body.getReader();
  const parts = [];
  for (let n = 0; ;) {
    const { done, value } = await reader.read();
    if (done) break;
    n += value.length;
    if (n > MAX_LIST_BYTES) { reader.cancel().catch(() => {}); throw new Error('too big'); }
    parts.push(value);
  }
  return new Blob(parts).text();
}

async function readM3U8(url, initiator) {
  const creds = listCreds(url, initiator);
  const hls = parseM3U8(await fetchList(url, creds), url);
  // 主列表：再读最高清晰度的分段列表拿到时长，按码率估算每一路多大
  if (hls && hls.master && hls.variants.length) {
    // 不是 http(s) 的、列表在外网却指到内网和本机的那几路不要
    hls.variants = hls.variants.filter(v => variantCreds(v.uri, url, creds) !== null);
    try {
      const top0 = hls.variants[0];
      const top = top0 ? parseM3U8(await fetchList(top0.uri, variantCreds(top0.uri, url, creds)), top0.uri) : null;
      if (top && !top.master) {
        hls.duration = top.duration; hls.live = top.live;
        for (const v of hls.variants) v.bytes = estBytes(v.bw, top.duration);
      }
    } catch { /* 读不到就不显示大小 */ }
  }
  return hls;
}

/* 网页部件要后台代它去读一个地址（看大小、取图片、取样式表）：网页在外网、地址却写明是内网或本机的，不读。
 * 这些请求不受浏览器对网页的内网限制，地址又是网页里写的 */
function pageMayFetch(url, sender) {
  let h = '', from = '';
  try { h = new URL(url).hostname; } catch { return false; }
  try { from = new URL((sender && sender.tab && sender.tab.url) || '').hostname; } catch { /* 没有标签页（面板、插件自己的页面） */ }
  return !isInternalHost(h) || (!!from && isInternalHost(from));
}

async function onMedia(tabId, url, c, length, contentType, initiator) {
  // 网站私有加密的 HLS（央视网的高清，GitHub issue #20）：下下来是花的，不列、不交给 Captae，也不去读它；只在标签页上记一笔，网页上的菜单说明一句
  const bad = c.kind === 'hls' ? scrambledHls(url) : '';
  if (bad) {
    await withTab(tabId, t => { t.scrambled = bad; });
    return;
  }
  let hls = null;
  if (c.kind === 'hls') {
    try { hls = await readM3U8(url, initiator); } catch { /* 读不到列表也照样列出来，桌面端会再读一次 */ }
    if (hls && hls.live) return; // 直播不收
  }
  let tab;
  try { tab = await chrome.tabs.get(tabId); } catch { return; }
  const added = await withTab(tabId, t => {
    if (!t.url) { t.url = tab.url; t.title = tab.title; }
    const clean = url.split('#')[0];
    if (t.items.some(i => i.url === clean)) return null;
    // 有整页下载的网站，只补收大图
    if (t.items.some(i => i.src === 'page') && c.kind !== 'image') return null;
    // 网页上认出了一条条帖子（抖音推荐流）：视频按帖子列，直链不另外列（lib/found.js 的 mergePosts）
    if (t.items.some(i => i.src === 'post') && c.kind !== 'image' && c.kind !== 'audio') return null;
    // 分段列表如果已经是某个主列表的一个清晰度，就不单独列
    if (hls && !hls.master && t.items.some(i => (i.variants || []).some(v => v.uri === clean))) return null;
    if (hls && hls.master) t.items = t.items.filter(i => !hls.variants.some(v => v.uri === i.url));
    if (t.items.length >= MAX_ITEMS) return null;
    const it = {
      id: 'i' + Math.random().toString(36).slice(2, 9),
      src: 'sniff', kind: c.kind === 'hls' ? 'video' : c.kind, hls: c.kind === 'hls', ext: c.ext,
      // M3U8 的文件名多半是 master.m3u8、index.m3u8，看不出是什么：用网页标题
      name: c.kind === 'hls' && cleanTitle(tab.title) ? cleanTitle(tab.title) : fileName(clean), url: clean, size: length || 0, contentType,
      host: new URL(clean).hostname,
      dur: hls && hls.duration ? clock(hls.duration) : '',
      variants: hls && hls.master ? hls.variants.map(v => ({ p: v.p, h: v.h, uri: v.uri, bytes: v.bytes || 0, audio: v.audio })) : [],
      q: c.kind === 'hls' && !!(hls && hls.master && hls.variants.length > 1),
      at: Date.now(),
    };
    t.items.push(it);
    return it;
  });
  if (!added) return;
  badge(tabId);
  chrome.tabs.sendMessage(tabId, { t: 'items-changed' }).catch(() => {});
  // 告诉桌面端，侧栏「浏览器里发现的」会出现它（桌面端没开就算了）
  if (added.kind !== 'image') {
    // 类型说明（「在线视频」「MP4 视频」）桌面端直接显示，按界面语言写（和 Captae 是同一种语言）
    await langReady;
    native('sniffed', { item: toSniffed(added, tab) }).catch(() => {});
  }
}

function toSniffed(it, tab) {
  return {
    t: it.name, m: it.hls ? tr('在线视频') : it.kind === 'audio' ? tr('音频') : tr('{ext}视频', { ext: (it.ext || 'mp4').toUpperCase() }),
    host: it.host, url: it.url, i: it.hls ? 'list' : it.kind === 'audio' ? 'music' : 'film',
    page_url: tab.url || '', page_title: tab.title || '', size: it.size || null, content_type: it.contentType || null,
    variants: (it.variants || []).map(v => v.p), headers: refererFor(tab.url, it.url), at: Date.now(),
  };
}

/* ---------------- 和 Captae 说话 ---------------- */
let port = null, seq = 0;
const pending = new Map();
/* 上一次连接失败的原因：missing 没有宿主清单 / forbidden 清单里没有这个插件 / exited 宿主一启动就退出了（Captae 被挪走、删掉） */
let hostFail = '';

function hostError(code, reason) {
  return Object.assign(new Error(code), { code, reason });
}

function connect() {
  let p;
  try {
    p = chrome.runtime.connectNative(HOST);
  } catch (e) {
    port = null; hostFail = 'missing'; return;
  }
  port = p;
  let talked = false;
  p.onMessage.addListener(m => {
    talked = true;
    hostFail = '';
    const q = pending.get(m.id);
    if (!q) return;
    pending.delete(m.id);
    if (m.ok) return q.res(m.data);
    // 桌面端分类过的失败带着错误码和详情，原样交给界面
    q.rej(Object.assign(new Error(m.error || tr('没办成')), { code: m.code || (m.fail && m.fail.code) || undefined, fail: m.fail || undefined }));
  });
  p.onDisconnect.addListener(() => {
    const err = (chrome.runtime.lastError && chrome.runtime.lastError.message) || '';
    // Chrome 的说法：Specified native messaging host not found / Access to the specified native messaging host is forbidden /
    // Native host has exited / Error when communicating with the native messaging host
    if (/not found/i.test(err)) hostFail = 'missing';
    else if (/forbidden|not allowed/i.test(err)) hostFail = 'forbidden';
    else if (!talked && /exited|communicating/i.test(err)) hostFail = 'exited';
    if (port === p) port = null;
    const e = hostFail === 'missing' ? hostError('HOST_MISSING') : hostFail ? hostError('HOST_BROKEN', hostFail) : hostError('HOST_GONE');
    for (const q of pending.values()) q.rej(e);
    pending.clear();
    if (hostFail === 'missing') setConn('nohost');
    else if (hostFail) { connReason = hostFail; setConn('broken'); }
  });
}

function native(type, payload = {}, timeout = 30000) {
  if (!port) connect();
  if (!port) return Promise.reject(hostError('HOST_MISSING'));
  const id = ++seq;
  return new Promise((res, rej) => {
    pending.set(id, { res, rej });
    try { port.postMessage({ id, type, ...payload }); } catch (e) { pending.delete(id); rej(e); return; }
    setTimeout(() => { if (pending.delete(id)) rej(hostError('TIMEOUT')); }, timeout);
  });
}

/** 存网页、复刻整站交完了，让 Captae 放进素材库。桌面端先回话、在后台挪文件（保存位置在另一块盘上时要复制，1 GB 的整站要好几分钟），
 *  回 { pending } 时过一秒再问，直到给出素材编号；同一个会话问几次都行（web.rs 的 import_web_poll），不会因为等得久就当成失败。
 *  launch：Captae 没开就打开它（复刻整站卡片上的「打开 Captae 并放进素材库」）。最多等 30 分钟 */
async function webImport(session, kind, meta, launch = false) {
  const t0 = Date.now();
  for (let n = 0; ; n++) {
    const first = launch && n === 0;
    const r = await native('web-import', { session, kind, meta, launch: first }, first ? 45000 : 30000);
    if (r && r.id) return r;
    if (Date.now() - t0 > 30 * 60e3) throw hostError('TIMEOUT');
    await new Promise(ok => setTimeout(ok, 1000));
  }
}

/* 复刻整站：录制在后台跑（lib/clone.js），和插件宿主说话用上面的 native */
const cloner = createCloner({ native, webImport });

/* 存网页：网页部件能写什么由后台管（lib/saves.js） */
const saves = createSaves(chrome.storage.session);
chrome.tabs.onRemoved.addListener(tabId => { saves.forget(tabId).catch(() => {}); chrome.storage.session.remove('cloned:' + tabId).catch(() => {}); });
/* 每个标签页刚复刻好的（素材编号）：卡片上的「打开」「用 AI 复刻」只能打开这几个，不能打开素材库里别的（2026-12-08 安全扫描 F11） */
async function cloned(tabId, id) {
  if (tabId == null || !id) return;
  const k = 'cloned:' + tabId, v = (await chrome.storage.session.get(k))[k] || [];
  await chrome.storage.session.set({ [k]: [...v, id].slice(-20) });
}
async function isCloned(tabId, id) {
  const k = 'cloned:' + tabId;
  return tabId != null && ((await chrome.storage.session.get(k))[k] || []).includes(id);
}

/* 当前画面：只截发消息的那个标签页自己。它不在前面时截到的是用户正在看的别的网页（2026-12-08 安全扫描 F26），截之前、截之后都看一眼 */
async function shotOf(tabId) {
  const front = async () => { const t = await chrome.tabs.get(tabId); return t.active ? t.windowId : null; };
  const win = await front();
  if (win == null) throw new Error('not the active tab');
  const img = await chrome.tabs.captureVisibleTab(win, { format: 'jpeg', quality: 82 });
  if ((await front()) !== win) throw new Error('not the active tab');
  return img;
}

/* 告诉桌面端是哪个浏览器连上来的（「浏览器插件」页显示用）；认不出的按 Chrome 算 */
function browserName() {
  const brands = (navigator.userAgentData && navigator.userAgentData.brands || []).map(b => b.brand).join(' ');
  const ua = navigator.userAgent || '';
  if (navigator.brave) return 'brave';
  if (/Edge/i.test(brands) || /Edg\//.test(ua)) return 'edge';
  if (/Opera/i.test(brands) || /OPR\//.test(ua)) return 'opera';
  if (/Vivaldi/i.test(brands) || /Vivaldi/.test(ua)) return 'vivaldi';
  if (/\b115Browser\//.test(ua)) return '115';
  if (/Chrome for Testing/i.test(brands)) return 'chrome-for-testing';
  if (/Chromium/i.test(brands) && !/Google Chrome/i.test(brands)) return 'chromium';
  return 'chrome';
}

/* ok：Captae 开着；off：装了但没开；nohost：电脑上没装；broken：装了但连接程序起不来。顺便让桌面端知道插件在。 */
async function connState() {
  let r;
  try {
    // 最多等 10 秒：Captae 开着但正忙时，宿主要问它几次（native_host.rs 的 connect_patient，最多约 7 秒）才回话。
    // 原来只等 4 秒，机器很忙时开着的 Captae 会被当成「没有打开」，跟着换版本（followApp）也要拖到下一分钟。Captae 真没开时宿主马上就回
    // caps：这个插件会做的事（login：在浏览器里登录），桌面端据此决定登录窗口里的按钮能不能用浏览器
    const h = await native('hello', { version: VERSION, browser: browserName(), caps: ['login'] }, 10000);
    r = { conn: h.app ? 'ok' : 'off', clipboardApp: !!h.clipboard, hostVersion: h.version || '', appVersion: h.appVersion || '' };
    syncLang(h.lang).catch(() => {});
    followApp(h.appVersion || h.version || '', !!h.app).catch(() => {});
  } catch (e) {
    if (e.code === 'HOST_MISSING') r = { conn: 'nohost' };
    else if (e.code === 'HOST_BROKEN') r = { conn: 'broken', reason: e.reason || connReason };
    else r = { conn: 'off' };
  }
  connReason = r.reason || '';
  setConn(r.conn);
  return r;
}

/* 「1.10.2」比「1.9.0」新：按点分开逐段比数字 */
function newerVersion(a, b) {
  const x = String(a).split('.').map(n => parseInt(n, 10) || 0), y = String(b).split('.').map(n => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0);
  return false;
}

/* 插件文件夹里现在是哪一版。「加载已解压」的插件，浏览器每次都从磁盘读文件，所以跑着旧代码也能看到新的 manifest.json；读不到（正在换）为空 */
async function diskVersion() {
  try { return (await (await fetch(chrome.runtime.getURL('manifest.json'), { cache: 'no-store' })).json()).version || ''; } catch { return ''; }
}

/* Captae 更新以后插件跟着换（docs/DESIGN.md 第 15 节）：插件是「加载已解压」装的，Captae 换成新版以后浏览器里跑的还是旧代码。
 * Captae 比插件新、文件夹里也已经是新文件时重新加载一次；同一个版本只试一次。
 * 文件夹在安装包里的（Windows、deb、以前从 .app 里装的），换了新版马上就是新的；拷出来的那份（macOS、AppImage）要等新版 Captae 打开才更新，
 * 所以先看文件夹里是哪一版，不然没打开 Captae 时提前重新加载，读到的还是旧文件，这一版也不再试了（2026-12-28 在 macOS 虚拟机里测到）。
 * Captae 开着（running）而文件夹里还是旧的：插件是从别的文件夹装的，记下 stale，工具栏面板里说明怎么更新 */
async function followApp(appVersion, running) {
  const { reloadedFor } = await chrome.storage.local.get('reloadedFor');
  // 已经换到这一版（或更新的）了：记号不要了。不然装回旧版的 Captae 再更新一次，碰上同一个版本号就不再重新加载
  if (reloadedFor && !newerVersion(reloadedFor, VERSION)) await chrome.storage.local.remove('reloadedFor');
  if (!appVersion || !newerVersion(appVersion, VERSION)) {
    await chrome.storage.local.remove('stale');
    return;
  }
  const self = chrome.management && chrome.management.getSelf ? await chrome.management.getSelf().catch(() => null) : null;
  if (self && self.installType === 'development' && reloadedFor !== appVersion && newerVersion(await diskVersion(), VERSION)) {
    await chrome.storage.local.set({ reloadedFor: appVersion });
    chrome.runtime.reload();
    return;
  }
  if (running) await chrome.storage.local.set({ stale: appVersion });
}

/* 浏览器开着就每分钟打一次招呼：桌面端据此显示「插件已连上」，工具栏图标也跟着变 */
chrome.alarms.create('ping', { periodInMinutes: 1 });
chrome.alarms.onAlarm.addListener(a => { if (a.name === 'ping') connState(); });
chrome.runtime.onStartup.addListener(() => connState());

/* ---------------- 设置 ---------------- */
/* 有哪几样、默认值是什么见 lib/settings.js（DEF）。给网页部件和面板的另外带上：lang 界面语言；dest 下载现在会交给谁（见下一节）；
 * debug 调试开关（storage.local 的 cxDebug，测试脚本在后台里设）：网页部件读不了 storage.local，由这里转给它 */
async function settings() {
  await langReady;
  const { cxDebug, ...s } = await chrome.storage.local.get([...Object.keys(DEF), 'cxDebug']);
  return { ...DEF, ...s, lang: lang(), dest: await destInfo().catch(() => null), ...(cxDebug ? { debug: true } : {}) };
}

/* ---------------- 我的 Captae 服务器（lib/server.js；设计稿 X1–X3，docs/DESIGN.md 17.3） ----------------
 * 连上以后下载可以交给「这台电脑」（本机的 Captae，照旧走 Native Messaging）或者「我的服务器」。去向在面板里选一次、记住（storage.local 的 dest），
 * 网页上的按钮和清晰度菜单照它走，菜单最下面一行小字写这次下到哪（content.js，样式 lib/ui.css 的 .cx-dest）。
 * 实际交给谁（where，判断在 lib/server.js 的 pickDest）：
 *   - 没连过服务器 → 这台电脑；
 *   - 服务器连着、选的是「我的服务器」→ 服务器；
 *   - 别的（选的是「这台电脑」、没选过，或者服务器现在连不上、在服务器上被撤销了）：电脑上有 Captae（开着、没开都算，没开时宿主会把它打开）→ 这台电脑；
 *     电脑上没装、连接程序坏了 → 服务器（服务器连不上时也是：只用服务器的人该看到「连不上你的服务器」那张卡，不是「先装 Captae」）。
 * 服务器连不连得上只看记着的那一份（lib/server.js 的 peek、sure），不为它等网络：服务器连不上而且是超时那种时，
 * 原来每个网页的按钮都晚 4 秒出来、点下载先等 4 秒才交给本机。面板打开时当场问，最多等 PANEL_WAIT，没等到先画记着的。
 * 交给服务器的只有下载这一条线（加任务、看进度、取消、停止并保存、查下载过没有）；发给 AI、字幕、存网页进素材库、复刻整站还是这台电脑上的 Captae 做。
 * 读清晰度（probe）：电脑上的 Captae 连着就照旧问它（只是读信息）；只有服务器时不读，菜单里给常用的几档，由服务器下载时挑最接近的。
 * 登录状态：交给服务器的下载不带浏览器里的 cookies（服务器读不到这个浏览器，要用户在面板里对着这个网站点「交上去」、确认过才交，只交这个网站域名下的）。 */
const srv = createServer({ browser: browserName, version: VERSION, changed: () => { broadcastSettings().catch(() => {}); } });

/** 这台电脑上的 Captae 能不能选成去向：开着、装了没开都算（没开时宿主会去打开它） */
async function localUsable() {
  if (conn === null) await connState().catch(() => {});
  return conn === 'ok' || conn === 'off';
}
/** 这一次下载交给谁：'server' | 'local'（规则见上）。st：已经拿到的服务器的样子；不给就用记着的（srv.sure） */
async function where(st) {
  st = st || await srv.sure();
  const { dest } = await chrome.storage.local.get('dest');
  // 要看电脑上有没有 Captae 才定得了的时候再去问（刚醒来时问它要等宿主回话）
  return pickDest(st.st, dest) || pickDest(st.st, dest, await localUsable());
}
/** 给网页部件的：下载现在会交给谁（没连过服务器、还不知道服务器连不连得上是 null，菜单里就不写那一行）。
 *  网页部件每次加载都要它（get-settings）：只看记着的样子，不等服务器回话，问到了由 changed 再发一次 */
async function destInfo() {
  const st = await srv.peek();
  if (!st || st.st === 'none' || st.st === 'pending') return null;
  return { to: await where(st), host: st.host };
}
/* 面板打开时等服务器回话最多等多久。服务器在（或者明说不在、被撤销）时几十毫秒就有回话，面板第一眼就是对的；
 * 没等到（连不上而且是超时那种）先画记着的那一份，问到了面板再换（消息 server-state） */
const PANEL_WAIT = 800;
/** 面板要的那几样：服务器的样子（没有令牌）、去向、这个网站的登录状态交没交过、上一次连接的结果（只说一次）。只给面板，网页部件不给。
 *  st：服务器的样子（srv.soon / srv.settled 的结果）；带着 wait 的是记着的那一份、后台还在问，回 srvWait: true；
 *  withNote：把上一次连接的结果取出来说（取走就没了，所以面板补问 server-state 时不取） */
async function serverState(tabId, tab, st, withNote) {
  const { wait, ...server } = st;
  const out = { server, dest: await where(server), note: withNote ? await srv.takeNote() : null, localUsable: await localUsable(), srvWait: !!wait };
  if (st.st === 'ok') {
    const site = siteOf(tab.url || '');
    if (site) {
      const n = (await cookiesOf([site], await storeOf(tabId), ['name'])).length;
      out.cookies = { site, count: n, given: await srv.givenAt(site) };
    }
  }
  return out;
}
/** 把这个标签页的网站的登录状态交给服务器（面板里确认过才调）。只交这个网站的，别的网站的不碰：按主域名取，
 *  设在主域名上的（网页在子域名上时，就是它上级域名的那些：video.example.com 的登录 cookie 常设在 .example.com 上）和各子域名上的都在里面；
 *  cookies 只在这一下里读、发完就丢（和上面「登录状态」一节同一个规矩）。
 *  shown：面板确认页上写的那个网站。交的得是它：面板开着的时候标签页可能已经换了网站（登录跳转，或者网页自己改了地址），
 *  这里是按点「交给服务器」那一刻的网址算的，对不上就不交（原来确认页写的是 A、交上去的可能是 B 的） */
async function giveCookies(tabId, shown) {
  const tab = await tabInfo(tabId);
  const site = siteOf(tab.url || '');
  if (!site || site !== shown) throw new Error(tr('这不是一个能交登录状态的网页'));
  const cookies = await cookiesOf([site], await storeOf(tabId), [...COOKIE_KEYS, 'sameSite']);
  if (!cookies.length) throw new Error(tr('浏览器里没有这个网站的登录状态。先在这个网页上登录，再交'));
  return srv.giveCookies(tab.url, site, cookies);
}

/* ---------------- 登录状态（规则见 docs/DESIGN.md 第 5 节「浏览器插件带来的」） ----------------
 * 下载、读取信息时把浏览器里的 cookies 和 User-Agent 一起交给 Captae，要登录才能看的视频也能下。取两组再去重：
 *   - 标签页网址的主域名（www.bilibili.com → bilibili.com）
 *   - 要下载的媒体地址的主机名（M3U8、直链常在 CDN 上，比如 upos-sz-mirror.bilivideo.com）
 * 只在发消息那一刻读，发完就丢：不存进 chrome.storage、不写日志、不在界面上显示。YouTube 也照发，由 Captae 决定什么时候用。
 * 面板里「带上这个网站的登录状态」按网站记：关掉的网站（主域名）记在 storage.local 的 loginOff 里，默认都开。 */

/* 两级的公共后缀（co.uk、com.cn、ne.jp……）：最后一段是两个字母的国家代码、倒数第二段是这些通用词时，主域名取三段 */
const SUFFIX2 = /^(co|com|net|org|gov|edu|ac|or|ne|go|mil|nom|sch|ltd|plc)$/;
/* 托管平台：每个用户一个子域名，主域名要多算一段（alice.github.io 和 bob.github.io 是两个网站） */
const SHARED = ['github.io', 'gitlab.io', 'blogspot.com', 'netlify.app', 'vercel.app', 'pages.dev', 'workers.dev', 'herokuapp.com', 'appspot.com', 'web.app', 'firebaseapp.com', 'azurewebsites.net', 'cloudfront.net'];
function mainDomain(host) {
  host = String(host || '').toLowerCase().replace(/\.$/, '');
  // localhost、IP 地址原样
  if (!host.includes('.') || /^[\d.]+$/.test(host) || /[:[]/.test(host)) return host;
  const p = host.split('.');
  const shared = SHARED.find(x => host === x || host.endsWith('.' + x));
  let n = 2;
  if (shared) n = shared.split('.').length + 1;
  else if (p.length >= 3 && /^[a-z]{2}$/.test(p[p.length - 1]) && SUFFIX2.test(p[p.length - 2])) n = 3;
  return p.slice(-n).join('.');
}
function hostOf(url) {
  try { const u = new URL(url); return /^https?:$/.test(u.protocol) ? u.hostname.toLowerCase() : ''; } catch { return ''; }
}
/** 这个标签页算哪个网站（面板开关按它记）：网页网址的主域名；不是 http(s) 网页时是空的 */
const siteOf = url => mainDomain(hostOf(url));

async function loginOff() {
  const { loginOff: off } = await chrome.storage.local.get('loginOff');
  return off && typeof off === 'object' ? off : {};
}
/** 面板开关的状态：{site, on} */
async function loginSetting(tabId) {
  const site = siteOf((await tabInfo(tabId)).url || '');
  return { site, on: !site || !(await loginOff())[site] };
}
async function setLogin(tabId, on) {
  const site = siteOf((await tabInfo(tabId)).url || '');
  if (!site) return { site, on: true };
  const off = await loginOff();
  if (on) delete off[site];
  else off[site] = true;
  await chrome.storage.local.set({ loginOff: off });
  return { site, on: !!on };
}

/* 标签页所在的 cookie 存储（无痕窗口的标签页在另一个存储里） */
async function storeOf(tabId) {
  try {
    const stores = await chrome.cookies.getAllCookieStores();
    return (stores.find(s => (s.tabIds || []).includes(tabId)) || {}).id;
  } catch { return undefined; }
}

const COOKIE_KEYS = ['name', 'value', 'domain', 'path', 'secure', 'httpOnly', 'hostOnly', 'expirationDate'];
/** 这几个域名（连子域名）的 cookies，去掉重复的，只留 keys 里的字段。storeId：标签页所在的 cookie 存储（没有就是默认的）。
 *  parents：再加上会发给这个主机的上级域名的（video.example.com 的登录 cookie 常设在 .example.com 上，按 domain 取不到） */
async function cookiesOf(domains, storeId, keys = COOKIE_KEYS, parents = false) {
  const seen = new Set();
  const cookies = [];
  const st = storeId ? { storeId } : {};
  for (const domain of domains) {
    let got = [];
    try { got = await chrome.cookies.getAll({ domain, ...st }); } catch { /* 读不到就当没有 */ }
    if (parents) {
      try { got = got.concat(await chrome.cookies.getAll({ url: `https://${domain}/`, ...st })); } catch { /* 同上 */ }
    }
    for (const c of got) {
      const k = `${c.name}\t${c.domain}\t${c.path}`;
      if (seen.has(k)) continue;
      seen.add(k);
      const o = {};
      for (const f of keys) if (c[f] !== undefined) o[f] = c[f];
      cookies.push(o);
    }
  }
  return cookies;
}
/** 给要发给 Captae 的消息 msg 加上 cookies 和 user_agent（下载放在 req 里，读取信息放在顶层），返回这次的情况：
 *  sent 带上了 / off 面板里关了这个网站 / none 这个网站没有 cookies（或不是网页）。
 *  cookies 只放进这条消息，函数结束就没有别的引用了。 */
async function withLogin(msg, tabId, tab, mediaUrl) {
  const site = siteOf(tab.url || '');
  if (site && (await loginOff())[site]) return 'off';
  const domains = [...new Set([site, hostOf(mediaUrl)].filter(Boolean))];
  if (!domains.length) return 'none';
  const cookies = await cookiesOf(domains, await storeOf(tabId));
  if (!cookies.length) return 'none';
  msg.cookies = cookies;
  msg.user_agent = navigator.userAgent;
  return 'sent';
}
/** 失败也带上这次有没有带登录状态：网页上的卡片据此说下一步（比如「面板里的开关关着」） */
const withState = login => e => { throw Object.assign(e instanceof Error ? e : new Error(String(e)), { login }); };

/* ---------------- 在浏览器里登录 ----------------
 * Captae 登录窗口里的网页用不了通行密钥和浏览器里存的密码（macOS 只给浏览器开放），工具条上有「在浏览器里登录」：
 * Captae 用这家浏览器打开 popup/login.html#<令牌>，那一页拿令牌来报到（login-begin，经宿主交给 Captae，回要打开的登录页、要交哪些域名），
 * 这里记下「正在等登录」，那一页再跳到登录页。等待期间，登录页那个标签页（或者打开了这几个域名的标签页）换网址、载入完时，
 * 外加服务进程醒着时每 2 秒，读这几个域名的 cookies，和上次交的不一样就交给 Captae（login-cookies）。
 * Captae 看到登录好了回 done；令牌作废（这一次结束了、点了「回到这里登录」、Captae 关了）回 LOGIN_GONE：都不再等。30 分钟没登录好也不等了。
 * cookies 只交给本机的 Captae、只交这几个域名的；「正在等登录」只记令牌和域名（storage.session，浏览器关了就没了），不记 cookies */
const LOGIN_WAIT = 'loginWait';
const LOGIN_MS = 30 * 60e3;
/* 正在等的那一次 {token, domains, tabId, until}，null = 没在等 */
let loginW = null;
let loginTimer = null, loginSig = '', loginBusy = false, loginAgain = false;

/* 服务进程醒来时接着等（浏览器随时可能停掉服务进程） */
const loginReady = chrome.storage.session.get(LOGIN_WAIT).then(v => {
  const w = v[LOGIN_WAIT];
  if (w && w.until > Date.now()) { loginW = w; loginLoop(); }
}).catch(() => {});

/** 过渡页拿令牌来报到：问 Captae 这次登录哪个网站，记下来，马上交一次现有的 cookies（浏览器里本来就登录着时这一下就好了），回要跳去的登录页 */
async function loginBegin(token, tabId) {
  await loginReady;
  const r = await native('login-begin', { token }, 15000);
  loginW = { token, domains: Array.isArray(r.domains) ? r.domains.map(String) : [], tabId, until: Date.now() + LOGIN_MS };
  loginSig = '';
  await chrome.storage.session.set({ [LOGIN_WAIT]: loginW });
  loginTick();
  loginLoop();
  return { url: r.url, name: r.name };
}

function loginLoop() {
  if (!loginTimer) loginTimer = setInterval(loginTick, 2000);
}

async function loginStop() {
  loginW = null;
  loginSig = '';
  if (loginTimer) { clearInterval(loginTimer); loginTimer = null; }
  await chrome.storage.session.remove(LOGIN_WAIT).catch(() => {});
}

/** cookies 的指纹：和上次交的比一比，没变就不再交（只在内存里，不存） */
async function cookieSig(list) {
  const buf = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(JSON.stringify(list)));
  return [...new Uint8Array(buf)].map(b => b.toString(16).padStart(2, '0')).join('');
}

/** 读一次这几个域名的 cookies，变了就交给 Captae。同一时间只跑一个，跑的时候又有人叫就跑完再来一次 */
async function loginTick() {
  if (loginBusy) { loginAgain = true; return; }
  loginBusy = true;
  const w = loginW;
  try {
    if (!w) return;
    if (w.until < Date.now()) { await loginStop(); return; }
    // 带上 sameSite：Captae 照原样写进登录窗口的存储；连上级域名的一起取（Captae 那边按网站的域名再筛一次）
    const cookies = await cookiesOf(w.domains, await storeOf(w.tabId), [...COOKIE_KEYS, 'sameSite'], true);
    const sig = await cookieSig(cookies);
    if (sig === loginSig) return;
    const r = await native('login-cookies', { token: w.token, cookies }, 20000);
    if (loginW !== w) return;
    loginSig = sig;
    if (r && r.done) await loginStop();
  } catch (e) {
    // Captae 一时没回话（正忙、超时）：下一次再交；这一次已经结束、Captae 关了、宿主没装：不再等。
    // 只停这一轮：等回话的时候用户可能已经点了新的一次「在浏览器里登录」，上一轮迟到的 LOGIN_GONE 不能把新的也停掉
    if (['LOGIN_GONE', 'APP_NOT_RUNNING', 'HOST_MISSING'].includes(e && e.code) && loginW === w) await loginStop();
  } finally {
    loginBusy = false;
    if (loginAgain) { loginAgain = false; loginTick(); }
  }
}

function hostIn(url, domains) {
  try {
    const h = new URL(url).hostname;
    return domains.some(d => h === d || h.endsWith('.' + d));
  } catch { return false; }
}

/* 等登录期间：登录页那个标签页、或者打开了这几个域名的标签页换网址、载入完，马上看一次（登录好多半会跳一次页面） */
chrome.tabs.onUpdated.addListener((tabId, info, tab) => {
  if (!info.url && info.status !== 'complete') return;
  loginReady.then(() => {
    const w = loginW;
    if (w && (tabId === w.tabId || hostIn(tab.url || '', w.domains))) loginTick();
  });
});

/* ---------------- 下载 / 发给 AI ---------------- */
/* 清晰度选择 ch：
 *   {q:'best'|'1080p'|'720p'|'480p'}      整页交给 yt-dlp，或 M3U8 按高度找最接近的一路
 *   {q:'1080p', stream:'303', fmt:'WebM'}  整页的：点名要「全部清晰度和格式」里的那一路
 *   {q:'audio'}                           只要声音
 *   {vi: k}                               M3U8 第 k 路
 *   {uri}                                 直链的另一个清晰度（<video> 里的 <source>） */
function pickVariant(it, ch) {
  const vs = it.variants || [];
  if (!vs.length) return null;
  if (ch.vi != null) return vs[ch.vi] || vs[0];
  if (ch.q === 'audio') return vs[vs.length - 1];
  const h = parseInt(ch.q, 10);
  if (!h) return vs[0];
  return vs.find(v => v.h && v.h <= h) || vs[vs.length - 1];
}
function request(it, tab, ch = {}) {
  const q = ch.q || 'best';
  const r = {
    url: ch.uri || it.url, page_url: tab.url || null, page_title: isWhole(it) ? null : (tab.title || null),
    headers: !isWhole(it) ? refererFor(tab.url, ch.uri || it.url) : {},
  };
  if (q === 'audio') { r.audio_only = true; r.format = 'MP3'; }
  else if (q !== 'best' && isWhole(it)) {
    r.quality = q;
    if (ch.stream) { r.stream = ch.stream; r.format = ch.fmt; }
  }
  // 正在直播：用户点了「从现在开始录」
  if (ch.live) r.record_live = true;
  // 多视频的帖子里只下网页上那一个（content.js 的 verify 对上的那一条，从 1 开始）
  if (ch.item) r.playlist_item = ch.item;
  const v = it.hls ? pickVariant(it, ch) : null;
  if (v) {
    // 选了哪一路就直接给那一路，不再让桌面端等选择；
    // 声音在单独列表里的，直接下那一路会没声音，只能给主列表，由桌面端带上声音
    if (!v.audio) r.url = v.uri;
    else r.quality = v.p;
  }
  return r;
}
function chLabel(it, ch = {}) {
  if (ch.q === 'audio') return tr('只要声音');
  const v = it && it.hls ? pickVariant(it, ch) : null;
  if (v) return v.p;
  return ch.label || (ch.q && ch.q !== 'best' ? ch.q : tr('最清晰'));
}

async function tabInfo(tabId) {
  try { return await chrome.tabs.get(tabId); } catch { return { url: '', title: '' }; }
}

/* 交给 Captae 最多等多久：宿主在 Captae 一时忙得没回话时会多等一会儿，没开时先把它打开（最多十来秒）。
 * 原来是默认的 30 秒：有一次 Captae 过了 50 多秒才收下，面板那一行先因为「超时」悄悄回到了「可以下载」（第三轮插件回归 t4 的偶发问题） */
const DL_WAIT = 120000;

async function download(tabId, itemId, ch) {
  const tab = await tabInfo(tabId);
  const t = await getTab(tabId);
  const it = findItem(t, itemId);
  if (!it) throw new Error(tr('这个文件已经不在列表里了'));
  const req = request(it, tab, ch);
  // 交给我的服务器：不带浏览器里的登录状态（见「我的 Captae 服务器」一节）
  if (await where() === 'server') {
    const job = await srv.add({ ...req, user_agent: navigator.userAgent });
    await withTab(tabId, t => { t.dl[itemId] = { job: job.id, ch: ch || {} }; });
    return { ...job, label: chLabel(it, ch), login: 'server' };
  }
  const login = await withLogin(req, tabId, tab, req.url);
  const job = await native('download', { req }, DL_WAIT).catch(withState(login));
  await withTab(tabId, t => { t.dl[itemId] = { job: job.id, ch: ch || {} }; });
  return { ...job, label: chLabel(it, ch), login };
}

async function downloadUrl(tabId, url, ch) {
  const tab = await tabInfo(tabId);
  url = canonicalPage(url);
  const isPage = url === canonicalPage(tab.url || '');
  // 信息流里别的帖子（X 首页上的一条、小红书弹窗里的笔记）：也是整页交给下载引擎（清晰度按高度选），只是不算这个标签页那一行
  // 整个合集（ch.list）的地址不在 pageSite 里，也一样
  const asPage = isPage || !!pageSite(url) || !!(ch && ch.list);
  const it = { url, src: asPage ? 'page' : 'link', hls: /\.m3u8(\?|$)/i.test(url), variants: [] };
  const req = request(it, tab, ch);
  if (!isPage) req.page_title = null;
  const toSrv = await where() === 'server';
  const login = toSrv ? 'server' : await withLogin(req, tabId, tab, req.url);
  const job = toSrv ? await srv.add({ ...req, user_agent: navigator.userAgent }) : await native('download', { req }, DL_WAIT).catch(withState(login));
  // 面板里对应的那一行也显示进度
  let added = false;
  await withTab(tabId, t => {
    let hit = t.items.find(i => i.url === url || (isPage && i.src === 'page'));
    // 录直播：直播的 M3U8 不在嗅探列表里（上面「直播不收」），从网页卡片开始录以后补上一行，面板里才看得到「正在录制」、能停止并保存
    if (!hit && ch && ch.live && t.items.length < MAX_ITEMS) {
      let host = '';
      try { host = new URL(url).hostname; } catch { /* 地址不对就不补 */ }
      if (host) {
        hit = { id: 'l' + Math.random().toString(36).slice(2, 9), src: 'link', kind: 'video', hls: it.hls, live: true, name: cleanTitle(tab.title) || fileName(url), url, host, size: 0, variants: [], q: false, at: Date.now() };
        t.items.push(hit);
        added = true;
      }
    }
    if (hit) t.dl[hit.id] = { job: job.id, ch: ch || {} };
  });
  if (added) {
    badge(tabId);
    chrome.tabs.sendMessage(tabId, { t: 'items-changed' }).catch(() => {});
  }
  return { ...job, label: chLabel(it, ch), login };
}

/* 停止下载：桌面端取消任务，面板那一行回到可以下载的样子 */
async function stop(tabId, itemId, jobId) {
  const t = await getTab(tabId);
  const d = itemId ? t.dl[itemId] : null;
  const job = jobId || (d && d.job);
  await withTab(tabId, t => {
    for (const [k, v] of Object.entries(t.dl)) if (k === itemId || v.job === job) delete t.dl[k];
  });
  if (isSrvJob(job)) {
    // 服务器上的：下完的、失败的那一条「取消」不了，换成从列表里去掉（面板里「再试一次」先去掉旧的那条）
    await srv.act(job, 'cancel').catch(e => (e.code === 'SRV_FAILED' ? srv.act(job, 'remove').catch(() => {}) : Promise.reject(e)));
    return true;
  }
  if (job) await native('job', { job, action: 'cancel' });
  return true;
}

/* 录直播「停止并保存」：桌面端让录制的进程收尾，录到的部分整理好放进素材库（JobAction::Stop）。
 * 和上面的「停止」不一样：那个是取消，会删掉录到的。面板那一行接着显示「正在保存」到「下载过了」，所以不去掉 dl 里的记录 */
async function save(jobId) {
  if (!jobId) throw new Error(tr('没有这个任务'));
  if (isSrvJob(jobId)) { await srv.act(jobId, 'stop'); return true; }
  await native('job', { job: jobId, action: 'stop' });
  return true;
}

/* 下载前查一下是不是已经下过；urls：同一个视频的几个地址（<source> 里的各档清晰度），下过其中一个就算 */
async function check(tabId, itemId, url, urls) {
  const tab = await tabInfo(tabId);
  let req;
  if (Array.isArray(urls) && urls.length) {
    req = { urls: urls.filter(u => /^https?:/.test(u)).slice(0, 12), page_url: null };
  } else if (itemId) {
    const it = findItem(await getTab(tabId), itemId);
    if (!it) return { found: false };
    req = { urls: [it.url, ...(it.variants || []).map(v => v.uri)], page_url: isWhole(it) ? it.url : null };
  } else {
    url = canonicalPage(url);
    req = { urls: [url], page_url: url === canonicalPage(tab.url || '') || pageSite(url) ? url : null };
  }
  // 去向是我的服务器：查的是服务器的素材库（点「下载过了」打开的也是服务器的网页）。
  // 服务器现在连不上（只用服务器的人，去向还是它）：不问，当没下过——问的话清晰度菜单要等到这个请求超时
  const st = await srv.sure().catch(() => ({ st: 'none' }));
  if (await where(st).catch(() => 'local') === 'server') return st.st === 'ok' ? srv.downloaded(req).catch(() => ({ found: false })) : { found: false };
  try { return await native('check', { req }, 8000); } catch { return { found: false }; }
}

/** 这几个任务现在的状态：这台电脑上的问 Captae，服务器上的（编号不小于 SRV_BASE）问服务器，合在一起回。
 *  一边问不到不连累另一边；两边都只有一边有任务、那一边又问不到时，把错误原样抛出去（面板和网页卡片靠它知道 Captae 关了、服务器连不上了） */
async function jobsOf(ids) {
  ids = Array.isArray(ids) ? ids : [];
  const far = ids.filter(isSrvJob), near = ids.filter(i => !isSrvJob(i));
  const [a, b] = await Promise.allSettled([near.length ? native('jobs', { ids: near }) : [], far.length ? srv.jobs(far) : []]);
  if (a.status === 'rejected' && !far.length) throw a.reason;
  if (b.status === 'rejected' && !near.length) throw b.reason;
  return [...(a.status === 'fulfilled' ? a.value : []), ...(b.status === 'fulfilled' ? b.value : [])];
}

/** 打开 Captae 的某一处。素材、任务在服务器上的（调用的地方标了 target.srv，或者任务编号是服务器的）：在新标签页打开服务器的网页；
 *  别的照旧是这台电脑上的 Captae（没标的一律当成本机的：「先打开 Captae」那张卡片上的按钮就是要把本机的打开） */
async function openTarget(target, sender) {
  target = target || {};
  const toSrv = target.srv === true || isSrvJob(target.job);
  if (!toSrv) return native('open', { target }, 15000);
  await chrome.tabs.create({ url: await srv.pageUrl(target), ...(sender && sender.tab ? { index: sender.tab.index + 1 } : {}) });
  return true;
}

/* 标题、时长、封面、各清晰度大小。整页的要问 yt-dlp，几秒钟；结果记在条目上 */
async function probe(tabId, itemId, url) {
  const t = await getTab(tabId);
  const it = itemId ? t.items.find(i => i.id === itemId) : null;
  if (it && it.probe) return it.probe;
  const tab = await tabInfo(tabId);
  const target = canonicalPage(it ? it.url : url);
  const own = it ? isWhole(it) : target === canonicalPage(tab.url || '') || !!pageSite(target);
  const msg = { url: target, headers: own ? {} : refererFor(tab.url, target) };
  // 去向是服务器、这台电脑上的 Captae 又没连着（没装、没开）：不读，回一份空的，菜单和面板给常用的几档，服务器下载时挑最接近的。
  // 服务进程刚醒来时 conn 还是 null（还没打过招呼）：先问一次再看。原来拿 null 当成「没连着」，
  // 本机的 Captae 明明开着，浏览器闲了一会儿以后第一次打开菜单却只有通用几档、没有字幕、不比对编号
  if (await where().catch(() => 'local') === 'server') {
    if (conn === null) await connState().catch(() => {});
    if (conn !== 'ok') return {};
  }
  const login = await withLogin(msg, tabId, tab, target);
  const r = await native('probe', msg, 60000).catch(withState(login));
  if (it) await withTab(tabId, t => {
    const x = t.items.find(i => i.id === itemId); if (!x) return;
    x.probe = r;
    if (r.duration && !x.dur) x.dur = clock(r.duration);
    if (r.thumbnail && !x.img) x.img = r.thumbnail;
    if (r.title && x.src === 'page') { x.name = r.title; x.named = true; }
  });
  return r;
}

/* 这个标签页里最像「正在看的那个视频」的条目：blob: 播放器用它，而不是页面地址。
 * 回 {item, scrambled}：scrambled 是这一页嗅探到过、没列出来的花屏 HLS 是哪一家（getTab 的说明），网页上的菜单据此说明一句 */
async function tabMedia(tabId) {
  const t = await getTab(tabId);
  const vids = t.items.filter(i => i.kind === 'video');
  const item = vids.find(i => i.src === 'page')
    || vids.find(i => i.src === 'post' && i.now)
    || vids.filter(i => i.hls).sort((a, b) => (b.variants || []).length - (a.variants || []).length || b.at - a.at)[0]
    || vids.sort((a, b) => (b.size || 0) - (a.size || 0))[0]
    || null;
  return { item, scrambled: t.scrambled || '' };
}

/* 发给 AI。item：多视频的帖子里只发第几个（content.js 比对过网页上的是哪一个），Captae 下载时带 --playlist-items */
async function share(tabId, itemId, url, item) {
  const tab = await tabInfo(tabId);
  let target = url, title = tab.title;
  if (itemId) {
    const it = (await getTab(tabId)).items.find(i => i.id === itemId);
    if (it) { target = it.url; title = isWhole(it) ? it.name : tab.title; }
  }
  const opts = { url: canonicalPage(target || tab.url), page_title: title, headers: refererFor(tab.url, target || tab.url) };
  if (Number.isInteger(item) && item > 0) opts.playlist_item = item;
  // 带上这个网站的登录状态（和下载同一套取法、同一个开关，cookies 放在 opts 里）：Captae 交给按网址下载那一步，只用这一次
  const login = await withLogin(opts, tabId, tab, opts.url);
  const r = await native('share', { opts }).catch(withState(login));
  return { ...r, login };
}

/* 菜单「字幕」那一节：按网址只下网站上的一条字幕（Captae 的后台任务，回 {task}，网页卡片用 task 轮询）。
 * 带上这个网站的登录状态（同一套取法、同一个开关）：B 站的 CC、AI 字幕要登录 */
async function subs(tabId, url, code, title, translate) {
  const tab = await tabInfo(tabId);
  const opts = { url: canonicalPage(url || tab.url), code: String(code || ''), title: title || null, translate: !!translate };
  const login = await withLogin(opts, tabId, tab, opts.url);
  const r = await native('subs', { opts }).catch(withState(login));
  return { ...r, login };
}

/* 网页元素里的大图、视频、音频：浏览器缓存里的东西不会再发网络请求，旁听不到，靠内容脚本从网页里找出来补上。
 * 只补直链（http/https），blob: 播放器靠嗅探到的 M3U8；整页交给下载引擎的网站不补视频 */
function addFromDom(t, media) {
  if (!Array.isArray(media)) return;
  const pageSiteOn = t.items.some(i => i.src === 'page'), postsOn = t.items.some(i => i.src === 'post');
  for (const m of media.slice(0, 40)) {
    if (!m || !/^https?:/.test(m.url || '') || t.items.length >= MAX_ITEMS) continue;
    const clean = m.url.split('#')[0];
    if (t.items.some(i => i.url === clean || (i.variants || []).some(v => v.uri === clean))) continue;
    // 整页下载的网站：视频交给下载引擎，封面已经按网页声明的列了，网页元素里的图多半是同一张封面换了尺寸，不再补
    if (pageSiteOn) continue;
    if (postsOn && m.kind === 'video') continue;
    const c = classify({ url: clean, type: m.kind === 'image' ? 'image' : 'media', contentType: '', length: m.kind === 'image' ? 1e6 : 0, status: 200 });
    if (!c || (m.kind === 'image' && c.kind !== 'image')) continue;
    let host = '';
    try { host = new URL(clean).hostname; } catch { continue; }
    t.items.push({
      id: 'd' + Math.random().toString(36).slice(2, 9), src: 'sniff', kind: c.kind === 'hls' ? 'video' : c.kind, hls: c.kind === 'hls', ext: c.ext,
      name: fileName(clean), url: clean, size: 0, host, dims: m.w ? [m.w, m.h] : undefined, variants: [], q: false, at: Date.now(), dom: true,
    });
  }
}

/* 页面里的封面（og:image）单独列成一张图片 */
function addCover(t, image) {
  if (!image || !/^https?:/.test(image) || t.items.some(i => i.url === image)) return false;
  if (!t.items.some(i => i.kind === 'video') || t.items.length >= MAX_ITEMS) return false;
  let host = '';
  try { host = new URL(image).hostname; } catch { return false; }
  const ext = ((image.match(/\.(jpe?g|png|webp|avif|gif)(\?|$)/i) || [])[1] || 'jpg').toLowerCase().replace('jpeg', 'jpg');
  t.items.push({ id: 'cover', src: 'cover', kind: 'image', name: tr('视频封面'), url: image, ext, host, size: 0, at: Date.now() });
  return true;
}

/* ---------------- 消息 ---------------- */
chrome.runtime.onMessage.addListener((m, sender, reply) => {
  // 是不是工具栏面板发来的（插件自己的 popup/ 下面的页面；网页里的部件发来的 sender.url 是那个网页的地址）
  const fromPanel = String(sender.url || '').startsWith(chrome.runtime.getURL('popup/'));
  const panelOnly = () => { if (!fromPanel) throw new Error(m.t + ': not from the panel'); };
  // 说的是哪个标签页：面板自己写明，网页里的部件只能是它自己那一页
  const own = sender.tab?.id;
  const tabId = fromPanel ? m.tabId ?? own : own;
  (async () => {
    // 回复里的文字（报错、清晰度的名字、封面条目的名字）跟界面语言：服务进程刚醒来时先等词表读好
    await langReady;
    switch (m.t) {
      case 'state': {
        // 面板打开时让网页再报一次元素里的大图和媒体（懒加载的、浏览器缓存里的）
        // 顺便要这一刻的帖子（抖音：看过的、正在看的）和小图片（lib/found.js）；网页部件自己问 state 时不要
        const seen = fromPanel && tabId != null && tabId >= 0 ? await chrome.tabs.sendMessage(tabId, { t: 'collect' }).catch(() => null) : null;
        if (seen) {
          await withTab(tabId, t => {
            mergePosts(t, seen.posts, clock);
            addFromDom(t, seen.media);
            mergeSmall(t, seen.small, classify, fileName);
          });
          badge(tabId);
        }
        // 服务器那几样只给面板（网页部件问 state 只为了看 Captae 连没连上）。和下面几样同时开始问，最多等 PANEL_WAIT
        const asked = fromPanel ? srv.soon(PANEL_WAIT) : null;
        if (asked) asked.catch(() => {});
        const [c, t, s] = await Promise.all([connState(), getTab(tabId), settings()]);
        const tab = await tabInfo(tabId);
        // stale：Captae 比插件新、重新加载也没换过来（插件是从别的文件夹装的），面板里提示
        const { stale } = await chrome.storage.local.get('stale');
        return { ...c, stale: stale || '', version: VERSION, items: t.items, small: t.small, dl: t.dl, qual: t.qual, settings: s, login: await loginSetting(tabId), page: { title: tab.title || t.title, url: tab.url || t.url, favIconUrl: tab.favIconUrl || '' }, ...(asked ? await serverState(tabId, tab, await asked, true) : {}) };
      }
      // ---- 我的 Captae 服务器（只认面板发来的：网页里的部件不能替用户连服务器、交登录状态、改去向）
      case 'server-begin': case 'server-open': case 'server-cancel': case 'server-retry': case 'server-forget': case 'server-state': case 'dest': case 'cookies-send': {
        if (!fromPanel) throw new Error(m.t + ': not from the panel');
        // state 回的是记着的那一份（srvWait）时面板来补问：等 state 里发出去的那一次问完，回服务器那几样
        if (m.t === 'server-state') return serverState(tabId, await tabInfo(tabId), await srv.settled(), false);
        if (m.t === 'server-begin') return srv.begin(m.url);
        if (m.t === 'server-open') { const tab = await tabInfo(tabId); return srv.openApprove(Number.isInteger(tab.index) ? tab.index + 1 : undefined); }
        if (m.t === 'server-cancel') return srv.cancel();
        if (m.t === 'server-retry') return srv.status(true);
        if (m.t === 'server-forget') return srv.forget();
        if (m.t === 'dest') { await chrome.storage.local.set({ dest: m.dest === 'server' ? 'server' : 'local' }); broadcastSettings(); return true; }
        return giveCookies(tabId, m.site);
      }
      // 「带上这个网站的登录状态」的开关也只认面板（它连 tabId 一起发，网页部件发的话能替别的标签页的网站改）
      case 'login': if (!fromPanel) throw new Error('login: not from the panel'); return setLogin(tabId, m.on !== false);
      case 'login-begin': {
        // 只认插件自己的过渡页（popup/login.html）发来的：网页里的内容脚本不能替用户发起
        if (!String(sender.url || '').startsWith(chrome.runtime.getURL('popup/login.html'))) throw new Error('login-begin: not from the login page');
        return loginBegin(String(m.token || ''), sender.tab ? sender.tab.id : null);
      }
      case 'page': {
        // 内容脚本报上来的页面信息：封面、真实标题、主视频时长
        await withTab(tabId, t => {
          const p = t.items.find(i => i.src === 'page');
          if (p) { if (m.image && !p.img) p.img = m.image; if (m.title && !p.named) p.name = cleanTitle(m.title); if (m.duration && !p.dur) p.dur = clock(m.duration); }
          for (const i of t.items) if (i.src === 'sniff' && !i.img && m.image && i.kind === 'video') i.img = m.image;
          if (m.hasVideo || p) addCover(t, m.image);
          addFromDom(t, m.media);
        });
        badge(tabId);
        return true;
      }
      // 网页上的帖子变了（抖音推荐流划到了下一条）：站点模块的 posts() 读到的，最近看的在前
      case 'posts': {
        // 网址变了（弹窗换一条，modal_id 跟着换）会清空这一页的列表，和这条消息谁先到不一定：
        // 列表还是上一个网址的就不并进去（并了马上被清掉），回 false，网页那边过一会儿再报
        let stale = false;
        const changed = await withTab(tabId, t => {
          stale = !!(t.url && m.page && !sameDoc(t.url, m.page));
          return stale ? false : mergePosts(t, m.posts, clock);
        });
        if (changed) badge(tabId);
        return !stale;
      }
      case 'dims': await withTab(tabId, t => { const i = findItem(t, m.itemId); if (i) i.dims = m.dims; }); return true;
      case 'qual':
        await withTab(tabId, t => { t.qual[m.itemId] = m.ch; });
        if (m.ch && m.ch.q) await chrome.storage.local.set(settingsPatch({ qpref: m.ch.q }));
        return true;
      case 'download': return download(tabId, m.itemId, m.ch);
      case 'download-url': return downloadUrl(tabId, m.url, m.ch);
      case 'stop': return stop(tabId, m.itemId, m.job);
      case 'save': return save(m.job || ((await getTab(tabId)).dl[m.itemId] || {}).job);
      case 'check': return check(tabId, m.itemId, m.url, m.urls);
      case 'probe': return probe(tabId, m.itemId, m.url);
      case 'head': {
        // 只为了在菜单里显示大小。登录状态只带给和这个网页同一个网站的地址，不跟跳转，内网的不问
        if (!/^https?:\/\//.test(m.url || '') || !pageMayFetch(m.url, sender)) return 0;
        const r = await fetch(m.url, { method: 'HEAD', credentials: listCreds(m.url, sender.tab && sender.tab.url), redirect: 'error' }).catch(() => null);
        return r && r.ok ? +r.headers.get('content-length') || 0 : 0;
      }
      case 'tab-media': return tabMedia(tabId);
      case 'jobs': return jobsOf(m.ids);
      case 'share': return share(tabId, m.itemId, m.url, m.item);
      case 'subs': return subs(tabId, m.url, m.code, m.title, m.translate);
      case 'task': return native('task', { task: m.id });
      case 'task-cancel': return native('task-cancel', { task: m.id });
      case 'recopy': return native('recopy', { task: m.id });
      case 'open': return openTarget(m.target, sender);
      // 只收设置表里的那几样（lib/settings.js）：这条消息网页部件也发，不能让它借这里改去向、登录状态的开关这些
      case 'settings': await chrome.storage.local.set(settingsPatch(m.patch)); broadcastSettings(); return settings();
      case 'get-settings': return settings();
      case 'lang': await langReady; return lang();
      // 网页里复制了东西：是视频链接就让宿主记下来（不弹任何东西；1 分钟内打开 Captae 时它来问，见 content.js 末尾）
      // X 帖子做成图片、文章存成 Markdown 时取头像和配图：后台取不受网页跨域的限制
      case 'fetch-data': if (!pageMayFetch(m.url, sender)) throw new Error('bad url'); return fetchData(m.url, sender);
      // 存网页：读不了 cssRules 的跨域样式表取原文（lib/snapshot.js）
      case 'fetch-text': if (!pageMayFetch(m.url, sender)) throw new Error('bad url'); return fetchText(m.url, sender);
      case 'conn': return connState();
      // 存网页的素材库缩略图：当前画面（网页部件先把自己藏起来再要）
      case 'shot': return shotOf(own);
      // 存网页、复刻整站的文件交给 Captae：经宿主一块一块地写进暂存文件夹，最后一次 import 交给桌面端放进素材库（宿主一条消息最多 8 MB）
      // 编号、能写哪些文件、写多少由后台管（lib/saves.js）；录制窗口里的定格版和大纲按录制那边说的收
      case 'web-begin': {
        if (own == null || !(await chrome.tabs.get(own)).active) throw new Error('not the active tab');
        const { session, old } = await saves.begin(own);
        if (old) native('web-cancel', { session: old }, 15000).catch(() => {});
        return { session };
      }
      case 'web-put':
        if (!cloner.accepts(own, m.session, m.path, sizeOf(m))) await saves.put(own, m.session, m.path, sizeOf(m));
        return native('web-put', { session: m.session, path: m.path, text: m.text, b64: m.b64, append: !!m.append }, 60000);
      case 'web-import': {
        await saves.check(own, m.session);
        const r = await webImport(m.session, 'page', m.meta || {});
        await saves.end(own, m.session);
        return { id: r.id };
      }
      // 存网页交给 Captae 没成、改存到下载文件夹：暂存的也删掉
      case 'web-cancel': await saves.end(own, m.session); return native('web-cancel', { session: m.session }, 15000);
      // 复刻整站（lib/clone.js）：在录制窗口里录，进度和结果发回点开始的那个标签页的卡片
      case 'clone-start': {
        if (!sender.tab) throw new Error('no tab');
        const src = sender.tab.id;
        cloner.start({ srcTab: src, scope: m.scope === 'site' ? 'site' : 'page', notify: async msg => { if (msg.t === 'clone-done') await cloned(src, msg.id); chrome.tabs.sendMessage(src, msg).catch(() => {}); } });
        return true;
      }
      case 'clone-stop': cloner.stop(m.how); return true;
      // 录完了、放进素材库没成（Captae 中途退出了……）：卡片上的「打开 Captae 并放进素材库」「不要了」
      case 'clone-retry': { const r = await cloner.retry(m.session); await cloned(own, r.id); return r; }
      case 'clone-discard': return cloner.discard(m.session);
      // 用 AI 复刻成可改的工程（popup/ai.html）：magpie 网关在哪、复刻过的网站、回放服务的地址、写工程、截工程的图
      // 除了问一句「有没有 magpie」、打开这一页刚复刻好的，都只给插件自己的页面用
      case 'magpie': { const r = await native('magpie', {}, 5000); return fromPanel ? r : {}; }
      case 'web-sites': panelOnly(); return native('web-sites', {}, 15000);
      case 'site-base': panelOnly(); return native('web-open', { asset: m.id }, 30000);
      case 'site-project': panelOnly(); return native('site-project', { asset: m.id, fresh: !!m.fresh, clear: !!m.clear, files: m.files || [], copies: m.copies || [] }, 60000);
      case 'ai-shot': panelOnly(); return aiShot(m.url, m.width, sender.tab);
      case 'ai-open': {
        if (!fromPanel && !(await isCloned(own, m.id))) throw new Error('unknown site');
        await chrome.tabs.create({ url: chrome.runtime.getURL('popup/ai.html') + (m.id ? `?asset=${encodeURIComponent(m.id)}` : ''), index: sender.tab ? sender.tab.index + 1 : undefined });
        return true;
      }
      // 打开复刻的整站：Captae 起回放服务，在这个浏览器里开一个新标签页
      case 'web-open': {
        if (!fromPanel && !(await isCloned(own, m.id))) throw new Error('unknown site');
        // 字段不能叫 id：native() 自己的消息编号就叫 id，会被盖掉、回话对不上
        const r = await native('web-open', { asset: m.id }, 30000);
        await chrome.tabs.create({ url: r.url, index: sender.tab ? sender.tab.index + 1 : undefined, openerTabId: sender.tab ? sender.tab.id : undefined });
        // 地址里有访问令牌，不给网页里的部件
        return true;
      }
      case 'copied': { const u = mediaLinkIn(m.text); if (u) await native('copied', { url: u }, 5000).catch(() => {}); return {}; }
      default: throw new Error('unknown ' + m.t);
    }
  })().then(v => reply({ ok: true, v }), e => reply({ ok: false, e: e.message, code: e.code, fail: e.fail, reason: e.reason, login: e.login }));
  return true;
});

/* ---------------- 用 AI 复刻：截工程的整页图 ----------------
 * 开一个小窗口打开 AI 写的工程（回放服务的入口地址，换好访问令牌的 cookie 再跳到 /__captae/project/），用调试接口按录的时候的宽度截整页（最高 16000），截完关掉。
 * 和录制一样要连调试接口（浏览器顶上会闪一下「正在调试」），所以复刻整站正在录的时候不截。 */
async function aiShot(url, width, back) {
  let to = '';
  try { const x = new URL(url); if (x.origin.startsWith('http://127.0.0.1:') && x.pathname === '/__captae/enter') to = x.searchParams.get('to') || ''; } catch { /* 不是网址 */ }
  if (!/^\/__captae\/project\//.test(to)) throw new Error('bad url');
  if (cloner.busy()) throw new Error(tr('已经在复刻一个网站了，等它录完再开始新的。'));
  const w = Math.max(320, Math.min(2560, Math.round(width) || 1280));
  const win = await chrome.windows.create({ url: 'about:blank', focused: true, type: 'normal', width: Math.min(w + 16, 1600), height: 900 })
    .catch(() => chrome.windows.create({ url: 'about:blank', focused: true, type: 'normal' }));
  const tabId = win.tabs[0].id;
  const target = { tabId };
  let attached = false;
  try {
    await chrome.debugger.attach(target, '1.3');
    attached = true;
    const cmd = (method, params = {}) => chrome.debugger.sendCommand(target, method, params);
    await cmd('Page.enable');
    await cmd('Emulation.setDeviceMetricsOverride', { width: w, height: 900, deviceScaleFactor: 1, mobile: false });
    const loaded = new Promise(ok => {
      const t = setTimeout(done, 20000);
      function done() { clearTimeout(t); chrome.debugger.onEvent.removeListener(on); ok(); }
      function on(src, method) { if (src.tabId === tabId && method === 'Page.loadEventFired') done(); }
      chrome.debugger.onEvent.addListener(on);
    });
    await cmd('Page.navigate', { url });
    await loaded;
    await cmd('Runtime.evaluate', { expression: 'document.fonts.ready.then(() => new Promise(r => setTimeout(r, 800)))', awaitPromise: true, timeout: 8000 }).catch(() => {});
    const m = await cmd('Page.getLayoutMetrics');
    const h = Math.max(1, Math.min(16000, Math.ceil((m.cssContentSize || m.contentSize).height)));
    const shot = await cmd('Page.captureScreenshot', { format: 'jpeg', quality: 80, captureBeyondViewport: true, clip: { x: 0, y: 0, width: w, height: h, scale: 1 } });
    return 'data:image/jpeg;base64,' + shot.data;
  } finally {
    if (attached) await chrome.debugger.detach(target).catch(() => {});
    await chrome.windows.remove(win.id).catch(() => {});
    // 回到 AI 复刻那一页
    if (back) await chrome.windows.update(back.windowId, { focused: true }).catch(() => {});
  }
}

/* ---------------- X 帖子图片、文章里的图片 ---------------- */
/** 代网页去取一个地址：不带 cookie、不带来源，跳转一步一步自己跟，每一步都过 pageMayFetch（2026-12-08 安全扫描 F18：
 *  原来只查第一个地址，外网的地址跳到路由器、本机的服务上照样跟过去了）。
 *  fetch 不说跳到哪，去哪从 webRequest 看到的响应头里拿（下面的监听） */
async function fetchFor(url, sender) {
  for (let hop = 0; hop < 8; hop++) {
    if (!/^https?:\/\//.test(url || '') || !pageMayFetch(url, sender)) throw new Error('bad url');
    const x = new URL(url);
    x.hash = '';
    url = x.href;
    let to = '';
    // 浏览器从缓存里回的跳转没有响应头事件：等不到就跳过缓存再问一次
    for (const cache of ['default', 'reload']) {
      let got;
      const where = new Promise(ok => { got = ok; });
      hops.set(url, [...(hops.get(url) || []), got]);
      try {
        const r = await fetch(url, { credentials: 'omit', referrerPolicy: 'no-referrer', redirect: 'manual', cache });
        if (r.type !== 'opaqueredirect') return r;
        // 响应头事件可能比 fetch 晚到一点
        to = await Promise.race([where, new Promise(ok => setTimeout(ok, cache === 'default' ? 300 : 2000, ''))]);
      } finally {
        const rest = (hops.get(url) || []).filter(x => x !== got);
        if (rest.length) hops.set(url, rest); else hops.delete(url);
      }
      if (to) break;
    }
    if (!to) throw new Error('redirect');
    url = new URL(to, url).href;
  }
  throw new Error('too many redirects');
}
const hops = new Map(); // 正在取的地址 → 在等它跳去哪的几次
chrome.webRequest.onHeadersReceived.addListener(d => {
  if (d.tabId >= 0 || d.statusCode < 300 || d.statusCode >= 400) return;
  const to = (d.responseHeaders || []).find(x => x.name.toLowerCase() === 'location');
  if (to && to.value) for (const got of hops.get(d.url) || []) got(to.value);
}, { urls: ['<all_urls>'], types: ['xmlhttprequest', 'other'] }, ['responseHeaders']);

/** 正文最多读 max 字节，再多就停：不等它整个发完再看多大 */
async function readBytes(r, max) {
  if (!r.ok) throw new Error('HTTP ' + r.status);
  if (+r.headers.get('content-length') > max) throw new Error('too big');
  const reader = r.body.getReader(), parts = [];
  for (let n = 0; ;) {
    const { done, value } = await reader.read();
    if (done) return new Blob(parts);
    n += value.length;
    if (n > max) { reader.cancel().catch(() => {}); throw new Error('too big'); }
    parts.push(value);
  }
}

/** 网址 → data URL。网页部件做帖子图片、打包 Markdown 用；不带 cookie、不带来源（微信的图片带了别的网站的来源会被换成「此图片来自微信公众平台」） */
async function fetchData(url, sender) {
  const r = await fetchFor(url, sender);
  const b = new Uint8Array(await (await readBytes(r, 30e6)).arrayBuffer());
  let s = '';
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
  return `data:${(r.headers.get('content-type') || 'application/octet-stream').split(';')[0]};base64,${btoa(s)}`;
}
/** 网址 → 文字（存网页取跨域样式表用）。不带 cookie、不带来源，和 fetchData 一样 */
const fetchText = async (url, sender) => (await readBytes(await fetchFor(url, sender), 20e6)).text();

async function broadcastSettings() {
  const s = await settings();
  for (const tab of await chrome.tabs.query({})) chrome.tabs.sendMessage(tab.id, { t: 'settings', s }).catch(() => {});
}

/* 右键菜单：链接、视频上都能直接交给 Captae。换语言时重建 */
async function menus() {
  await langReady;
  await chrome.contextMenus.removeAll();
  chrome.contextMenus.create({ id: 'captae-dl', title: tr('用 Captae 下载'), contexts: ['link', 'video', 'audio', 'image'] });
  chrome.contextMenus.create({ id: 'captae-ai', title: tr('用 Captae 发给 AI'), contexts: ['link', 'video', 'page'] });
  // X、Threads、Instagram 的帖子：帖子的链接上、帖子页面上
  const X = ['*://x.com/*/status/*', '*://twitter.com/*/status/*', '*://mobile.x.com/*/status/*'];
  const CARD = [...X, '*://*.threads.com/@*/post/*', '*://*.threads.net/@*/post/*', '*://www.instagram.com/p/*', '*://www.instagram.com/*/p/*', '*://www.instagram.com/reel/*', '*://www.instagram.com/*/reel/*'];
  chrome.contextMenus.create({ id: 'captae-ximg', title: tr('把这条帖子做成图片'), contexts: ['link'], targetUrlPatterns: CARD });
  chrome.contextMenus.create({ id: 'captae-ximg-page', title: tr('把这条帖子做成图片'), contexts: ['page'], documentUrlPatterns: CARD });
  // X 帖子的链接上存那条帖子；网页上存文章，X 上存点的那条帖子（content.js 的 saveFromMenu）
  chrome.contextMenus.create({ id: 'captae-md-post', title: tr('存成 Markdown'), contexts: ['link'], documentUrlPatterns: ['*://x.com/*', '*://twitter.com/*', '*://mobile.x.com/*'], targetUrlPatterns: X });
  chrome.contextMenus.create({ id: 'captae-md', title: tr('存成 Markdown'), contexts: ['page'], documentUrlPatterns: ['http://*/*', 'https://*/*'] });
  chrome.contextMenus.create({ id: 'captae-page', title: tr('把这个网页存下来'), contexts: ['page'], documentUrlPatterns: ['http://*/*', 'https://*/*'] });
  chrome.contextMenus.create({ id: 'captae-clone', title: tr('复刻整站…'), contexts: ['page'], documentUrlPatterns: ['http://*/*', 'https://*/*'] });
}
chrome.runtime.onInstalled.addListener(() => {
  menus();
  connState();
});
chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (!tab) return;
  if (info.menuItemId === 'captae-ximg' || info.menuItemId === 'captae-ximg-page') {
    chrome.tabs.sendMessage(tab.id, { t: 'ctx-ximg', url: info.linkUrl || info.pageUrl }).catch(() => {});
    return;
  }
  if (info.menuItemId === 'captae-md' || info.menuItemId === 'captae-md-post') { chrome.tabs.sendMessage(tab.id, { t: 'ctx-md', url: info.linkUrl || '' }).catch(() => {}); return; }
  if (info.menuItemId === 'captae-page') { chrome.tabs.sendMessage(tab.id, { t: 'ctx-page' }).catch(() => {}); return; }
  if (info.menuItemId === 'captae-clone') { chrome.tabs.sendMessage(tab.id, { t: 'ctx-clone' }).catch(() => {}); return; }
  let url = info.srcUrl || info.linkUrl || info.pageUrl;
  if (!url || !tab) return;
  // 播放器里的 blob: 地址下载不了：换成这个页面嗅探到的视频，没有就交整页
  if (/^blob:/.test(url)) {
    const m = await tabMedia(tab.id).catch(() => null);
    url = m && m.item ? m.item.url : tab.url;
  }
  const act = info.menuItemId === 'captae-dl' ? { t: 'ctx-download', url } : { t: 'ctx-share', url };
  chrome.tabs.sendMessage(tab.id, act).catch(() => {
    (info.menuItemId === 'captae-dl' ? downloadUrl(tab.id, url) : share(tab.id, null, url)).catch(() => {});
  });
});
