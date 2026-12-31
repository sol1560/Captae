/* 一个标签页里「找到的东西」怎么合并（background.js 用；不碰 chrome.*，scripts/test-extension.mjs 直接测）。
 *
 * 帖子（src: 'post'）：一页里有好几个视频的网站（现在是抖音：推荐流、精选点开的弹窗），由站点模块的 posts() 从网页上读出来，
 * 每条带封面、标题、时长和帖子地址，和 src: 'page' 一样整页交给下载引擎。
 * 小图片（t.small）：不到「大图」标准的图，另外放着，不算进数量，面板里点了「显示」才列。 */
import { pageSite } from './sniff.js';

export const MAX_ITEMS = 60;
const MAX_POSTS = 40;
const MAX_SMALL = 150;

/** 整页交给下载引擎的（按清晰度高度选、不带 Referer、名字用帖子的）：这个标签页的网页，或者网页上的一条帖子 */
export const isWhole = it => it.src === 'page' || it.src === 'post';
/** 按编号找：列出来的、小图片里的都算 */
export const findItem = (t, id) => t.items.find(i => i.id === id) || (t.small || []).find(i => i.id === id) || null;

const https = u => typeof u === 'string' && /^https:\/\//.test(u);
const hostOf = u => { try { return new URL(u).hostname; } catch { return ''; } };

/** 去掉参数和 # 后面那段（单个视频页的地址常带着来源参数） */
const bare = u => String(u).split(/[?#]/)[0];

/** 把网页上读到的帖子并进 t.items。posts：最近看的在前，正在看的那条带 now。返回列表有没有变。
 *  帖子已经在列表里的（同一个地址，单个视频页的 page 那一条也算）只补封面、标题、时长；
 *  认出了帖子，原来嗅探到的视频直链就去掉：抖音的那些是同一批视频的分段，或者推荐流里直播间的预览（stream-<数字>），看不出是哪个、也没有封面。正在下的留着 */
export function mergePosts(t, posts, clock) {
  if (!Array.isArray(posts)) return false;
  const before = JSON.stringify(t.items);
  const got = [];
  for (const p of posts.slice(0, MAX_POSTS)) {
    const site = p && typeof p.url === 'string' ? pageSite(p.url) : null;
    if (!site || got.some(i => i.url === p.url)) continue;
    let it = t.items.find(i => i.url === p.url || (i.src === 'page' && bare(i.url) === p.url));
    if (!it) it = { id: 'p' + Math.random().toString(36).slice(2, 9), src: 'post', kind: 'video', name: '', url: p.url, site, q: true, host: hostOf(p.url), at: Date.now() };
    // 封面地址带签名、会过期：每次换成新的
    if (https(p.img)) it.img = p.img;
    if (p.name && !it.named) it.name = String(p.name).slice(0, 200);
    if (!it.name) it.name = site;
    if (p.dur > 0 && !it.dur) it.dur = clock(p.dur);
    if (p.now) it.now = true; else delete it.now;
    got.push(it);
  }
  if (got.length) {
    // posts 是网页上完整的历史（content.js 的 seenPosts，最多 40 条）：里面已经没有的旧帖子也去掉，不然一直往下划会占着位置，把最近看的挤掉
    const rest = t.items.filter(i => !got.includes(i) && (t.dl[i.id] || !(i.src === 'post' || (i.src === 'sniff' && i.kind === 'video'))));
    for (const i of rest) delete i.now;
    const page = rest.filter(i => i.src === 'page'), other = rest.filter(i => i.src !== 'page');
    // 放不下时先去掉最早看过的帖子，网页上别的东西不挤掉
    const room = Math.max(1, MAX_ITEMS - page.length - other.length);
    t.items = [...page, ...got.filter((i, k) => k < room || t.dl[i.id]), ...other];
  }
  return JSON.stringify(t.items) !== before;
}

/** 网页上现在的小图片。换掉上一次的（编号照旧，正在下的留着），已经列成大图的不重复 */
export function mergeSmall(t, list, classify, fileName) {
  const old = t.small || [];
  const out = [];
  for (const m of Array.isArray(list) ? list : []) {
    if (out.length >= MAX_SMALL) break;
    if (!m || typeof m.url !== 'string') continue;
    const url = m.url.split('#')[0];
    if (t.items.some(i => i.url === url) || out.some(i => i.url === url)) continue;
    // 只收看得出是图片的地址（和大图同一套规则）：没有扩展名的会被当成网页交给下载引擎，下不下来
    const c = classify({ url, type: 'image', contentType: '', length: 1e6, status: 200 });
    if (!c || c.kind !== 'image') continue;
    out.push(old.find(i => i.url === url) || {
      id: 's' + Math.random().toString(36).slice(2, 9), src: 'sniff', kind: 'image', small: true, ext: c.ext, name: fileName(url), url, size: 0,
      host: hostOf(url), dims: m.w ? [m.w, m.h] : undefined, variants: [], q: false, at: Date.now(),
    });
  }
  t.small = [...out, ...old.filter(i => t.dl[i.id] && !out.includes(i))];
}
