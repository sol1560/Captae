/* Threads（threads.com，2026-12-29 没登录时在信息流、帖子页、个人主页上实测）：网页上的视频、图片是哪一条帖子，下载按钮放在哪。
 * - 每条帖子一个 [data-pressable-container]（没有 <article>）；引用的帖子在里面再套一个，它有自己的操作栏，所以按钮各管各的。
 * - 帖子自己的地址是包着 <time> 的链接 /@用户名/post/<短编号>。点开大图的查看器（/@用户名/post/<短编号>/media）里没有这个链接，看网址。
 * - 操作栏：一个 div，下面几个子元素各有一个带图标的 [role=button]（赞、评论、转发、分享，36px 高）。图标的名字跟着界面语言变，按样子认。
 *   视频上的静音按钮也是 [role=button]，多张的帖子里每个视频一个，看着也像一排：操作栏在最下面、只有一行高，取最后一个够矮的。
 * - 图片在 <picture> 里，srcset 最大的一档就是上传时的尺寸；多张的帖子全部图片都已经在网页上，不用再问接口。
 * - 视频的封面图不在 <picture> 里，<video> 在它旁边那个元素的里面几层；多张的帖子里拿封面的文件名和下载引擎读回的比，知道是第几个。
 * 下载引擎（crates/captae-core/src/sites/threads.rs）读回的 id：一个视频的帖子是短编号；几个的是列表，列表的 id 是短编号，每一项的封面就是网页上那张。 */

const POST = /^\/@([\w.]+)\/post\/([\w-]{5,})(?:\/media)?\/?$/;
const BOX = '[data-pressable-container]';
const TIME = 'a[href*="/post/"] time';
const BAR_MAX = 60; // 操作栏的高度（实测 36px）；多张的帖子那一长条有几百像素高

/** 地址里的用户名和短编号，不是帖子地址是 null */
export function postOf(href, base = 'https://www.threads.com/') {
  try {
    const u = new URL(String(href || ''), base);
    if (!/(^|\.)threads\.(com|net)$/.test(u.hostname)) return null;
    const m = decodeURIComponent(u.pathname).match(POST);
    return m ? { user: m[1], code: m[2] } : null;
  } catch { return null; }
}
/** 图片地址里的文件名：同一张图的各种尺寸、各个服务器上都一样 */
export function fileOf(u) {
  try { return new URL(u).pathname.split('/').pop() || ''; } catch { return ''; }
}
/** el 是这条帖子自己的（不是引用的帖子里的） */
const mine = (el, box) => el.closest(BOX) === box;

/** 这条帖子的用户名和短编号：看自己的时间链接；没有时（查看器）看网址，引用的帖子不看网址 */
function idOf(box, loc) {
  for (const t of box.querySelectorAll(TIME)) {
    if (!mine(t, box)) continue;
    const p = postOf(t.closest('a').getAttribute('href'), loc.href);
    if (p) return p;
  }
  return box.parentElement && box.parentElement.closest(BOX) ? null : postOf(loc.pathname, loc.href);
}

/** 视频和它的封面在哪一格：往上找到直接放着封面图的那一层 */
function frame(v, box) {
  for (let e = v.parentElement; e && e !== box; e = e.parentElement) {
    if ([...e.children].some(c => c.localName === 'img' && c.getAttribute('height') === '100%')) return e;
  }
  return v.parentElement;
}
/** 帖子里的图片和视频，按网页上的顺序：[{video, img, cover}]。video 是 <video>（还没放上来时是 null）；cover：这一格是视频 */
function tiles(box) {
  const out = [], seen = new Map();
  for (const e of box.querySelectorAll('video, picture img, img[height="100%"]')) {
    // 链接预览图、头像都在链接里：帖子自己的图只会在指向帖子的链接里（/post/<短编号>/media）
    const a = e.closest('a[href]');
    if (!mine(e, box) || (a && !postOf(a.getAttribute('href')))) continue;
    const pic = e.localName === 'img' && !!e.closest('picture');
    if (pic) { out.push({ video: null, img: e, cover: false }); continue; }
    const key = e.localName === 'video' ? frame(e, box) : e.parentElement;
    let t = seen.get(key);
    if (!t) { t = { video: null, img: null, cover: true }; seen.set(key, t); out.push(t); }
    if (e.localName === 'video') t.video = e; else t.img = e;
  }
  return out;
}

