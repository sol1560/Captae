/* Instagram：网页上的视频是哪一个帖子，下载按钮放在哪（设计稿 work/native-buttons/design/instagram.jpg）。
 * 靠认帖子：Instagram 的视频元素上没有编号（地址是 blob:），交出去的地址和比对用的是同一个短编号，所以下面几条宁可认不出，也不认错。
 * - 包着视频的链接（原声页、个人主页的格子：视频就在 /reel/<短编号>/ 的链接里）：用它。
 * - 首页信息流、帖子页：帖子（article）里 /p/<短编号>/、/reel/<短编号>/ 的链接；帖子里出现两个不同的编号（推荐的 Reels 一排、引用）时认不出。
 * - Reels 页（/reels/<短编号>/）：每一格里没有自己的链接，网址跟着正在播的那一格换。往下滑时网址先换、上一格的视频还可能跨在中线上，
 *   所以只认窗口正中那一格，而且网址已经稳定了一小段时间（SETTLE），这个视频正在播（或者网址换了以后最后开始播的就是它，用户自己暂停了也认）；
 *   交出去之前除了编号还比时长（sameLength）：网址还停在上一格、正中放的是广告时编号对得上，时长对不上。
 * 编号后面不能再跟一段路径：/reels/audio/<编号>/ 是原声页，原来会认成编号「audio」。
 * 下载引擎读回的 id 是短编号（多张的帖子读回来是列表，列表本身的 id 是短编号）。2026-11-28 实测。
 * 按钮：Reels 右边那一列（赞、评论、转发、分享、收藏、更多）分享下面，线性图标 + 「下载」，菜单往左开；信息流里帖子下面那一排（赞、评论、转发、分享）分享后面。
 * 图片帖（2026-12-28）：同一个位置，菜单是图片的（content.js 的 renderImages），见下面「图片帖」。 */

const CODE = /^\/(?:[\w.]+\/)?(p|reel|reels|tv)\/([\w-]{5,})\/?$/;
/* 不是帖子编号的路径（/reels/audio/<编号>/ 原声页） */
const NOT_CODE = /^(audio|explore|saved|tagged|liked_by|comments)$/i;
const SHARE = /^(分享|Share|分享到|Compartir|Partager|Teilen|シェア|공유)$/;

/** 地址里的帖子编号：{kind: 'p' | 'reel', code}；不是帖子地址（原声页、个人主页、带了别的后缀）是 null */
export function codeOf(href, base = 'https://www.instagram.com/') {
  let path = '';
  try {
    const u = new URL(String(href || ''), base);
    if (!/(^|\.)instagram\.com$/.test(u.hostname)) return null;
    path = u.pathname;
  } catch { return null; }
  const m = path.match(CODE);
  if (!m || NOT_CODE.test(m[2])) return null;
  return { kind: m[1] === 'p' ? 'p' : 'reel', code: m[2] };
}

/* ---- 网址稳定了没有、哪个视频最后开始播（Reels 往下滑时网址先换，见上面）。第一次用到时才开始记 ---- */
const SETTLE = 700;
let watching = false, seen = { href: '', at: 0 }, lastPlay = null;
function noteHref(href) {
  if (href !== seen.href) seen = { href, at: performance.now() };
}
function watch(loc) {
  if (watching) return;
  watching = true;
  noteHref(loc.href);
  const t = setInterval(() => noteHref(location.href), 200);
  if (t && t.unref) t.unref(); // 只在 node 里跑测试时有（scripts/test-extension.mjs 跑完能退出）
  document.addEventListener('play', e => { if (e.target instanceof HTMLVideoElement) lastPlay = { v: e.target, at: performance.now() }; }, true);
}
/** 这个视频是不是「网址说的那一个」：网址稳定了 SETTLE 毫秒，它在播，或者网址换了前后最后开始播的就是它 */
function settled(v, loc) {
  watch(loc);
  noteHref(loc.href);
  if (performance.now() - seen.at < SETTLE) return false;
  if (!v.paused) return true;
  return !!lastPlay && lastPlay.v === v && lastPlay.at >= seen.at - 1000;
}
/** 跨在窗口中线上，而且没有别的正在播的视频也跨在中线上 */
function center(v) {
  const hit = x => { const r = x.getBoundingClientRect(); return r.height > 0 && r.top < innerHeight / 2 && r.bottom > innerHeight / 2; };
  if (!hit(v)) return false;
  for (const o of document.querySelectorAll('video')) if (o !== v && !o.paused && hit(o)) return false;
  return true;
}

