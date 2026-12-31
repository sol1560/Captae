/* 抖音：网页上的视频是哪一个，下载按钮放在哪（设计稿 work/native-buttons/design/douyin.jpg）。
 * 推荐流、精选点开的弹窗：每一格（data-e2e 是 feed-active-video 或 feed-video）上有 data-e2e-vid=<视频编号>（弹窗打开时和网址的 modal_id 一致）；单个视频页 /video/<编号> 用网址。
 * 交给下载引擎的地址写成 douyin.com/video/<编号>，下载引擎读回的 id 就是视频编号（要带浏览器里的 cookies，没登录也有，插件照常带）。
 * 按钮：视频右边那一列（头像、赞、评论、收藏、分享、听抖音、更多）里分享下面，实心图标 + 「下载」，菜单往左开。 */

export function owner(v, loc = location) {
  const box = v.closest('[data-e2e-vid]');
  let id = box ? box.getAttribute('data-e2e-vid') : '';
  if (!id) id = (loc.pathname.match(/^\/video\/(\d{6,})/) || [])[1] || '';
  if (!/^\d{6,}$/.test(id || '')) return null;
  return { url: `https://www.douyin.com/video/${id}`, key: id, n: 1, of: 1, el: box, match: x => x == null ? null : String(x) === id };
}

export function slots(doc = document) {
  const out = [];
  for (const share of doc.querySelectorAll('[data-e2e="video-player-share"]')) {
    if (!share.getBoundingClientRect().width) continue;
    const box = share.closest('[data-e2e-vid]') || share.closest('[data-e2e="feed-active-video"]');
    const v = box && box.querySelector('video');
    if (!v) continue;
    out.push({ bar: share.parentElement, parent: share.parentElement, after: share, videos: [v], ...(horizontal(share.parentElement, share) ? { style: 'row', align: 'left' } : { style: 'col', side: 'left' }), icon: 'fill', ref: share });
  }
  return out;
}
/** 那一排是横的还是竖的：分享那一项旁边有没有和它在同一行的兄弟（有就是横的） */
function horizontal(bar, item) {
  const r = item.getBoundingClientRect();
  return [...bar.children].some(c => {
    if (c === item || c.localName === 'captae-nb') return false;
    const q = c.getBoundingClientRect();
    return q.width > 0 && Math.abs(q.left - r.left) > r.width / 2 && Math.abs(q.top + q.height / 2 - (r.top + r.height / 2)) < r.height / 2;
  });
}
/** 网页上现在有的视频，一条一条的（面板里列，2026-12-30 微信群里说「抖音没有预览，不知道要下载哪个」）。
 *  推荐流、弹窗：看得见的每一格（data-e2e-vid），正在看的那一格是 feed-active-video，上下各先载好一格；
 *  从推荐流切到精选以后，推荐流的几格还藏在网页里（宽度是 0），不算；直播间那几格没有视频编号，不算。单个视频页没有这些格子，用网址。
 *  封面是格子里 biz_tag=pcweb_cover 的那张（头像、合集图标也是 douyinpic.com 上的），标题取简介里第一个话题之前的部分（和下载引擎起名一样） */
export function posts(doc = document, loc = location) {
  const out = [];
  for (const box of doc.querySelectorAll('[data-e2e-vid]')) {
    const id = box.getAttribute('data-e2e-vid') || '';
    const v = box.querySelector('video');
    if (!v || !/^\d{6,}$/.test(id) || !box.getBoundingClientRect().width || box.closest('[data-e2e="feed-live"]')) continue;
    const url = `https://www.douyin.com/video/${id}`;
    if (out.some(p => p.url === url)) continue;
    const text = q => (box.querySelector(q) || {}).innerText || '';
    out.push({ url, name: titleOf(text('[data-e2e="video-desc"]')) || text('[data-e2e="feed-video-nickname"]').trim(), img: coverOf(box), dur: secs(v), now: box.getAttribute('data-e2e') === 'feed-active-video' });
  }
  const id = (loc.pathname.match(/^\/video\/(\d{6,})/) || [])[1];
  const box = id && !out.length && doc.querySelector('[data-e2e="player-container"]');
  if (box) out.push({ url: `https://www.douyin.com/video/${id}`, name: '', img: coverOf(box), dur: secs(box.querySelector('video')), now: true });
  return out;
}
const secs = v => (v && isFinite(v.duration) && v.duration > 0 ? v.duration : 0);
const coverOf = box => { const im = [...box.querySelectorAll('img')].find(i => /[?&]biz_tag=pcweb_cover(&|$)/.test(i.src)); return im ? im.src : ''; };
export function titleOf(desc) {
  const s = String(desc || '').replace(/\s+/g, ' ').replace(/\s*(展开|收起)$/, '').trim();
  return s.split('#')[0].trim() || s;
}
export const CSS = ``;