/** 下载引擎读到的 id、封面和网页上的这个是不是同一个 */
function same(code, cover, id, thumb) {
  if (id != null && String(id) === code) return true;
  const a = fileOf(cover), b = fileOf(thumb);
  if (a && b) return a === b;
  return id == null || !a ? null : false;
}

function mk(p, box, ts, t) {
  const cover = t && t.img ? t.img.currentSrc || t.img.src : '';
  return {
    url: `https://www.threads.com/@${p.user}/post/${p.code}`, key: p.code, user: p.user, el: box,
    n: Math.max(1, ts.indexOf(t) + 1), of: Math.max(1, ts.length),
    // 图片和视频混着放：菜单里不能把数目都说成视频
    mixed: ts.some(x => x.cover) && ts.some(x => !x.cover),
    match: (id, thumb) => same(p.code, cover, id, thumb),
  };
}

/** 这个视频属于哪条帖子。认不出时是 null */
export function owner(v, loc = location) {
  const box = v.closest(BOX);
  const p = box && idOf(box, loc);
  if (!p) return null;
  const ts = tiles(box);
  return mk(p, box, ts, ts.find(t => t.video === v));
}
/** 图片帖是哪条帖子 */
export function note(box, loc = location) {
  const p = box && idOf(box, loc);
  return p ? mk(p, box, [], null) : null;
}

const OWN = /^captae-/; // 我们自己的按钮：<captae-nb> 下载、<captae-ximg> 做成图片
const hasButton = el => !OWN.test(el.localName) && (el.matches('[role=button]') ? !!el.querySelector('svg') : !!el.querySelector('[role=button] svg'));
/** 操作栏、里面的几项（赞、评论、转发、分享）和最后一项（分享） */
function actionBar(box) {
  let bar = null, all = [];
  const tried = new Set();
  for (const b of box.querySelectorAll('[role=button]')) {
    if (!mine(b, box)) continue;
    for (let e = b.parentElement, k = 0; e && e !== box && k < 4; e = e.parentElement, k++) {
      if (tried.has(e)) continue;
      tried.add(e);
      const items = [...e.children].filter(hasButton);
      if (items.length < 3) continue;
      const h = e.getBoundingClientRect().height;
      if (h > 0 && h <= BAR_MAX) { bar = e; all = items; }
      break;
    }
  }
  return bar ? { bar, items: all, item: all[all.length - 1] } : null;
}

export function slots(doc = document, loc = location) {
  const out = [];
  for (const box of doc.querySelectorAll(BOX)) {
    const ts = tiles(box);
    const videos = ts.map(t => t.video).filter(Boolean), image = ts.length > 0 && ts.every(t => !t.cover);
    // 视频还没放上来（只有封面）：等它出来再放按钮，菜单要拿它认是哪一个
    if ((!videos.length && !image) || !idOf(box, loc)) continue;
    const a = actionBar(box);
    if (!a) continue;
    const ref = a.item.querySelector('svg');
    out.push({ bar: a.bar, parent: a.bar, after: a.item, videos, style: 'x', ref, align: 'left', multi: !image && ts.length > 1, image, box: image ? box : null });
  }
  return out;
}

/** 操作栏里的「做成图片」：每条帖子都有（只有文字的也有），分享后面；有下载按钮时排在它后面（content.js 的 scanTools）。
 *  引用的帖子有自己的操作栏，做的是引用的那一条 */
export function toolSlots(doc = document, loc = location) {
  const out = [];
  for (const box of doc.querySelectorAll(BOX)) {
    const p = idOf(box, loc), a = p && actionBar(box);
    if (a) out.push({ bar: a.bar, parent: a.bar, after: a.item, ref: a.item.querySelector('svg'), style: 'x', post: box, id: p.code });
  }
  return out;
}

