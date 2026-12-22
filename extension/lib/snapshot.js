/* 存网页：把正在看的网页定格成一个 HTML 文件，样式表、图片、字体都放在文件里，脚本全部去掉（docs/DESIGN.md 第 8 节「存网页」）。
 *
 * 思路参考了 open-design 的网页剪藏插件（clipper/capture.js）：克隆整个网页、样式表写成 <style>、图片换成 data URL。
 * 代码是按 Captae 的写法重新写的，另外处理了它不管的几种情况：
 * - 用 insertRule 写的样式（X 和很多 React 网站，<style> 标签里没有文字）从 cssRules 读；
 * - 读不了 cssRules 的跨域样式表、@import 交给后台取原文；
 * - 网址在克隆的 DOM 上换成 data URL，不在拼好的字符串上换（字符串里 & 是 &amp;，一个网址是另一个的开头时也会换错）；
 * - 开着的 Shadow DOM、canvas、表单里填的、懒加载图片、同源 iframe。
 *
 * 在内容脚本里运行。克隆放进一个不显示的文档（createHTMLDocument：不加载图片、不升级自定义元素），原网页一点都不动；
 * 克隆完立刻对原网页和克隆各取一遍全部元素，两边顺序一样，靠这个从原网页读当时的状态。 */

const MAX_EACH = 15e6;    // 单个文件超过这么大不放进去
const MAX_TOTAL = 60e6;   // 放进去的文件加起来超过这么大：先把最大的几张照片压成 WebP，还超就留网上地址
const MAX_URLS = 600;
const MAX_FRAME_DEPTH = 2;
const MAX_REFETCH = 8;    // 画不下当时画面的视频（跨域又没有 CORS）最多重新取几个
const PNG_BIG = 1.1e6;    // 超过这么大（data URL 长度，约 800 KB）的 PNG 转成 WebP（省得多才换）
const VAR_MIN = 30000;    // 样式里出现两次以上、又超过这么长的 data URL 只存一份（CSS 变量）
const SVG_NS = 'http://www.w3.org/2000/svg';
const CSP = "script-src 'none'; object-src 'none'";
const DROP_LINK = /^(preload|prefetch|modulepreload|preconnect|dns-prefetch|prerender|manifest|serviceworker)$/i;
const RASTER = /^image\/(png|jpe?g|webp|bmp|avif)$/i;

const abs = (u, base) => { try { return new URL(u, base).href; } catch { return u; } };
const fetchable = u => /^(https?|blob):/i.test(u || '');

/** CSS 里的每个 url(...) 交给 fn：返回新地址就换，返回 null 不动 */
function mapCssUrls(css, fn) {
  return css.replace(/url\(\s*(?:"([^"]*)"|'([^']*)'|([^)'"\s][^)]*?))\s*\)/gi, (m, a, b, c) => {
    const u = (a ?? b ?? c ?? '').trim();
    if (!u || /^(data:|#)/i.test(u)) return m;
    const r = fn(u);
    if (r == null) return m;
    return typeof r === 'object' ? r.raw : `url("${String(r).replace(/"/g, '%22')}")`;
  });
}
const absCss = (css, base) => mapCssUrls(css, u => abs(u, base));
function collectCss(css, set) {
  mapCssUrls(css, u => { if (fetchable(u)) set.add(u); return null; });
}

/** @import 包一层，保留它带的 media / layer / supports */
function wrapImport(inner, r) {
  let s = inner;
  const media = r.media && r.media.mediaText;
  if (media && media !== 'all') s = `@media ${media} {\n${s}\n}`;
  if (r.supportsText) s = `@supports (${r.supportsText}) {\n${s}\n}`;
  if (r.layerName != null) s = `@layer ${r.layerName} {\n${s}\n}`.replace('@layer  {', '@layer {');
  return s;
}

/** 一张样式表 → 文字。读得到 cssRules 就从 cssRules 读（insertRule 写进去的也在），@import 展开；读不了（跨域）交给后台取原文 */
async function sheetText(sheet, base, ctx, depth) {
  let rules = null;
  try { rules = sheet.cssRules; } catch { rules = null; }
  if (!rules) return sheet.href ? cssFromText(await ctx.fetchText(sheet.href).catch(() => ''), sheet.href, ctx, depth) : '';
  const out = [];
  for (const r of rules) {
    if (r instanceof CSSImportRule) {
      if (depth >= 4) continue;
      const href = abs(r.href, base);
      const inner = r.styleSheet ? await sheetText(r.styleSheet, r.styleSheet.href || href, ctx, depth + 1)
        : await cssFromText(await ctx.fetchText(href).catch(() => ''), href, ctx, depth + 1);
      out.push(wrapImport(inner, r));
    } else {
      out.push(absCss(r.cssText, base));
    }
  }
  return out.join('\n');
}