export function owner(v, loc = location) {
  // 包着视频的链接：就是它
  const wrap = v.closest('a[href]');
  const w = wrap && codeOf(wrap.getAttribute('href'), loc.href);
  if (w) return mk(w, wrap);
  const art = v.closest('article');
  if (art) {
    // 帖子里所有指向帖子的链接（时间、「查看全部评论」……），都是同一个编号才认
    const codes = new Map();
    for (const a of art.querySelectorAll('a[href]')) {
      const c = codeOf(a.getAttribute('href'), loc.href);
      if (c) codes.set(c.code, c);
    }
    if (codes.size === 1) return mk([...codes.values()][0], art);
    if (codes.size > 1) return null;
  }
  // 网址上的编号只给窗口正中、正在播的那一个（Reels 往下滑时网址先换、下一格才到正中）
  const c = codeOf(loc.pathname, loc.href);
  if (c && center(v) && settled(v, loc)) return mk(c, null, v);
  return null;
}
/** byUrl：按网址认出来的那个视频，比对时再比时长（见 sameLength） */
function mk(c, el, byUrl = null) {
  const code = c.code;
  return { url: `https://www.instagram.com/${c.kind}/${code}/`, key: code, n: 1, of: 1, el, byUrl: !!byUrl, match: (x, _thumb, dur) => x == null ? null : String(x) === code && sameLength(byUrl, dur) };
}
/** 按网址认出来的（网址和视频之间没有别的证据）：再比一次时长。网页上这个视频的时长和下载引擎读回的差太多，就不是同一个
 *  （网址还停在上一格、正中放的是广告）。两边有一边不知道时长时不比 */
function sameLength(v, d) {
  const a = v ? v.duration : NaN;
  if (!isFinite(a) || !(a > 0) || !(d > 0)) return true;
  return Math.abs(a - d) <= Math.max(1.5, 0.03 * Math.max(a, d));
}

function itemOf(el, min) {
  for (let e = el; e && e.parentElement && e !== document.body; e = e.parentElement) {
    if ([...e.parentElement.children].filter(c => c.getBoundingClientRect().width > 0).length >= min) return e;
  }
  return null;
}

