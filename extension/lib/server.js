/* 「我的 Captae 服务器」：插件连到用户自己部署的 Captae 服务器（网页版），把下载交给它、把某个网站的登录状态交给它。
 * 服务器那头的入口和规矩见 crates/captae-server/src/ext.rs；怎么连写在 docs/DEPLOY.md 第 11 节，设计在 docs/DESIGN.md 17.3。
 *
 * 连接：
 *   1. 用户在面板里填服务器的地址。先读一次 <地址>/auth/state（不用登录就能读）：认得出是 Captae 服务器、已经有主人，才往下走。
 *   2. 这里生成一个随机的验证值（32 个随机字节），它的 SHA-256 是「挑战值」；从挑战值算出 6 位的配对码，显示在面板上。
 *   3. 打开服务器的 /connect?challenge=…：主人在那一页登录，核对页面上的配对码和面板上的一样，点「允许」。
 *   4. 这里每 2 秒拿验证值去 POST /ext/v1/token：主人点了「允许」就拿到设备令牌（只给一次）；点了「不允许」回 403，马上停；最多等 10 分钟。
 * 令牌只存在 chrome.storage.local 里，只放在发给这台服务器的请求头里（Authorization），不进网址、不进日志、不给网页里的部件。
 * 验证值在等的这段时间放在 chrome.storage.session 里（只在内存里，浏览器关了就没了；服务进程被浏览器停掉再醒来时接着等）。
 *
 * 权限：manifest 里本来就有所有网站的主机权限，这里不加新的。用户把插件的「网站访问权限」收紧过的话，面板在连接前按填的那个源单独申请
 * （chrome.permissions.request，要在用户点按钮的那一下里调，所以在面板里做，不在这里）。
 *
 * 服务器上的任务编号和这台电脑上 Captae 的任务编号各数各的：给面板和网页部件的编号一律加上 SRV_BASE，两边不会撞，
 * 后台按「编号是不是不小于 SRV_BASE」知道该问谁。 */
import { tr } from './i18n.js';

export const SRV_BASE = 1e12;
export const isSrvJob = id => typeof id === 'number' && id >= SRV_BASE;

const CFG = 'server';           // storage.local：{url, host, token, id, at}
const PENDING = 'srvPending';   // storage.session：{url, host, verifier, challenge, code, until, opened}
const NOTE = 'srvNote';         // storage.session：上一次连接的结果，面板打开时说一次：{kind, host, at}
const GIVEN = 'srvGiven';       // storage.local：{<服务器地址>: {<网站>: 交的时刻}}
const WAIT_MS = 10 * 60e3;
const POLL_MS = 2000;
/* 服务器的状态记多久再问：连着的时候 10 分钟（网页部件每次加载都要知道「这次下到哪」，不能每开一个网页就去敲一次服务器：
 * 按用量计费的平台上那会让它一直醒着），连不上、被撤销的时候 15 秒（等它回来）。面板打开时不看这个，当场问 */
const STATUS_TTL_OK = 10 * 60e3, STATUS_TTL_DOWN = 15e3;
/* 配对码的字母表：和服务器的认领码、恢复码同一张（去掉了容易看错的 0 O 1 I），正好 32 个 */
const ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';