/** 样式表原文 → 地址都换成绝对地址，@import 取回来展开（最多套 4 次） */
async function cssFromText(text, base, ctx, depth) {
  if (!text) return '';
  const re = /@import\s+(?:url\(\s*(?:"([^"]*)"|'([^']*)'|([^)]*?))\s*\)|"([^"]*)"|'([^']*)')\s*([^;]*);/gi;
  const parts = [];
  let last = 0, m;
  while ((m = re.exec(text))) {
    parts.push(absCss(text.slice(last, m.index), base));
    last = re.lastIndex;
    const href = abs((m[1] ?? m[2] ?? m[3] ?? m[4] ?? m[5] ?? '').trim(), base);
    const media = (m[6] || '').trim();
    const inner = depth < 4 ? await cssFromText(await ctx.fetchText(href).catch(() => ''), href, ctx, depth + 1) : '';
    parts.push(media && !/^(layer|supports)/i.test(media) ? `@media ${media} {\n${inner}\n}` : inner);
  }
  parts.push(absCss(text.slice(last), base));
  return parts.join('\n');
}

/** <style> 的内容：标签里的文字和样式表对得上就用文字（保留其他浏览器才认的写法），
 *  文字是空的、或者后来又 insertRule 过（样式表的规则比文字多）就从样式表读 */
async function styleText(live, base, ctx) {
  const t = live.textContent || '';
  let rules = null;
  try { rules = live.sheet && live.sheet.cssRules; } catch { rules = null; }
  if (rules && rules.length) {
    let parsed = -1;
    if (t.trim()) { try { const s = new CSSStyleSheet(); s.replaceSync(t); parsed = s.cssRules.length; } catch { parsed = -1; } }
    if (parsed < rules.length) return sheetText(live.sheet, base, ctx, 0);
  }
  return cssFromText(t, base, ctx, 0);
}

const adoptedCss = (sheets, base, ctx) => Promise.all([...(sheets || [])].map(s => sheetText(s, base, ctx, 0)));

/* ---------------- 字体：只放网页实际用到的，每个只放一种格式 ----------------
 * 网站的 @font-face 常常一个字重给 woff2、woff、ttf 三种格式，还声明一大堆网页根本没用到的字重（apple.com 全放进去有 35 MB）。
 * 浏览器已经加载的字体在 document.fonts 里（status 是 loaded）；没加载过的保留网上地址、不取，用到的只取第一种它认的格式（woff2 优先）。 */
const unq = s => String(s || '').trim().replace(/^["']|["']$/g, '').toLowerCase();
const WEIGHT = { normal: '400', bold: '700' };
/** unicode-range 写成统一的样子（U+0000-00FF、U+4?? 都换成十六进制的起止） */
function normRange(r) {
  if (!r || !r.trim()) return 'u+0-10ffff';
  return r.split(',').map(x => {
    const m = /u\+([0-9a-f?]+)(?:-([0-9a-f]+))?/i.exec(x.trim());
    if (!m) return '';
    const a = parseInt(m[1].replace(/\?/g, '0'), 16), b = m[2] ? parseInt(m[2], 16) : parseInt(m[1].replace(/\?/g, 'f'), 16);
    return `u+${a.toString(16)}-${b.toString(16)}`;
  }).filter(Boolean).join(',');
}
const faceKey = (fam, w, st, ur) => [unq(fam), String(w || 'normal').trim().toLowerCase().split(/\s+/).map(x => WEIGHT[x] || x).join(' '),
  String(st || 'normal').trim().toLowerCase(), normRange(ur)].join('|');
/** 这个文档里浏览器加载过哪些字体 */
function fontInfo(d) {
  const loaded = new Set(), families = new Set();
  try {
    for (const f of d.fonts) {
      families.add(unq(f.family));
      if (f.status === 'loaded') loaded.add(faceKey(f.family, f.weight, f.style, f.unicodeRange));
    }
  } catch { /* 没有 document.fonts：全都留着 */ }
  return { loaded, families };
}
/** src 的几项按顶层的逗号分开（括号、引号里的逗号不算） */
function splitTop(s) {
  const out = [];
  let depth = 0, q = '', cur = '';
  for (const ch of s) {
    if (q) { if (ch === q) q = ''; }
    else if (ch === '"' || ch === "'") q = ch;
    else if (ch === '(') depth++;
    else if (ch === ')') depth--;
    else if (ch === ',' && depth === 0) { out.push(cur.trim()); cur = ''; continue; }
    cur += ch;
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}
/** 样式表的最后一道：没用到的字体不要；:defined 按保存那一刻的样子算 */
function fixCss(css, job, ctx) {
  return pruneFonts(css, job, ctx).replace(/:not\(\s*:defined\s*\)/gi, '[data-captae-undef]').replace(/:defined\b/gi, ':not([data-captae-undef])');
}
function pruneFonts(css, job, ctx) {
  const { loaded, families } = job.fonts;
  return css.replace(/@font-face\s*\{([^{}]*)\}/gi, (m, body) => {
    if (/data:/i.test(body)) return m;   // 已经是 data URL（分号多，下面按分号拆会拆错），原样
    const get = p => { const r = new RegExp(`(?:^|;)\\s*${p}\\s*:\\s*([^;]+)`, 'i').exec(body); return r ? r[1].trim() : ''; };
    const src = /(^|;)(\s*src\s*:\s*)([^;]+)/i.exec(body);
    if (!src) return m;
    const items = splitTop(src[3]);
    const urls = items.filter(x => /^url\(/i.test(x));
    if (!urls.length) return m;
    const pick = urls.find(x => /format\(\s*["']?woff2/i.test(x) || /\.woff2(\?|["')#])/i.test(x))
      || urls.find(x => /format\(\s*["']?woff["')]/i.test(x) || /\.woff(\?|["')#])/i.test(x)) || urls[0];
    const fam = unq(get('font-family'));
    const used = !families.has(fam) || loaded.has(faceKey(fam, get('font-weight'), get('font-style'), get('unicode-range')));
    // 同一个文件可能被几个字体名共用（openai.com 的「OpenAI Sans」和没用到的「OpenAI Sans Mini Clients」），记下用到的文件，取的时候用到优先
    if (used) { ctx.stats.fonts++; mapCssUrls(pick, u => { ctx.need.add(u); return null; }); }
    else { ctx.stats.fontsSkipped++; mapCssUrls(pick, u => { ctx.skip.add(u); return null; }); }
    const keep = [...items.filter(x => /^local\(/i.test(x)), pick].join(', ');
    return '@font-face {' + body.slice(0, src.index) + src[1] + src[2] + keep + body.slice(src.index + src[0].length) + '}';
  });
}

/** 一棵树（整个文档，或者一个 Shadow DOM）：原网页的元素 L[i] 对应克隆里的 C[i] */
async function processTree(L, C, base, ctx, depth, job) {
  const drop = [], links = [], styles = [], shadows = [], frames = [];
  const res = ctx.res;
  for (let i = 0; i < L.length; i++) {
    const l = L[i], c = C[i];
    if (!c) continue;
    const tag = l.localName;
    // 脚本、Captae 自己的部件（右下角的 captae-ui、放进网站按钮那一排的 captae-nb）和注入的字体、只为加载服务的 link、网页自带的 base / 刷新 / CSP / 字符集（换成我们的）
    if (tag === 'script' || tag === 'noscript' || tag === 'captae-ui' || tag === 'captae-nb' || tag === 'base') { drop.push(c); continue; }
    if (tag === 'meta') {
      const he = (l.getAttribute('http-equiv') || '').toLowerCase();
      if (l.hasAttribute('charset') || he === 'refresh' || he === 'content-security-policy' || he === 'content-type') { drop.push(c); continue; }
    }
    if (tag === 'style' && /"Captae Geist/.test(l.textContent || '')) { drop.push(c); continue; }
    if (tag === 'link') {
      const rel = (l.getAttribute('rel') || '').trim();
      if (rel.split(/\s+/).some(r => DROP_LINK.test(r))) { drop.push(c); continue; }
      if (/\bstylesheet\b/i.test(rel)) {
        if (l.disabled || (l.sheet && l.sheet.disabled)) drop.push(c);
        else links.push({ l, c });
        continue;
      }
      if (/\bicon\b/i.test(rel) && l.href) { c.setAttribute('href', l.href); res.add(l.href); }
    }
    if (tag === 'style') { styles.push({ l, c }); continue; }

    // 事件属性、javascript: 链接
    for (const a of [...c.attributes]) {
      if (/^on/i.test(a.name)) c.removeAttribute(a.name);
      else if ((a.name === 'href' || a.name === 'src' || a.name === 'action' || a.name === 'xlink:href') && /^\s*javascript:/i.test(a.value)) c.setAttribute(a.name, '#');
    }
    // 链接和地址都换成绝对地址：点链接回到原网站
    for (const a of ['href', 'src', 'action', 'formaction', 'data', 'poster']) {
      const v = c.getAttribute(a);
      if (v && !/^(#|data:|blob:|javascript:|mailto:|tel:)/i.test(v)) c.setAttribute(a, abs(v, base));
    }
    const xl = c.getAttribute('xlink:href');
    if (xl && !/^(#|data:)/i.test(xl)) c.setAttribute('xlink:href', abs(xl, base));

    if (tag === 'img') {
      let src = l.currentSrc || l.src || '';
      // 懒加载：真地址在 data-src 这类属性里，src 是占位图或者还没加载
      const lazy = l.getAttribute('data-src') || l.getAttribute('data-original') || l.getAttribute('data-lazy-src') || l.getAttribute('data-actualsrc');
      if (lazy && (!src || (/^data:/.test(src) && src.length < 600) || !l.complete || l.naturalWidth <= 1)) src = abs(lazy, base);
      if (src) c.setAttribute('src', src);
      c.removeAttribute('srcset');
      c.removeAttribute('sizes');
      c.removeAttribute('loading');
      if (fetchable(src)) res.add(src);
    } else if (tag === 'source' && l.parentElement && l.parentElement.localName === 'picture') {
      drop.push(c);   // 用 <img> 当时选中的那张
    } else if (tag === 'video' || tag === 'audio') {
      if (c.getAttribute('poster')) res.add(c.getAttribute('poster'));
      // 视频当时的画面：克隆完一起取（captureMedia），断网打开时显示这一帧
      if (tag === 'video') ctx.videos.push({ l, c });
    } else if (tag === 'input') {
      const t = (l.type || '').toLowerCase();
      if (t === 'checkbox' || t === 'radio') l.checked ? c.setAttribute('checked', '') : c.removeAttribute('checked');
      else if (t === 'image') { if (fetchable(l.src)) res.add(l.src); }
      else if (t !== 'password' && t !== 'file' && t !== 'hidden') c.setAttribute('value', l.value);   // 密码不存
    } else if (tag === 'textarea') {
      c.textContent = l.value;
    } else if (tag === 'option') {
      l.selected ? c.setAttribute('selected', '') : c.removeAttribute('selected');
    } else if (tag === 'canvas') {
      // 当时画的是什么：克隆完一起取（captureMedia），放成这个 canvas 的背景图（保留 canvas 元素，网页样式里按标签名写的规则照样生效）
      ctx.canvases.push({ l, c });
    } else if (tag === 'iframe' || tag === 'frame') {
      let d = null;
      try { d = l.contentDocument; } catch { d = null; }
      if (d && d.documentElement && depth < MAX_FRAME_DEPTH) frames.push({ d, c });
      else if (!d && /^https?:/i.test(c.getAttribute('src') || '')) ctx.xframes.push({ l, c });
    } else if (tag === 'use') {
      // 引用外部图标文件（sprite.svg#icon）：取回来放进文件里（inlineSprites）
      const u = c.getAttribute('href') || c.getAttribute('xlink:href') || '';
      if (/^https?:[^#]+#./i.test(u)) ctx.uses.push({ c, href: u, job });
    } else if ((tag === 'image' || tag === 'feImage') && (c.getAttribute('href') || xl)) {
      const u = c.getAttribute('href') || c.getAttribute('xlink:href');
      if (fetchable(u)) res.add(u);
    }
    // 老网页的 <td background="…">
    const bga = c.getAttribute('background');
    if (bga && !/^(data:|#)/i.test(bga)) { c.setAttribute('background', abs(bga, base)); if (fetchable(c.getAttribute('background'))) res.add(c.getAttribute('background')); }
    const st = c.getAttribute('style');
    if (st && st.includes('url(')) {
      const s = absCss(st, base);
      c.setAttribute('style', s);
      collectCss(s, res);
    }
    // 没注册的自定义元素做个记号：存下来的网页不运行脚本，组件全都是「没注册」，样式里的 :defined / :not(:defined) 改成看这个记号（fixCss）
    if (tag.includes('-') && l.matches(':not(:defined)')) c.setAttribute('data-captae-undef', '');
    if (l.shadowRoot) shadows.push({ l, c });
  }
  for (const c of drop) c.remove();

  // 样式表：<link> 换成 <style>，<style> 读当时真正生效的规则
  await Promise.all(links.map(async ({ l, c }) => {
    const css = fixCss(l.sheet ? await sheetText(l.sheet, l.href, ctx, 0) : await cssFromText(await ctx.fetchText(l.href).catch(() => ''), l.href, ctx, 0), job, ctx);
    const s = ctx.doc.createElement('style');
    if (l.media && l.media !== 'all') s.setAttribute('media', l.media);
    s.textContent = css;
    collectCss(css, res);
    c.replaceWith(s);
  }));
  await Promise.all(styles.map(async ({ l, c }) => {
    const css = fixCss(await styleText(l, base, ctx), job, ctx);
    for (const a of [...c.attributes]) if (a.name !== 'media') c.removeAttribute(a.name);
    c.textContent = css;
    collectCss(css, res);
  }));

  // 开着的 Shadow DOM：写成声明式 Shadow DOM（<template shadowrootmode>，Chrome 111 起认）
  for (const { l, c } of shadows) {
    const sr = l.shadowRoot;
    const frag = ctx.doc.createDocumentFragment();
    for (const n of sr.childNodes) frag.append(ctx.doc.importNode(n, true));
    await processTree([...sr.querySelectorAll('*')], [...frag.querySelectorAll('*')], base, ctx, depth, job);
    const t = ctx.doc.createElement('template');
    t.setAttribute('shadowrootmode', sr.mode);
    if (sr.delegatesFocus) t.setAttribute('shadowrootdelegatesfocus', '');
    t.content.append(frag);
    c.prepend(t);
    // adoptedStyleSheets：同一张表常常被几百个组件共用（reddit.com 一张 283 KB 的表用了 413 次），先记进这个文档的表，写出时再定怎么放
    const adopted = await adoptedCss(sr.adoptedStyleSheets, base, ctx);
    if (adopted.length) job.adopt.push({ tpl: t, host: c, idx: adopted.map(css => sheetIndex(job, fixCss(css, job, ctx), ctx)) });
  }

  // 同源 iframe：整个存进 srcdoc；跨域的读不到，留网上地址
  for (const { d, c } of frames) {
    const sub = await snapDoc(d, ctx, depth + 1);
    ctx.frames.push({ sub, c });
  }
}

/** 一个文档：克隆、处理，返回克隆的根元素 */
async function snapDoc(d, ctx, depth) {
  const root = ctx.doc.importNode(d.documentElement, true);
  const L = [d.documentElement, ...d.documentElement.querySelectorAll('*')];
  const C = [root, ...root.querySelectorAll('*')];
  const job = { root, d, depth, fonts: fontInfo(d), sheets: new Map(), list: [], uses: [], adopt: [] };
  if (depth === 0 && ctx.pre && L.length === C.length) restoreView(L, C, ctx.pre, ctx.seen);
  // 两边数目对不上（不该发生）：只按克隆本身清理，读不到当时的状态
  await processTree(L.length === C.length ? L : C, C, d.baseURI, ctx, depth, job);
  let head = root.querySelector('head');
  if (!head) { head = ctx.doc.createElement('head'); root.prepend(head); }
  // 文档的 adoptedStyleSheets 排在所有样式表后面，放到 body 最后
  const tail = root.querySelector('body') || root;
  for (const css of await adoptedCss(d.adoptedStyleSheets, d.baseURI, ctx)) {
    const s = ctx.doc.createElement('style');
    s.textContent = fixCss(css, job, ctx);
    collectCss(s.textContent, ctx.res);
    tail.append(s);
  }
  ctx.docs.push(job);
  return job;
}

/* ---------------- 视频、canvas 当时的画面 ---------------- */

const once = (el, ev, ms) => new Promise((ok, no) => {
  const t = setTimeout(() => no(new Error('timeout')), ms);
  el.addEventListener(ev, () => { clearTimeout(t); ok(); }, { once: true });
  el.addEventListener('error', () => { clearTimeout(t); no(new Error('error')); }, { once: true });
});
/** 视频这一帧 → JPEG（最长边 2400）。跨域又没有 CORS 的视频画上去以后读不出来，这里抛 SecurityError */
function drawFrame(v) {
  const k = Math.min(1, 2400 / Math.max(v.videoWidth, v.videoHeight));
  const cv = document.createElement('canvas');
  cv.width = Math.max(1, Math.round(v.videoWidth * k));
  cv.height = Math.max(1, Math.round(v.videoHeight * k));
  cv.getContext('2d').drawImage(v, 0, 0, cv.width, cv.height);
  return cv.toDataURL('image/jpeg', 0.86);
}
/** 新开一个 <video>，读到能画的时候跳到 t 秒，画下这一帧 */
async function frameAt(src, t, cors) {
  const x = document.createElement('video');
  x.muted = true;
  x.preload = 'auto';
  if (cors) x.crossOrigin = 'anonymous';
  try {
    const loaded = once(x, 'loadeddata', 10000);
    x.src = src;
    await loaded;
    const tt = Math.min(t || 0, (x.duration || 0) - 0.05);
    if (tt > 0.05) { const sk = once(x, 'seeked', 6000); x.currentTime = tt; await sk; }
    return drawFrame(x);
  } finally {
    x.removeAttribute('src');
    x.load();   // 停下还在下载的
  }
}
/** 视频当时的画面，拿不到返回 ''。
 *  1. 直接画（同源、带 CORS 的视频）；
 *  2. 跨域的视频没写 crossorigin 时画上去就读不出来：同一个地址开一个带 crossorigin 的 <video> 跳到同一刻再画
 *     （服务器给 CORS 头就行，anthropic.com 的视频是这样；只取到这一刻要的那一段，也不受网页 CSP 对 blob: 的限制）；
 *  3. 再不行，后台把整个视频文件取回来（30 MB 以内）在本地播（hark.com 的视频是这样）。
 *  有封面、也没在播的直接用封面，不取。都不行时 captureMedia 再用截图里的那一块 */
async function videoFrame(v, ctx) {
  if (v.readyState >= 2 && v.videoWidth) { try { return drawFrame(v); } catch { /* 画不下来，往下 */ } }
  if (v.getAttribute('poster') && !(v.currentTime > 0)) return '';
  const src = v.currentSrc || v.getAttribute('src') || v.querySelector('source[src]')?.src || '';
  if (!/^https?:/i.test(src) || ctx.stats.refetched >= MAX_REFETCH) return '';
  ctx.stats.refetched++;
  try { return await frameAt(src, v.currentTime, true); } catch { /* 没有 CORS 头 */ }
  let u = '';
  try {
    const d = await ctx.fetchData(src);
    if (/^data:(text|application\/json)/i.test(d)) return '';
    u = URL.createObjectURL(dataUrlBlob(d));
    return await frameAt(u, v.currentTime, false);
  } catch { return ''; } finally { if (u) URL.revokeObjectURL(u); }
}
/** canvas 当时的画面。WebGL 画布（没开 preserveDrawingBuffer）画完一帧就清空，平时读出来是空的；
 *  网页自己的绘制回调是上一帧排好的，我们这时排的回调在同一帧里排在它后面，读到的就是它刚画好的。没有下一帧（标签页在后台）时 0.6 秒后直接读 */
function canvasShots(list) {
  const grab = () => list.map(({ l }) => { try { return l.width && l.height ? l.toDataURL('image/webp', 0.9) : ''; } catch { return ''; } });
  return Promise.race([new Promise(r => requestAnimationFrame(() => r(grab()))), new Promise(r => setTimeout(() => r(grab()), 600))]);
}
/** 整个都在视野里（没被窗口边切掉）的元素：内容区在窗口里的位置 */
function inView(el) {
  const r = el.getBoundingClientRect();
  const box = { x: r.left + el.clientLeft, y: r.top + el.clientTop, w: el.clientWidth || r.width, h: el.clientHeight || r.height };
  const vis = getComputedStyle(el).visibility !== 'hidden';
  return vis && box.w > 20 && box.h > 20 && box.x >= 0 && box.y >= 0 && box.x + box.w <= innerWidth && box.y + box.h <= innerHeight ? box : null;
}
/** 当前画面里的一块 → JPEG。截图的宽和窗口宽的比就是缩放（Retina、网页缩放都对） */
async function crop(shot, box) {
  const bmp = await createImageBitmap(dataUrlBlob(shot));
  const k = bmp.width / innerWidth;
  const cv = document.createElement('canvas');
  cv.width = Math.max(1, Math.round(box.w * k));
  cv.height = Math.max(1, Math.round(box.h * k));
  cv.getContext('2d').drawImage(bmp, Math.round(box.x * k), Math.round(box.y * k), cv.width, cv.height, 0, 0, cv.width, cv.height);
  bmp.close();
  return cv.toDataURL('image/jpeg', 0.9);
}

async function captureMedia(ctx) {
  if (ctx.canvases.length) {
    const shots = await canvasShots(ctx.canvases);
    ctx.canvases.forEach(({ l, c }, i) => {
      let d = shots[i];
      if ((!d || d.length < 400) && ctx.seenCanvas.has(l)) d = ctx.seenCanvas.get(l);
      if (!d || d.length < 400) return;   // 空的画布
      c.style.backgroundImage = `url("${d}")`;
      c.style.backgroundSize = '100% 100%';
      c.style.backgroundRepeat = 'no-repeat';
      ctx.stats.canvases++;
    });
  }
  let next = 0;
  const one = async () => {
    while (next < ctx.videos.length && !ctx.signal?.aborted) {
      const { l, c } = ctx.videos[next++];
      const d = await videoFrame(l, ctx);
      if (d) { c.setAttribute('poster', d); ctx.stats.frames++; }
    }
  };
  await Promise.all([one(), one(), one()]);
  // 跨域的 iframe（Google 登录按钮、嵌入的帖子和地图）读不到里面，断网时是空白；画不下来的视频也是。
  // 整个都在视野里的，用截图里那一块代替：iframe 换成只有这张图的 srcdoc，视频当封面。上面盖着的东西会一起截进去
  const want = [...ctx.xframes.map(f => ({ ...f, kind: 'frame' })), ...ctx.videos.filter(v => !v.c.getAttribute('poster')?.startsWith('data:')).map(v => ({ ...v, kind: 'video' }))]
    .map(f => ({ ...f, box: inView(f.l) })).filter(f => f.box);
  if (!want.length || !ctx.shot) return;
  // Chrome 每秒最多截两次：刚截过缩略图时会被拒，等一下再试
  let shot = await ctx.shot().catch(() => '');
  if (!shot) { await new Promise(r => setTimeout(r, 700)); shot = await ctx.shot().catch(() => ''); }
  if (!shot) return;
  for (const f of want) {
    try {
      const d = await crop(shot, f.box);
      if (f.kind === 'video') { f.c.setAttribute('poster', d); ctx.stats.frames++; continue; }
      f.c.removeAttribute('src');
      f.c.setAttribute('srcdoc', `<!DOCTYPE html><style>html,body{margin:0;height:100%;overflow:hidden}img{display:block;width:100%;height:100%}</style><img alt="" src="${d}">`);
      ctx.stats.frameShots++;
    } catch { /* 这一块不要了 */ }
  }
}

/** <use href="sprite.svg#icon">：图标文件取回来，用到的图标放进文件里（藏起来的 <svg>），href 改成文件里的 #id。
 *  Shadow DOM 里的 #id 只在那个 Shadow DOM 里找，这种不管 */
async function inlineSprites(ctx) {
  const files = new Map();
  for (const u of ctx.uses) {
    if (u.c.getRootNode() instanceof DocumentFragment) continue;
    const i = u.href.indexOf('#');
    const f = u.href.slice(0, i);
    if (!files.has(f)) files.set(f, []);
    files.get(f).push({ ...u, id: decodeURIComponent(u.href.slice(i + 1)) });
  }
  let k = 0;
  for (const [file, list] of files) {
    let svg = null;
    try {
      const t = new URL(file).origin === location.origin ? await fetch(file, { credentials: 'include' }).then(r => (r.ok ? r.text() : '')) : await ctx.fetchText(file);
      svg = new DOMParser().parseFromString(t, 'image/svg+xml').documentElement;
    } catch { svg = null; }
    if (!svg || svg.localName !== 'svg') continue;
    const n = k++;
    for (const u of list) {
      const src = svg.querySelector(`[id="${CSS.escape(u.id)}"]`);
      if (!src) continue;
      const job = u.job, nid = `captae-s${n}-${u.id}`;
      if (!job.sprite) {
        job.sprite = ctx.doc.createElementNS(SVG_NS, 'svg');
        job.sprite.setAttribute('aria-hidden', 'true');
        // 不用 display:none：里面的渐变、滤镜会跟着失效
        job.sprite.setAttribute('style', 'position:absolute;width:0;height:0;overflow:hidden');
        (job.root.querySelector('body') || job.root).prepend(job.sprite);
        job.spriteIds = new Set();
      }
      if (!job.spriteIds.has(nid)) {
        const el = ctx.doc.importNode(src, true);
        el.setAttribute('id', nid);
        job.sprite.append(el);
        job.spriteIds.add(nid);
      }
      u.c.setAttribute(u.c.hasAttribute('href') ? 'href' : 'xlink:href', '#' + nid);
      ctx.stats.icons++;
    }
  }
}

function sheetIndex(job, css, ctx) {
  let i = job.sheets.get(css);
  if (i == null) {
    i = job.list.length;
    job.sheets.set(css, i);
    job.list.push(css);
    job.uses.push(0);
    collectCss(css, ctx.res);
  }
  job.uses[i]++;
  return i;
}

/* 共用的样式表：用了 3 次以上的只存一份，打开时由一小段脚本建成 CSSStyleSheet、挂到各个 Shadow DOM 上（adoptedStyleSheets，和原网页一样）。
 * 这段脚本是文件里唯一能运行的脚本：CSP 只放行它的 sha256，网页自己的脚本照样一条都没有。用得少的照旧写成 <style> 放进各自的 Shadow DOM。 */
const BOOT = "(()=>{const e=document.getElementById('captae-sheets');if(!e)return;const S=JSON.parse(e.textContent).map(t=>{if(!t)return null;const s=new CSSStyleSheet();s.replaceSync(t);return s});const go=r=>{for(const h of r.querySelectorAll('[data-captae-sheets]')){const sr=h.shadowRoot;if(sr)sr.adoptedStyleSheets=[...sr.adoptedStyleSheets,...h.dataset.captaeSheets.split(',').map(i=>S[+i]).filter(Boolean)]}for(const h of r.querySelectorAll('*'))if(h.shadowRoot)go(h.shadowRoot)};go(document)})()";
const SHARED_MIN = 3;
// BOOT 的哈希，写死：http:// 的网页里没有 crypto.subtle，现算的话在这种网页上存不了、复刻也没有定格版（2026-12-22 实测）。
// 改了 BOOT 要跟着改，scripts/test-extension.mjs 会核对
const BOOT_HASH = "'sha256-Q2EXgOEZEDNZT1crFRVm0z60OfFbVYwlsqffJhZDeeE='";
export const boot = { code: BOOT, hash: BOOT_HASH };
/** 写出前：共用样式表放进 body 最后的数据块，返回用没用到脚本 */
function finishSheets(job, ctx, map) {
  const get = v => (v && map.has(v) ? map.get(v) : null);
  const texts = job.list.map(job.cssSub || (css => mapCssUrls(css, get)));
  const shared = new Set();
  for (const a of job.adopt) {
    const keep = [];
    for (const i of a.idx) {
      if (job.uses[i] >= SHARED_MIN) { keep.push(i); continue; }
      const s = ctx.doc.createElement('style');
      s.textContent = texts[i];
      a.tpl.content.append(s);
    }
    if (keep.length) { a.host.setAttribute('data-captae-sheets', keep.join(',')); keep.forEach(i => shared.add(i)); }
  }
  if (!shared.size) return false;
  ctx.stats.shared += shared.size;
  const tail = job.root.querySelector('body') || job.root;
  const data = ctx.doc.createElement('script');
  data.setAttribute('type', 'application/json');
  data.id = 'captae-sheets';
  data.textContent = JSON.stringify(texts.map((t, i) => (shared.has(i) ? t : ''))).replace(/</g, '\\u003c');
  const boot = ctx.doc.createElement('script');
  boot.textContent = BOOT;
  tail.append(data, boot);
  return true;
}

/** @font-face 里的 url() 不能换成 var()：font-face 块交给 face，其余部分交给 rest */
function eachFace(css, face, rest) {
  let out = '', last = 0, m;
  const re = /@font-face\s*\{[^{}]*\}/gi;
  while ((m = re.exec(css))) { out += rest(css.slice(last, m.index)) + face(m[0]); last = re.lastIndex; }
  return out + rest(css.slice(last));
}

/** 克隆里的资源地址 → data URL（只换资源，不换普通链接）。
 *  样式里出现两次以上的大图（aside.com 同一张 1.8 MB 的背景图写在 24 个元素的 style 里）只存一份：
 *  :root 上定义 --captae-rN: url(data:…)，用的地方写 var(--captae-rN)。CSS 变量会继承进 Shadow DOM，共用样式表里也能用 */
function rewrite(job, map) {
  const get = v => (v && map.has(v) ? map.get(v) : null);
  const walk = (n, f) => { for (const el of n.querySelectorAll('*')) { f(el); if (el.localName === 'template') walk(el.content, f); } };
  const uses = new Map();
  const count = css => { eachFace(css, f => f, r => { mapCssUrls(r, u => { const d = get(u); if (d && d.length > VAR_MIN) uses.set(u, (uses.get(u) || 0) + 1); return null; }); return r; }); };
  walk(job.root, el => {
    const st = el.getAttribute('style');
    if (st && st.includes('url(')) count(st);
    if (el.localName === 'style') count(el.textContent);
  });
  job.list.forEach(count);
  const vars = new Map();
  for (const [u, n] of uses) if (n >= 2) vars.set(u, `--captae-r${vars.size}`);
  const sub = css => eachFace(css, f => mapCssUrls(f, get), r => mapCssUrls(r, u => (vars.has(u) ? { raw: `var(${vars.get(u)})` } : get(u))));
  job.cssSub = sub;
  walk(job.root, el => {
    const tag = el.localName;
    if (tag === 'img' || tag === 'input' || tag === 'source') { const r = get(el.getAttribute('src')); if (r) el.setAttribute('src', r); }
    if (tag === 'video' || tag === 'audio') { const r = get(el.getAttribute('poster')); if (r) el.setAttribute('poster', r); }
    if (tag === 'link' || tag === 'image' || tag === 'feImage') {
      const r = get(el.getAttribute('href'));
      if (r) el.setAttribute('href', r);
      const x = get(el.getAttribute('xlink:href'));
      if (x) el.setAttribute('xlink:href', x);
    }
    const bg = get(el.getAttribute('background'));
    if (bg) el.setAttribute('background', bg);
    const st = el.getAttribute('style');
    if (st && st.includes('url(')) el.setAttribute('style', sub(st));
    if (tag === 'style') el.textContent = sub(el.textContent);
  });
  if (vars.size) {
    const s = job.root.ownerDocument.createElement('style');
    s.textContent = `:root{${[...vars].map(([u, name]) => `${name}:url("${map.get(u)}")`).join(';')}}`;
    job.root.querySelector('head').prepend(s);
  }
  job.vars = vars.size;
}

const blobToDataUrl = b => new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = () => no(r.error); r.readAsDataURL(b); });
/** data URL → Blob（不用 fetch(data:)：有的网页的 CSP 不许 connect-src data:） */
function dataUrlBlob(d) {
  const i = d.indexOf(',');
  const s = atob(d.slice(i + 1));
  const b = new Uint8Array(s.length);
  for (let k = 0; k < s.length; k++) b[k] = s.charCodeAt(k);
  return new Blob([b], { type: d.slice(5, i).split(';')[0] });
}
/** 动图 PNG（APNG）：文件头附近有 acTL 块，转 WebP 会只剩第一帧 */
function apng(d) {
  const i = d.indexOf(',');
  try { return atob(d.slice(i + 1, i + 1 + 2000)).includes('acTL'); } catch { return true; }
}

/** 把一张大图压成 WebP（最长边 max，质量 q）；压不小就返回 null */
async function shrink(dataUrl, { max = 2400, q = 0.85 } = {}) {
  try {
    const bmp = await createImageBitmap(dataUrlBlob(dataUrl));
    const k = Math.min(1, max / Math.max(bmp.width, bmp.height));
    const cv = new OffscreenCanvas(Math.max(1, Math.round(bmp.width * k)), Math.max(1, Math.round(bmp.height * k)));
    cv.getContext('2d').drawImage(bmp, 0, 0, cv.width, cv.height);
    bmp.close();
    const d = await blobToDataUrl(await cv.convertToBlob({ type: 'image/webp', quality: q }));
    return d.length < dataUrl.length ? d : null;
  } catch { return null; }
}

/** 取回所有资源：同源的在网页里取（带 cookie），跨域的交给后台。返回 网址 → data URL，取不到、太大的不在里面 */
async function fetchAll(urls, ctx) {
  // 没用到的字体文件不取（用到的字体也在用这个文件时照样取）
  const list = [...urls].filter(u => fetchable(u) && (!ctx.skip.has(u) || ctx.need.has(u))).slice(0, MAX_URLS);
  const got = new Map();
  let next = 0, done = 0;
  ctx.onProgress?.({ step: 'files', done: 0, total: list.length });
  const one = async () => {
    while (next < list.length && !ctx.signal?.aborted) {
      const u = list[next++];
      try {
        let d;
        const same = /^blob:/i.test(u) || new URL(u).origin === location.origin;
        // 两条路：网页里取（同源带 cookie；跨域的按 CORS，字体、带 CORS 的 CDN 走得通，还能用上浏览器缓存），后台取（不受跨域限制，不带 cookie 和来源）。
        // 先走一条，失败了换另一条（服务器一时没回、防盗链、没有 CORS 头）
        const inPage = async () => {
          const r = await fetch(u, same ? { credentials: 'include' } : { mode: 'cors', credentials: 'omit', cache: 'force-cache' });
          if (!r.ok) throw new Error(String(r.status));
          const b = await r.blob();
          if (b.size > MAX_EACH || /^text\/html/i.test(b.type)) throw new Error('skip');
          return blobToDataUrl(b);
        };
        const viaBg = async () => {
          const x = await ctx.fetchData(u);
          // 防盗链的网站会回一个网页，不要
          if (x.length * 0.75 > MAX_EACH || /^data:text\/html/i.test(x)) throw new Error('skip');
          return x;
        };
        try { d = await (same ? inPage() : viaBg()); } catch (e) {
          if (e.message === 'skip' || /^blob:/i.test(u)) throw e;
          d = await (same ? viaBg() : inPage());
        }
        // 大的 PNG（照片、截图存成 PNG 的，hark.com 一张 2.4 MB）转成 WebP，小一半以上才换；尺寸不变
        if (/^data:image\/png;/i.test(d) && d.length > PNG_BIG && !apng(d)) {
          const s2 = await shrink(d, { max: 8192, q: 0.9 });
          if (s2 && s2.length < d.length * 0.6) { d = s2; ctx.stats.reencoded++; }
        }
        got.set(u, d);
      } catch { /* 留网上地址 */ }
      ctx.onProgress?.({ step: 'files', done: ++done, total: list.length });
    }
  };
  await Promise.all(Array.from({ length: 6 }, one));
  // 太大了：先压最大的照片，还超就把最大的几个留成网上地址
  let total = 0;
  for (const d of got.values()) total += d.length;
  if (total > MAX_TOTAL) {
    const big = [...got.entries()].sort((a, b) => b[1].length - a[1].length);
    for (const [u, d] of big) {
      if (total <= MAX_TOTAL) break;
      const mime = d.slice(5, d.indexOf(';'));
      if (!RASTER.test(mime) || d.length < 300e3) continue;
      const s = await shrink(d);
      if (s) { total -= d.length - s.length; got.set(u, s); }
    }
    for (const [u, d] of [...got.entries()].sort((a, b) => b[1].length - a[1].length)) {
      if (total <= MAX_TOTAL) break;
      got.delete(u);
      total -= d.length;
    }
  }
  return { got, total: list.length, missedUrls: list.filter(u => !got.has(u)).slice(0, 20) };
}

function doctype(d) {
  const t = d.doctype;
  if (!t) return '';   // 没有 doctype 的老网页是怪异模式，加上会排得不一样
  return `<!DOCTYPE ${t.name}${t.publicId ? ` PUBLIC "${t.publicId}"` : ''}${t.systemId ? `${t.publicId ? '' : ' SYSTEM'} "${t.systemId}"` : ''}>`;
}

function serialize(job, ctx, url, iso, map) {
  const { root, d, depth } = job;
  const head = root.querySelector('head');
  const boot = finishSheets(job, ctx, map);
  const meta = attrs => { const m = ctx.doc.createElement('meta'); for (const k in attrs) m.setAttribute(k, attrs[k]); return m; };
  // 不加 <base>：地址都已经换成绝对地址；加了以后 SVG 里 url(#id) 的遮罩、渐变会指到原网站（anthropic.com 的 Lottie logo 缺字），页内的 #锚点也会跳走
  const csp = boot ? CSP.replace("script-src 'none'", `script-src ${ctx.bootHash}`) : CSP;
  const top = [meta({ charset: 'utf-8' }), meta({ 'http-equiv': 'Content-Security-Policy', content: csp })];
  if (depth === 0) top.push(meta({ name: 'captae:source', content: url }), meta({ name: 'captae:saved', content: iso }));
  head.prepend(...top);
  const note = depth === 0 ? `\n<!-- Saved by Captae from ${url.replace(/--/g, '%2D%2D')} on ${iso} -->` : '';
  return `${doctype(d)}${note}\n${root.outerHTML}`;
}

/** 网页往下滚一遍再回来：让懒加载的图片和内容出来。只滚到开始时的高度（无限滚动的网页不会越滚越长），最多 20 屏、9 秒。
 *  每一屏停一下，记下视野里元素的样子（seenState）和 canvas 的画面：很多网页的内容滚到才出现、滚走就复原（ambi.ai 中段的水面是 WebGL 画的，
 *  滚出视野就不画了；上面几层图片的显示范围跟着滚动位置变），滚回顶上再复制时它们已经回到「还没滚到」的样子 */
async function warmUp(ctx) {
  const se = document.scrollingElement || document.documentElement;
  const h0 = se.scrollHeight, vh = innerHeight, x0 = scrollX, y0 = scrollY;
  if (h0 <= vh * 2) return;
  const all = [...(document.body ? document.body.querySelectorAll('*') : [])];
  // 钉在窗口上的（position: fixed）不记：「回到顶部」这类滚了才出现的按钮，存下来应该是没滚时的样子
  const pinned = new Set();
  for (const el of all) if (!pinned.has(el) && getComputedStyle(el).position === 'fixed') { pinned.add(el); for (const d of el.querySelectorAll('*')) pinned.add(d); }
  const watch = all.filter(el => !pinned.has(el));
  const t0 = Date.now();
  for (let y = 0, n = 0; y < h0 && n < 20 && Date.now() - t0 < 9000 && !ctx.signal?.aborted; y += vh * 0.9, n++) {
    scrollTo({ left: x0, top: y, behavior: 'instant' });
    await new Promise(r => setTimeout(r, 280));
    seenState(watch, ctx.seen);
    const cvs = ctx.canvasesInView();
    if (cvs.length) {
      const shots = await canvasShots(cvs.map(l => ({ l })));
      cvs.forEach((l, i) => { if (shots[i] && shots[i].length >= 400) ctx.seenCanvas.set(l, shots[i]); });
    }
  }
  scrollTo({ left: x0, top: y0, behavior: 'instant' });
}
/** 视野里的元素现在的属性，记进 map（同一个元素后记的盖掉先记的） */
function seenState(list, map) {
  for (const el of list) {
    const r = el.getBoundingClientRect();
    if (!r.width && !r.height) continue;
    if (r.bottom <= 0 || r.top >= innerHeight || r.right <= 0 || r.left >= innerWidth) continue;
    map.set(el, [...el.attributes].map(a => [a.name, a.value]));
  }
}

/** 现在看得到的元素当时的属性（class、style、SVG 的 opacity……）。
 *  存网页前要往下滚一遍再回来，滚动、时间触发的动画会重新开始：anthropic.com 首屏视频上的字滚回来以后要过几秒才出现，logo 要先收起再展开。
 *  复制以后把这些元素改回点「存网页」那一刻的样子（restoreView），第一屏和用户当时看到的一样；下面的部分照旧用滚过以后的样子（滚到才出现的内容都在） */
function viewState() {
  const m = new Map();
  seenState(document.body ? document.body.querySelectorAll('*') : [], m);
  return m;
}
/* 复原时不动的：图片、视频这类（地址和加载状态以现在的为准），带 lazy 的 class（lazysizes 的 lazyload → lazyloaded，记的那一刻可能还没加载完，
 * 改回去图片就是透明的），地址和 data-* 属性（懒加载的真地址、网页自己的状态） */
const MEDIA_TAGS = new Set(['img', 'picture', 'source', 'video', 'audio', 'iframe', 'canvas']);
const KEEP_ATTR = /^(src|srcset|sizes|poster|href|loading|data-.*)$/i;
/** 克隆的元素改回记下的样子：第一屏用点「存网页」那一刻的（pre），下面的用最后一次在视野里时的（seen） */
function restoreView(L, C, pre, seen) {
  for (let i = 0; i < L.length; i++) {
    const a = pre.get(L[i]) || seen.get(L[i]), c = C[i];
    if (!a || !c || MEDIA_TAGS.has(L[i].localName)) continue;
    const cls = a.find(x => x[0] === 'class')?.[1] || '';
    if (/lazy/i.test(cls) || /lazy/i.test(c.getAttribute('class') || '')) continue;
    const keep = new Set(a.map(x => x[0]));
    for (const x of [...c.attributes]) if (!keep.has(x.name) && !KEEP_ATTR.test(x.name)) c.removeAttribute(x.name);
    for (const [k, v] of a) if (!KEEP_ATTR.test(k) && c.getAttribute(k) !== v) { try { c.setAttribute(k, v); } catch { /* 名字不合法的属性 */ } }
  }
}

/** 等网页安静下来再复制：0.4 秒内 DOM 没有变化（滚动触发的动画播完了：anthropic.com 的 logo 往下滚时收成「A\」，滚回顶上要播一会儿才展开），
 *  一直在动的网页（轮播、循环动画）最多等 2.5 秒 */
function settle(quiet = 400, max = 2500) {
  return new Promise(ok => {
    let t = 0;
    const mo = new MutationObserver(() => { clearTimeout(t); t = setTimeout(done, quiet); });
    const cap = setTimeout(done, max);
    function done() { mo.disconnect(); clearTimeout(t); clearTimeout(cap); ok(); }
    mo.observe(document.documentElement, { subtree: true, childList: true, attributes: true, characterData: true });
    t = setTimeout(done, quiet);
  });
}

/** 正文开头一段（素材库的简介、搜索用）：按码点截到 n 个字，不切开代理对，去掉孤立的代理项（交给宿主、写进 JSON 的字符串都要这样） */
export function excerpt(n = 2000) {
  const el = document.querySelector('article') || document.querySelector('main') || document.body;
  const text = (el?.innerText || '').replace(/\s+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim().toWellFormed();
  let out = '', k = 0;
  for (const ch of text) { if (k++ >= n) break; out += ch; }
  return out;
}

/**
 * 存网页。fetchData(url) → data URL、fetchText(url) → 文字：后台取跨域文件用；shot() → 当前画面（Captae 自己的部件藏起来截的），跨域 iframe 和画不下来的视频用。
 * onProgress({step: 'warm' | 'page' | 'files', done, total})；signal 用来取消。
 * 返回 { html, missed: 没放进去的文件数, files: 一共要放的文件数, stats: 各种计数（字体、视频画面、共用样式表……）, missedUrls: 没取到的前 20 个地址 }
 */
export async function snapshot({ fetchData, fetchText, shot, onProgress, signal, warm = true } = {}) {
  const ctx = { doc: document.implementation.createHTMLDocument(''), res: new Set(), skip: new Set(), need: new Set(), docs: [], frames: [],
    videos: [], canvases: [], uses: [], xframes: [], seen: new Map(), seenCanvas: new Map(),
    canvasesInView: () => [...document.querySelectorAll('canvas')].filter(l => { const r = l.getBoundingClientRect(); return r.width > 20 && r.height > 20 && r.bottom > 0 && r.top < innerHeight; }),
    fetchData, fetchText, shot, onProgress, signal,
    stats: { fonts: 0, fontsSkipped: 0, shared: 0, frames: 0, canvases: 0, refetched: 0, reencoded: 0, icons: 0, frameShots: 0 }, bootHash: BOOT_HASH };
  if (warm) { ctx.pre = viewState(); onProgress?.({ step: 'warm' }); await warmUp(ctx); }
  await settle();
  if (signal?.aborted) return null;
  onProgress?.({ step: 'page' });
  const main = await snapDoc(document, ctx, 0);
  if (signal?.aborted) return null;
  // 克隆完马上取视频、canvas 的画面（离克隆的那一刻越近越对得上），再取外部图标
  await captureMedia(ctx);
  await inlineSprites(ctx);
  if (signal?.aborted) return null;
  const { got, total, missedUrls } = await fetchAll(ctx.res, ctx);
  if (signal?.aborted) return null;
  for (const job of ctx.docs) rewrite(job, got);
  const url = location.href, iso = new Date().toISOString();
  // 里面的 iframe 先写好（最深的先），再写进外面那一层的 srcdoc
  for (const { sub, c } of [...ctx.frames].sort((a, b) => b.sub.depth - a.sub.depth)) {
    c.setAttribute('srcdoc', serialize(sub, ctx, url, iso, got));
    c.removeAttribute('src');
  }
  const html = serialize(main, ctx, url, iso, got);
  return { html, missed: Math.max(0, total - got.size), files: total, stats: ctx.stats, missedUrls };
}