export function slots(doc = document, loc = location) {
  const out = [];
  for (const svg of doc.querySelectorAll('svg[aria-label]')) {
    if (!SHARE.test((svg.getAttribute('aria-label') || '').trim()) || !svg.getBoundingClientRect().width) continue;
    const art = svg.closest('article');
    if (art) {
      // 信息流：那一排是横的（赞、评论、转发、分享）。正在看的那一张是图片时下图片，不然帖子里要有视频
      // 正看着图片、但认不出是哪条帖子：不放按钮，不能拿帖子里别的视频顶上
      const image = showsPhoto(art);
      if (image && !note(art, loc)) continue;
      const v = image ? null : art.querySelector('video');
      const item = itemOf(svg.closest('[role=button], button, a') || svg, 3);
      if ((!v && !image) || !item) continue;
      out.push({ bar: item.parentElement, parent: item.parentElement, after: item, videos: v ? [v] : [], style: 'row', icon: 'line', ref: item, align: 'left', image, box: image ? art : null });
      continue;
    }
    // Reels：竖的一列（赞、评论、转发、分享、收藏、更多）；往上找到包着视频的那一层，找这一列对应的视频
    // 分享那一项：往上第一层有 3 个以上看得见的兄弟（Reels 那一列有 6 项；帖子页那一排左边一组是赞、评论、分享）
    const item = itemOf(svg.closest('[role=button], button, a') || svg, 3);
    if (!item) continue;
    // 帖子页（/p/<短编号>/）和个人主页上打开的帖子弹窗：没有 <article>（2026-12-28 登录后实测）。往上第一层有图的就是这条帖子，是图片就下图片
    let v = null, box = null;
    const post = codeOf(loc.pathname, loc.href)?.kind === 'p';
    for (let e = item.parentElement; e && e !== document.body && !v && !box; e = e.parentElement) {
      if (post && showsPhoto(e)) box = e;
      else v = e.querySelector('video');
    }
    if (box) {
      out.push({ bar: item.parentElement, parent: item.parentElement, after: item, videos: [], style: 'row', icon: 'line', ref: item, align: 'left', image: true, box });
      continue;
    }
    if (!v) continue;
    // 帖子页（/reel/<短编号>/，没登录时）上那一排是横的（赞、评论、分享 | 收藏），不是 Reels 那种竖的一列
    const row = horizontal(item.parentElement, item);
    out.push({ bar: item.parentElement, parent: item.parentElement, after: item, videos: [v], style: row ? 'row' : 'col', icon: 'line', ref: item, ...(row ? { align: 'left' } : { side: 'left' }) });
  }
  return out;
}
/** 那一排是横的还是竖的：分享那一项旁边有没有和它在同一行的兄弟（有就是横的） */
function horizontal(bar, item) {
  const r = item.getBoundingClientRect();
  return [...bar.children].some(c => {
    if (c === item || c.localName.startsWith('captae-')) return false;
    const q = c.getBoundingClientRect();
    return q.width > 0 && Math.abs(q.left - r.left) > r.width / 2 && Math.abs(q.top + q.height / 2 - (r.top + r.height / 2)) < r.height / 2;
  });
}
export const CSS = ``;

/** 操作栏里的「做成图片」（2026-12-30）：信息流里的帖子、打开的帖子（/p/、/reel/ 页和弹窗）都有，图片、视频都算，分享后面；有下载按钮时排在它后面。
 *  Reels 页（/reels/）那竖的一列不放：网址跟着往下滑先换，认不准是哪一条 */
export function toolSlots(doc = document, loc = location) {
  const out = [];
  const page = /\/reels\//.test(loc.pathname) ? null : codeOf(loc.pathname, loc.href);
  for (const svg of doc.querySelectorAll('svg[aria-label]')) {
    if (!SHARE.test((svg.getAttribute('aria-label') || '').trim()) || !svg.getBoundingClientRect().width) continue;
    const btn = svg.closest('[role=button], button, a') || svg, art = svg.closest('article'), item = itemOf(btn, 3);
    if (!item) continue;
    let post = art, id = '';
    if (art) id = note(art, loc)?.key || '';
    else if (page && horizontal(item.parentElement, item)) {
      for (let e = item.parentElement; e && e !== document.body && !post; e = e.parentElement) if (e.querySelector('video') || photoIn(e)) post = e;
      id = page.code;
    }
    if (post && id) out.push({ bar: item.parentElement, parent: item.parentElement, after: item, ref: btn, style: 'row', post, id });
  }
  return out;
}

/* ---------------- 图片帖（2026-12-28，登录后在信息流、帖子页、个人主页的弹窗上实测） ----------------
 * 多张的帖子是 <ul>：第一个 <li> 只有 1px 宽，用 translateX 把总宽度撑开（张数 × 每张的宽 - 1）；后面每一张一个 <li>，translateX 是「第几张 × 宽」。
 * 网页上只有正在看的和旁边的一两张，整条帖子的图要问 Instagram 自己的接口（/api/v1/media/<数字编号>/info/，网页自己和 yt-dlp 用的都是它），
 * 只在点开菜单时问一次，用浏览器里登录的状态。接口给的最大一档就是上传时的尺寸（original_width）。
 * 接口回的图里要有网页上正在显示的那一张（比文件名）才用：弹窗里翻到下一条帖子时网址先换、图还没换，不能给错。
 * 没登录、接口读不到、对不上时退回网页上已经显示出来的，菜单里说明（partial）。 */
