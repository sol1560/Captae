/* B 站：网页上的视频是哪个视频（哪一 P）。靠认帖子：B 站的视频元素上没有编号（地址是 blob: 或只带 cid 的 CDN 地址）。
 * 视频页的播放器：网址里的 BV 号和 p=；首页、搜索页鼠标停在卡片上的预览：卡片上的视频链接（预览播放器就在这个链接里面）。
 * 下载引擎读回的 id：单 P 是 BV 号，分 P 是「BV 号_p2」；多 P 的视频不带 p= 时读回的是列表，各条也是这样编号。
 * 老的 av 号地址（/video/av170001）读回来的也是 BV 号：按 B 站公开的换算算出 BV 号再比（原来 key 是 av 号，永远「没对上」）。
 * 番剧页（/bangumi/play/…）照网址交出去，不比对（编号的写法不一样）。 */

const BV = /\/video\/(BV[0-9A-Za-z]{10}|av\d+)(?=[/?#]|$)/i;

/* av 号 → BV 号（B 站 2024 年起的换算，支持 2^51 以内的大 av 号）：(2^51 | av) ^ XOR 按 58 进制从最后一位往前写，再换两组位置。
 * 对照（scripts/test-extension.mjs）：av170001 = BV17x411w7KC，av2 = BV1xx411c7mD，av80433022 = BV1GJ411x7h7 */
const XOR = 23442827791579n, MAX_AID = 1n << 51n, BASE = 58n;
const ABC = 'FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf';
export function av2bv(av) {
  const aid = BigInt(String(av).replace(/^av/i, '') || '0');
  if (aid <= 0n || aid >= MAX_AID) return '';
  const b = [...'BV1000000000'];
  let v = (MAX_AID | aid) ^ XOR;
  for (let i = b.length - 1; v > 0n && i >= 3; i--) { b[i] = ABC[Number(v % BASE)]; v /= BASE; }
  [b[3], b[9]] = [b[9], b[3]];
  [b[4], b[7]] = [b[7], b[4]];
  return b.join('');
}
/** 网址里的视频编号统一成 BV 号（av 号换算过去；大小写照 B 站的写法） */
export function bvOf(raw) {
  const s = String(raw || '');
  if (/^av\d+$/i.test(s)) return av2bv(s);
  return /^bv[0-9A-Za-z]{10}$/i.test(s) ? 'BV' + s.slice(2) : '';
}

function forVideo(bv, part, url) {
  const want = part > 1 ? [`${bv}_p${part}`] : [bv, `${bv}_p1`];
  return { url, key: part > 1 ? `${bv}_p${part}` : bv, n: 1, of: 1, match: x => x == null ? null : want.includes(String(x)) };
}

export function owner(v, loc = location) {
  // 卡片上的悬停预览（首页、搜索、视频页右边的推荐）：预览播放器就放在卡片自己的链接 a.bili-video-card__image--link 里面
  const a = v.closest('a[href*="/video/"]') || v.closest('.bili-video-card, .bili-feed-card, .video-card, [class*="video-card"]')?.querySelector('a[href*="/video/"]');
  if (a) {
    const m = (a.getAttribute('href') || '').match(BV);
    const bv = m ? bvOf(m[1]) : '';
    return bv ? forVideo(bv, 1, `https://www.bilibili.com/video/${bv}`) : null;
  }
  // 视频页、番剧页的播放器（#bilibili-player）；首页的预览也是同一种播放器（.bpx-player-container），所以只认这个 id
  if (v.closest('#bilibili-player, #playerWrap')) {
    if (/^\/bangumi\//.test(loc.pathname)) return { url: loc.href, key: '', n: 1, of: 1, match: () => null };
    const m = loc.pathname.match(BV);
    const bv = m ? bvOf(m[1]) : '';
    if (!bv) return null;
    return forVideo(bv, parseInt(new URLSearchParams(loc.search).get('p') || '1', 10) || 1, loc.href);
  }
  return null;
}

/* 卡片上的悬停预览不出浮动按钮组（GitHub issue #25）：首页、搜索页、UP 主空间、热门、视频页右边的推荐，鼠标停在卡片上时 B 站放一个预览播放器，
 * 贴满封面（首页 1440 宽时 250×141，2026-12-17 实测），够浮动按钮组的大小，按钮组贴在视频右上角、层级最高，正好盖住 B 站自己的「稍后观看」。
 * 预览播放器在卡片里：.bili-video-card（首页、搜索页、UP 主空间）、.bili-feed-card（首页）、.video-card（热门）、.card-box（视频页右边的推荐），
 * 播放器本身是 .v-inline-player（首页、搜索页）、.v-recommend-inline-player（右边的推荐）；卡片换了外层的写法时，包着它的视频链接也认。
 * 视频页、番剧页的播放器（#bilibili-player）不算：视频页有操作栏里的按钮，番剧页找不到操作栏，浮动按钮组照旧。
 * 卡片上的视频要下：点进视频页用操作栏里的按钮，或者在卡片上右键「用 Captae 下载」。 */
const CARD = '.bili-video-card, .bili-feed-card, .video-card, .video-page-card-small, .card-box, .v-inline-player, .v-recommend-inline-player';
export function noOverlay(v) {
  if (v.closest('#bilibili-player, #playerWrap')) return false;
  return !!(v.closest(CARD) || v.closest('a[href*="/video/"]'));
}

/* ---------------- 工具栏里的下载按钮（设计稿 work/native-buttons/design/bilibili.jpg） ----------------
 * 视频页「点赞 投币 收藏 转发」后面，实心图标 + 「下载」。间距是「转发」自己的右外边距给的（1440 宽 8px、1920 宽 18px），按钮本身不加。
 *
 * 等 B 站的主程序接管了网页再放（GitHub issue #27，2026-12-17 实测）：视频页是 Vue 2 服务端渲染的，
 * #app 带 data-server-rendered，主程序要等播放器初始化完（实测 1.5–6 秒，限速 800 kbps、CPU 降 4 倍时 4–64 秒）才接管（hydrate），接管一开始就把这个属性去掉。
 * 原来播放器的 <video> 一出来就放（约 0.3 秒），接管时 Vue 发现操作栏里多了一个元素、和它渲染的对不上，就扔掉服务端渲染的整个 #app 重画一遍，
 * 另外挂在旧 DOM 上的页头（#biliMainHeader 里的导航栏）跟着没了，只剩一条空白（测试浏览器里开插件 4 次 4 次没页头，不开插件都在）。
 * 所以 data-server-rendered 还在时什么都不放：content.js 的观察器盯着这个属性，一去掉就重新扫、补上按钮。
 * 外壳也不再用 B 站自己的类名 toolbar-left-item-wrap：B 站给它的样式带 Vue 的作用域属性，本来就套不到我们的元素上（实测按钮的宽、外边距和不加类名一样），
 * 留着它只会让 B 站自己按这个类名找元素的脚本把我们的按钮也算进去。 */
export function slots(doc = document) {
  const main = doc.querySelector('.video-toolbar-left-main');
  const v = doc.querySelector('#bilibili-player video');
  if (!main || !v) return [];
  if (main.closest('[data-server-rendered]')) return [];
  const items = main.querySelectorAll(':scope > .toolbar-left-item-wrap');
  const last = items[items.length - 1];
  if (!last) return [];
  return [{ bar: main, parent: main, after: last, videos: [v], style: 'bili', ref: last.querySelector('.video-toolbar-left-item, div') || last, align: 'left' }];
}

/* 和「点赞 投币 收藏 转发」一样：28px 图标 + 13px 字，颜色取旁边那个（--c），悬停 B 站蓝 */
export const CSS = `
:host { display: flex; align-items: center; }
.b.bili { height: 28px; gap: 8px; color: var(--c, #61666d); font-size: 13px; font-weight: 500; line-height: 28px; white-space: nowrap; }
.b.bili .ico, .b.bili .ico svg { width: 28px; height: 28px; }
.b.bili[aria-expanded="true"] { color: #00aeec; }
@media (hover: hover) and (pointer: fine) {
  .b.bili:hover { color: #00aeec; }
}
`;
