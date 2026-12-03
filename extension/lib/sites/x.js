/* X（2026 新版网页）：网页上的视频属于哪条帖子。
 * 每条帖子一个 <article>；引用的帖子嵌在里面（div[role=link] > article），引用帖外面那层还有一个盖满整块的链接，指向引用帖。
 * 没有 data-testid、没有 <time>（2026-11-28 实测），帖子地址取帖子头上「/用户名/status/编号」的链接。
 * 视频的编号取封面地址：amplify_video_thumb/<媒体编号>/（老视频 ext_tw_video_thumb），GIF 是 tweet_video_thumb/<文件名>。
 * 下载引擎读帖子地址回的 id 就是媒体编号，GIF 的封面地址里是同一个文件名（都实测过），交出去之前拿它们比（content.js 的 verify）。 */

const POST = /^\/(\w{1,15})\/status\/(\d+)$/;

/** 这条帖子自己的地址：属于这个 <article> 的第一个帖子链接（引用帖的链接、引用帖外面那层的链接都不算） */
function postOf(a) {
  for (const l of a.querySelectorAll('a[href*="/status/"]')) {
    if (l.closest('article') !== a) continue;
    // 引用帖外面那层盖满整块的链接（div[role=link] 里面套着引用的 <article>）不算；别的 role=link（带社群笔记的帖子整条都包在一个 role=link 里）照常
    const q = l.closest('[role="link"]');
    if (q && q !== a && a.contains(q) && q.querySelector('article')) continue;
    const m = (l.getAttribute('href') || '').match(POST);
    if (m) return { user: m[1], id: m[2] };
  }
  return null;
}