const APP_ID = '936619743392459'; // Instagram 网页版自己的应用编号，不带的话接口不回
const BIG = 240; // 帖子的图至少这么宽，头像小得多

/** 图片地址里的文件名：同一张图的各种尺寸、各个服务器上都一样 */
export function fileOf(u) {
  try { return new URL(u).pathname.split('/').pop() || ''; } catch { return ''; }
}
/** 短编号 → 接口用的数字编号。私密帖子的短编号后面多 28 个字符，不算在内；认不出是 '' */
export function mediaId(code) {
  const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
  let s = String(code || '');
  if (s.length > 28) s = s.slice(0, -28);
  let n = 0n;
  for (const c of s) {
    const i = A.indexOf(c);
    if (i < 0) return '';
    n = n * 64n + BigInt(i);
  }
  return n ? String(n) : '';
}
/** 帖子的图在 Instagram 自己的图片服务器上；评论里的动图有 300 多像素宽，在 cdn.fbsbx.com 上（2026-12-28 实测，弹窗里原来把它当成帖子的图） */
const isPhoto = u => { try { return /(^|\.)(cdninstagram\.com|fbcdn\.net)$/.test(new URL(u).hostname); } catch { return false; } };
/** 帖子自己的大图：在链接里的不算（「更多帖子」的格子、广告、推荐的 Reels） */
const photoIn = el => [...el.querySelectorAll('img')].find(i => isPhoto(i.currentSrc || i.src) && i.getBoundingClientRect().width >= BIG && !i.closest('a[href]')) || null;

/** 网页上现在有的几张：{list: [{pos, shown, video}], active}。pos 从 0 开始；active 是正在看的那一张在 list 里的位置，看不出是 -1 */
export function slidesOf(box) {
  const ul = [...box.querySelectorAll('ul')].find(u => [...u.children].some(l => shift(l) != null && l.getBoundingClientRect().width >= BIG));
  if (!ul) {
    const img = photoIn(box), video = !!box.querySelector('video');
    return img || video ? { list: [{ pos: 0, shown: img && !video ? img.currentSrc || img.src : '', video }], active: 0 } : { list: [], active: -1 };
  }
  // 看得见的那一块：<ul> 自己只有 1px 宽，往上第一层够宽的
  let view = ul.parentElement;
  while (view && view !== box && view.getBoundingClientRect().width < BIG) view = view.parentElement;
  const vr = (view || box).getBoundingClientRect(), mid = vr.left + vr.width / 2;
  const list = [];
  let active = -1;
  for (const li of ul.children) {
    const x = shift(li), r = li.getBoundingClientRect();
    if (x == null || r.width < BIG) continue;
    if (r.left <= mid && r.right > mid) active = list.length;
    const img = photoIn(li), video = !!li.querySelector('video');
    list.push({ pos: Math.round(x / r.width), shown: img && !video ? img.currentSrc || img.src : '', video });
  }
  return { list, active };
}
/** <li> 的 translateX（px），没有是 null */
function shift(li) {
  const m = (li.getAttribute('style') || '').match(/translateX\(\s*(-?[\d.]+)px\s*\)/);
  return m ? parseFloat(m[1]) : null;
}
/** 正在看的那一张是不是图片（多张里混着视频时，翻到视频那张照旧下视频） */
function showsPhoto(box) {
  const s = slidesOf(box), a = s.list[s.active];
  return !!a && !a.video && !!a.shown;
}

/** 图片帖是哪条帖子：信息流看帖子里的链接（都是同一个编号才认），帖子页和弹窗没有 <article>，看网址 */
export function note(box, loc = location) {
  if (!box) return null;
  if (box.localName !== 'article') {
    const c = codeOf(loc.pathname, loc.href);
    return c && c.kind === 'p' ? mk(c, box) : null;
  }
  const codes = new Map();
  for (const a of box.querySelectorAll('a[href]')) {
    const c = codeOf(a.getAttribute('href'), loc.href);
    if (c) codes.set(c.code, c);
  }
  return codes.size === 1 ? mk([...codes.values()][0], box) : null;
}