/* 和 Threads 自己那一排一样：36px 高的圆角、20px 的图标，平时是旁边图标的颜色（--c），鼠标停上去加一层淡底 */
export const CSS = `
:host { display: flex; align-items: center; flex: none; }
.b.x { height: 36px; padding: 0 8px; border-radius: 9999px; color: var(--c, rgb(97, 97, 97)); }
.b.x .ico, .b.x .ico svg { width: 20px; height: 20px; }
.b.x[aria-expanded="true"] { background-color: color-mix(in srgb, var(--c, #999) 14%, transparent); }
@media (hover: hover) and (pointer: fine) {
  .b.x:hover { background-color: color-mix(in srgb, var(--c, #999) 14%, transparent); }
}
`;

/** srcset 里最大的一档。Threads 写成「2000w,https…」，逗号后面没有空格，地址里也有逗号，所以按「地址 空格 宽度w」取 */
export function biggest(srcset) {
  let best = '', w = 0;
  for (const m of String(srcset || '').matchAll(/(https:\/\/\S+)\s+(\d+)w/g)) if (+m[2] > w) { best = m[1]; w = +m[2]; }
  return best;
}
/** 图片帖的图：{list: [{shown, url, jpg, pos}]}。帖子横着排开几张，看不出正在看哪一张，active 不给（菜单里每张一行） */
export function images(box) {
  const list = tiles(box).map((t, pos) => ({ t, pos })).filter(x => !x.t.cover)
    .map(({ t, pos }) => { const shown = t.img.currentSrc || t.img.src; return { shown, url: biggest(t.img.getAttribute('srcset')) || shown, jpg: '', pos }; });
  return { list };
}
/** 文件名用：帖子文字的开头；没写字的用「@用户名 短编号」 */
export function imageMeta(box, loc = location) {
  const p = idOf(box, loc);
  const e = [...box.querySelectorAll('span[dir=auto]')].find(s => mine(s, box) && !s.closest('a, button, [role=button]') && !s.querySelector('time') && (s.textContent || '').trim());
  const text = [...(e ? e.textContent : '').replace(/\s+/g, ' ').trim()].slice(0, 40).join('').trim();
  return { title: text || (p ? `@${p.user} ${p.code}` : 'Threads'), author: p ? '@' + p.user : '' };
}

/* ---------------- 做成图片（2026-12-30） ----------------
 * 全从网页上那条帖子读，出来的样子和 X 的一样（lib/xcard.js 的 cardHTML 画）。网页上只有用户名，没有显示名。 */

