/* 帖子做成图片（X；Threads、Instagram 的数据由站点模块的 card 读，画法一样）：
 * - 数据：从用户正在看的网页上那条帖子的 DOM 读（readCard），新版、旧版（data-testid）两套标记都认。原来取的是 X 给网页嵌入帖子用的公开接口
 *   （cdn.syndication.twimg.com/tweet-result），2026-12 起没带签名的请求一律回 403，不用了。
 * - 出图：卡片是一段带内联样式的 HTML，放进 SVG 的 <foreignObject> 当图片画到 canvas 上，按 3 倍画（600 宽的卡片出 1800 宽的 PNG）。
 *   图片（头像、配图）先由后台取成 data URL 塞进去：SVG 当图片用时不会去网上取东西，canvas 也就不会被「污染」、能导出。
 *   字体用系统字体（苹方、SF、系统 emoji），系统字体在 SVG 图片里能用，不用打包。
 * - 译文：X 网页上 Grok 翻译的正文（content.js 从网页上读），卡片里可以只写原文、只写译文或者两个都写（opts.text）。
 * 图标来自 Hugeicons Free（MIT），路径数据原样。 */

import { ARTICLE_BODY, note, quoteOf, sized } from './sites/x.js';
import { EMOJI, looksCut, moreButton, own, plainText, postText, quotedPost, readArticle, snowflake } from './article.js';

/* ---------------- 从网页上读 ---------------- */