/** 视频的编号：{id}（视频）或 {thumb}（GIF 的封面文件名）；读不出是 null */
function keyOf(v) {
  const s = (v.poster || '') + ' ' + (v.currentSrc || v.src || '');
  let m = s.match(/(?:amplify_video|ext_tw_video)_thumb\/(\d+)\//) || s.match(/(?:amplify_video|ext_tw_video)\/(\d+)\//);
  if (m) return { id: m[1] };
  m = s.match(/tweet_video(?:_thumb)?\/([\w-]+)/);
  return m ? { thumb: m[1] } : null;
}

/** 下载引擎读到的 id、封面地址 和网页上的编号是不是同一个视频 */
function same(key, id, thumb) {
  if (!key || (id == null && !thumb)) return null;
  thumb = String(thumb || '');
  if (key.id) return String(id || '') === key.id || thumb.includes(`_thumb/${key.id}/`);
  return thumb.includes(`tweet_video_thumb/${key.thumb}`);
}

/** 这个视频属于哪条帖子。认不出时是 null（content.js 不下载，说明原因） */
export function owner(v, loc = location) {
  const a = v.closest('article');
  let p = a && postOf(a);
  // 帖子页的主帖、打开的媒体查看器（/用户名/status/编号/video/1）上可能没有帖子链接：这时用网址。
  // 只认最外层的帖子（引用帖一定有自己的链接）；认错了交出去之前的比对也会拦下来
  const lm = loc.pathname.match(/^\/(\w{1,15})\/status\/(\d+)/);
  if (!p && lm && (!a || !a.parentElement?.closest('article'))) p = { user: lm[1], id: lm[2] };
  if (!p) return null;
  const vids = a ? [...a.querySelectorAll('video')].filter(x => x.closest('article') === a) : [v];
  const key = keyOf(v);
  return {
    url: `https://x.com/${p.user}/status/${p.id}`,
    post: p.id,
    user: p.user,
    // 引用的帖子：菜单标题写「引用的帖子 · @用户名」
    quoted: !!(a && a.parentElement?.closest('article')),
    el: a,
    n: Math.max(1, vids.indexOf(v) + 1),
    of: Math.max(1, vids.length),
    key: key ? (key.id || key.thumb) : '',
    match: (id, thumb) => same(key, id, thumb),
  };
}

/* ---------------- 操作栏里的下载按钮（docs/DESIGN.md 第 8 节，设计稿 work/native-buttons/design/x.jpg） ----------------
 * 带视频或 GIF 的帖子：操作栏（[role=group]：回复、转帖、点赞、查看、书签、分享）里书签和分享之间。
 * 外层帖子自己没有视频、引用的帖子里有：按钮下引用帖的。一条帖子几个视频：按钮的菜单给全部和「在 Captae 里选」，每个视频上另有浮动按钮组只下那一个。 */
export function slots(doc = document) {
  const out = [];
  for (const a of doc.querySelectorAll('article')) {
    if (a.parentElement?.closest('article')) continue; // 引用的帖子没有自己的操作栏
    let videos = [...a.querySelectorAll('video')].filter(v => v.closest('article') === a);
    if (!videos.length) videos = [...a.querySelectorAll('article video')];
    // 没有视频、有图片的帖子（图片帖）：同一个位置，菜单是图片的（content.js 的 renderImages）
    const image = !videos.length && photos(a).length > 0;
    if (!videos.length && !image) continue;
    const bar = actionBar(a, videos);
    if (!bar) continue;
    const { group, share } = bar;
    out.push({ bar: group, parent: share.parentElement, before: share, videos, style: 'x', ref: share, multi: videos.length > 1, align: 'right', image, box: image ? a : null });
  }
  return out;
}

/** 操作栏是帖子底下那一排：属于这条帖子、不在视频播放器里的最后一个 [role=group]；分享是里面最后一个按钮（文字跟着 X 的语言变，不按 aria-label 找）。
 *  鼠标停到视频上时播放器的控制条也是 [role=group]，排在操作栏前面（2026-11-28 实测，原来取第一个，鼠标一停上去按钮就没了）。
 *  我们自己的两个按钮（<captae-nb> 下载、<captae-ximg> 做成图片）不算 */
function actionBar(a, videos) {
  const media = videos.map(v => v.parentElement?.parentElement?.parentElement).filter(Boolean);
  const groups = [...a.querySelectorAll('[role="group"]')].filter(g => g.closest('article') === a && !media.some(m => m.contains(g)) && g.querySelectorAll('button, a').length >= 3);
  const group = groups[groups.length - 1];
  if (!group) return null;
  const btns = [...group.querySelectorAll('button')].filter(b => !b.closest('captae-nb, captae-ximg'));
  const share = btns[btns.length - 1];
  return share ? { group, share } : null;
}

/* ---------------- 操作栏里的「做成图片」（2026-11-30，原来是鼠标停在帖子上时右上角浮出来的胶囊） ----------------
 * 每条帖子都有（不只是带视频、图片的）：分享前面；这条帖子有下载按钮时排在它后面（书签、下载、做成图片、分享，content.js 的 scanNative 排）。
 * 嵌着 X 长文的帖子不出（和原来一样：图片只有帖子开头几行和一个链接；鼠标停在上面出「存成 Markdown」）。
 * 引用的帖子没有自己的操作栏，按钮做的是外面这条；要引用的那条在它的链接上点右键（background.js 的 captae-ximg）。 */
export function toolSlots(doc = document) {
  const out = [];
  for (const a of doc.querySelectorAll('article')) {
    if (a.parentElement?.closest('article')) continue;
    if (a.querySelector('.x-article-body')) continue;
    const bar = actionBar(a, [...a.querySelectorAll('video')]);
    if (!bar) continue;
    out.push({ bar: bar.group, parent: bar.share.parentElement, before: bar.share, ref: bar.share, style: 'x', post: a });
  }
  return out;
}

/* 和 X 的 .x-engagement-button 一样：36px 高的圆角胶囊、18.75px 图标；平时是旁边按钮的次要文字色（--c，跟着 X 的浅色、暗色、黑色变），
 * 悬停和菜单开着时 X 的蓝色加一圈淡蓝底（X 自己书签、分享悬停就是这样） */
export const CSS = `
:host { display: flex; align-items: center; flex: none; }
.b.x { height: 36px; padding: 0 10px; border-radius: 9999px; color: var(--c, rgb(83, 100, 113)); }
.b.x .ico, .b.x .ico svg { width: 18.75px; height: 18.75px; }
.b.x[aria-expanded="true"] { color: rgb(29, 155, 240); background-color: rgba(29, 155, 240, 0.1); }
@media (hover: hover) and (pointer: fine) {
  .b.x:hover { color: rgb(29, 155, 240); background-color: rgba(29, 155, 240, 0.1); }
}
`;

/* ---------------- 图片帖 ----------------
 * 帖子自己的图（引用帖里的不算）：a[href$="/photo/<n>"] 里的 img，地址 pbs.twimg.com/media/<编号>?format=jpg&name=small。
 * 原图把 name 换成 orig（format 不变）；取不到原图时用 name=large。按 /photo/<n> 的 n 排顺序（X 一条帖子最多 20 张，2026-11 起；原来是 4 张） */
function photos(a) {
  const seen = new Map();
  for (const l of a.querySelectorAll('a[href*="/photo/"]')) {
    if (l.closest('article') !== a) continue;
    const n = parseInt((l.getAttribute('href').match(/\/photo\/(\d+)/) || [])[1] || '0', 10);
    const img = l.querySelector('img[src*="pbs.twimg.com/media/"]');
    if (!n || !img || seen.has(n)) continue;
    seen.set(n, img.currentSrc || img.src);
  }
  const linked = [...seen.entries()].sort((x, y) => x[0] - y[0]).map(e => e[1]);
  // 帖子页（没登录时，2026-11-28 实测）上图片不在 /photo/<n> 的链接里：按网页上的顺序取这条帖子自己的图（引用帖里的不算），一个编号只取一次
  const links = new Set([...a.querySelectorAll('a[href*="/photo/"]')].filter(l => l.closest('article') === a).map(l => l.getAttribute('href'))).size;
  if (linked.length && linked.length >= links) return linked;
  const ids = new Map();
  for (const img of a.querySelectorAll('img[src*="pbs.twimg.com/media/"]')) {
    if (img.closest('article') !== a) continue;
    const id = (img.src.match(/\/media\/([\w-]+)/) || [])[1];
    if (id && !ids.has(id)) ids.set(id, img.currentSrc || img.src);
  }
  return [...ids.values()].slice(0, 20);
}
function sized(u, name) {
  try {
    const x = new URL(u);
    if (!x.searchParams.get('format')) {
      const m = x.pathname.match(/\.(jpg|jpeg|png|webp)$/i);
      if (m) { x.pathname = x.pathname.slice(0, -m[0].length); x.searchParams.set('format', m[1].toLowerCase()); }
    }
    x.searchParams.set('name', name);
    return x.href;
  } catch { return u; }
}
/** 图片帖的图：{list: [{shown, url, jpg}], active}（X 的信息流里没有「正在看的那张」，active 不给） */
export function images(a) {
  return { list: photos(a).map(u => ({ shown: sized(u, 'large'), url: sized(u, 'orig'), jpg: '' })) };
}
/** 图片帖是哪条帖子（和 owner 一样的地址和编号，比对用帖子编号） */
export function note(a, loc = location) {
  let p = a && postOf(a);
  const lm = loc && loc.pathname && loc.pathname.match(/^\/(\w{1,15})\/status\/(\d+)/);
  if (!p && lm && (!a || !a.parentElement?.closest('article'))) p = { user: lm[1], id: lm[2] };
  if (!p) return null;
  return { url: `https://x.com/${p.user}/status/${p.id}`, key: p.id, user: p.user, n: 1, of: 1, el: a, match: x => x == null ? null : String(x) === p.id };
}
/** 文件名用：帖子文字的开头 + @作者 */
export function imageMeta(a, loc = location) {
  let p = a && postOf(a);
  const lm = loc && loc.pathname && loc.pathname.match(/^\/(\w{1,15})\/status\/(\d+)/);
  if (!p && lm && (!a || !a.parentElement?.closest('article'))) p = { user: lm[1], id: lm[2] };
  const text = [...a.querySelectorAll('[lang]')].find(e => e.closest('article') === a)?.textContent || '';
  return { title: text.replace(/\s+/g, ' ').trim().slice(0, 40) || (p ? `@${p.user} ${p.id}` : 'x'), author: p ? '@' + p.user : '' };
}