/** 接口回的一条帖子 → {list: [{pos, url}], files, title, author}：list 只有图片，files 是每一张（视频是封面）的文件名，比对用；看不懂是 null */
export function parseMedia(j) {
  const it = j && Array.isArray(j.items) ? j.items[0] : null;
  if (!it) return null;
  const all = Array.isArray(it.carousel_media) && it.carousel_media.length ? it.carousel_media : [it];
  const list = [], files = [];
  all.forEach((m, pos) => {
    const best = (m.image_versions2?.candidates || []).filter(c => /^https:/.test(c.url || '')).sort((a, b) => (b.width || 0) * (b.height || 0) - (a.width || 0) * (a.height || 0))[0];
    if (!best) return;
    files.push(fileOf(best.url));
    if (m.media_type === 1) list.push({ pos, url: best.url });
  });
  return { list, files, title: titleOf(it.caption?.text), author: it.user?.username ? '@' + it.user.username : '' };
}
const titleOf = s => [...String(s || '').replace(/\s+/g, ' ').trim()].slice(0, 40).join('').trim();

async function readMedia(code) {
  const it = await readItem(code);
  return it && parseMedia({ items: [it] });
}
/** 一条帖子的数据：先问接口（要登录）；读不到时看网页里的 JSON，没登录时 Instagram 把同样的数据写在那里（2026-12-30 实测）；这一页上没有的再取一次帖子页 */
async function readItem(code) {
  const id = mediaId(code);
  if (!id) return null;
  try {
    const r = await fetch(`/api/v1/media/${id}/info/`, { headers: { 'X-IG-App-ID': APP_ID }, signal: AbortSignal.timeout(8000) });
    const it = r.ok ? (await r.json()).items?.[0] : null;
    if (it) return it;
  } catch { /* 没登录时回的可能是登录页，不是 JSON */ }
  const here = itemIn([...document.querySelectorAll(JSON_TAG)].map(s => s.textContent), code);
  if (here) return here;
  try {
    const r = await fetch(`/p/${code}/`, { signal: AbortSignal.timeout(12000) });
    return r.ok ? itemIn([...new DOMParser().parseFromString(await r.text(), 'text/html').querySelectorAll(JSON_TAG)].map(s => s.textContent), code) : null;
  } catch { return null; }
}
const JSON_TAG = 'script[type="application/json"]';
/** 网页里的几段 JSON 里短编号是 code 的那条帖子；没有是 null */
export function itemIn(texts, code) {
  for (const s of texts) {
    if (!s.includes(`"${code}"`) || !s.includes('image_versions2')) continue;
    let j;
    try { j = JSON.parse(s); } catch { continue; }
    const todo = [j];
    while (todo.length) {
      const o = todo.pop();
      if (!o || typeof o !== 'object') continue;
      if (o.code === code && o.user && o.image_versions2) return o;
      todo.push(...Object.values(o));
    }
  }
  return null;
}