/** 正文元素 → 片段：普通文字和蓝色的（@某人、#话题、链接），链接用网页上显示的字。quoted：引用的帖子 */
function segments(el, quoted) {
  const out = [];
  const push = (s, link) => { if (!s) return; const last = out[out.length - 1]; if (last && last.link === link) last.s += s; else out.push({ s, link }); };
  // 旧版网页的链接里藏着不显示的「https://」（字号 0）
  const hidden = e => { try { return parseFloat(getComputedStyle(e).fontSize) === 0; } catch { return false; } };
  // 新版网页引用框里的 @某人、#话题、链接不是 <a>，是多套了一层的 <span>
  const entity = e => quoted && e.tagName === 'SPAN' && e.parentElement?.tagName === 'SPAN' && !e.children.length && /^([@#$]\S+|\S+\.\S+)$/.test(e.textContent);
  const walk = (n, link) => {
    for (const c of n.childNodes) {
      if (c.nodeType === 3) push(c.nodeValue, link);
      else if (c.nodeType !== 1 || c.tagName === 'BUTTON') continue;
      else if (c.tagName === 'IMG') push(EMOJI.test(c.getAttribute('src') || '') ? c.getAttribute('alt') || '' : '', link);
      else if (c.tagName === 'BR') push('\n', link);
      else if (!hidden(c)) walk(c, link || c.tagName === 'A' || entity(c));
    }
  };
  walk(el, false);
  if (out.length) { out[0].s = out[0].s.replace(/^\s+/, ''); out[out.length - 1].s = out[out.length - 1].s.replace(/\s+$/, ''); }
  return out.filter(x => x.s);
}

/** 作者那一行：{name, handle, verified}。新版：@用户名是 [dir=ltr]，往上到包着名字（[dir=auto]）的那一层；旧版是 data-testid="User-Name"（第一块名字，第二块 @用户名 和时间） */
function author(a, user) {
  const old = own(a, '[data-testid="User-Name"]')[0];
  let box = old, name = old && old.children[0], handle = user;
  if (old) handle = (plainText(old.children[1] || old).match(/@(\w{1,15})/) || [])[1] || user;
  else {
    const at = own(a, '[dir="ltr"]').find(e => { const s = e.textContent.trim(); return user ? s.toLowerCase() === '@' + user.toLowerCase() : /^@\w{1,15}$/.test(s); });
    if (at) handle = at.textContent.trim().slice(1);
    for (box = at; box && box !== a; box = box.parentElement) if ((name = box.querySelector('[dir="auto"]'))) break;
  }
  const use = box && box.querySelector('use[href*="icon-verified"]'), svg = box && box.querySelector('[data-testid="icon-verified"]');
  const kind = use ? use.getAttribute('href') : '';
  // 旧版的标记没有名字：金色的是渐变，灰色的写着颜色
  const gold = /business/.test(kind) || !!svg?.querySelector('linearGradient'), gray = /government/.test(kind) || /#829aab/i.test(svg?.innerHTML || '');
  return { name: (name && plainText(name).trim()) || handle, handle, verified: gold ? 'gold' : gray ? 'gray' : use || svg ? 'blue' : '' };
}

const num = (a, act, ids) => {
  const b = own(a, `[data-engagement-action="${act}"] button, ${ids}`)[0];
  // 按钮上显示的是「1.9万」，完整的数字在 aria-label 里（「19741 次点赞。点赞」）；没有数字、只有缩写（读不准）时是 0
  const m = (b?.getAttribute('aria-label') || '').match(/(?<![\d.,])(?:\d{1,3}(?:[.,\u00a0\u202f\u2019]\d{3})+|\d+)(?![.,]?\d|[KMB万萬亿億천만억])/i);
  return m ? +m[0].replace(/\D/g, '') : 0;
};

/** 这条帖子自己的图和视频，按网页上的顺序；skip 里面的（长文卡片的封面）不算 */
function mediaOf(a, skip) {
  const got = new Map();
  const px = (e, k) => { const n = +e.getAttribute(k); return n > 0 ? n : 0; };
  for (const e of own(a, 'img, video')) {
    if (skip?.contains(e) || e.closest('[data-testid="card.wrapper"]')) continue;
    const video = e.tagName === 'VIDEO', src = (video ? e.getAttribute('poster') : e.getAttribute('src')) || '';
    const m = src.match(/pbs\.twimg\.com\/(media|\w*video_thumb)\/([\w-]+)/);
    if (!m) continue;
    // 有的视频封面也是 /media/ 的图，播放器里另有一张同样的 <img>：算一个，按视频画
    const had = got.get(m[2]), kind = video || m[1] !== 'media' ? 'video' : 'photo';
    if (had) { if (kind === 'video') had.kind = kind; continue; }
    got.set(m[2], { kind, url: src, w: px(e, 'width'), h: px(e, 'height') });
  }
  const list = [...got.values()].slice(0, 20);
  // 超过 4 张时格子小，取 medium（最长边 1200）就够画
  for (const x of list) if (/\/media\//.test(x.url)) x.url = sized(x.url, list.length > 4 ? 'medium' : 'large');
  return list;
}

/** 链接卡片：正文外面、里面是整块（<div>）的 t.co 链接。大图卡片里只有标题，网站写在下面另一个同样的链接里（「自 vercel.com」）；小图卡片里依次是网站、标题、简介 */
function linkCardOf(a) {
  const t = postText(a);
  const links = own(a, 'a[href*="//t.co/"]').filter(l => !t?.contains(l));
  const lines = l => [...l.querySelectorAll('div')].filter(d => !d.querySelector('div')).map(d => plainText(d).trim()).filter(Boolean);
  const box = links.find(l => lines(l).length);
  if (!box) return null;
  const s = lines(box), rest = links.filter(l => l !== box && l.getAttribute('href') === box.getAttribute('href')).map(l => l.textContent).join(' ');
  const [domain, title, desc = ''] = s.length > 1 ? s : [(rest.match(/[\w-]+(?:\.[\w-]+)+/) || [])[0] || '', s[0]];
  const img = (box.closest('[data-testid="card.wrapper"]') || box).querySelector('img[src*="pbs.twimg.com/"]');
  return { title, desc, domain, img: img ? img.getAttribute('src') : '' };
}

function read(a, p, quoted, loc) {
  // 打开了的 X 长文嵌在帖子里：和信息流里一样只画封面和标题，长文的正文、配图不算这条帖子的
  const long = !quoted && a.querySelector(ARTICLE_BODY) ? readArticle(document, loc) : null;
  const text = postText(a), el = text?.closest(ARTICLE_BODY) ? null : text;
  const who = author(a, p?.user || '');
  if (!who.handle) return null;
  // X 长文的卡片（信息流里）：封面和标题画成链接卡片。引用的长文不画链接卡片：标题当正文，封面当配图
  const at = own(a, '[dir="auto"].font-article')[0], cover = quoted ? null : at?.closest('a');
  const media = long ? [] : mediaOf(a, cover);
  const segs = el ? segments(el, quoted) : quoted && at ? [{ s: plainText(at).trim(), link: false }] : [];
  const pic = own(a, 'img[src*="profile_images/"]')[0];
  const shape = pic?.closest('.x-avatar');
  // 编号是雪花编号，高位是时间；2010 年 11 月以前的编号不是，旧版网页上有 <time>
  const ms = snowflake(p?.id), time = own(a, 'time[datetime]')[0];
  const cut = quoted && !!el && looksCut(el);
  if (cut) segs.push({ s: '…', link: false });
  const q = quoted ? null : quoteOf(a);
  const post = {
    id: p?.id || '',
    url: p ? `https://x.com/${p.user}/status/${p.id}` : '',
    ...who,
    avatar: pic ? pic.getAttribute('src').replace(/_(?:normal|mini|bigger|x96|200x200)(\.\w+)$/, '_400x400$1') : '',
    // 企业、政府账号的头像是方的（新版 .x-avatar 上是 rounded-[10%]，圆的是 rounded-full；旧版用 shape-square 裁）
    square: shape ? /(^|\s)rounded-\[/.test(shape.getAttribute('class') || '') : !!pic?.closest('[style*="shape-square"]'),
    created: ms ? new Date(ms).toISOString() : time ? time.getAttribute('datetime') : '',
    segs,
    // 还折叠着的长帖（content.js 先展开再读）；引用框里 X 只放长帖的前一段，没有记号，按长度估
    truncated: cut || !!moreButton(a),
    media,
    linkCard: long ? { title: long.title, desc: '', domain: '', img: long.cover } : media.length ? null : cover ? { title: plainText(at).trim(), desc: '', domain: '', img: sized(cover.querySelector('img[src*="/media/"]')?.getAttribute('src') || '', 'large') } : linkCardOf(a),
    quote: q ? read(q, quotedPost(a), true, loc) : null,
    likes: num(a, 'like', '[data-testid="like"], [data-testid="unlike"]'),
    replies: num(a, 'reply', '[data-testid="reply"]'),
  };
  return segs.length || media.length || post.linkCard || post.quote ? post : null;
}

/** 网页上的一条帖子（<article>）→ 卡片要的样子；读不出时 null */
export function readCard(a, loc = location) {
  const p = note(a, loc);
  return p && read(a, { user: p.user, id: p.key }, false, loc);
}

/** 网页上读到的纯文字（译文）→ 片段：原文里蓝色的那些（@某人、#话题、链接）译文里原样出现时，照样标蓝。长的先认 */
export function textSegs(text, like = []) {
  const keys = [...new Set(like.filter(x => x.link).map(x => x.s.trim()).filter(k => k.length > 1))].sort((a, b) => b.length - a.length);
  const out = [];
  let rest = String(text || '').replace(/\s+$/, '');
  while (rest) {
    let at = -1, key = '';
    for (const k of keys) {
      const i = rest.indexOf(k);
      if (i >= 0 && (at < 0 || i < at)) { at = i; key = k; }
    }
    if (at < 0) { out.push({ s: rest, link: false }); break; }
    if (at) out.push({ s: rest.slice(0, at), link: false });
    out.push({ s: key, link: true });
    rest = rest.slice(at + key.length);
  }
  return out;
}

/** 卡片里所有要换成 data URL 的图片地址（交给后台去取） */
export function imageUrls(p) {
  if (!p) return [];
  return [p.avatar, ...p.media.map(m => m.url), p.linkCard?.img, ...imageUrls(p.quote)].filter(Boolean);
}

/* ---------------- 卡片 ---------------- */

const esc = s => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const svg = (paths, size, extra = '') => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" ${extra}>${paths}</svg>`;
// Hugeicons Free：CheckmarkBadge01Icon、FavouriteIcon、Comment01Icon、PlayIcon、TranslateIcon
const BADGE = '<path d="M18.9905 19H19M18.9905 19C18.3678 19.6175 17.2393 19.4637 16.4479 19.4637C15.4765 19.4637 15.0087 19.6537 14.3154 20.347C13.7251 20.9374 12.9337 22 12 22C11.0663 22 10.2749 20.9374 9.68457 20.347C8.99128 19.6537 8.52349 19.4637 7.55206 19.4637C6.76068 19.4637 5.63218 19.6175 5.00949 19C4.38181 18.3776 4.53628 17.2444 4.53628 16.4479C4.53628 15.4414 4.31616 14.9786 3.59938 14.2618C2.53314 13.1956 2.00002 12.6624 2 12C2.00001 11.3375 2.53312 10.8044 3.59935 9.73817C4.2392 9.09832 4.53628 8.46428 4.53628 7.55206C4.53628 6.76065 4.38249 5.63214 5 5.00944C5.62243 4.38178 6.7556 4.53626 7.55208 4.53626C8.46427 4.53626 9.09832 4.2392 9.73815 3.59937C10.8044 2.53312 11.3375 2 12 2C12.6625 2 13.1956 2.53312 14.2618 3.59937C14.9015 4.23907 15.5355 4.53626 16.4479 4.53626C17.2393 4.53626 18.3679 4.38247 18.9906 5C19.6182 5.62243 19.4637 6.75559 19.4637 7.55206C19.4637 8.55858 19.6839 9.02137 20.4006 9.73817C21.4669 10.8044 22 11.3375 22 12C22 12.6624 21.4669 13.1956 20.4006 14.2618C19.6838 14.9786 19.4637 15.4414 19.4637 16.4479C19.4637 17.2444 19.6182 18.3776 18.9905 19Z" fill="currentColor" stroke="currentColor" stroke-width="1.5"/><path d="M9 12.8929C9 12.8929 10.2 13.5447 10.8 14.5C10.8 14.5 12.6 10.75 15 9.5" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>';
const HEART = '<path d="M2 8.69444C2 13.0348 7.58942 17.858 10.4107 19.9677C11.3601 20.6776 12.6399 20.6776 13.5893 19.9677C16.4106 17.858 22 13.0348 22 8.69444C22 5.82563 19.8947 3.5 17 3.5C15.5 3.5 14 4 12 6C10 4 8.5 3.5 7 3.5C4.10526 3.5 2 5.82563 2 8.69444Z" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6"/>';
const BUBBLE = '<path d="M8 13.0012H16M8 8.00122H12" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6"/><path d="M12 18.0012H15C18.2998 18.0012 19.9497 18.0012 20.9749 16.9761C22 15.951 22 14.3011 22 11.0012V9.50122C22 6.20139 22 4.55147 20.9749 3.52635C19.9497 2.50122 18.2998 2.50122 15 2.50122H9C5.70017 2.50122 4.05025 2.50122 3.02513 3.52635C2 4.55147 2 6.20139 2 9.50122V14.0012C2 14.4656 2 14.6978 2.02201 14.8931C2.20484 16.5158 3.48545 17.7964 5.10812 17.9792C5.30344 18.0012 5.53563 18.0012 6 18.0012V20.0819C6 20.9044 6 21.3157 6.26407 21.457C6.52814 21.5983 6.87033 21.3702 7.5547 20.914L12 18.0012Z" stroke="currentColor" stroke-linecap="square" stroke-linejoin="round" stroke-width="1.6"/>';
const PLAY = '<path d="M18.8906 12.846C18.5371 14.189 16.8667 15.138 13.5257 17.0361C10.296 18.8709 8.6812 19.7884 7.37983 19.4196C6.8418 19.2671 6.35159 18.9776 5.95624 18.5787C5 17.6139 5 15.7426 5 12C5 8.2574 5 6.3861 5.95624 5.42132C6.35159 5.02245 6.8418 4.73288 7.37983 4.58042C8.6812 4.21165 10.296 5.12907 13.5257 6.96393C16.8667 8.86197 18.5371 9.811 18.8906 11.154C19.0365 11.7084 19.0365 12.2916 18.8906 12.846Z" fill="#fff" stroke="#fff" stroke-linejoin="round" stroke-width="1.5"/>';
const TRANSLATE = '<path d="M5 5.82759H7.7M11 5.82759H9.5M7.7 5.82759H9.5M7.7 5.82759V5M9.5 5.82759C9.18351 6.95937 8.52075 8.02923 7.76429 8.96946M5.83571 11C6.44723 10.4377 7.13788 9.74802 7.76429 8.96946M7.76429 8.96946C7.37857 8.51724 6.83857 7.78558 6.68429 7.45455M7.76429 8.96946L8.92143 10.1724" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5"/><path d="M13.5 19L14.3333 17M18.5 19L17.6667 17M14.3333 17L16 13L17.6667 17M14.3333 17H17.6667" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5"/><path d="M14 10V8C14 5.17157 14 3.75736 13.1213 2.87868C12.2426 2 10.8284 2 8 2C5.17157 2 3.75736 2 2.87868 2.87868C2 3.75736 2 5.17157 2 8C2 10.8284 2 12.2426 2.87868 13.1213C3.75736 14 5.17157 14 8 14H10" stroke="currentColor" stroke-linecap="round" stroke-width="1.5"/><path d="M10 16C10 13.1716 10 11.7574 10.8787 10.8787C11.7574 10 13.1716 10 16 10C18.8284 10 20.2426 10 21.1213 10.8787C22 11.7574 22 13.1716 22 16C22 18.8284 22 20.2426 21.1213 21.1213C20.2426 22 18.8284 22 16 22C13.1716 22 11.7574 22 10.8787 21.1213C10 20.2426 10 18.8284 10 16Z" stroke="currentColor" stroke-width="1.5"/><path d="M4 16.5C4 17.9045 4 18.6067 4.33706 19.1111C4.48298 19.3295 4.67048 19.517 4.88886 19.6629C5.39331 20 6.09554 20 7.5 20" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5"/><path d="M20 7.5C20 6.09554 20 5.39331 19.6629 4.88886C19.517 4.67048 19.3295 4.48298 19.1111 4.33706C18.6067 4 17.9045 4 16.5 4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5"/>';

const THEMES = {
  light: { card: '#ffffff', ink: '#0f1419', ink2: '#536471', line: 'rgba(15,20,25,.1)', link: '#1d8cd8', well: '#f4f5f6',
    bg: 'radial-gradient(120% 90% at 0% 0%, #dde7f3 0%, rgba(221,231,243,0) 60%), radial-gradient(110% 90% at 100% 100%, #efe4da 0%, rgba(239,228,218,0) 60%), #eef0f3',
    shadow: '0 1px 2px rgba(15,20,25,.06), 0 12px 40px -12px rgba(15,20,25,.22)' },
  dark: { card: '#16181c', ink: '#e7e9ea', ink2: '#8b9096', line: 'rgba(255,255,255,.12)', link: '#4aa8f0', well: '#202327',
    bg: 'radial-gradient(120% 90% at 0% 0%, #1f2b3d 0%, rgba(31,43,61,0) 60%), radial-gradient(110% 90% at 100% 100%, #2b2233 0%, rgba(43,34,51,0) 60%), #0b0d10',
    shadow: '0 0 0 1px rgba(255,255,255,.06), 0 18px 48px -14px rgba(0,0,0,.7)' },
};
const BADGE_COLOR = { blue: '#1d9bf0', gold: '#e2b719', gray: '#829aab' };
const FONT = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", "Hiragino Sans", "Apple SD Gothic Neo", "Segoe UI", "Microsoft YaHei", "Noto Sans CJK SC", system-ui, sans-serif, "Apple Color Emoji", "Segoe UI Emoji"';

/** 卡片的宽度（CSS 像素）；出图时乘 scale */
export const CARD_W = 600;

function textHTML(segs) {
  return segs.map(x => x.link ? `<span class="lk">${esc(x.s)}</span>` : esc(x.s)).join('');
}
const MAX_MEDIA = 20;

function gridRows(items) {
  const n = items.length;
  // 5..20 张：前 0/1/2 行用 2 列，其余全 3 列，最多 3 列且每行填满不留缺角
  const twoRows = n % 3 === 2 ? 1 : n % 3 === 1 ? 2 : 0;
  const rows = [];
  let i = 0;
  for (let k = 0; k < twoRows && i + 2 <= n; k++, i += 2) rows.push(items.slice(i, i + 2));
  for (; i < n; i += 3) rows.push(items.slice(i, i + 3));
  return rows;
}

function origRowsHTML(rows, one, W) {
  const gap = 3;
  const ratioOf = m => (m.w && m.h ? m.w / m.h : 1);
  return `<div class="md ng orig">${rows.map(row => {
    const avail = W - gap * (row.length - 1);
    const ratios = row.map(ratioOf);
    const sum = ratios.reduce((a, b) => a + b, 0);
    const rawH = avail / sum;
    const minCell = Math.min(...ratios) * rawH;
    // 比例差异不大时按比例分列宽，行高严格匹配原图比例（不裁切也不留黑边）；
    // 若混入极端细长图导致单格过窄（< 68px），退回等宽列 + object-fit: contain 保底完整显示
    if (minCell >= 68) {
      const hh = Math.max(48, Math.round(rawH));
      const cols = ratios.map(r => `${r.toFixed(4)}fr`).join(' ');
      return `<div class="mr" style="grid-template-columns:${cols}">${row.map(m => one(m, hh)).join('')}</div>`;
    }
    const hh = Math.min(360, Math.max(100, Math.round(Math.max(...ratios.map(r => (avail / row.length) / r)))));
    return `<div class="mr" style="grid-template-columns:repeat(${row.length},1fr)">${row.map(m => one(m, hh)).join('')}</div>`;
  }).join('')}</div>`;
}

function mediaHTML(media, imgs, orig = false, W = CARD_W - 56) {
  if (!media.length) return '';
  const items = media.slice(0, MAX_MEDIA);
  const src = m => esc(imgs[m.url] || '');
  const one = (m, hh, cls = '') => `<div class="mi ${cls}"${hh > 0 ? ` style="height:${hh}px"` : ''}><img src="${src(m)}" alt=""/>${m.kind === 'video' ? `<span class="pl">${svg(PLAY, 26)}</span>` : ''}</div>`;
  const n = items.length;
  if (orig) {
    if (n === 1) return `<div class="md n1 orig">${one(items[0], 0)}</div>`;
    const rows = n <= 3 ? [items] : n === 4 ? [items.slice(0, 2), items.slice(2, 4)] : gridRows(items);
    return origRowsHTML(rows, one, W);
  }
  if (n === 1) {
    const m = items[0];
    const ratio = m.w && m.h ? m.h / m.w : 0.5625;
    return `<div class="md n1">${one(m, Math.round(W * Math.min(Math.max(ratio, 0.4), 1.25)))}</div>`;
  }
  if (n === 2) return `<div class="md n2">${items.map(m => one(m, 300)).join('')}</div>`;
  if (n === 3) return `<div class="md n3">${one(items[0], 320, 'tall')}<div class="col">${one(items[1], 158)}${one(items[2], 158)}</div></div>`;
  if (n === 4) return `<div class="md n4">${items.map(m => one(m, 170)).join('')}</div>`;
  const h2 = Math.round(W * 0.31), h3 = Math.round(W * 0.28);
  return `<div class="md ng">${gridRows(items).map(row => `<div class="mr" style="grid-template-columns:repeat(${row.length},1fr)">${row.map(m => one(m, row.length === 2 ? h2 : h3)).join('')}</div>`).join('')}</div>`;
}
function headHTML(p, imgs, small) {
  const av = `<img class="av${p.square ? ' sq' : ''}" src="${esc(imgs[p.avatar] || '')}" alt=""/>`;
  // 只有用户名时（Threads 的网页上、没填名字的 Instagram 帐号）：名字下面不再写一遍，写是哪个网站（引用的小头里不写）
  const under = p.from && p.name === p.handle ? (small ? '' : p.from) : '@' + p.handle;
  const badge = p.verified ? `<span class="bd" style="color:${BADGE_COLOR[p.verified]}">${svg(BADGE, small ? 15 : 19)}</span>` : '';
  return `<div class="hd${small ? ' sm' : ''}">${av}<div class="who"><div class="nm"><b>${esc(p.name)}</b>${badge}</div>${under ? `<div class="hn">${esc(under)}</div>` : ''}</div></div>`;
}

/** 样式都挂在 .xc-root 下面：卡片先放进网页部件的 Shadow DOM 里排版、量尺寸，不加前缀会套到部件自己的 .nm、.st 上 */
const scope = css => css.replace(/(^|})\s*([^{}]+)\{/g, (m, b, sel) => b + '\n' + sel.split(',').map(x => x.trim()).map(x => x.startsWith('.xc-root') ? x : '.xc-root ' + x).join(',') + '{');

/** 卡片的 HTML（外层是背景，里面是卡片）。opts: {theme: 'light'|'dark', bg: true|false, stats: true|false, lang, text, orig}
 *  text：'orig' 只写原文（默认），'trans' 只写译文，'both' 原文在上、译文在下。译文在 p.trans（{segs, label}，label 是 X 网页上的「翻译自 英语」），
 *  没有 p.trans 时都只写原文。译文上面一行小字写 label，和 X 网页上一样
 *  orig：true 按原始比例完整显示（不裁切），false 默认填满宫格 */
export function cardHTML(p, imgs, opts = {}) {
  const th = THEMES[opts.theme] || THEMES.light;
  const lang = opts.lang || 'en';
  const orig = !!opts.orig;
  const d = p.created ? new Date(p.created) : null;
  let when = '';
  if (d && !isNaN(d)) {
    try {
      when = `${new Intl.DateTimeFormat(lang, { hour: 'numeric', minute: '2-digit' }).format(d)} · ${new Intl.DateTimeFormat(lang, { year: 'numeric', month: 'short', day: 'numeric' }).format(d)}`;
    } catch { when = d.toISOString().slice(0, 10); }
  }
  let nf;
  try { nf = new Intl.NumberFormat(lang, { notation: 'compact', maximumFractionDigits: 1 }); } catch { nf = new Intl.NumberFormat('en', { notation: 'compact' }); }
  // Threads 上只有「10.6K」这种缩写：照网页上写的
  const stat = (ico, n) => n ? `<span class="st">${svg(ico, 18)}${esc(typeof n === 'number' ? nf.format(n) : n)}</span>` : '';
  const stats = opts.stats !== false ? stat(HEART, p.likes) + stat(BUBBLE, p.replies) : '';
  const q = p.quote;
  const quote = q ? `<div class="qt">${headHTML(q, imgs, true)}${q.segs.length ? `<div class="tx sm">${textHTML(q.segs)}</div>` : ''}${q.media.length ? mediaHTML(q.media.slice(0, 1), imgs, orig, CARD_W - 90).replace('class="md', 'class="md qm') : ''}</div>` : '';
  const tr = p.trans && p.trans.segs.length ? p.trans : null;
  const mode = tr ? opts.text || 'orig' : 'orig';
  const tlabel = tr && tr.label ? `<div class="tl">${svg(TRANSLATE, 15)}<span>${esc(tr.label)}</span></div>` : '';
  let body = '';
  if (mode === 'trans') body = `${tlabel}<div class="tx${tlabel ? ' af' : ''}">${textHTML(tr.segs)}</div>`;
  else {
    if (p.segs.length) body = `<div class="tx">${textHTML(p.segs)}</div>`;
    if (mode === 'both') body += `<div class="tb">${tlabel}<div class="tx sm2">${textHTML(tr.segs)}</div></div>`;
  }
  const lc = p.linkCard;
  const link = lc ? `<div class="lc">${lc.img && imgs[lc.img] ? `<img src="${esc(imgs[lc.img])}" alt=""/>` : ''}<div class="lt">${lc.domain ? `<span>${esc(lc.domain)}</span>` : ''}<b>${esc(lc.title)}</b></div></div>` : '';
  const css = `
.xc-root{width:${CARD_W + (opts.bg === false ? 0 : 96)}px;padding:${opts.bg === false ? 0 : 48}px;box-sizing:border-box;background:${opts.bg === false ? 'transparent' : th.bg};font-family:${FONT};-webkit-font-smoothing:antialiased}
.xc-root *{box-sizing:border-box;margin:0}
.xc-card{width:${CARD_W}px;padding:26px 28px 22px;border-radius:26px;background:${th.card};color:${th.ink};box-shadow:${opts.bg === false ? 'none' : th.shadow}}
.hd{display:flex;align-items:center;gap:12px}
.av{width:52px;height:52px;border-radius:50%;object-fit:cover;flex:none;background:${th.well}}
.av.sq{border-radius:12px}
.who{min-width:0}
.nm{display:flex;align-items:center;gap:4px;font-size:17px;line-height:1.25;white-space:nowrap}
.nm b{font-weight:700;overflow:hidden;text-overflow:ellipsis}
.bd{display:flex;flex:none}
.hn{font-size:15px;line-height:1.3;color:${th.ink2}}
.hd.sm{gap:8px}.hd.sm .av{width:24px;height:24px}.hd.sm .av.sq{border-radius:6px}.hd.sm .who{display:flex;gap:6px;align-items:baseline;min-width:0}
.hd.sm .nm{font-size:15px}.hd.sm .hn{font-size:14px}
.tx{margin-top:16px;font-size:20px;line-height:1.5;letter-spacing:-.005em;white-space:pre-wrap;word-wrap:break-word;overflow-wrap:anywhere}
.tx.sm{margin-top:8px;font-size:16px;line-height:1.45}
.tl{display:flex;align-items:center;gap:5px;margin-top:14px;font-size:13.5px;line-height:1.3;color:${th.ink2}}
.tl svg{flex:none}
.tx.af{margin-top:6px}
.tb{margin-top:16px;padding-top:2px;border-top:1px solid ${th.line}}
.tb .tl{margin-top:12px}
.tb .tx.sm2{margin-top:6px;font-size:18px;line-height:1.5}
.tb .tl+.tx.sm2{margin-top:6px}
.tb>.tx.sm2:first-child{margin-top:12px}
.lk{color:${th.link}}
.md{margin-top:16px;display:grid;gap:3px;border-radius:18px;overflow:hidden;border:1px solid ${th.line}}
.md.n2,.md.n4{grid-template-columns:1fr 1fr}
.md.n3{grid-template-columns:1fr 1fr}
.md.ng{display:flex;flex-direction:column;gap:3px}
.md .mr{display:grid;gap:3px}
.md .col{display:grid;gap:3px}
.mi{position:relative;overflow:hidden;background:${th.well}}
.mi img{display:block;width:100%;height:100%;object-fit:cover}
.md.orig .mi img{object-fit:contain}
.md.n1.orig .mi img{height:auto}
.pl{position:absolute;left:50%;top:50%;width:60px;height:60px;margin:-30px 0 0 -30px;border-radius:50%;background:rgba(15,20,25,.62);display:flex;align-items:center;justify-content:center;padding-left:3px}
.qt{margin-top:16px;padding:14px 16px;border:1px solid ${th.line};border-radius:18px}
.qt .md{margin-top:10px;border-radius:12px}
.lc{margin-top:16px;border:1px solid ${th.line};border-radius:18px;overflow:hidden}
.lc img{display:block;width:100%;height:270px;object-fit:cover;border-bottom:1px solid ${th.line}}
.lt{padding:12px 16px;display:flex;flex-direction:column;gap:2px;font-size:15px;line-height:1.35}
.lt span{color:${th.ink2}}
.lt b{font-weight:600}
.ft{display:flex;align-items:center;justify-content:space-between;gap:12px;margin-top:18px;padding-top:14px;border-top:1px solid ${th.line};font-size:14.5px;color:${th.ink2};white-space:nowrap}
.sts{display:flex;gap:18px}
.st{display:flex;align-items:center;gap:6px;font-variant-numeric:tabular-nums}`;
  return `<div class="xc-root"><style>${scope(css)}</style><div class="xc-card">${headHTML(p, imgs)}${body}${mediaHTML(p.media, imgs, orig)}${link}${quote}<div class="ft"><span>${esc(when)}</span><span class="sts">${stats}</span></div></div></div>`;
}

/** 量好尺寸的卡片元素（已经在页面里、排好版）→ PNG。scale 3：600 宽的卡片出 1800 宽 */
export async function rasterize(el, scale = 3) {
  const w = Math.ceil(el.offsetWidth), hh = Math.ceil(el.offsetHeight);
  const s = hh * scale > 16000 ? Math.max(1, 16000 / hh) : scale;
  const cw = Math.round(w * s), ch = Math.round(hh * s);
  const xhtml = new XMLSerializer().serializeToString(el);
  const src = `<svg xmlns="http://www.w3.org/2000/svg" width="${cw}" height="${ch}" viewBox="0 0 ${w} ${hh}"><foreignObject x="0" y="0" width="${w}" height="${hh}">${xhtml}</foreignObject></svg>`;
  const img = new Image();
  img.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(src);
  await img.decode();
  const c = document.createElement('canvas');
  c.width = cw;
  c.height = ch;
  c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
  const blob = await new Promise(r => c.toBlob(r, 'image/png'));
  if (!blob) throw new Error('canvas');
  return { blob, w: c.width, h: c.height };
}