/** 正文的一段 → 片段：文字，和蓝色的（@某人、#话题、链接，网页上显示的字） */
function runs(el, out) {
  const push = (s, link) => { if (!s) return; const last = out[out.length - 1]; if (last && last.link === link) last.s += s; else out.push({ s, link }); };
  const walk = (n, link) => {
    for (const c of n.childNodes) {
      if (c.nodeType === 3) push(c.nodeValue, link);
      else if (c.localName === 'br') push('\n', link);
      else if (c.nodeType === 1 && c.localName !== 'svg' && c.getAttribute('role') !== 'button') walk(c, link || c.localName === 'a');
    }
  };
  walk(el, false);
}
const before = (a, b) => !!(a.compareDocumentPosition(b) & 4);
/** 正文：每一段一个 span[dir=auto]，各包一层，并排在同一个父元素里。在时间后面、图片和操作栏前面；视频上标着的人名、「已置顶」这些也是 span，不算 */
function textOf(box, time, ends) {
  const p = box.querySelectorAll('span[dir="auto"]');
  const first = [...p].find(s => {
    const a = s.closest('a[href]');
    // 引用的帖子整块在指向它自己的链接里
    return mine(s, box) && !s.closest('[role=button]') && (!a || !!postOf(a.getAttribute('href'))) && !s.querySelector('time') && !s.closest('time') && before(time, s) && ends.every(e => before(s, e)) && s.textContent.trim();
  });
  const out = [];
  if (!first) return out;
  const wrap = first.parentElement, list = wrap.parentElement ? [...wrap.parentElement.children].map(w => [...w.children].find(c => c.localName === 'span' && c.getAttribute('dir') === 'auto')).filter(Boolean) : [];
  for (const s of list.includes(first) ? list : [first]) {
    if (out.length) out.push({ s: '\n\n', link: false });
    runs(s, out);
  }
  // 两段中间的空行并到前一段文字里
  return out.reduce((r, x) => { const l = r[r.length - 1]; if (l && l.link === x.link) l.s += x.s; else r.push({ ...x }); return r; }, []);
}
/** 链接卡片：去外面的链接里有一张大图或者一块标题。里面第一行是网站，第二行是标题 */
function linkOf(box) {
  for (const a of box.querySelectorAll('a[href]')) {
    if (!mine(a, box) || a.closest('span[dir="auto"]') || postOf(a.getAttribute('href')) || !/^https?:/.test(a.getAttribute('href'))) continue;
    const s = [...a.querySelectorAll('span[dir="auto"]')].map(e => e.textContent.trim()).filter(Boolean);
    if (!s.length) continue;
    const img = a.querySelector('img[height="100%"]');
    return { el: a, card: { domain: s.length > 1 ? s[0] : '', title: s.length > 1 ? s[1] : s[0], desc: '', img: img ? img.currentSrc || img.src : '' } };
  }
  return null;
}
/** 操作栏上的数：「127」是数，「46.1万」「10.6K」照网页上写的 */
export function countOf(item) {
  const s = [...(item ? item.querySelectorAll('span') : [])].filter(e => !e.children.length).map(e => e.textContent.trim()).find(t => /\d/.test(t)) || '';
  return /^\d+$/.test(s) ? +s : s || 0;
}

/** 一条帖子 → 卡片要的样子（和 xcard.js 的 readCard 一样）；读不出时 null */
export function card(box, loc = location, quoted = false) {
  const p = idOf(box, loc);
  const time = p && [...box.querySelectorAll('time')].find(t => mine(t, box));
  if (!time) return null;
  const ts = tiles(box), a = actionBar(box), link = linkOf(box);
  const inner = quoted ? null : [...box.querySelectorAll(BOX)].find(b => b.parentElement.closest(BOX) === box);
  const px = (e, k) => { const n = +(e.getAttribute(k) || ''); return n > 0 ? n : 0; };
  const media = ts.map(t => ({
    kind: t.cover ? 'video' : 'photo',
    url: !t.img ? '' : t.cover ? t.img.currentSrc || t.img.src : biggest(t.img.getAttribute('srcset')) || t.img.currentSrc || t.img.src,
    w: t.img ? px(t.img, 'width') : 0, h: t.img ? px(t.img, 'height') : 0,
  })).filter(m => m.url).slice(0, 20);
  const face = [...box.querySelectorAll('a[href] img')].find(i => mine(i, box) && !postOf(i.closest('a').getAttribute('href')) && before(i, time));
  // 认证的标记：名字和时间之间、不在按钮里的图标（话题前面的「›」没有 role）
  const tick = [...box.querySelectorAll('svg[role="img"]')].some(s => mine(s, box) && !s.closest('[role=button]') && before(s, time));
  const post = {
    id: p.code, url: `https://www.threads.com/@${p.user}/post/${p.code}`, from: 'Threads',
    name: p.user, handle: p.user, verified: tick ? 'blue' : '', square: false,
    avatar: face ? face.currentSrc || face.src : '',
    created: time.getAttribute('datetime') || '',
    segs: textOf(box, time, [...ts.map(t => t.video || t.img), a && a.bar, link && link.el, inner].filter(Boolean)),
    truncated: false, media,
    linkCard: media.length || !link ? null : link.card,
    quote: inner ? card(inner, loc, true) : null,
    likes: a ? countOf(a.items[0]) : 0, replies: a ? countOf(a.items[1]) : 0,
  };
  return post.segs.length || media.length || post.linkCard || post.quote ? post : null;
}