/** 帖子文字 → 片段：@某人、#话题是蓝色的（邮箱里的 @ 不算） */
function runs(s) {
  const out = [];
  let at = 0;
  for (const m of s.matchAll(/(?<![\p{L}\p{N}_.])(?:@[\w.]*\w|#[\p{L}\p{N}\p{M}_]+)/gu)) {
    if (m.index > at) out.push({ s: s.slice(at, m.index), link: false });
    out.push({ s: m[0], link: true });
    at = m.index + m[0].length;
  }
  if (at < s.length) out.push({ s: s.slice(at), link: false });
  return out;
}
/** 接口回的一条帖子 → 卡片要的样子（和 xcard.js 的 readCard 一样） */
export function cardOf(it) {
  const u = it?.user;
  if (!u?.username) return null;
  const all = Array.isArray(it.carousel_media) && it.carousel_media.length ? it.carousel_media.slice(0, 20) : [it];
  const media = all.map(m => {
    const c = (m.image_versions2?.candidates || []).filter(x => /^https:/.test(x.url || ''));
    const w = m.original_width || 0, h = m.original_height || 0;
    // 后面几档是裁成方的，不要；没写尺寸的第一个是最大的。超过 4 张时格子小，取 640 以上最小的一档就够画
    const same = c.filter(x => x.width > 0 && x.height > 0 && w && h && Math.abs(x.width / x.height - w / h) < 0.02).sort((a, b) => b.width - a.width);
    const best = (all.length > 4 && same.filter(x => x.width >= 640).pop()) || same[0] || c[0];
    return best && { kind: m.media_type === 2 ? 'video' : 'photo', url: best.url, w: w || best.width || 0, h: h || best.height || 0 };
  }).filter(Boolean);
  const n = x => (x > 0 ? x : 0);
  return {
    id: it.code || '', url: `https://www.instagram.com/p/${it.code}/`, from: 'Instagram',
    name: (u.full_name || '').trim() || u.username, handle: u.username, verified: u.is_verified ? 'blue' : '', square: false,
    avatar: u.hd_profile_pic_url_info?.url || u.profile_pic_url || '',
    created: it.taken_at ? new Date(it.taken_at * 1000).toISOString() : '',
    segs: runs((it.caption?.text || '').trim()), truncated: false, media, linkCard: null, quote: null,
    // 作者关掉了赞数显示时接口照样回一个数：网页上不给看的不画
    likes: it.like_and_view_counts_disabled ? 0 : n(it.like_count), replies: n(it.comment_count),
  };
}
/** 网页上的一条帖子 → 卡片。读回来的要有网页上正显示着的那张图（弹窗里翻到下一条时网址先换、图还没换）；读不到时 null */
export async function card(box, loc = location, read = readItem) {
  const id = toolId(box, loc);
  const it = id && await read(id);
  if (!it) return null;
  const files = [it, ...(it.carousel_media || [])].flatMap(m => (m.image_versions2?.candidates || []).map(c => fileOf(c.url)));
  const shown = slidesOf(box).list.map(s => s.shown).filter(Boolean);
  if (toolId(box, loc) !== id || (shown.length && !shown.some(s => files.includes(fileOf(s))))) return null;
  return cardOf(it);
}
const toolId = (box, loc) => (box.localName === 'article' ? note(box, loc)?.key : codeOf(loc.pathname, loc.href)?.code) || '';

/** 图片帖的图：{list: [{shown, url, jpg, pos}], active, partial, title, author}。active 是正在看的那张在 list 里的位置；partial：没读到接口，是网页上已经显示出来的几张（尺寸可能小一些，也可能不全） */
export async function images(box, loc = location, read = readMedia) {
  const own = note(box, loc);
  if (!own) return { list: [] };
  const got = await read(own.key);
  // 等接口的时候可能翻了一张、换了一条帖子：回来以后再看网页
  const dom = slidesOf(box), cur = dom.list[dom.active];
  const shown = new Map(dom.list.filter(s => s.shown).map(s => [fileOf(s.shown), s.shown]));
  if (got && dom.list.some(s => s.shown && got.files.includes(fileOf(s.shown)))) {
    const list = got.list.map(p => ({ shown: shown.get(fileOf(p.url)) || p.url, url: p.url, jpg: '', pos: p.pos }));
    const active = cur ? list.findIndex(p => fileOf(p.url) === fileOf(cur.shown)) : -1;
    return { list, active: active < 0 ? undefined : active, partial: false, title: got.title, author: got.author };
  }
  const list = dom.list.filter(s => s.shown).map(s => ({ shown: s.shown, url: s.shown, jpg: '', pos: s.pos }));
  const active = cur && cur.shown ? list.findIndex(p => p.pos === cur.pos) : -1;
  return { list, active: active < 0 ? undefined : active, partial: true };
}

/** 文件名用（接口读不到时）：作者和帖子编号 */
export function imageMeta(box, loc = location) {
  const own = note(box, loc);
  const who = [...box.querySelectorAll('a[href]')].map(a => (a.getAttribute('href') || '').match(/^\/([\w.]+)\/$/)?.[1]).find(Boolean) || '';
  return { title: [who && '@' + who, own?.key].filter(Boolean).join(' '), author: who ? '@' + who : '' };
}