/** 地址像不像样：要 http(s)；没写协议的按 https 补上。回源（https://captae.example.com），不像样回 null */
export function normalizeServer(v) {
  const s = String(v || '').trim();
  if (!s) return null;
  try {
    const u = new URL(/^https?:\/\//i.test(s) ? s : `https://${s}`);
    if (!/^https?:$/.test(u.protocol) || u.username || u.password) return null;
    return u.hostname.includes('.') || u.hostname === 'localhost' || u.hostname.startsWith('[') ? u.origin : null;
  } catch { return null; }
}

const enc = new TextEncoder();
const sha256 = async text => new Uint8Array(await crypto.subtle.digest('SHA-256', enc.encode(text)));
export const b64url = bytes => btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

/** 验证值的挑战值：SHA-256，base64url（43 个字符） */
export const challengeOf = async verifier => b64url(await sha256(verifier));

/** 配对码：SHA-256("captae-pair-v1:" + 挑战值) 的前 6 个字节，每个取低 5 位查字母表，中间一道横线（K7M-2QX）。
 *  和服务器 ext.rs 的 pair_code 是同一个算法（两边用同一组例子测：scripts/test-extension.mjs 和 ext.rs 的测试） */
export async function pairCode(challenge) {
  const d = await sha256(`captae-pair-v1:${challenge}`);
  const c = [...d.slice(0, 6)].map(b => ALPHABET[b & 31]).join('');
  return `${c.slice(0, 3)}-${c.slice(3)}`;
}

/** 失败：code 是 SRV_OFFLINE 连不上 / SRV_REVOKED 服务器上撤销了这个浏览器 / SRV_NOT_FOUND 地址上没有 Captae 服务器 /
 *  SRV_UNCLAIMED 服务器还没有主人 / SRV_NONE 还没连过服务器 / SRV_FAILED 服务器说没办成（message 是它的原话） */
export function srvError(code, message, more) {
  return Object.assign(new Error(message || code), { code }, more || {});
}

/** 磁盘的大小：「41.6 GB」「128 GB」「860 MB」（和网页版侧栏底部那一行同一个写法，web/server.ts 的 size） */
export function sizeText(n) {
  if (!n || n <= 0) return '';
  if (n < 1e9) return `${Math.max(1, Math.round(n / 1e6))} MB`;
  const gb = n / 1e9;
  return `${gb >= 100 ? Math.round(gb) : String(Math.round(gb * 10) / 10).replace(/\.0$/, '')} GB`;
}

/** 浏览器和系统的名字，给服务器的批准页和「连上来的浏览器」那一行显示。只是给人看的，服务器不拿它判断任何事 */
function who(browserId) {
  const names = { chrome: 'Chrome', edge: 'Edge', brave: 'Brave', opera: 'Opera', vivaldi: 'Vivaldi', chromium: 'Chromium', 'chrome-for-testing': 'Chrome for Testing' };
  const p = navigator.platform || '', ua = navigator.userAgent || '';
  const os = /Mac/.test(p) ? 'Mac' : /Win/.test(p) ? 'Windows' : /CrOS/.test(ua) ? 'ChromeOS' : 'Linux';
  return { browser: names[browserId] || 'Chrome', os };
}

/** opts：browser() 这是哪家浏览器（background.js 的 browserName）；version 插件的版本；changed() 连上了、断开了、去向可能变了时叫一声 */
export function createServer({ browser, version, changed }) {
  let timer = null, polling = false;
  let last = null; // 最近一次问服务器的结果：{at, st, free, version}

  const local = k => chrome.storage.local.get(k).then(v => v[k]);
  const session = k => chrome.storage.session.get(k).then(v => v[k]);

  /** 存着的服务器（没连过是 null）。里面有令牌：只在这个文件里用，不要原样发给面板和网页部件 */
  async function cfg() {
    const c = await local(CFG);
    return c && c.url && c.token ? c : null;
  }

  async function note(kind, host) {
    await chrome.storage.session.set({ [NOTE]: { kind, host, at: Date.now() } });
  }
  /** 上一次连接的结果（连上了 / 被拒绝了 / 等太久了），取走就没了：面板只说一次 */
  async function takeNote() {
    const n = await session(NOTE);
    if (n) await chrome.storage.session.remove(NOTE);
    return n && Date.now() - n.at < 30 * 60e3 ? n : null;
  }

  /** 发给服务器的请求。不带浏览器里这台服务器的 Cookie（会话是主人在页面上用的，插件只认设备令牌），不跟跳转（带着令牌的请求不该被带到别处） */
  async function call(c, path, body, { method = 'POST', timeout = 15000 } = {}) {
    let r;
    /** 记下这一次看到的样子；和上次不一样就叫一声（网页上那一行「下载到…」跟着换） */
    const mark = st => {
      const was = last && last.url === c.url ? last.st : null;
      last = { ...(was === st ? last : {}), at: Date.now(), url: c.url, st };
      if (was !== st) changed();
    };
    try {
      r = await fetch(c.url + path, {
        method,
        headers: { ...(c.token ? { Authorization: `Bearer ${c.token}` } : {}), ...(method === 'POST' ? { 'Content-Type': 'application/json' } : {}) },
        body: method === 'POST' ? JSON.stringify(body || {}) : undefined,
        credentials: 'omit', redirect: 'error', cache: 'no-store', signal: AbortSignal.timeout(timeout),
      });
    } catch {
      // 连不上：记下来，下一次下载就退回这台电脑（电脑上有 Captae 的话）
      mark('offline');
      throw srvError('SRV_OFFLINE', tr('连不上你的 Captae 服务器（{host}）', { host: c.host }));
    }
    const data = await r.json().catch(() => null);
    if (r.status === 401) {
      // 令牌不认了：主人在服务器上撤销了这个浏览器，或者服务器重置过登录。记下来，面板上说清楚
      mark('revoked');
      throw srvError('SRV_REVOKED', tr('服务器（{host}）上撤销了这个浏览器的连接，要重新连接一次', { host: c.host }));
    }
    if (!r.ok) throw srvError('SRV_FAILED', (typeof data === 'string' && data) || (data && data.message) || `HTTP ${r.status}`);
    return data;
  }

  /** 服务器现在的样子，给面板和「下载交给谁」用：
   *  {st: none} 没连过；{st: pending, url, host, code, opened} 正在等主人点「允许」；
   *  {st: ok | offline | revoked, url, host, free, version}。里面没有令牌。不久前问过就用上次的（多久见 STATUS_TTL_*），force 重新问 */
  async function status(force) {
    const p = await session(PENDING);
    if (p && p.until > Date.now()) return { st: 'pending', url: p.url, host: p.host, code: p.code, opened: !!p.opened };
    const c = await cfg();
    if (!c) return { st: 'none' };
    if (!force && last && last.url === c.url && Date.now() - last.at < (last.st === 'ok' ? STATUS_TTL_OK : STATUS_TTL_DOWN)) return { st: last.st, url: c.url, host: c.host, free: last.free || '', version: last.version || '' };
    let st = 'ok', free = '', ver = '';
    try {
      const me = await call(c, '/ext/v1/me', null, { method: 'GET', timeout: 4000 });
      free = sizeText(me && me.server && me.server.free);
      ver = (me && me.server && me.server.version) || '';
    } catch (e) {
      st = e.code === 'SRV_REVOKED' ? 'revoked' : 'offline';
    }
    const was = last && last.url === c.url ? last.st : null;
    last = { at: Date.now(), url: c.url, st, free, version: ver };
    if (was !== st) changed();
    return { st, url: c.url, host: c.host, free, version: ver };
  }

  /** 开始连接：核对地址上是不是 Captae 服务器，生成验证值和配对码，先不打开页面（面板先把配对码显示出来）。回 {url, host, code} */
  async function begin(input) {
    let url = normalizeServer(input);
    if (!url) throw srvError('SRV_NOT_FOUND', tr('这不像一个网址'));
    let st = null;
    try {
      // 这一下不带令牌、不带 Cookie，可以跟跳转：填的是 http、服务器前面的反向代理把它转到 https 时，用转过去的那个地址
      const r = await fetch(`${url}/auth/state`, { credentials: 'omit', cache: 'no-store', signal: AbortSignal.timeout(8000) });
      const final = normalizeServer(new URL(r.url).origin);
      st = r.ok ? await r.json().catch(() => null) : null;
      if (final && final !== url && st && typeof st.owned === 'boolean') url = final;
    } catch { /* 连不上，和不是 Captae 服务器一样说 */ }
    if (!st || typeof st.owned !== 'boolean' || !('passwordAllowed' in st))
      throw srvError('SRV_NOT_FOUND', tr('这个地址上没有找到 Captae 服务器。检查一下地址，或者在浏览器里先打开它看看'));
    if (!st.owned) throw srvError('SRV_UNCLAIMED', tr('这台服务器还没有设好。先在浏览器里打开它，输认领码、设好登录，再回来连接'));
    const verifier = b64url(crypto.getRandomValues(new Uint8Array(32)));
    const challenge = await challengeOf(verifier);
    const code = await pairCode(challenge);
    const host = new URL(url).host;
    await chrome.storage.session.set({ [PENDING]: { url, host, verifier, challenge, code, until: Date.now() + WAIT_MS, opened: false } });
    await chrome.storage.session.remove(NOTE);
    return { url, host, code };
  }

  /** 打开服务器的批准页，开始等主人点「允许」。index：新标签页放在第几个（挨着现在这个） */
  async function openApprove(index) {
    const p = await session(PENDING);
    if (!p || p.until < Date.now()) throw srvError('SRV_FAILED', tr('这一次连接已经过期了，重新点一次「连接」'));
    const w = who(browser());
    const q = new URLSearchParams({ challenge: p.challenge, browser: w.browser, os: w.os, version });
    await chrome.tabs.create({ url: `${p.url}/connect?${q}`, ...(Number.isInteger(index) ? { index } : {}) });
    await chrome.storage.session.set({ [PENDING]: { ...p, opened: true } });
    loop();
    return true;
  }

  async function cancel() {
    await chrome.storage.session.remove(PENDING);
    stop();
    return true;
  }

  function loop() {
    if (!timer) timer = setInterval(poll, POLL_MS);
  }
  function stop() {
    if (timer) { clearInterval(timer); timer = null; }
  }

  /** 拿验证值去取令牌：主人还没点是 401，接着等；点了「不允许」是 403，停；连不上（服务器一时没回）下次再问 */
  async function poll() {
    if (polling) return;
    polling = true;
    try {
      const p = await session(PENDING);
      if (!p || !p.opened) { stop(); return; }
      if (p.until < Date.now()) {
        await chrome.storage.session.remove(PENDING);
        await note('expired', p.host);
        stop();
        changed();
        return;
      }
      let r;
      try {
        r = await fetch(`${p.url}/ext/v1/token`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ verifier: p.verifier }), credentials: 'omit', redirect: 'error', cache: 'no-store', signal: AbortSignal.timeout(8000) });
      } catch { return; }
      if (r.status === 403) {
        await chrome.storage.session.remove(PENDING);
        await note('denied', p.host);
        stop();
        changed();
        return;
      }
      if (!r.ok) return;
      const got = await r.json().catch(() => null);
      // 在等回话的这一下里用户点了「取消」、又发起了新的一次：这一次的令牌不要了（服务器那头在「连上来的浏览器」里能撤销）
      const now = await session(PENDING);
      if (!got || !got.token || !now || now.verifier !== p.verifier) return;
      await chrome.storage.local.set({ [CFG]: { url: p.url, host: p.host, token: got.token, id: got.id || '', at: Date.now() }, dest: 'server' });
      await chrome.storage.session.remove(PENDING);
      await note('connected', p.host);
      last = null;
      stop();
      changed();
    } finally {
      polling = false;
    }
  }

  /** 不再用这台服务器：令牌删掉。服务器那头「连上来的浏览器」里的那一行还在，要主人自己在那里撤销（令牌已经不在这个浏览器里了，没人拿得到） */
  async function forget() {
    const c = await cfg();
    await chrome.storage.local.remove([CFG, 'dest']);
    if (c) {
      const g = (await local(GIVEN)) || {};
      delete g[c.url];
      await chrome.storage.local.set({ [GIVEN]: g });
    }
    await chrome.storage.session.remove([PENDING, NOTE]);
    last = null;
    stop();
    changed();
    return true;
  }

  const need = async () => (await cfg()) || Promise.reject(srvError('SRV_NONE', tr('还没有连接 Captae 服务器')));
  /** 服务器上的任务 → 面板和网页部件认的样子：编号加上 SRV_BASE，标上 srv */
  const lift = j => (j && typeof j.id === 'number' ? { ...j, id: j.id + SRV_BASE, srv: true } : j);

  /** 加一个下载任务。req 是 background.js 的 request() 拼的；服务器只收这几样（带了别的整个拒掉），登录状态不在这里带（要用户另外点了才交） */
  async function add(req) {
    const c = await need();
    const body = {};
    for (const k of ['url', 'quality', 'format', 'audio_only', 'page_url', 'page_title', 'headers', 'user_agent', 'record_live', 'playlist_item']) if (req[k] != null) body[k] = req[k];
    return lift(await call(c, '/ext/v1/add', body, { timeout: 30000 }));
  }
  /** 这几个任务现在的状态（ids 是加过 SRV_BASE 的） */
  async function jobs(ids) {
    const c = await need();
    const list = await call(c, '/ext/v1/jobs', { ids: (ids || []).map(i => i - SRV_BASE) });
    return (Array.isArray(list) ? list : []).map(lift);
  }
  /** 取消（cancel）、停止并保存（stop）、从列表里去掉（remove）一个插件自己加的任务 */
  async function act(id, action) {
    const c = await need();
    return call(c, '/ext/v1/job', { id: id - SRV_BASE, action });
  }
  /** 这几个链接下载过没有：查的是服务器的素材库。回 {found, assetId, title, …, srv: true} */
  async function downloaded(req) {
    const c = await need();
    const r = await call(c, '/ext/v1/downloaded', { urls: (req.urls || []).slice(0, 50), ...(req.page_url ? { page_url: req.page_url } : {}) }, { timeout: 8000 });
    return { ...(r || { found: false }), srv: true, where: c.host };
  }

  /** 把一个网站的登录状态交给服务器（用户在面板里确认过才调）。cookies 是 chrome.cookies.getAll 的结果。回 {site, count}，并记下什么时候交的 */
  async function giveCookies(pageUrl, site, cookies) {
    const c = await need();
    const r = await call(c, '/ext/v1/cookies', { url: pageUrl, cookies }, { timeout: 30000 });
    const g = (await local(GIVEN)) || {};
    g[c.url] = { ...(g[c.url] || {}), [site]: Date.now() };
    await chrome.storage.local.set({ [GIVEN]: g });
    return r;
  }
  /** 这个网站上次什么时候交给过现在这台服务器（没交过是 null） */
  async function givenAt(site) {
    const c = await cfg();
    const g = c && (await local(GIVEN));
    return (g && g[c.url] && g[c.url][site]) || null;
  }

  /** 服务器网页上的某一处：素材、下载页里的某个任务、首页 */
  async function pageUrl(target = {}) {
    const c = await need();
    if (target.asset != null) return `${c.url}/#/library?asset=${encodeURIComponent(target.asset)}`;
    if (isSrvJob(target.job)) return `${c.url}/#/downloads?t=${target.job - SRV_BASE}`;
    if (target.page === 'library' || target.page === 'downloads' || target.page === 'extension') return `${c.url}/#/${target.page}`;
    return `${c.url}/`;
  }

  // 服务进程醒来时：还在等主人点「允许」的话接着等
  session(PENDING).then(p => { if (p && p.opened && p.until > Date.now()) loop(); }).catch(() => {});

  return { cfg, status, begin, openApprove, cancel, forget, takeNote, add, jobs, act, downloaded, giveCookies, givenAt, pageUrl };
}
