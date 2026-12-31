/* 网页里的 Captae（第二版，轻玻璃）：
 * - 视频右上角的按钮组「下载 ⌄」「发给 AI」，清晰度菜单（分辨率、格式、大小、推荐、封面图）
 * - 右下角的卡片：下载进度（停止、收起成小胶囊、在 Captae 里查看）、下载过了、发给 AI、要打开 / 安装 Captae、下载失败的原因
 *   （复制了视频链接不弹卡片，只告诉 Captae 一声：1 分钟内打开 Captae 时由它来问，见文件末尾）
 * 全部放在一个 Shadow DOM 里，不受网页样式影响，也不影响网页；不用 React（每个网页都会注入，计划 5.6），动画全是 CSS（样式在 lib/ui.css）。 */
(async () => {
  if (window.top !== window || window.__captae) return;
  window.__captae = true;
  const { icon, logo, ring, setRing, doneMark, h, mb, mbOf, speedOf, clock, host } = await import(chrome.runtime.getURL('lib/kit.js'));
  const { tr, tAny, N_, setLang, lang, decimal } = await import(chrome.runtime.getURL('lib/i18n.js'));
  const { langBase, langCode } = await import(chrome.runtime.getURL('lib/subs.js'));
  const { copyMessageOk, copyEventOk, putBackLimit } = await import(chrome.runtime.getURL('lib/guard.js'));

  /* ---------------- 外壳 ---------------- */

  /* 字体要声明在网页上（Shadow DOM 里的 @font-face 不生效）。名字带 Captae 前缀，不和网页自己的 Geist 混在一起 */
  const LATIN = 'U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD';
  const ff = document.createElement('style');
  ff.textContent = `@font-face{font-family:"Captae Geist";src:url(${chrome.runtime.getURL('fonts/geist-latin.woff2')}) format("woff2");font-weight:100 900;font-display:swap;unicode-range:${LATIN}}
@font-face{font-family:"Captae Geist Mono";src:url(${chrome.runtime.getURL('fonts/geist-mono-latin.woff2')}) format("woff2");font-weight:100 900;font-display:swap;unicode-range:${LATIN}}`;
  (document.head || document.documentElement).appendChild(ff);

  const hostEl = document.createElement('captae-ui');
  hostEl.style.cssText = 'all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483646;';
  const root = hostEl.attachShadow({ mode: 'closed' });
  const style = document.createElement('style');
  style.textContent = await fetch(chrome.runtime.getURL('lib/ui.css')).then(r => r.text());
  const dockEl = h('div', { class: 'cx-dock' });
  root.append(style, dockEl);
  document.documentElement.appendChild(hostEl);

  /* 插件被重新加载或停用后，这个旧脚本还留在网页里但已经和插件断开：收起自己，不留一堆点不动的按钮。
   * 放进网站操作栏里的按钮（<captae-nb> 下载、<captae-ximg> 做成图片）不在 hostEl 里，要一个个拿掉（外部贡献 PR #10，作者 iF2007）。
   * natives、tools 在后面才声明：刚开始和后台打招呼就失败时（还没走到声明那一行）这里碰它们会报错，那时也还没放过按钮，跳过就行 */
  let dead = false;
  function teardown() {
    if (dead) return;
    dead = true;
    hostEl.remove();
    ff.remove();
    try {
      for (const nb of natives.values()) nb.host.remove();
      natives.clear();
      for (const t of tools.values()) t.host.remove();
      tools.clear();
      toolPosts.clear();
    } catch { /* 还没走到 natives、tools 的声明 */ }
  }
  /* 网站把 <html> 底下不认识的元素拿掉时，把部件放回去。X 的新版网页（2026-12 见到：没登录的帖子页、主页）由 React 从 <html> 起接管整份网页，
   * 接管时把 captae-ui 一起删了：菜单、卡片没地方画，操作栏里的下载按钮还在、点了却没反应。
   * 网站要是盯着删，短时间里放回去太多次就先停手，不和它来回抢；真的要用时（开菜单、出卡片，must）再放一次 */
  const mayPutBack = putBackLimit();
  function stay(must) {
    if (dead || (hostEl.isConnected && ff.isConnected)) return;
    if (!must && !mayPutBack(performance.now())) return;
    if (!hostEl.isConnected) document.documentElement.appendChild(hostEl);
    if (!ff.isConnected) (document.head || document.documentElement).appendChild(ff);
  }
  new MutationObserver(() => stay()).observe(document.documentElement, { childList: true });
  /** 往部件里放一样东西：先确认部件还在网页上 */
  function put(el) { stay(true); root.append(el); }
  /** 和后台说话；失败时错误上带着 code（HOST_MISSING…）和 fail（桌面端分类过的失败：{code, message, raw, action}） */
  function send(m) {
    if (dead) return Promise.reject(new Error('GONE'));
    try {
      return chrome.runtime.sendMessage(m).then(r => {
        if (!r) throw new Error(tr('没有回应'));
        if (!r.ok) throw Object.assign(new Error(r.e || tr('没办成')), { code: r.code, fail: r.fail, reason: r.reason, login: r.login });
        return r.v;
      }, e => {
        if (!chrome.runtime?.id) teardown();
        throw e;
      });
    } catch (e) {
      teardown();
      return Promise.reject(e);
    }
  }

  const KEY = /Mac/.test(navigator.platform) ? '⌘V' : 'Ctrl+V';
  /* 去哪里打开、怎么装 Captae：macOS「应用程序」，Windows 开始菜单、安装程序，Linux 应用列表、deb / AppImage（原文都写成字面量，scripts/i18n.py 才找得到） */
  const OS = /Mac/.test(navigator.platform) ? 'mac' : /Win/.test(navigator.platform) ? 'win' : 'linux';
  const wakeFailed = () => OS === 'mac' ? tr('没能打开 Captae。在「应用程序」里打开它，再点一次「再试一次」。')
    : OS === 'win' ? tr('没能打开 Captae。从开始菜单打开它，再点一次「再试一次」。')
    : tr('没能打开 Captae。从应用列表里打开它，再点一次「再试一次」。');
  const installStep = () => OS === 'mac' ? tr('装好 Captae：打开安装包，把 Captae 拖进「Applications」。')
    : OS === 'win' ? tr('装好 Captae：运行 Captae 的安装程序。')
    : tr('装好 Captae：安装 .deb 包或 AppImage。');
  /* 最近一次操作是不是键盘：只有用键盘时，新出现的卡片才把焦点接过去（鼠标用户不需要，也别从网页里抢焦点） */
  let byKey = false;
  addEventListener('keydown', e => { if (e.isTrusted && !e.metaKey && !e.ctrlKey) byKey = true; }, true);
  addEventListener('pointerdown', e => { if (e.isTrusted) byKey = false; }, true);
  const focusIfKey = el => { if (byKey && el) el.focus({ preventScroll: true }); };
  /* dest：连着「我的 Captae 服务器」时，下载现在会交给谁（{to: 'server' | 'local', host}；没连过、后台还不知道服务器连不连得上是 null），清晰度菜单最下面一行写它 */
  let S = { inj: true, intro: false, qpref: '', xorig: false, xtheme: '', dest: null };
  try { S = { ...S, ...(await send({ t: 'get-settings' })) }; } catch { /* 用默认值 */ }
  // 界面语言由后台定（Captae 里选的，或者浏览器的界面语言）；换了语言以后新出来的按钮、卡片用新的
  await setLang(S.lang || 'zh-CN').catch(() => {});
  hostEl.setAttribute('lang', lang());

  /* 站点模块（lib/sites/）：网页上的视频属于哪条帖子。有模块的网站，视频一律按模块认出来的帖子交给 Captae，
   * 不用标签页的网址（信息流里标签页的网址是首页、搜索页，帖子页上回复和引用里的视频也不是主帖的）。见 docs/DESIGN.md 第 8 节 */
  const SITE_MODS = [[/(^|\.)youtube\.com$/, 'youtube'], [/(^|\.)(x|twitter)\.com$/, 'x'], [/(^|\.)(xiaohongshu|rednote)\.com$/, 'xhs'], [/(^|\.)bilibili\.com$/, 'bili'],
    [/(^|\.)tiktok\.com$/, 'tiktok'], [/(^|\.)douyin\.com$/, 'douyin'], [/(^|\.)instagram\.com$/, 'instagram'], [/(^|\.)facebook\.com$/, 'facebook'], [/(^|\.)threads\.(com|net)$/, 'threads']];
  const siteMod = (SITE_MODS.find(([re]) => re.test(location.hostname)) || [])[1];
  let site = null;
  if (siteMod) {
    try { site = await import(chrome.runtime.getURL(`lib/sites/${siteMod}.js`)); } catch { /* 读不到就照旧按标签页 */ }
  }
  /* 调试开关（测试脚本在插件后台里设 chrome.storage.local 的 cxDebug）：认出来的帖子、比对结果写在 <video> 的 data-captae-* 上，测试从网页上读。
   * 由后台在 get-settings 里转过来（debug）：网页部件不直接读 chrome.storage.local（后台把它对网页部件关掉了，见 background.js 开头） */
  const DEBUG = !!S.debug;

  chrome.runtime.onMessage.addListener((m, _sender, reply) => {
    if (m.t === 'collect') { reply({ media: domMedia(), small: smallImages(), posts: seenPosts() }); return; }
    if (m.t === 'settings') { S = { ...S, ...m.s }; if (S.lang && S.lang !== lang()) setLang(S.lang).then(() => hostEl.setAttribute('lang', lang()), () => {}); scan(); }
    if (m.t === 'share-item') shareAI({ itemId: m.itemId, name: m.name, img: m.img, dur: m.dur });
    // 右键菜单只知道地址：先用地址占位，Captae 读到标题后换上（guess）
    if (m.t === 'ctx-download') startDownload({ url: m.url }, { q: 'best' }, { name: shortUrl(m.url), img: m.img || '', guess: true });
    if (m.t === 'ctx-share') shareAI({ url: m.url });
    if (m.t === 'ctx-ximg') xImage(cardId(m.url));
    if (m.t === 'ctx-md') saveFromMenu(m.url);
    if (m.t === 'ctx-page') savePage();
    if (m.t === 'ctx-clone') cloneSite();
    if (/^clone-(progress|done|failed|cancelled)$/.test(m.t)) cloneUpdate(m);
    // 复刻整站的录制窗口里：后台要这一页的定格版，存好写进同一个暂存文件夹
    // 复刻整站的录制窗口里过人机验证时（调试接口断开着）：还在不在验证页
    if (m.t === 'clone-challenge') {
      const challenged = !!document.querySelector('#challenge-form, #challenge-stage, #cf-challenge-running')
        || (/just a moment|请稍候|attention required|checking your browser|verify you are human|one more step/i.test(document.title || '')
          && !!document.querySelector('script[src*="/cdn-cgi/challenge-platform/"], iframe[src*="challenges.cloudflare.com"]'));
      reply({ challenged, ready: document.readyState === 'complete' });
      return;
    }
    if (m.t === 'clone-snap') { snapForClone(m).then(reply, e => reply({ ok: false, e: e.message })); return true; }
  });

  const og = p => document.querySelector(`meta[property="${p}"],meta[name="${p}"]`)?.content || '';
  /* og 标签是首次加载时的；单页应用（YouTube）换了视频以后就过时了，只在网址没变时用 */
  const firstHref = location.href;
  const fresh = () => location.href === firstHref;
  const pageImg = () => (fresh() ? og('og:image') || og('twitter:image') : '');
  const tidy = t => (t || '').replace(/\s*[-|–_]\s*(YouTube|哔哩哔哩.*|bilibili.*)$/i, '').trim();
  const pageTitle = () => tidy(fresh() && og('og:title')) || tidy(document.title) || host(location.href);
  /* 右键菜单下载时，Captae 读到标题之前卡片上先用地址当名字：去掉协议和 www，最多 60 个字 */
  const shortUrl = u => String(u || '').replace(/^https?:\/\/(www\.)?/, '').slice(0, 60);

  /** 网页元素里的大图（至少 800×450）、有直链地址的视频和音频：补上浏览器缓存里、旁听不到请求的那些 */
  function domMedia() {
    const out = [];
    for (const im of document.images) {
      const w = im.naturalWidth, hh = im.naturalHeight;
      if (w >= 800 && hh >= 450 && /^https?:/.test(im.currentSrc || im.src)) out.push({ kind: 'image', url: im.currentSrc || im.src, w, h: hh });
    }
    for (const m of document.querySelectorAll('video, audio')) {
      const u = m.currentSrc || m.src || m.querySelector('source[src]')?.src || '';
      if (/^https?:/.test(u)) out.push({ kind: m.tagName === 'AUDIO' ? 'audio' : 'video', url: u });
    }
    return out;
  }
  /** 小图片：网页上长宽都到 48 像素、又没到上面那个大小的图（<img> 和样式里的背景图）。只在面板打开时找一次，更小的多半是图标、占位 */
  function smallImages() {
    const out = new Map();
    const add = (url, w, h) => { if (/^https?:/.test(url || '') && !out.has(url)) out.set(url, { url, w, h }); };
    for (const im of document.images) {
      const w = im.naturalWidth, hh = im.naturalHeight;
      if (w >= 48 && hh >= 48 && !(w >= 800 && hh >= 450)) add(im.currentSrc || im.src, w, hh);
    }
    let n = 0;
    for (const el of document.body ? document.body.getElementsByTagName('*') : []) {
      // 背景图要一个个问样式，网页太大时只看前面这些
      if (++n > 6000) break;
      if (el.offsetWidth < 48 || el.offsetHeight < 48) continue;
      const m = getComputedStyle(el).backgroundImage.match(/url\("(https?:[^"]+)"\)/);
      if (m) add(m[1], 0, 0);
    }
    return [...out.values()].slice(0, 300);
  }
  /* 一页里有好几个视频的网站（站点模块有 posts() 的，现在是抖音）：一条条记下来，看过的也留着，交给后台列在面板里（lib/found.js 的 mergePosts）。
   * 换了网页（路径变了；弹窗只换 modal_id，算同一页）就重新记 */
  const posts = new Map();
  let postsPath = '', postsSig = '', postsRetry = 0;
  function seenPosts() {
    if (!site || !site.posts) return [];
    if (postsPath !== location.pathname) { postsPath = location.pathname; posts.clear(); }
    let list = [];
    try { list = site.posts(); } catch { /* 站点模块出错时照旧 */ }
    for (const p of posts.values()) p.now = false;
    for (const p of list) {
      const old = posts.get(p.url);
      // 切到下一条的那一下，标题、封面会空一会儿：用上一次读到的
      const next = { ...p, name: p.name || (old && old.name) || '', img: p.img || (old && old.img) || '', dur: p.dur || (old && old.dur) || 0 };
      // 正在看的排到最后（最近看的）；旁边先载好的那一条留在原来的位置
      if (p.now) posts.delete(p.url);
      posts.set(p.url, next);
    }
    while (posts.size > 40) posts.delete(posts.keys().next().value);
    const all = [...posts.values()].reverse();
    return [...all.filter(p => p.now), ...all.filter(p => !p.now)];
  }
  function reportPosts() {
    if (!site || !site.posts) return;
    const list = seenPosts();
    // 网址变了后台会清空这一页的列表，所以网址也算进去
    const sig = location.href + JSON.stringify(list.map(p => [p.url, !!p.name, !!p.img, !!p.dur, p.now]));
    if (sig === postsSig) return;
    postsSig = sig;
    if (!list.length) return;
    send({ t: 'posts', page: location.href, posts: list }).then(ok => {
      if (ok !== false) { postsRetry = 0; return; }
      // 后台还没换到这个网址：等它清完再报。最多连着试 10 次，之后等网页再有变化
      if (postsRetry++ < 10) setTimeout(() => { if (postsSig === sig) postsSig = ''; if (!dead) reportPosts(); }, 300);
      else postsRetry = 0;
    }, () => {});
  }
  function reportPage() {
    const v = mainVideo();
    send({ t: 'page', image: pageImg(), title: fresh() ? og('og:title') : '', duration: v && isFinite(v.duration) ? v.duration : 0, hasVideo: !!v, media: domMedia() }).catch(() => {});
  }

  /* ---------------- 右下角的卡片栈 ----------------
   * 最新的在最下面。每张卡片的位置 = 下面那些卡片的高度之和 + 间距，写进它自己的 --y；
   * 增删和内容变高时重新排（ResizeObserver），CSS transition 负责移动（可打断）。 */
  const GAP = 10;
  const stack = [];
  function layout() {
    let y = 0;
    for (let i = stack.length - 1; i >= 0; i--) {
      stack[i].style.setProperty('--y', `${-y}px`);
      y += stack[i].offsetHeight + GAP;
    }
  }
  const ro = new ResizeObserver(() => layout());
  /** 放进卡片栈。swapFor：收起 / 展开时换掉原来那一张，位置不变 */
  function dockIn(el, swapFor) {
    if (swapFor && stack.includes(swapFor)) {
      el.dataset.swap = '';
      stack.splice(stack.indexOf(swapFor), 1, el);
      el.style.setProperty('--y', swapFor.style.getPropertyValue('--y'));
      dockOut(swapFor, 'swap');
    } else {
      stack.push(el);
    }
    stay(true);
    dockEl.append(el);
    ro.observe(el);
    layout();
    // 太多了：收走最早的一张不在进行中的
    if (stack.length > 4) {
      const old = stack.find(x => !x._busy);
      if (old) old._close ? old._close() : dockOut(old);
    }
  }
  /** 退场：立刻不占位置（其余卡片同时合拢），淡出后移除 */
  function dockOut(el, how = '') {
    if (!el || !el.isConnected || el.dataset.out != null) return;
    const i = stack.indexOf(el);
    if (i >= 0) stack.splice(i, 1);
    ro.unobserve(el);
    if (el.contains(root.activeElement)) root.activeElement.blur();
    el.dataset.out = how;
    layout();
    const gone = () => el.remove();
    el.addEventListener('transitionend', e => { if (e.target === el && e.propertyName === 'opacity') gone(); });
    setTimeout(gone, 450);
  }
  /** 自动收起：鼠标在卡片上、或者焦点在卡片里时暂停计时（配方 h2） */
  function autoClose(el, ms, close = () => dockOut(el)) {
    let t = 0;
    const arm = () => { clearTimeout(t); t = setTimeout(() => { if (!el.matches(':hover') && !el.contains(root.activeElement)) close(); else arm(); }, ms); };
    el.addEventListener('mouseenter', () => clearTimeout(t));
    el.addEventListener('mouseleave', arm);
    arm();
    return () => clearTimeout(t);
  }

  /* ---------------- 卡片的零件 ---------------- */
  const stopEv = e => e.stopPropagation();
  function card(cls = '') {
    const el = h('div', { class: `cx cx-card cx-glass ${cls}`, attrs: { role: 'group' } });
    el.addEventListener('pointerdown', stopEv);
    return el;
  }
  /** 卡片顶上一行：标（或状态图标）+ 标题 + 关闭 */
  function topBar(title, { mark, tone, onX, xLabel = tr('关闭') } = {}) {
    const st = h('span', { class: 'st', data: { tone } }, mark || logo(20));
    // 只有标题是读屏的播报区：状态变了（下载好了、没下载成功）念一句，进度数字不念
    const t = h('span', { class: 't', text: title, attrs: { 'aria-live': 'polite' } });
    const x = onX ? h('button', { class: 'cx-x', attrs: { type: 'button', 'aria-label': xLabel }, on: { click: onX } }, icon('close', 14)) : null;
    return { el: h('div', { class: 'top' }, st, t, x), st, t, x };
  }
  function setThumb(th, src) {
    if (!src || th._src === src) return;
    th._src = src;
    // 读到了才放进去，淡入动画对着真正出现的那一刻
    const im = new Image();
    im.alt = '';
    im.referrerPolicy = 'no-referrer';
    im.onload = () => { if (th._src === src) { th.querySelector('img')?.remove(); th.append(im); } };
    im.src = src;
  }
  /** 缩略图 + 名字 + 一行小字 */
  function mediaRow(name, meta, img, kind = 'video') {
    const th = h('span', { class: 'cx-th' }, icon(kind === 'image' ? 'image' : kind === 'audio' ? 'music' : kind === 'doc' ? 'doc' : 'video', 18));
    setThumb(th, img);
    const nm = h('span', { class: 'nm', text: name || '', attrs: { title: name || '' } });
    const m = h('span', { class: 'm', text: meta || '' });
    return { el: h('div', { class: 'cx-row' }, th, h('div', { style: 'min-width:0' }, nm, m)), th, nm, m };
  }
  function btn(text, onClick, { primary, danger, ico, label } = {}) {
    return h('button', { class: 'cx-b' + (primary ? ' primary' : '') + (danger ? ' danger' : ''), attrs: { type: 'button', 'aria-label': label }, on: { click: onClick } }, ico, text);
  }
  /* 录直播中的红点：静止（常驻界面不放循环动画，同桌面端 .cp-rec-dot） */
  const recDot = () => h('span', { class: 'cx-rec-dot', attrs: { 'aria-hidden': 'true' } });
  function note(tone, ico, ...kids) {
    return h('div', { class: 'cx-note', data: { tone } }, icon(ico, 16), h('div', { class: 'grow' }, ...kids));
  }
  const spinner = () => h('span', { class: 'cx-spin', attrs: { 'aria-hidden': 'true' } }, ...Array.from({ length: 8 }, () => h('i')));
  const open = target => send({ t: 'open', target }).catch(e => problem(e));
  /** 句子里嵌一个元素（插件没有 tx）：译文里的 {name} 换成元素 el，返回 [前半句, el, 后半句]，交给 h() 当子节点 */
  const withEl = (s, name, el) => {
    const i = s.indexOf(`{${name}}`);
    return i < 0 ? [s, el] : [s.slice(0, i), el, s.slice(i + name.length + 2)];
  };

  /** 一张简单的提示卡片，几秒后自己收起 */
  function noteCard(title, text, { tone = 'ok', ico = 'done', ms = 3200 } = {}) {
    const el = card();
    const tb = topBar(title, { onX: () => dockOut(el) });
    el.append(tb.el);
    if (text) el.append(note(tone, ico, text));
    dockIn(el);
    autoClose(el, ms);
    return el;
  }

  /* ---------------- 出了问题怎么说 ---------------- */

  /* 桌面端分类过的失败（错误码见 crates/captae-core/src/errors.rs）：标题 + 下一步。文字用 N_ 标出来，显示时（failOf）按当时的语言翻译 */
  const FAIL = {
    need_login: { t: N_('要登录才能下载'), tone: 'warn', ico: 'lock' },
    need_verify: { t: N_('要先在网页上确认一下'), tone: 'warn', ico: 'shield' },
    drm: { t: N_('这个视频不能下载'), tone: 'err', ico: 'lock' },
    geo: { t: N_('这个地区看不了'), tone: 'warn', ico: 'alert', hint: N_('换个网络或代理后，可以在 Captae 里重试。') },
    blocked: { t: N_('连接被拦截了'), tone: 'warn', ico: 'offline', hint: N_('检查一下代理设置，然后在 Captae 里重试。') },
    unavailable: { t: N_('视频不在了'), tone: 'err', ico: 'alert' },
    unsupported: { t: N_('Captae 读不了这个网页'), tone: 'warn', ico: 'info', hint: N_('如果网页上有视频，先点播放，再点工具栏上的 Captae 图标，从「这个页面能下载的」里选。') },
    no_media: { t: N_('没找到视频'), tone: 'warn', ico: 'info', hint: N_('有的网站要先点播放，视频才会出现。') },
    live_upcoming: { t: N_('直播还没开始'), tone: 'warn', ico: 'clock' },
    live: { t: N_('这是正在进行的直播'), tone: 'warn', ico: 'video', hint: N_('可以从现在开始录，录到你在 Captae 里停下为止。') },
    rate_limited: { t: N_('网站让我们慢一点'), tone: 'warn', ico: 'clock', hint: N_('Captae 会过一会儿自动再试，不用管它。') },
    network: { t: N_('网络不太稳'), tone: 'warn', ico: 'offline', hint: N_('可以在 Captae 里重试。') },
    disk: { t: N_('存不下了'), tone: 'err', ico: 'alert', hint: N_('在 Captae 的设置里换一个保存位置。') },
    tool: { t: N_('Captae Engine 的组件出了问题'), tone: 'err', ico: 'alert', hint: N_('在 Captae 的设置里看看「Captae Engine」。') },
    unknown: { t: N_('没下载成功'), tone: 'err', ico: 'alert' },
  };
  /* 图片帖（小红书图文、抖音和 TikTok 图集、Instagram 多图……）：桌面端只下视频和声音，图片在插件里下 */
  const IMAGE_POST = { t: N_('这是图片帖'), tone: 'warn', ico: 'info', hint: N_('点工具栏上的 Captae 图标，从「这个页面能下载的」里选要的图片。') };
  // reason 是后端给的细分（errors.rs）；看文字那条照顾旧版 Captae
  const isImagePost = f => !!f && f.code === 'unsupported' && (f.reason === 'image_post' || /图片帖/.test(f.message || ''));
  /* 网页里的地址指到这台电脑上、内网里（reason: internal_address，net.rs）：网页给的地址 Captae 一律不去读。错误码是 unavailable，标题另说，不说「视频不在了」 */
  const INTERNAL = { t: N_('Captae 不读这个地址'), tone: 'warn', ico: 'shield' };
  /** 失败的标题、下一步（按现在的语言）和图标 */
  const failOf = f => {
    const k = isImagePost(f) ? IMAGE_POST : f && f.reason === 'internal_address' ? INTERNAL : FAIL[f && f.code] || FAIL.unknown;
    return { ...k, t: tr(k.t), hint: k.hint ? tr(k.hint) : '' };
  };
  /* 桌面端的说法后半句「可以用浏览器插件在网页里下」是说给在 Captae 里粘贴链接的人听的；已经在插件里了，去掉这半句，下一步看提示 */
  function msgOf(f, fallback) {
    if (isImagePost(f)) return tr('Captae 只下视频和声音，图片由插件在网页里下。');
    const m = ((f && (f.brief || f.message)) || fallback || '').replace(/[，,。]\s*(可以)?用浏览器插件在网页里下(载|图片)?[。.]?$/, '');
    return m || fallback || tr('没下载成功');
  }
  /* 要登录、要验证：插件下载时会带上浏览器里这个网站的登录状态，所以下一步是在网页上登录（或验证）后从这里再下载一次。
   * login 是后台告诉的这次的情况：sent 带上了 / off 面板里这个网站的开关关着 / none 这个网站没有登录状态 */
  const needsLogin = f => !!f && (f.code === 'need_login' || f.code === 'need_verify');
  /* 失败原因里的网站名字（fail.site，「芒果TV」「哔哩哔哩」，crates/captae-core/src/errors.rs 的 site_name）是桌面端存的中文原文，显示时用 tAny 翻译。
   * 这里用 N_ 标出来，词表里才有它们；后端加了新的中文站点名，这里也要加（同 apps/desktop/src/i18n/sites.ts） */
  const SITE_NAMES = [N_('哔哩哔哩'), N_('抖音'), N_('微博'), N_('小红书'), N_('快手'), N_('微信'), N_('腾讯视频'), N_('爱奇艺'), N_('优酷'), N_('西瓜视频'), N_('知乎'), N_('芒果TV'), N_('网易云音乐'), N_('喜马拉雅')];
  function hintOf(f, login) {
    if (!needsLogin(f)) return failOf(f).hint;
    if (login === 'off') return tr('工具栏里 Captae 面板的「带上这个网站的登录状态」关着。打开它，再下载一次。');
    if (f.code === 'need_verify') return tr('在这个网页上把视频播放一次（有验证就先完成），再下载一次。');
    // 网站名字用桌面端说法里的那一个（fail.site），和上面那句话对得上；中文里夹英文名字时自动空一格（「登录 YouTube」「登录芒果TV」）
    return f.site
      ? tr('先在网页上登录{site}（已经登录了，就确认这个账号能看这个视频），再下载一次。', { site: tAny(f.site) })
      : tr('先在这个网页上登录（已经登录了，就确认这个账号能看这个视频），再下载一次。');
  }

  /** 清晰度菜单最下面那一行：「下载到 我的服务器 captae.example.com」/「下载到 这台电脑」 */
  function destLine() {
    const srv = S.dest.to === 'server';
    return h('div', { class: 'cx-dest' }, h('span', { text: tr('下载到') }), h('b', { text: srv ? tr('我的服务器') : tr('这台电脑') }), ...(srv ? [h('span', { class: 'host', text: S.dest.host || '' })] : []));
  }

  /** 交给「我的 Captae 服务器」没成：连不上，或者服务器上把这个浏览器撤销了。说清楚是哪台，下一步去工具栏面板里做 */
  function serverProblem(e, retry) {
    const el = card();
    const gone = e.code === 'SRV_REVOKED';
    el.append(
      topBar(gone ? tr('服务器不认这个浏览器了') : tr('连不上你的服务器'), { mark: icon(gone ? 'alert' : 'offline', 18), tone: 'warn', onX: () => dockOut(el) }).el,
      note('warn', 'info', e.message, h('small', { text: gone ? tr('点工具栏上的 Captae 图标，重新连接一次。') : tr('服务器可能关着，或者这台电脑断网了。点工具栏上的 Captae 图标，可以改成下载到这台电脑。') })),
      h('div', { class: 'cx-foot' }, btn(tr('好的'), () => dockOut(el)), ...(retry && !gone ? [btn(tr('再试一次'), () => { dockOut(el); retry(); }, { primary: true })] : [])));
    dockIn(el);
    return el;
  }

  /** 没装、没开、连不上 Captae，或者桌面端报的失败：都在右下角说清楚，能接着做的给按钮 */
  function problem(e, retry) {
    const code = e && (e.code || e.message) || '';
    if (/SRV_OFFLINE|SRV_REVOKED/.test(code)) return serverProblem(e, retry);
    if (/HOST_MISSING/.test(code)) return needInstall(retry);
    if (/HOST_BROKEN/.test(code)) return hostBroken(e.reason, retry);
    // 等太久没回话：Captae 是开着的（只是忙），东西可能已经交过去了，别说「先打开 Captae」
    if (/TIMEOUT/.test(code)) return slowApp(retry);
    if (/APP_NOT_RUNNING|HOST_GONE/.test(code)) return needOpen(retry);
    if (/GONE/.test(code)) return null;
    if (e && e.fail) return failCard(e.fail, { retry });
    const el = card();
    el.append(topBar(tr('没办成'), { mark: icon('alert', 18), tone: 'err', onX: () => dockOut(el) }).el, note('err', 'alert', (e && e.message) || tr('出了点问题')));
    dockIn(el);
    autoClose(el, 6000);
    return el;
  }

  function needOpen(retry) {
    const el = card();
    const go = btn(tr('打开 Captae'), async () => {
      go.disabled = true;
      go.replaceChildren(spinner(), tr('正在打开…'));
      try {
        await send({ t: 'open', target: {} });
        dockOut(el);
        noteCard(tr('Captae 已连上'), retry ? tr('接着刚才的事继续。') : tr('现在可以下载了。'), { ms: 2400 });
        retry && retry();
      } catch {
        go.disabled = false;
        go.textContent = tr('再试一次');
        msg.replaceChildren(wakeFailed());
      }
    }, { primary: true });
    const msg = h('span', { text: tr('下载要靠电脑上的 Captae 完成，它现在没有打开。') });
    el.append(topBar(tr('先打开 Captae'), { onX: () => dockOut(el) }).el, note('warn', 'info', msg), h('div', { class: 'cx-foot' }, btn(tr('稍后'), () => dockOut(el)), go));
    dockIn(el);
    focusIfKey(go);
    return el;
  }

  function slowApp(retry) {
    const el = card();
    el.append(
      topBar(tr('Captae 一直没回话'), { mark: icon('clock', 18), tone: 'warn', onX: () => dockOut(el) }).el,
      note('warn', 'info', tr('等了一会儿 Captae 没有回应，下载可能已经交给它了。'), h('small', { text: tr('先在 Captae 的下载列表里看看；没有的话再试一次。') })),
      h('div', { class: 'cx-foot' },
        btn(tr('在 Captae 里查看'), () => { dockOut(el); open({ page: 'downloads' }); }),
        retry ? btn(tr('再试一次'), () => { dockOut(el); retry(); }, { primary: true }) : btn(tr('好的'), () => dockOut(el), { primary: true })));
    dockIn(el);
    return el;
  }

  function needInstall(retry) {
    const el = card();
    const again = btn(tr('再试一次'), async () => {
      again.disabled = true;
      again.replaceChildren(spinner(), tr('正在检查…'));
      const st = await send({ t: 'state' }).catch(() => null);
      if (st && st.conn === 'ok') { dockOut(el); noteCard(tr('Captae 已连上'), retry ? tr('接着刚才的事继续。') : tr('现在可以下载了。'), { ms: 2400 }); retry && retry(); return; }
      if (st && st.conn === 'off') { dockOut(el); needOpen(retry); return; }
      again.disabled = false;
      again.textContent = tr('再试一次');
    }, { primary: true });
    el.append(
      topBar(tr('电脑上还没有 Captae'), { onX: () => dockOut(el) }).el,
      note('warn', 'info',
        tr('下载和保存都由电脑上的 Captae 完成。'),
        h('ol', null,
          h('li', { text: installStep() }),
          h('li', { text: tr('打开一次 Captae，它会自己连上这个浏览器。') })),
        h('small', { text: tr('已经装了还连不上：在 Captae 的「浏览器插件」页点「修复」。') })),
      h('div', { class: 'cx-foot' }, btn(tr('好的'), () => dockOut(el)),
        btn(tr('下载 Captae'), () => window.open('https://github.com/sol1560/Captae/releases/latest', '_blank', 'noopener')), again));
    dockIn(el);
    focusIfKey(again);
    return el;
  }

  function hostBroken(reason, retry) {
    const el = card();
    const why = reason === 'forbidden'
      ? tr('Captae 没认出这个插件（插件的身份对不上）。')
      : tr('Captae 的连接程序没能启动，可能 Captae 被移动或删掉了。');
    el.append(
      topBar(tr('连不上 Captae'), { mark: icon('offline', 18), tone: 'warn', onX: () => dockOut(el) }).el,
      note('warn', 'alert', why, h('small', { text: tr('打开 Captae，到「浏览器插件」页点「修复」，然后再试一次。') })),
      h('div', { class: 'cx-foot' }, btn(tr('好的'), () => dockOut(el)), btn(tr('再试一次'), () => { dockOut(el); retry ? retry() : send({ t: 'state' }).catch(() => {}); }, { primary: true })));
    dockIn(el);
    return el;
  }

  /** 读取或下载失败（还没有任务的时候，比如菜单里读清晰度失败后仍然点了下载） */
  function failCard(f, { retry, name, img, login } = {}) {
    const k = failOf(f);
    const el = card();
    const kids = [topBar(k.t, { mark: icon(k.ico, 18), tone: k.tone, onX: () => dockOut(el) }).el];
    if (name) kids.push(mediaRow(name, host(location.href), img).el);
    const hint = hintOf(f, login);
    kids.push(note(k.tone, k.ico, msgOf(f, k.t), hint ? h('small', { text: hint }) : null));
    const foot = h('div', { class: 'cx-foot' }, btn(tr('好的'), () => dockOut(el)));
    if (f.code === 'unknown' && f.raw) foot.prepend(btn(tr('复制错误信息'), e => copyText(f.raw, e.currentTarget), { ico: icon('copy', 14) }));
    if (retry && ['network', 'geo', 'blocked', 'unknown', 'need_login', 'need_verify'].includes(f.code)) foot.append(btn(needsLogin(f) ? tr('再下载一次') : tr('再试一次'), () => { dockOut(el); retry(); }, { primary: true }));
    kids.push(foot);
    el.append(...kids);
    dockIn(el);
    return el;
  }

  async function copyText(text, b) {
    try {
      await navigator.clipboard.writeText(text);
      b.replaceChildren(icon('tick', 14), tr('已复制'));
    } catch {
      b.textContent = tr('复制不了');
    }
  }

  /* ---------------- 下载 ---------------- */

  /** target：{itemId}（插件嗅探到的条目）或 {url}；ch：清晰度选择；info：卡片上显示的名字、封面、清晰度和大小 */
  async function startDownload(target, ch, info = {}, force = false) {
    endIntro();
    if (!force) {
      let dup = null;
      try { dup = await send({ t: 'check', ...target }); } catch { /* 查不了就直接下 */ }
      if (dup && dup.found) return dupCard(dup, info, () => startDownload(target, ch, info, true));
    }
    const jc = new JobCard(info);
    let job;
    try {
      job = await send(target.itemId ? { t: 'download', itemId: target.itemId, ch } : { t: 'download-url', url: target.url, ch });
    } catch (e) {
      jc.drop();
      return e.fail ? failCard(e.fail, { name: info.name, img: info.img, login: e.login, retry: () => startDownload(target, ch, info, true) }) : problem(e, () => startDownload(target, ch, info, true));
    }
    jc.attach(job, { target, ch });
  }

  /** 这个视频已经下载过了：打开看看，或者再下一次 */
  function dupCard(d, info, again) {
    const el = card();
    const see = btn(tr('打开看看'), () => { dockOut(el); open({ asset: d.assetId, srv: !!d.srv }); }, { primary: true });
    el.append(
      topBar(tr('这个视频下载过了'), { mark: icon('done', 18), tone: 'ok', onX: () => dockOut(el) }).el,
      mediaRow(d.title || info.name || '', [tr('在 {where} 里', { where: d.where || 'Captae' }), d.dur].filter(Boolean).join(' · '), info.img, d.kind).el,
      h('div', { class: 'cx-foot' }, btn(tr('再下一次'), () => { dockOut(el); again(); }), see));
    dockIn(el);
    focusIfKey(see);
    autoClose(el, 9000);
  }

  /* 进度：所有卡片共用一个轮询（900ms），过渡时长和它一样（配方 c5） */
  const TICK = 900;
  const watching = new Map();
  let pollT = 0;
  function watch(jc) {
    watching.set(jc.job, jc);
    if (!pollT) pollT = setInterval(poll, TICK);
  }
  function unwatch(jc) {
    watching.delete(jc.job);
    if (!watching.size) { clearInterval(pollT); pollT = 0; fails = 0; failSince = 0; nextAt = 0; }
  }
  /* 连不上 Captae 的次数、从什么时候开始连不上、下一次什么时候再问（连不上时放慢到 3 秒一次） */
  let polling = false, fails = 0, failSince = 0, nextAt = 0;
  const LOST_AFTER = 3, LOST_MS = 3000, LOST_EVERY = 3000;
  async function poll() {
    if (polling || !watching.size || Date.now() < nextAt) return;
    polling = true;
    // 只更新这一次问到的任务：请求在路上时新加进来的卡片等下一轮，不然会被当成「在 Captae 里没了」（第三轮插件回归 t3、t4 的偶发问题）
    const ids = [...watching.keys()];
    try {
      const list = await send({ t: 'jobs', ids });
      fails = 0; failSince = 0; nextAt = 0;
      const by = new Map(list.map(j => [j.id, j]));
      for (const id of ids) watching.get(id)?.update(by.get(id) || null);
    } catch (e) {
      if (/APP_NOT_RUNNING|HOST_GONE|HOST_MISSING|TIMEOUT/.test(e.code || e.message)) {
        // 连着几次、过了几秒还连不上才说「Captae 关掉了」：桌面端一时忙得没回话（宿主那边已经多等了一会儿）不算；
        // 说了以后放慢继续问，Captae 重新打开后卡片自己接上
        fails++;
        if (!failSince) failSince = Date.now();
        if (fails >= LOST_AFTER && Date.now() - failSince >= LOST_MS) {
          for (const jc of [...watching.values()]) jc.lost();
          nextAt = Date.now() + LOST_EVERY;
        }
      }
    } finally {
      polling = false;
    }
  }
  /* 录了多久：12:34 / 1:02:03，刚开始是 0:00 */
  const recClock = ms => clock(Math.floor(Math.max(0, ms) / 1000)) || '0:00';

  /** 一个下载任务的卡片：展开是完整的卡片，收起是右下角的小胶囊；两种样子随时互换 */
  class JobCard {
    constructor(info) {
      this.info = info;
      this.job = null;
      this.j = null;
      this.mini = false;
      this.speed = 0;
      this.last = null;
      this.closed = false;
      this.buildFull();
      this.full._busy = true;
      this.full._close = () => this.close();
      // 先占位：交给 Captae 要一会儿（Captae 没开时宿主会先把它打开）
      this.paint({ state: 'queue', phase: 'probe', pending: true });
      dockIn(this.full);
    }
    buildFull() {
      const el = card();
      this.top = topBar(tr('正在交给 Captae…'), { onX: () => this.close(), xLabel: tr('关闭卡片（下载照常进行）') });
      this.row = mediaRow(this.info.name || '', '', this.info.img, this.info.kind);
      this.bar = h('div', { class: 'cx-bar', attrs: { role: 'progressbar', 'aria-label': tr('下载进度'), 'aria-valuemin': 0, 'aria-valuemax': 100 } }, h('i'));
      this.bar.style.setProperty('--tick', TICK + 'ms');
      this.stopB = h('button', { class: 'cx-stop', attrs: { type: 'button', 'aria-label': tr('停止下载'), title: tr('停止下载') }, on: { click: () => this.stop() } }, icon('stop', 16));
      this.prog = h('div', { class: 'cx-prog' }, this.bar, this.stopB);
      this.extra = h('div');
      this.foot = h('div', { class: 'cx-foot' });
      el.append(this.top.el, this.row.el, this.prog, this.extra, this.foot);
      this.full = el;
      this.footKey = '';
    }
    attach(job, again) {
      if (this.closed) return;
      this.job = job.id;
      this.again = again;
      this.login = job.login;
      if (job.title && !this.info.name) this.row.nm.textContent = job.title;
      if (job.thumb && /^https?:/.test(job.thumb)) setThumb(this.row.th, job.thumb);
      this.update(job);
      watch(this);
    }
    drop() {
      this.closed = true;
      dockOut(this.full);
    }
    close() {
      this.closed = true;
      if (this.job != null) unwatch(this);
      // 卡片关掉以后不再问进度：按钮回到平时的样子，下完以后下次扫描时查得到「下载过了」
      postJob(this.info.post, null);
      clearTimeout(this.autoT);
      this.recTick(false);
      dockOut(this.mini ? this.cap : this.full);
    }
    async stop() {
      if (this.job == null) return;
      this.stopB.disabled = true;
      try {
        await send({ t: 'stop', job: this.job });
      } catch (e) {
        this.stopB.disabled = false;
        return problem(e);
      }
      unwatch(this);
      this.paint({ state: 'stopped' });
    }
    /** 录直播「停止并保存」：录制的进程收尾，录到的部分整理好放进素材库（后端 JobAction::Stop）。点了马上换成「正在保存」，不等下一轮 */
    async saveRec(b) {
      if (this.job == null || !this.j) return;
      b.disabled = true;
      try {
        await send({ t: 'save', job: this.job });
      } catch (e) {
        b.disabled = false;
        // 刚好直播自己结束了（已经在保存）：下一轮轮询会显示真实的样子
        if (e.code === 'NOT_RECORDING' || /只有正在录制/.test(e.message || '')) return;
        return problem(e);
      }
      this.confirming = false;
      this.paint(this.j = { ...this.j, phase: 'merge', rec: { ...this.j.rec, stopping: true, until: Date.now() } });
    }
    /** 取消录制 = 不要了，录到的删掉：先在卡片里问一句（照桌面端的说法），第二次点「取消录制」才生效 */
    askCancelRec(on) {
      this.confirming = on;
      if (this.j) this.paint(this.j);
    }
    async cancelRec(b) {
      if (this.job == null) return;
      b.disabled = true;
      try {
        await send({ t: 'stop', job: this.job });
      } catch (e) {
        b.disabled = false;
        return problem(e);
      }
      unwatch(this);
      this.confirming = false;
      this.paint({ state: 'rec-cancelled' });
    }
    /** 录制中每秒更新一次「已录 12:34」（只换文字，等宽数字，不做动画）；对齐到开始录的那一刻，和桌面端同一秒变 */
    recTick(on) {
      clearTimeout(this.recT);
      this.recT = 0;
      if (!on || !this.j || !this.j.rec) return;
      const since = this.j.rec.since;
      const step = () => {
        if (!this.isRec(this.j)) return this.recTick(false);
        this.row.m.textContent = this.recLine(this.j);
        if (this.mini && this.cap && this.cap._txt) this.cap._txt.textContent = tr('已录{time}', { time: recClock(Date.now() - since) });
        this.recT = setTimeout(step, 1000 - ((Date.now() - since) % 1000) + 5);
      };
      this.recT = setTimeout(step, 1000 - ((Date.now() - since) % 1000) + 5);
    }
    /** 正在录（录制的进程在跑、还没点停止）：同后端 Job::recording */
    isRec(j) {
      const r = j && j.rec;
      return !!r && j.state === 'run' && j.phase === 'dl' && r.until == null && !r.stopping;
    }
    recLine(j) {
      return [tr('正在录制 · 已录{time}', { time: recClock(Date.now() - j.rec.since) }), j.got ? mbOf(j.got) : ''].filter(Boolean).join(' · ');
    }
    lost() {
      this.isLost = true;
      this.recTick(false);
      this.paint({ state: 'lost' });
    }
    /** 轮询拿到的任务；null = 任务在 Captae 里没了（取消了，或者播放列表选好了条目） */
    update(j) {
      if (this.closed) return;
      if (!j) {
        unwatch(this);
        // Captae 关掉又打开了：没下完的任务恢复成了新的任务（编号变了），在 Captae 里接着进行
        postJob(this.info.post, null);
        if (this.isLost) return this.paint({ state: 'reopened' });
        return this.paint({ state: this.j && this.j.choose ? 'chosen' : 'gone' });
      }
      this.isLost = false;
      // 速度：宿主不回速度，按两次的已下载量自己算，再平滑一下
      const now = performance.now();
      if (j.state === 'run' && j.phase === 'dl' && this.last && j.got >= this.last.got) {
        const dt = (now - this.last.t) / 1000;
        if (dt > 0.3) {
          const v = (j.got - this.last.got) / dt;
          this.speed = this.speed ? this.speed * 0.6 + v * 0.4 : v;
          this.last = { t: now, got: j.got };
        }
      } else if (j.state !== 'run' || j.phase !== 'dl') {
        this.speed = 0;
        this.last = { t: now, got: j.got || 0 };
      }
      if (!this.last) this.last = { t: now, got: j.got || 0 };
      this.j = j;
      if (this.info.guess && j.title && !j.untitled && !/正在读取/.test(j.title) && this.row.nm.textContent !== j.title) {
        this.row.nm.textContent = j.title;
        this.row.nm.title = j.title;
      }
      if (j.state === 'done' || j.state === 'failed') unwatch(this);
      postJob(this.info.post, j);
      this.paint(j);
    }
    /** 按任务状态画：标题、小字、进度条、底部按钮 */
    paint(j) {
      const pct = j.size > 0 ? Math.min(0.99, (j.got || 0) / j.size) : 0;
      const meta = [this.info.label, this.info.size].filter(Boolean).join(' · ');
      let title = tr('已交给 Captae'), line = '', busy = false, tone = '', bar = true, full = false, mark = null, extra = null, foot = 'run';
      // 录直播：正在录（「已录 12:34」，没有百分比和剩余时间）、正在保存录到的部分
      const rec = j.rec || null;
      const recording = this.isRec(j);
      const saving = !!rec && !recording && (j.state === 'run' || j.state === 'queue');
      if (!recording) this.confirming = false;
      switch (j.state) {
        case 'queue':
          if (saving) {
            title = rec.interrupted ? tr('正在整理上次录到的部分') : tr('正在保存录到的部分');
            line = [rec.interrupted ? tr('Captae 上次退出时还在录') : tr('录完了，正在整理成能播放的文件'), j.got ? mbOf(j.got) : ''].filter(Boolean).join(' · ');
            busy = true;
            foot = 'saving';
            break;
          }
          title = j.pending ? tr('正在交给 Captae…') : tr('已交给 Captae');
          line = j.pending ? meta || tr('马上就好') : tr('排队中…');
          busy = true;
          break;
        case 'run':
          if (recording) {
            title = tr('正在录直播');
            mark = recDot();
            line = this.recLine(j);
            bar = false;
            foot = this.confirming ? 'rec-ask' : 'rec';
            if (this.confirming) extra = note('warn', 'alert', tr('取消这次录制？'), h('small', { text: j.got ? tr('已经录的{size}会被删掉。想留下录到的部分，点「停止并保存」。', { size: mbOf(j.got) }) : tr('已经录到的会被删掉。想留下录到的部分，点「停止并保存」。') }));
          } else if (saving) {
            title = rec.interrupted ? tr('正在整理上次录到的部分') : tr('正在保存录到的部分');
            line = [rec.interrupted ? tr('Captae 上次退出时还在录') : tr('录完了，正在整理成能播放的文件'), j.got ? mbOf(j.got) : ''].filter(Boolean).join(' · ');
            busy = true;
            foot = 'saving';
          } else if (j.phase === 'probe') { line = tr('正在读取视频信息…'); busy = true; }
          else if (j.phase === 'pick') { line = tr('正在选清晰度…'); busy = true; }
          else if (j.phase === 'merge' || j.phase === 'post') { line = tr('快好了，正在生成文件…'); busy = true; }
          else if (j.size > 0) line = [tr('正在下载'), Math.round(pct * 100) + '%', speedOf(this.speed)].filter(Boolean).join(' · ');
          else { line = [tr('正在下载'), j.got ? tr('已下{size}', { size: mbOf(j.got) }) : '', speedOf(this.speed)].filter(Boolean).join(' · '); busy = true; }
          break;
        case 'pause':
          if (j.choose) {
            const n = (j.entries || []).length;
            title = tr('要选一下');
            mark = icon('list', 18);
            tone = 'warn';
            line = n ? tr('一共{n}个视频', { n }) : '';
            bar = false;
            extra = note('warn', 'list', n > 1 ? tr('这是播放列表（或多视频帖子），有{n}个视频。', { n }) : tr('这是一个播放列表。'), h('small', { text: tr('在 Captae 里选要下的，再开始下载。') }));
            foot = 'choose';
          } else if (j.askDir) {
            // 设置里开了「每次下载都问我存到哪」：Captae 弹着选文件夹的窗口，选好就开始，点取消这个任务就没了（卡片变成「已在 Captae 里取消」）
            line = tr('在 Captae 里选保存位置…');
            busy = true;
          } else {
            line = tr('已暂停');
            tone = 'paused';
          }
          break;
        case 'done':
          title = rec ? tr('录好了') : tr('下载好了');
          mark = doneMark(!this.doneShown);
          tone = 'ok';
          line = rec
            ? [tr('已存进 Captae 素材库'), rec.secs ? tr('录了{time}', { time: recClock(rec.secs * 1000) }) : '', j.size ? mbOf(j.size) : ''].filter(Boolean).join(' · ')
            : [tr('已存进 Captae 素材库'), j.fmt || '', j.size ? mbOf(j.size) : ''].filter(Boolean).join(' · ');
          // 进度条走满留在原处（不收掉这一行）：卡片高度不变，贴着屏幕底边的卡片顶边就不会跳
          full = true;
          foot = 'done';
          break;
        case 'failed': {
          const k = failOf(j.fail);
          title = k.t;
          mark = icon(k.ico, 18);
          tone = k.tone;
          line = '';
          bar = false;
          const hint = hintOf(j.fail, this.login);
          extra = note(k.tone, k.ico, msgOf(j.fail, j.err || tr('没下载成功')), hint ? h('small', { text: hint }) : null);
          foot = j.fail && j.fail.code === 'live' ? 'live' : needsLogin(j.fail) && this.again ? 'relogin' : 'failed';
          break;
        }
        case 'stopped':
          title = tr('已停止');
          mark = icon('stop', 18);
          line = tr('已在 Captae 里取消这个下载');
          bar = false;
          foot = 'none';
          break;
        case 'gone':
          title = tr('已在 Captae 里取消');
          mark = icon('info', 18);
          line = '';
          bar = false;
          foot = 'none';
          break;
        case 'chosen':
          title = tr('已在 Captae 里选好');
          mark = icon('done', 18);
          tone = 'ok';
          line = tr('选中的视频会在 Captae 里接着下载');
          bar = false;
          foot = 'none';
          break;
        case 'lost':
          title = tr('Captae 关掉了');
          mark = icon('offline', 18);
          tone = 'warn';
          line = tr('重新打开 Captae，下载会接着进行');
          bar = false;
          foot = 'lost';
          break;
        case 'reopened':
          title = tr('Captae 重新打开了');
          mark = icon('info', 18);
          line = tr('这个任务在 Captae 的下载列表里');
          bar = false;
          foot = 'reopened';
          break;
        case 'rec-cancelled':
          title = tr('已取消录制');
          mark = icon('stop', 18);
          line = tr('录到的部分已经删掉');
          bar = false;
          foot = 'none';
          break;
      }
      if (j.state === 'done') this.doneShown = true;
      this.state = j.state;
      this.full._busy = ['queue', 'run', 'pause'].includes(j.state);
      if (this.cap) this.cap._busy = this.full._busy;
      this.recTick(recording);

      // 标题和图标：变了才换（图标重新挂上会重播画勾）
      if (this.top.t.textContent !== title) this.top.t.textContent = title;
      const markKey = mark ? j.state + (j.fail ? j.fail.code : '') + (j.choose ? 'c' : '') : 'logo';
      if (this.markKey !== markKey) {
        this.markKey = markKey;
        this.top.st.replaceChildren(mark || logo(20));
        this.top.st.dataset.tone = tone === 'paused' ? '' : tone;
      }
      this.row.m.textContent = line;

      this.prog.hidden = !bar;
      // 不能停的时候去掉停止按钮，进度条占满一行；这一行有最小高度（ui.css .cx-prog），卡片不会变矮。
      // 录直播（在录、在保存）不放这个按钮：它是「取消」，会删掉录到的；录制中的取消在底下，要先确认
      this.stopB.hidden = !(this.job != null && ['queue', 'run', 'pause'].includes(j.state) && !j.choose && !rec);
      const shown = full ? 1 : pct;
      this.bar.toggleAttribute('data-busy', busy);
      this.bar.dataset.tone = tone === 'paused' ? 'paused' : '';
      this.bar.firstChild.style.clipPath = busy ? '' : `inset(0 ${(1 - shown) * 100}% 0 0 round 99px)`;
      if (busy) this.bar.removeAttribute('aria-valuenow');
      else this.bar.setAttribute('aria-valuenow', Math.round(shown * 100));

      const extraKey = extra ? markKey : '';
      if (this.extraKey !== extraKey) {
        this.extraKey = extraKey;
        this.extra.replaceChildren(...(extra ? [extra] : []));
      }
      this.paintFoot(foot, j);
      if (this.mini) this.paintCap(j, pct, busy, saving ? tr('正在保存') : line);

      // 完成、停止、取消后：一会儿自己收起（鼠标放在上面就不收）
      if (['done', 'stopped', 'gone', 'chosen', 'rec-cancelled', 'reopened'].includes(j.state) && !this.autoT) {
        const el = this.mini ? this.cap : this.full;
        this.autoT = 1;
        autoClose(el, j.state === 'done' || j.state === 'reopened' ? 8000 : 2600, () => this.close());
      }
    }
    paintFoot(kind, j) {
      if (this.footKey === kind) return;
      this.footKey = kind;
      const see = (label = tr('在 Captae 里查看'), primary = true) => btn(label, () => this.see(), { primary });
      const b = [];
      if (kind === 'run') b.push(btn(tr('收起'), () => this.collapse()), see());
      else if (kind === 'done') b.push(btn(tr('好的'), () => this.close()), see());
      else if (kind === 'choose') b.push(btn(tr('好的'), () => this.close()), see(tr('在 Captae 里选')));
      else if (kind === 'live') b.push(btn(tr('好的'), () => this.close()), see(tr('在 Captae 里查看'), false), btn(tr('从现在开始录'), () => this.recordLive(), { primary: true }));
      // 要登录、要验证：在网页上登录（或验证）后从这里再下载一次，会带上新的登录状态；在 Captae 里重试是带不上的
      else if (kind === 'relogin') b.push(see(tr('在 Captae 里查看'), false), btn(tr('再下载一次'), () => this.redownload(), { primary: true }));
      else if (kind === 'failed') {
        if (j.fail && j.fail.code === 'unknown' && j.fail.raw) b.push(btn(tr('复制错误信息'), e => copyText(j.fail.raw, e.currentTarget), { ico: icon('copy', 14) }));
        b.push(btn(tr('好的'), () => this.close()), see());
      } else if (kind === 'lost') b.push(btn(tr('好的'), () => this.close()), btn(tr('打开 Captae'), () => { open({}); this.close(); }, { primary: true }));
      // 录直播：主按钮「停止并保存」（录到的整理好放进素材库）；「取消录制」会删掉录到的，先问一句
      else if (kind === 'rec') {
        const save = btn(tr('停止并保存'), () => this.saveRec(save), { primary: true, ico: icon('stop', 14) });
        b.push(btn(tr('收起'), () => this.collapse()), btn(tr('取消录制'), () => this.askCancelRec(true)), save);
      } else if (kind === 'rec-ask') {
        // 问的那句话说了「想留下录到的部分，点『停止并保存』」，这个按钮还在；连点两下时第二下落在它上面，不会误删
        const save = btn(tr('停止并保存'), () => this.saveRec(save));
        const yes = btn(tr('取消录制'), () => this.cancelRec(yes), { danger: true });
        b.push(btn(tr('继续录'), () => this.askCancelRec(false)), save, yes);
      } else if (kind === 'saving') b.push(btn(tr('收起'), () => this.collapse()), see());
      // Captae 关掉又打开了：任务编号变了，只打开下载页
      else if (kind === 'reopened') b.push(btn(tr('好的'), () => this.close()), btn(tr('在 Captae 里查看'), () => { open({ page: 'downloads' }); this.close(); }, { primary: true }));
      else if (kind === 'none') b.push(btn(tr('好的'), () => this.close()));
      const had = this.foot.contains(root.activeElement);
      this.foot.replaceChildren(...b);
      // 焦点原来在底部按钮上：落到最后一个（主按钮）；问要不要取消录制时落到「继续录」，回车不会误删
      if (had) (kind === 'rec-ask' ? b[0] : b[b.length - 1])?.focus({ preventScroll: true });
    }
    /** 在 Captae 里查看：下好了直接打开素材，没下好打开下载页（带上任务号，桌面端支持后直接选中这一条） */
    see() {
      const j = this.j;
      if (j && j.state === 'done' && j.assetId != null) open({ asset: j.assetId, srv: !!j.srv });
      else open({ page: 'downloads', job: this.job });
      if (j && ['done', 'failed'].includes(j.state)) this.close();
    }
    /** 再下载一次：先把 Captae 里这条失败的任务去掉（不留两条），再用新的登录状态重新下 */
    redownload() {
      const a = this.again, old = this.job;
      this.close();
      if (old != null) send({ t: 'stop', job: old }).catch(() => {});
      if (a) startDownload(a.target, a.ch, this.info, true);
    }
    /** 从现在开始录：录制是新加的一个任务；Captae 里那条「这是正在进行的直播」先去掉，不留两条（和桌面端、「再下载一次」一样） */
    recordLive() {
      const a = this.again, old = this.job;
      this.close();
      if (old != null) send({ t: 'stop', job: old }).catch(() => {});
      if (a) startDownload(a.target, { ...a.ch, live: true }, this.info, true);
    }
    /* 收起：卡片往右下角缩小淡出，小胶囊从同一个角放大出来（配方 l3 第一档，只动 transform 和 opacity） */
    collapse() {
      if (this.mini || this.closed) return;
      const kb = this.full.contains(root.activeElement) && root.activeElement.matches(':focus-visible');
      this.mini = true;
      this.cap = h('button', { class: 'cx cx-cap cx-glass', attrs: { type: 'button', 'aria-label': tr('展开下载卡片') }, on: { click: () => this.expand(), pointerdown: stopEv } });
      this.cap._busy = this.full._busy;
      this.cap._close = () => this.close();
      const j = this.j || { state: 'queue' };
      this.paintCap(j, j.size > 0 ? Math.min(0.99, j.got / j.size) : 0, !(j.size > 0), '');
      dockIn(this.cap, this.full);
      if (kb) this.cap.focus({ preventScroll: true });
    }
    expand() {
      if (!this.mini || this.closed) return;
      const done = this.j && this.j.state === 'done';
      if (done && this.j.assetId != null) { open({ asset: this.j.assetId, srv: !!this.j.srv }); return this.close(); }
      this.mini = false;
      this.buildFull();
      this.full._busy = this.cap._busy;
      this.full._close = () => this.close();
      this.markKey = this.extraKey = this.footKey = null;
      this.paint(this.j || { state: 'queue', pending: true });
      dockIn(this.full, this.cap);
      this.cap = null;
    }
    paintCap(j, pct, busy, line) {
      const c = this.cap;
      if (!c) return;
      let key = j.state;
      if (j.state === 'run' || j.state === 'queue' || j.state === 'pause') key = 'run';
      // 正在录：红点 +「已录 12:34」（每秒由 recTick 更新）
      if (this.isRec(j)) key = 'rec';
      if (c._key !== key) {
        c._key = key;
        if (key === 'rec') {
          c._txt = h('span', { class: 'num', text: tr('已录{time}', { time: recClock(Date.now() - j.rec.since) }) });
          c._name = h('span', { class: 't', text: this.row.nm.textContent });
          c.replaceChildren(recDot(), c._txt, c._name);
          c.setAttribute('aria-label', tr('展开录制卡片'));
        } else if (key === 'run') {
          c._ring = ring(pct, busy);
          c._txt = h('span', { class: 'num' });
          c._name = h('span', { class: 't', text: this.row.nm.textContent });
          c.replaceChildren(c._ring, c._txt, c._name);
        } else if (key === 'done') {
          c.replaceChildren(h('span', { class: 'ok' }, doneMark(true)), tr('下载好了'));
          c.setAttribute('aria-label', tr('下载好了，在 Captae 里打开'));
        } else {
          const k = j.state === 'failed' ? failOf(j.fail) : null;
          c.replaceChildren(h('span', { class: k ? 'bad' : '' }, icon(k ? k.ico : 'info', 16)), k ? k.t : this.top.t.textContent);
        }
      }
      if (key === 'run') {
        setRing(c._ring, pct, busy);
        c._txt.textContent = j.state === 'pause' && !j.choose && !j.askDir ? tr('已暂停') : j.choose ? tr('要选一下') : busy ? (line || tr('准备中')).replace(/…$/, '') : Math.round(pct * 100) + '%';
      } else if (key === 'rec') {
        c._txt.textContent = tr('已录{time}', { time: recClock(Date.now() - j.rec.since) });
      }
    }
  }

  /* ---------------- 发给 AI ---------------- */
  const AI_STEPS = [
    { t: N_('下载视频'), d: N_('用清晰度够 AI 看清的版本'), upto: 45 },
    { t: N_('把说的话转成文字'), d: N_('带时间点'), upto: 75 },
    { t: N_('挑出关键画面'), d: N_('从头到尾每一段挑一张'), upto: 97 },
    { t: N_('整理好，放进剪贴板'), d: '', upto: 100 },
  ];
  let aiRun = null;
  async function shareAI({ itemId, url, item, name, img, dur, check }) {
    endIntro();
    // 一次只准备一个：上一个还在跑就把它那张卡片抖到前面
    if (aiRun && !aiRun.over) {
      focusIfKey(aiRun.el.querySelector('.cx-b'));
      return;
    }
    name = name || pageTitle();
    const el = card();
    const run = { el, task: null, over: false, timer: 0 };
    aiRun = run;
    const cancel = () => {
      if (run.over) return;
      run.over = true;
      clearInterval(run.timer);
      if (run.task) send({ t: 'task-cancel', id: run.task }).catch(() => {});
      dockOut(el);
      noteCard(tr('已取消'), tr('没有复制任何内容。'), { tone: '', ico: 'info', ms: 2400 });
    };
    const steps = AI_STEPS.map(s => {
      const ico = h('span', { class: 'ico' });
      const pct = h('span', { class: 'pct num' });
      const li = h('li', { class: 'cx-step' }, ico, h('span', { class: 'lb' }, tr(s.t), s.d ? h('span', { class: 'd', text: tr(s.d) }) : null), pct);
      return { li, ico, pct, s: '' };
    });
    el.append(
      topBar(tr('正在准备发给 AI'), { mark: icon('ai', 18), onX: cancel, xLabel: tr('取消') }).el,
      mediaRow(name, [dur, tr('来自{host}', { host: host(location.href) })].filter(Boolean).join(' · '), img).el,
      h('ol', { class: 'cx-steps' }, ...steps.map(s => s.li)),
      h('div', { class: 'cx-foot' }, btn(tr('取消'), cancel)));
    el._busy = true;
    el._close = cancel;
    const paint = p => steps.forEach((st, i) => {
      const lo = i ? AI_STEPS[i - 1].upto : 0, hi = AI_STEPS[i].upto;
      const s = p >= hi ? 'done' : p >= lo ? 'now' : 'todo';
      if (st.s !== s) {
        // 刚完成的那一步画圈打勾；一开始就已经完成的直接显示（配方 e3）
        st.ico.replaceChildren(s === 'done' ? doneMark(st.s === 'now', 18) : s === 'now' ? stepNow() : stepTodo());
        st.li.dataset.s = s;
        st.s = s;
      }
      // 这一步还没有进度可报（下载视频那一步后端不报百分比）就不写 0%，只留呼吸的点
      const pc = s === 'now' && hi > lo ? Math.round((p - lo) / (hi - lo) * 100) : 0;
      st.pct.textContent = pc > 0 ? pc + '%' : '';
    });
    paint(0);
    dockIn(el);
    // 交出去之前比过（见 aiPick）：网页上的视频和这条帖子对不上、多视频的帖子认不出是哪一个，都不发
    if (check) {
      const c = await check;
      if (run.over) return;
      if (!c.ok) {
        run.over = true;
        dockOut(el);
        if (c.why === 'multi') return noteCard(tr('没认出是哪一个视频'), tr('这条帖子里有{n}个视频，Captae 分不出网页上的是哪一个，没有发给 AI。在 Captae 里选好要下的，下好以后从素材库发给 AI。', { n: c.n }), { tone: 'warn', ico: 'alert', ms: 6500 });
        return noteCard(tr('没对上这条帖子'), tr('Captae 读到的视频和网页上的这个不是同一个，没有发给 AI。打开这条帖子再试。'), { tone: 'warn', ico: 'alert', ms: 5200 });
      }
      // 多视频的帖子：只发对上的那一条（有自己地址的条目用它的地址，没有的按帖子地址 + 第几个）
      if (c.url) { url = c.url; itemId = undefined; }
      if (c.item) item = c.item;
    }
    if (run.over) return;
    try {
      run.task = (await send({ t: 'share', itemId, url, item })).task;
    } catch (e) {
      run.over = true;
      dockOut(el);
      return problem(e, () => shareAI({ itemId, url, item, name, img, dur }));
    }
    if (run.over) { send({ t: 'task-cancel', id: run.task }).catch(() => {}); return; }
    run.timer = setInterval(async () => {
      if (run.over || !el.isConnected) return clearInterval(run.timer);
      let s;
      try { s = await send({ t: 'task', id: run.task }); } catch { return; }
      if (run.over) return;
      if (s.st === 'run') return paint(s.pct || 0);
      clearInterval(run.timer);
      run.over = true;
      el._busy = false;
      if (s.st === 'cancel') return dockOut(el);
      if (s.st === 'err') {
        el.replaceChildren(
          topBar(tr('没准备好'), { mark: icon('alert', 18), tone: 'err', onX: () => dockOut(el) }).el,
          note('err', 'alert', s.err || tr('出了点问题')),
          h('div', { class: 'cx-foot' }, btn(tr('好的'), () => dockOut(el))));
        return;
      }
      paint(100);
      aiDone(el, s.result || {}, run.task, { name, img });
    }, 700);
  }
  const stepNow = () => {
    const t = document.createElement('template');
    t.innerHTML = '<svg viewBox="0 0 18 18" width="18" height="18" fill="none" aria-hidden="true"><circle cx="9" cy="9" r="7.25" stroke="currentColor" stroke-opacity=".35" stroke-width="1.5"/><circle class="pulse" cx="9" cy="9" r="3.4" fill="currentColor"/></svg>';
    return t.content.firstElementChild;
  };
  const stepTodo = () => {
    const t = document.createElement('template');
    t.innerHTML = '<svg viewBox="0 0 18 18" width="18" height="18" fill="none" aria-hidden="true"><circle cx="9" cy="9" r="7.25" stroke="currentColor" stroke-width="1.5"/></svg>';
    return t.content.firstElementChild;
  };

  function aiDone(el, b, task, info) {
    const md = b.markdown || '';
    const title = b.title || (md.match(/- 标题：(.*)/) || [])[1] || info.name;
    const lines = [...md.matchAll(/^\[(\d+:\d{2}(?::\d{2})?)\]\s+(.+)$/gm)].map(m => [m[1], m[2]]);
    const more = Math.max(0, lines.length - 3);
    const frames = (b.frames || []).length, thumbs = b.thumbs || [];
    const again = btn(tr('再复制一次'), async () => {
      try {
        await send({ t: 'recopy', id: task });
        again.replaceChildren(icon('tick', 14), tr('已复制'));
      } catch {
        try { await navigator.clipboard.writeText(md); again.replaceChildren(icon('tick', 14), tr('已复制文字')); } catch { again.textContent = tr('复制不了，去 Captae 里复制'); return; }
      }
      setTimeout(() => { if (again.isConnected) again.replaceChildren(icon('copy', 14), tr('再复制一次')); }, 1600);
    }, { ico: icon('copy', 14) });
    const x = topBar(b.copied ? tr('已复制，去 AI 对话里粘贴') : tr('准备好了'), { mark: doneMark(true, 18), tone: 'ok', onX: () => dockOut(el) });
    const okLine = b.copied ? h('span', null, ...withEl(tr('在 AI 的输入框里按 {key} 就行。'), 'key', h('kbd', { text: KEY }))) : tr('没能放进剪贴板，点「再复制一次」试试。');
    el.replaceChildren(
      x.el,
      note(b.copied ? 'ok' : 'warn', b.copied ? 'done' : 'alert', okLine),
      h('div', { class: 'cx-paste', attrs: { 'aria-label': tr('将要粘贴的内容') } },
        h('div', { class: 'ph' }, icon('copy', 13), tr('会粘贴这些内容')),
        h('div', { class: 'pt', text: title }),
        h('div', { class: 'pm', text: [b.site ? tAny(b.site) : host(location.href), b.dur].filter(Boolean).join(' · ') }),
        lines.length ? h('div', { class: 'tr' }, ...lines.slice(0, 3).flatMap(l => [h('s', { text: l[0] }), h('span', { text: l[1] })]), more ? [h('s', { text: '…' }), h('span', { text: tr('还有{n}段', { n: more }), style: 'color:var(--ink-3)' })] : null) : null,
        thumbs.length ? h('div', { class: 'frames' }, ...thumbs.slice(0, 6).map(t => h('img', { attrs: { src: t, alt: '' } }))) : null,
        h('div', { class: 'inc' },
          h('span', null, icon('doc', 13), b.transcript_source ? tr('完整文字稿') : tr('视频信息')),
          frames ? h('span', null, icon('image', 13), tr('关键画面{n}张', { n: frames })) : null)),
      h('div', { class: 'cx-foot' }, again, btn(tr('在 Captae 里查看'), () => { dockOut(el); open(b.asset_id != null ? { asset: b.asset_id } : { page: 'library' }); }, { primary: true })));
    focusIfKey(x.x);
  }

  /* ---------------- 视频旁边的按钮组 ---------------- */
  const overlays = new Map(); // video → {box, dl, label, v, got, key}
  function mainVideo() {
    let best = null, area = 0;
    for (const v of document.querySelectorAll('video')) {
      const r = v.getBoundingClientRect(), a = r.width * r.height;
      if (a > area) { best = v; area = a; }
    }
    return best;
  }
  function eligible(v) {
    // 站点模块说这个视频上不放（B 站卡片的悬停预览：按钮组会盖住封面右上角 B 站自己的「稍后观看」，issue #25）
    if (site && site.noOverlay) { try { if (site.noOverlay(v)) return false; } catch { /* 站点模块出错时照旧 */ } }
    const r = v.getBoundingClientRect();
    return r.width >= 240 && r.height >= 135 && getComputedStyle(v).visibility !== 'hidden';
  }
  function makeOverlay(v) {
    const label = sameWidth([tr('下载'), tr('下载过了')]);
    const dl = h('button', { class: 'cx-pill', attrs: { type: 'button', 'aria-haspopup': 'menu', 'aria-expanded': 'false' } }, logo(20), label, h('span', { class: 'chev' }, icon('chevron', 13)));
    const ai = h('button', { class: 'cx-pill plain', attrs: { type: 'button' } }, icon('ai', 15), tr('发给 AI'));
    const box = h('div', { class: 'cx cx-inj' }, dl, ai);
    box.addEventListener('pointerdown', stopEv);
    put(box);
    const o = { box, dl, label, v, got: null, key: '' };
    dl.addEventListener('click', e => {
      e.stopPropagation();
      if (menu && menu.v === v && menu.open) closeMenu(true);
      else openMenu(o, e.detail === 0);
    });
    ai.addEventListener('click', e => {
      e.stopPropagation();
      aiFor(v);
    });
    box.addEventListener('focusin', () => showBox(o, true));
    box.addEventListener('focusout', () => setTimeout(() => { if (!box.contains(root.activeElement)) hover(); }, 0));
    overlays.set(v, o);
    return o;
  }
  function showBox(o, on) {
    // 已经显示着、但位置上算出来要藏的（轮播翻走过）：翻回来不一定滚动过，这里重新量一次
    if (on && (o.box.hidden || !o.box.hasAttribute('data-show'))) place();
    if (on && !o.box.hasAttribute('data-show')) {
      o.box.toggleAttribute('data-show', true);
      checkGot(o);
      if (!S.intro) showIntro(o);
    } else if (!on && o.box.hasAttribute('data-show')) {
      o.box.removeAttribute('data-show');
    }
  }

  /* 这个 <video> 实际要下的是什么：
   * - 整页交给下载引擎的网站（YouTube、B 站……）：页面本身
   * - 有 http 地址的直链：它自己（<source> 里有别的清晰度就一起列出来）
   * - blob: 播放器：这个标签页里嗅探到的 M3U8，都没有才退回页面地址 */
  /** 这个视频属于哪条帖子：有站点模块的网站返回 {url, key, n, of, match…}，认不出是 null；没有模块的网站是 undefined（照旧按标签页） */
  function ownerOf(v) {
    if (!site) return undefined;
    let o = null;
    try { o = site.owner(v, location) || null; } catch { o = null; }
    if (DEBUG) {
      v.dataset.captaePost = o ? o.url : '';
      v.dataset.captaeKey = o ? o.key || '' : '';
      v.dataset.captaeN = o ? `${o.n}/${o.of}` : '';
    }
    return o;
  }
  const noHash = u => String(u || '').split('#')[0];

  async function mediaOf(v) {
    if (!v) return { kind: 'unknown', url: '', name: '', img: '', dur: '' };
    let item = null, scrambled = '';
    try { ({ item = null, scrambled = '' } = (await send({ t: 'tab-media' })) || {}); } catch { /* 后台不在 */ }
    const own = ownerOf(v);
    if (own === null) return { kind: 'unknown', url: '', name: '', img: v.poster || '', dur: isFinite(v.duration) && v.duration ? clock(v.duration) : '' };
    if (own) {
      const dur = isFinite(v.duration) && v.duration ? clock(v.duration) : '';
      // 就是这个标签页的帖子（帖子页的主帖、看视频页）：用后台记着的那一条（面板那一行跟着显示进度，读过的清晰度也不用再读）
      if (item && item.src === 'page' && noHash(item.url) === noHash(own.url)) return { kind: 'page', item, own, url: own.url, name: item.named ? item.name : pageTitle(), img: v.poster || item.img || pageImg(), dur: item.dur || dur };
      const main = noHash(own.url) === noHash(location.href);
      return { kind: 'page', own, url: own.url, name: main ? pageTitle() : '', img: v.poster || (main ? pageImg() : ''), dur };
    }
    const isMain = v === mainVideo();
    const img = v.poster || (isMain ? pageImg() : '') || (item && item.img) || '';
    const name = isMain ? pageTitle() : document.title;
    const dur = isFinite(v.duration) && v.duration ? clock(v.duration) : '';
    // preload="none" 的视频可能还没选好地址：用第一个 <source>
    const src = v.currentSrc || v.src || v.querySelector('source[src]')?.src || '';
    // 浏览器自己能播 M3U8 时，<video> 的地址就是列表本身：按 M3U8 处理（列出各档清晰度），不当成一个文件
    const hls = /\.m3u8(\?|#|$)/i.test(src);
    if (item && item.src === 'page') return { kind: 'page', item, url: location.href, name: item.named ? item.name : name, img: item.img || img, dur: item.dur || dur };
    if (hls) {
      const it = item && item.hls ? item : null;
      return { kind: 'hls', item: it, url: it ? it.url : src, alts: [], name, img, dur: (it && it.dur) || dur, size: 0, height: shortEdge(v) };
    }
    if (/^https?:/.test(src)) {
      const alts = [...v.querySelectorAll('source[src]')]
        .map(s => ({ uri: s.src, label: s.getAttribute('label') || s.getAttribute('title') || s.getAttribute('data-quality') || s.getAttribute('res') || s.getAttribute('size') || '' }))
        .filter(a => /^https?:/.test(a.uri) && a.label);
      const seen = new Set();
      const ext = (src.split('?')[0].match(/\.([a-z0-9]{2,4})$/i) || [])[1] || 'mp4';
      return { kind: 'file', url: src, ext, alts: alts.filter(a => !seen.has(a.uri) && seen.add(a.uri)), name, img, dur, size: item && item.url === src ? item.size : 0, height: shortEdge(v) };
    }
    if (item) return { kind: item.hls ? 'hls' : 'file', item, url: item.url, ext: item.ext || 'mp4', alts: [], name, img, dur: item.dur || dur, size: item.size, height: shortEdge(v) };
    // 嗅探到的只有下下来是花的 HLS（央视网的高清，后台没列）：按网页交给 Captae（央视网读网页链接拿到的是不加密的那一路），菜单上说明一句
    return { kind: 'page', url: location.href, name, img, dur, scrambled };
  }

  /** 清晰度数字按短边算：竖屏视频（1080×1920）叫 1080p，不叫 1920p（和桌面端读到的清晰度一样） */
  function shortEdge(v) {
    const w = v.videoWidth || 0, h = v.videoHeight || 0;
    return w && h ? Math.min(w, h) : h;
  }

  /** 按钮上的字：几种写法叠在一起、只显示一种，宽度一直是最宽的那一种。
   *  「下载过了」比「下载」宽，按钮跟着变宽的话，网页量一下按钮就知道它给的链接在不在素材库里（2026-12-08 安全扫描 F6） */
  function sameWidth(texts) {
    const el = h('span', { class: 't cx-same' }, ...texts.map(x => h('span', { text: x })));
    el.say = t => {
      const i = texts.indexOf(t);
      [...el.children].forEach((c, k) => {
        c.toggleAttribute('data-on', i < 0 ? k === 0 : k === i);
        // 百分比这类会变的写在第一格里（比「下载过了」窄）
        if (k === 0) c.textContent = i < 0 ? t : texts[0];
      });
    };
    el.say(texts[0]);
    return el;
  }
  /** 下载过没有：按钮上写「下载过了」，菜单最上面给「打开」 */
  async function checkGot(o) {
    if (!o.v) return;
    const ow = ownerOf(o.v);
    const key = (ow ? ow.url + '#' + ow.n : ow === null ? '?' : location.href) + '|' + (o.v.currentSrc || o.v.src || '');
    if (o.key === key) return;
    o.key = key;
    o.got = null;
    gotPaint(o);
    let m;
    try { m = await mediaOf(o.v); } catch { return; }
    if (m.kind === 'unknown') return;
    const q = m.item ? { t: 'check', itemId: m.item.id } : m.alts && m.alts.length ? { t: 'check', urls: [m.url, ...m.alts.map(a => a.uri)] } : { t: 'check', url: m.url };
    const d = await send(q).catch(() => null);
    if (o.key !== key || !d || !d.found) return;
    o.got = d;
    gotPaint(o);
  }

  /** 把网页上的这个视频发给 AI：先认出是哪条帖子、交出去之前比一次（对不上不发，见 verify）。
   *  多视频的帖子读回来是列表：认出是其中哪一个就只发它（playlist_item），认不出不发。原来比过以后还是交整条帖子，
   *  Captae 里的下载任务停在「选条目」，发给 AI 一定失败，还留下一条任务。probe：菜单里已经读过的，不再读 */
  async function aiFor(v, probe) {
    const m = await mediaOf(v);
    if (m.kind === 'unknown') return noteCard(tr('没认出这个视频属于哪条帖子'), tr('打开这条帖子，在帖子页上再发给 AI。'), { tone: 'warn', ico: 'alert', ms: 4200 });
    // 认出了帖子就先读一次（读过的不再读）：网页上读不出编号时也要知道是不是多视频的帖子。不读就交出去的话，
    // Captae 的素材库里已经有这条帖子的某一个视频时会直接拿它去发，可能是另一个
    const have = probe || (m.item && m.item.probe) || null;
    const check = have ? Promise.resolve(aiPick(m, have))
      : m.own ? send(m.item ? { t: 'probe', itemId: m.item.id } : { t: 'probe', url: m.url }).then(p => aiPick(m, p), () => ({ ok: true }))
      : null;
    shareAI({ ...(m.item ? { itemId: m.item.id } : { url: m.url }), name: m.name, img: m.img, dur: m.dur, check });
  }
  /** 读回来的信息 → 发不发、发哪一个：{ok, item?, url?, why?: 'mismatch' | 'multi', n?}。
   *  没有站点模块、读不出编号的多视频帖子这里拦不住，Captae 那边读回列表时会取消、说明（share.rs） */
  function aiPick(m, p) {
    const c = verify(m, p);
    if (c.state === 'mismatch') return { ok: false, why: 'mismatch' };
    if (p && p.choose) {
      const e = c.entry;
      if (!e) return { ok: false, why: 'multi', n: (p.entries || []).length };
      return e.item ? { ok: true, item: e.item } : e.url ? { ok: true, url: e.url } : { ok: false, why: 'multi', n: (p.entries || []).length };
    }
    return { ok: true };
  }

  /** 交出去之前比一次：下载引擎读这条帖子的地址拿回来的视频，是不是网页上的这一个（站点模块的 match 比编号或封面）。
   *  返回 {state: 'ok' | 'mismatch' | 'unknown', entry}；多视频的帖子 entry 是对上的那一条（只下它）。
   *  读回来没有编号（老版本的 Captae、网站不给）、网页上读不出编号时是 unknown，照旧交出去 */
  function verify(m, p) {
    const o = m && m.own;
    if (!o || !o.key || !p) return { state: 'unknown' };
    if (p.choose) {
      const es = p.entries || [];
      const r = es.map(e => o.match(e.id, e.thumb, e.dur));
      const hits = es.filter((_, i) => r[i] === true);
      if (hits.length) return { state: 'ok', entry: hits.length === 1 ? hits[0] : hits.find(e => e.n === o.n) || hits[0] };
      // 条目都对不上、列表本身的编号对上了（Instagram 多张的帖子：列表的编号是帖子的短编号）：就是这条帖子，交给 Captae 选
      if (p.id != null && o.match(p.id, '') === true) return { state: 'ok' };
      return { state: r.every(x => x === null) ? 'unknown' : 'mismatch' };
    }
    // 时长也交给站点模块：按网址认出来的（Instagram、Facebook 的 Reels）编号对上了还要时长对上
    const r = o.match(p.id, p.thumbnail, p.duration);
    return { state: r === true ? 'ok' : r === false ? 'mismatch' : 'unknown' };
  }

  /* ---------------- 清晰度菜单（配方 f1 / l2） ---------------- */
  let menu = null; // {el, o, v, open, m, opts}
  const REC_MAX = 1080;

  /** 菜单里的选项：[{ch, label, fmt, rec, size, sub, cover}] */
  /** 视频旁边的那一串叫什么。和桌面端 pages/downloads/model.ts 的 groupOf 一样分 */
  function groupLabel(url) {
    if (/^https?:\/\/([^/]+\.)?bilibili\.com\/video\//.test(url)) return tr('选别的分 P');
    return /^https?:\/\/([^/]+\.)?(bilibili|douyin)\.com\//.test(url) ? tr('下载整个合集') : tr('下载整个列表');
  }

  function menuOptions(m, p) {
    const out = [];
    if (m.kind === 'hls') {
      const vs = (m.item && m.item.variants) || [];
      if (!vs.length) out.push({ ch: { q: 'best' }, label: tr('原画质'), fmt: 'MP4', size: mb(m.size), rec: true });
      const rec = vs.findIndex(v => !v.h || v.h <= REC_MAX);
      vs.forEach((v, k) => out.push({ ch: { vi: k }, label: v.p, fmt: 'MP4', size: mb(v.bytes), rec: k === rec, sub: v.audio ? tr('声音单独一路，Captae 会合在一起') : '' }));
      out.push({ ch: { q: 'audio' }, label: tr('只要声音'), fmt: 'MP3', size: mb(p && p.audio) });
      return out;
    }
    if (m.kind === 'file') {
      const fmt = (m.ext || 'mp4').toUpperCase();
      if (m.alts.length > 1) m.alts.forEach((a, k) => out.push({ ch: { uri: a.uri, label: a.label }, label: a.label, fmt, size: mb(a.size), rec: k === 0 }));
      else out.push({ ch: { q: 'best' }, label: m.height ? `${m.height}p` : tr('原画质'), fmt, size: mb(m.size), rec: true });
      out.push({ ch: { q: 'audio' }, label: tr('只要声音'), fmt: 'MP3', size: '' });
      return out;
    }
    // 整页：按下载引擎读到的分辨率列，最多 4 档（最高的 + 1080/720/480 里有的）
    const qs = [];
    for (const q of (p && p.qualities) || []) if (q.height && !qs.some(x => x.height === q.height)) qs.push(q);
    const list = qs.length ? [qs[0]] : [];
    for (const hh of [1080, 720, 480]) {
      const q = qs.find(x => x.height <= hh);
      if (q && !list.includes(q) && list.length < 4) list.push(q);
    }
    const rec = list.findIndex(q => q.height <= REC_MAX);
    if (!list.length) out.push({ ch: { q: 'best' }, label: tr('最清晰'), fmt: 'MP4', size: '', rec: true });
    list.forEach((q, k) => out.push({ ch: k ? { q: `${q.height}p` } : { q: 'best' }, label: q.label || `${q.height}p`, fmt: 'MP4', size: mb(q.bytes), rec: k === (rec < 0 ? 0 : rec) }));
    out.push({ ch: { q: 'audio' }, label: tr('只要声音'), fmt: 'MP3', size: mb(p && p.audio) });
    // 上面几档之外还有别的（别的编码、更低的清晰度）：收在这一行里，点开列出每一路的编码、码率、大小
    const n = ((p && p.streams) || []).length;
    if (n > 1) out.push({ more: 'streams', label: tr('全部清晰度和格式（{n} 种）', { n }) });
    return out;
  }
  /** Captae 读到的每一路画面（核心库 probe.rs 的 Stream）。选了哪一路，编号跟着交过去 */
  const kbps = k => !k ? '' : k >= 1000 ? `${decimal(k / 1000, 1)} Mbps` : `${k} kbps`;
  const streamOptions = p => ((p && p.streams) || []).map(s => ({
    ch: { q: `${s.height}p`, stream: s.id, fmt: s.fmt }, label: s.label, fmt: [s.fmt, s.codec].filter(Boolean).join(' · '),
    sub: [kbps(s.kbps), s.hdr ? 'HDR' : '', s.premium ? 'Premium' : ''].filter(Boolean).join(' · '), size: mb(s.bytes),
  }));

  async function openMenu(o, byKey) {
    endIntro();
    closeMenu(false, true);
    // Instagram 多张的帖子里图片、视频混着放，翻一张网页不一定有增删节点：打开菜单前重新看一次现在是哪一种
    if (o.native && siteMod === 'instagram') { scanNative(); if (!o.host.isConnected) return; }
    const el = h('div', { class: 'cx cx-menu cx-glass', attrs: { role: 'menu', 'aria-label': tr('选择清晰度'), tabindex: '-1' }, data: { state: 'open', instant: byKey } });
    el.addEventListener('pointerdown', stopEv);
    const mm = { el, o, v: o.v, open: true, m: null, opts: [], probe: null, cover: null };
    menu = mm;
    o.dl.setAttribute('aria-expanded', 'true');
    el.append(h('div', { class: 'h' }, h('span', { class: 't', text: tr('这个视频') })), h('div', { class: 'cx-wait' }, spinner(), tr('正在读取清晰度…')));
    put(el);
    wireMenu(mm);
    place();
    if (o.image) {
      const box = o.noteBox;
      const own = site && site.note ? site.note(box, location) : null;
      let im = own && site.images ? site.images(box) : null;
      // Instagram 要问一次接口才知道整条帖子的图：等的时候菜单里先说在读
      if (im && typeof im.then === 'function') {
        el.replaceChildren(h('div', { class: 'h' }, h('span', { class: 't', text: tr('这条帖子') })), h('div', { class: 'cx-wait' }, spinner(), tr('正在读取帖子…')));
        place();
        im = await im.catch(() => null);
        if (menu !== mm) return;
        // 等的时候翻到了视频那张（按钮改成管视频），或者换了一条帖子：读回来的不是现在看的，收起
        if (o.noteBox !== box || site.note(box, location)?.key !== own.key) return closeMenu(false);
      }
      const meta = (site.imageMeta && site.imageMeta(box)) || {};
      mm.m = { kind: 'images', own, url: own ? own.url : '', list: im ? im.list : [], active: im ? im.active : undefined, partial: !!(im && im.partial), name: (im && im.title) || meta.title || (own ? own.key : document.title), author: (im && im.author) || meta.author || '' };
      if (DEBUG) o.host.dataset.captaeImages = `${own ? own.key : ''}|${mm.m.list.length}|${mm.m.active}`;
      renderImages(mm, true);
      return;
    }
    // 按钮和视频一时对不准（TikTok 那一列跟着正中那一格换，往下滑到一半）：先重新扫一次，还对不准就当认不出
    if (o.native && o.unsure) scanNative();
    const m = o.native && o.unsure ? { kind: 'unknown', unsure: true, url: '', name: '', img: '', dur: '' } : await mediaOf(o.v);
    if (menu !== mm) return;
    mm.m = m;
    mm.probe = m.item && m.item.probe || null;
    renderMenu(mm, true);
    // 大小、封面尺寸慢慢补上：整页的问下载引擎（几秒），直链问一下文件大小，封面读一下尺寸
    if (m.kind === 'page' && !mm.probe) {
      send(m.item ? { t: 'probe', itemId: m.item.id } : { t: 'probe', url: m.url }).then(p => {
        if (p.title) m.name = p.title;
        if (p.thumbnail && !m.img) m.img = p.thumbnail;
        if (p.duration && !m.dur) m.dur = clock(p.duration);
        mm.probe = p;
        if (menu === mm) renderMenu(mm);
      }, e => {
        mm.probeErr = e;
        if (menu === mm) renderMenu(mm);
      });
    } else if (m.kind === 'file') {
      const need = [...(m.alts.length > 1 ? m.alts : []), ...(!m.size ? [{ uri: m.url, self: true }] : [])];
      Promise.all(need.map(a => send({ t: 'head', url: a.uri }).then(n => { if (a.self) m.size = n; else a.size = n; }).catch(() => {}))).then(() => { if (need.length && menu === mm) renderMenu(mm); });
    }
    coverOf(m).then(c => { mm.cover = c; if (c && menu === mm) renderMenu(mm); });
  }

  /** 封面图：地址 + 像素尺寸（读不到图就不列） */
  async function coverOf(m) {
    const src = m.img || (m.item && m.item.img) || '';
    if (!/^https?:/.test(src)) return null;
    return new Promise(res => {
      const im = new Image();
      im.referrerPolicy = 'no-referrer';
      // 太小的不算封面（B 站老视频读到的是 1×1 的透明图）
      im.onload = () => res(im.naturalWidth >= 64 && im.naturalHeight >= 64 ? { url: src, w: im.naturalWidth, h: im.naturalHeight } : null);
      im.onerror = () => res(null);
      im.src = src;
      setTimeout(() => res(null), 6000);
    });
  }

  function renderMenu(mm, first) {
    const { el, m } = mm;
    const had = el.contains(root.activeElement) ? root.activeElement.dataset.k : null;
    const kids = [];
    if (mm.all === 'subs' && mm.probe && (mm.probe.subs || []).length) return renderAll(mm, had, tr('全部字幕（{n} 种）', { n: mm.probe.subs.length }), subOptions(mm.probe, true));
    if (mm.all === 'streams' && mm.probe && (mm.probe.streams || []).length) return renderAll(mm, had, tr('全部清晰度和格式（{n} 种）', { n: mm.probe.streams.length }), streamOptions(mm.probe));
    const what = m.own && m.own.quoted ? tr('引用的帖子 · @{user}', { user: m.own.user }) : tr('这个视频');
    const head = [mm.probe && mm.probe.choose ? '' : what, m.dur].filter(Boolean).join(' · ');
    const chk = m.kind === 'page' && mm.probe ? verify(m, mm.probe) : null;
    if (DEBUG && mm.v) mm.v.dataset.captaeCheck = chk ? chk.state + (chk.entry ? ':' + chk.entry.n : '') : m.kind === 'unknown' ? (m.unsure ? 'unsure' : 'unknown-post') : '';
    if (mm.o.got) {
      const d = mm.o.got;
      kids.push(h('button', { class: 'cx-item got', attrs: { type: 'button', role: 'menuitem' }, data: { k: 'got' } },
        h('span', { class: 'l' }, icon('done', 16), h('span', null, tr('下载过了'), h('span', { class: 'sub', text: tr('在 {where} 里', { where: d.where || 'Captae' }) }))), h('span', { class: 'size', text: tr('打开') })));
      kids.push(h('div', { class: 'cx-sep', attrs: { role: 'separator' } }));
    }
    let opts = [];
    // Threads 的帖子图片和视频混着放，下载引擎两样都列
    const chooseSub = m.own && m.own.mixed ? tr('交给 Captae，列出全部视频和图片，选好再下') : tr('交给 Captae，列出全部视频，选好再下');
    const warn = text => h('div', { class: 'cx-note', data: { tone: 'warn' }, style: 'margin:2px 4px 6px' }, icon('alert', 16), h('div', { class: 'grow', text }));
    if (m.kind === 'unknown') {
      // 有站点模块的网站上认不出这个视频是哪条帖子的：不拿标签页的网址去下（多半是首页、搜索页，会下错）
      kids.unshift(h('div', { class: 'h' }, h('span', { class: 't', text: head })));
      kids.push(warn(m.unsure ? tr('视频还在切换，等它开始播放再点下载。') : tr('没认出这个视频属于哪条帖子。打开这条帖子，在帖子页上再下。')));
    } else if (chk && chk.state === 'mismatch') {
      kids.unshift(h('div', { class: 'h' }, h('span', { class: 't', text: head })));
      kids.push(warn(tr('没对上这条帖子：Captae 读到的视频和网页上的这个不是同一个。为了不下错，这里先不下载。')));
      opts = [{ open: m.url, label: tr('在新标签页打开这条帖子'), sub: tr('到帖子页上再下'), size: '' }];
    } else if (mm.probe && mm.probe.choose && chk && chk.entry && !mm.o.multi) {
      // 多视频的帖子：鼠标停着的就是其中一个，只下它；要别的交给 Captae 选
      const e = chk.entry, n = (mm.probe.entries || []).length;
      kids.unshift(h('div', { class: 'h' }, h('span', { class: 't', text: [m.own.mixed ? tr('这条帖子里的第{k}个（共{n}个）', { k: e.n, n }) : tr('这条帖子里的第{k}个视频（共{n}个）', { k: e.n, n }), e.dur ? clock(e.dur) : ''].filter(Boolean).join(' · ') })));
      const ch = q => e.item ? { q, item: e.item } : { q, uri: e.url };
      opts = [
        { ch: ch('best'), label: tr('最清晰'), fmt: 'MP4', size: '', rec: true },
        { ch: ch('audio'), label: tr('只要声音'), fmt: 'MP3', size: '' },
        { ch: { q: 'best' }, label: tr('在 Captae 里选要下的'), sub: chooseSub, size: '', choose: true, sep: true },
      ];
    } else if (mm.probe && mm.probe.choose) {
      const n = (mm.probe.entries || []).length;
      kids.unshift(h('div', { class: 'h' }, h('span', { class: 't', text: m.own && m.own.mixed ? tr('这条帖子里有{n}个视频和图片', { n }) : n > 1 ? tr('这里有{n}个视频', { n }) : tr('这是一个播放列表') })));
      opts = [{ ch: { q: 'best' }, label: tr('在 Captae 里选要下的'), sub: chooseSub, size: '', choose: true }];
    } else {
      kids.unshift(h('div', { class: 'h' }, h('span', { class: 't', text: head })));
      // 网页上放的是加密的高清，嗅探到的那几路没列（lib/sniff.js 的 scrambledHls，GitHub issue #20）：下面是 Captae 按网页读到的
      if (m.scrambled === 'cctv') kids.push(h('div', { class: 'cx-note', style: 'margin:2px 4px 6px' }, icon('info', 16), h('div', { class: 'grow', text: tr('央视网的高清画面是加密的，下下来会花屏。这里按网页交给 Captae，下画质低一些、能正常播放的版本。') })));
      if (m.kind === 'page' && !mm.probe && !mm.probeErr) {
        kids.push(h('div', { class: 'cx-wait' }, spinner(), tr('正在读取清晰度…')));
      } else if (mm.probeErr) {
        const f = mm.probeErr.fail;
        const k = f ? failOf(f) : null;
        if (/HOST_MISSING|HOST_BROKEN|APP_NOT_RUNNING|HOST_GONE|TIMEOUT/.test(mm.probeErr.code || mm.probeErr.message)) {
          kids.push(h('div', { class: 'cx-note', style: 'margin:2px 4px 6px' }, icon('info', 16), h('div', { class: 'grow', text: tr('读不到清晰度：Captae 没有连上。点下面会先打开 Captae。') })));
        } else {
          const hint = f ? hintOf(f, mm.probeErr.login) : '';
          kids.push(h('div', { class: 'cx-note', data: { tone: k ? k.tone : 'warn' }, style: 'margin:2px 4px 6px' }, icon(k ? k.ico : 'alert', 16), h('div', { class: 'grow' }, (f && f.message) || mm.probeErr.message, hint ? h('small', { text: hint }) : null)));
        }
        opts = f && ['drm', 'unavailable', 'no_media'].includes(f.code) ? [] : [{ ch: { q: 'best' }, label: tr('仍然交给 Captae'), sub: tr('按最清晰的下载'), size: '' }];
      } else {
        opts = menuOptions(m, mm.probe);
        opts.push(...subOptions(mm.probe, false));
        // 这个视频旁边还有一串（合集、播放列表、分 P）：整个交给 Captae，读出来以后在那边选
        const pl = m.kind === 'page' && mm.probe && mm.probe.playlist;
        if (pl && pl.url) opts.push({ ch: { q: 'best', list: true }, group: pl.url, name: pl.title, label: groupLabel(pl.url), sub: pl.title || tr('交给 Captae，列出全部视频，选好再下'), size: pl.count ? tr('共{n}个', { n: pl.count }) : '', choose: true, sep: true });
      }
    }
    if (mm.cover && !(mm.probe && mm.probe.choose) && m.kind !== 'unknown' && !(chk && chk.state === 'mismatch')) opts.push({ cover: mm.cover.url, label: tr('封面图'), size: mm.cover.w ? `${mm.cover.w}×${mm.cover.h}` : '', sep: true });
    // 「发给 AI」：一条帖子几个视频时，操作栏的按钮管整条帖子，不知道发哪一个，不给（每个视频上的浮动按钮组有，只发那一个）；
    // 读回来是列表、又认不出是哪一个时也不给
    const aiOk = !mm.o.multi && !(mm.probe && mm.probe.choose && !(chk && chk.entry));
    if (mm.o.native && m.kind !== 'unknown' && !(chk && chk.state === 'mismatch') && aiOk) opts.push({ ai: true, label: tr('发给 AI'), size: '', sep: true });
    mm.opts = opts;
    opts.forEach((o, k) => {
      if (o.sep) kids.push(h('div', { class: 'cx-sep', attrs: { role: 'separator' } }));
      if (o.head) { kids.push(h('div', { class: 'h' }, h('span', { class: 't', text: o.head }))); return; }
      const l = h('span', { class: 'l' }, h('span', { text: o.label }), o.fmt ? h('small', { text: o.fmt }) : null, o.rec ? h('span', { class: 'rec', text: tr('推荐') }) : null);
      const body = o.sub ? h('span', null, l, h('span', { class: 'sub', text: o.sub })) : l;
      kids.push(h('button', { class: 'cx-item', attrs: { type: 'button', role: 'menuitem' }, data: { k } }, body, h('span', { class: 'size', text: o.size || '' })));
    });
    // 连着「我的 Captae 服务器」时最下面一行小字：这次会下到哪。只写不选（去向在工具栏面板里选一次、记住；设计稿 X2-menu）
    if (S.dest && opts.some(o => o.ch)) kids.push(h('div', { class: 'cx-sep', attrs: { role: 'separator' } }), destLine());
    el.replaceChildren(...kids);
    place();
    const items = [...el.querySelectorAll('[data-k]')];
    if (had != null) items.find(b => b.dataset.k === had)?.focus({ preventScroll: true });
    else if (first) {
      // 记住的选择优先获得焦点；键盘打开时让焦点落在菜单里（鼠标打开不抢焦点高亮）
      // 用户上次选过的那档优先，没选过就是「推荐」那档
      let pref = S.qpref ? opts.findIndex(x => x.ch && x.ch.q === S.qpref) : -1;
      if (pref < 0) pref = Math.max(0, opts.findIndex(x => x.rec));
      const target = items.find(b => b.dataset.k === String(pref)) || items[0];
      if (el.dataset.instant != null) target?.focus({ preventScroll: true });
      else el.focus({ preventScroll: true });
    }
  }

  /* 小红书图文笔记的菜单：「全部 N 张原图」「只下这一张」（只有一张时就是「原图」）。图片不交给 Captae 的下载引擎（引擎不下图片帖），
   * 后台取原图（不带 cookie 和来源，和存成 Markdown 取图一样），几张打成一个不压缩的 zip，存到浏览器的下载文件夹 */
  function renderImages(mm, first) {
    const { el, m } = mm;
    const n = m.list.length;
    const note = siteMod === 'xhs';
    const kids = [h('div', { class: 'h' }, h('span', { class: 't', text: n ? (note ? tr('这篇笔记 · {n}张图', { n }) : tr('这条帖子 · {n}张图', { n })) : (note ? tr('这篇笔记') : tr('这条帖子')) }))];
    let opts = [];
    if (!m.own) kids.push(h('div', { class: 'cx-note', data: { tone: 'warn' }, style: 'margin:2px 4px 6px' }, icon('alert', 16), h('div', { class: 'grow', text: note ? tr('没认出这是哪篇笔记。打开这篇笔记，在笔记页上再下。') : tr('没认出这是哪条帖子。打开这条帖子，在帖子页上再下。') })));
    else if (!n) kids.push(h('div', { class: 'cx-note', data: { tone: 'warn' }, style: 'margin:2px 4px 6px' }, icon('alert', 16), h('div', { class: 'grow', text: note ? tr('这篇笔记里没找到图片。') : tr('这条帖子里没找到图片。') })));
    else if (n === 1) opts = [{ imgs: [0], label: tr('原图'), sub: m.list[0].live ? tr('连实况图的视频一起') : '', rec: true }];
    else if (m.active != null) opts = [
      { imgs: m.list.map((_, i) => i), label: tr('全部{n}张原图', { n }), sub: tr('打成一个 .zip'), rec: true },
      { imgs: [m.active], label: tr('只下这一张'), sub: tr('第{k}张，正在看的这张', { k: posOf(m, m.active) }) },
    ];
    // 网页上看不出正在看哪一张（X 的信息流）：每一张列一行
    else opts = [
      { imgs: m.list.map((_, i) => i), label: tr('全部{n}张原图', { n }), sub: tr('打成一个 .zip'), rec: true },
      ...m.list.map((_, i) => ({ imgs: [i], label: tr('第{k}张§图片帖菜单里单独下其中一张', { k: posOf(m, i) }), sep: i === 0 })),
    ];
    if (n && m.partial) kids.push(h('div', { class: 'cx-note', data: { tone: 'warn' }, style: 'margin:2px 4px 6px' }, icon('alert', 16), h('div', { class: 'grow', text: tr('没读到这条帖子的原图，这里是网页上已经显示出来的图，尺寸可能小一些，也可能不全。没登录 Instagram 的话登录以后再试，登录了就过一会儿再试。') })));
    mm.opts = opts;
    opts.forEach((o, k) => {
      if (o.sep) kids.push(h('div', { class: 'cx-sep', attrs: { role: 'separator' } }));
      const l = h('span', { class: 'l' }, h('span', { text: o.label }), o.rec ? h('span', { class: 'rec', text: tr('推荐') }) : null);
      kids.push(h('button', { class: 'cx-item', attrs: { type: 'button', role: 'menuitem' }, data: { k } }, o.sub ? h('span', null, l, h('span', { class: 'sub', text: o.sub })) : l, h('span', { class: 'size' })));
    });
    el.replaceChildren(...kids);
    place();
    if (first) {
      const target = el.querySelector('[data-k]');
      if (el.dataset.instant != null && target) target.focus({ preventScroll: true });
      else el.focus({ preventScroll: true });
    }
  }
  /** 列表里的第 i 张是帖子里的第几张（从 1 开始）：Instagram 的帖子图片、视频混着放，列表里只有图片，站点模块给 pos */
  const posOf = (m, i) => (m.list[i].pos ?? i) + 1;
  /** 按文件头认格式（服务器给的类型常常是 application/octet-stream）：jpg / png / gif / webp / heic / avif / mp4 / mov，认不出是 '' */
  function fileExt(b) {
    if (!b || b.length < 12) return '';
    if (b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return 'jpg';
    if (b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47) return 'png';
    if (b[0] === 0x47 && b[1] === 0x49 && b[2] === 0x46) return 'gif';
    const s = (i, n) => String.fromCharCode(...b.subarray(i, i + n));
    if (s(0, 4) === 'RIFF' && s(8, 4) === 'WEBP') return 'webp';
    if (s(4, 4) === 'ftyp') {
      const brand = s(8, 4);
      if (/^(heic|heix|heim|heis|mif1|msf1|hevc)$/.test(brand)) return 'heic';
      if (/^avi[fs]$/.test(brand)) return 'avif';
      if (brand === 'qt  ') return 'mov';
      return 'mp4';
    }
    return '';
  }
  /** 下载图文笔记的图（idx：第几张，从 0 开始）。一张直接存，几张打成 zip（01.png、02.jpg…，实况图的视频是 01.mp4） */
  async function saveImages(m, idx) {
    const pick = idx.map(i => ({ ...m.list[i], n: posOf(m, i) }));
    if (!pick.length) return;
    const el = card();
    let stop = false;
    const status = h('span');
    el.append(
      topBar(tr('正在下载图片'), { mark: icon('image', 18), onX: () => { stop = true; dockOut(el); }, xLabel: tr('取消') }).el,
      mediaRow(m.name, [m.author, host(location.href)].filter(Boolean).join(' · '), pick[0].shown, 'image').el,
      h('div', { class: 'cx-wait' }, spinner(), status));
    el._busy = true;
    dockIn(el);
    const jobs = [];
    for (const p of pick) {
      jobs.push({ base: String(p.n).padStart(2, '0'), urls: [p.url, p.jpg, p.shown].filter((u, i, a) => u && a.indexOf(u) === i) });
      if (p.live) jobs.push({ base: String(p.n).padStart(2, '0'), urls: [p.live], live: true });
    }
    const files = [];
    let next = 0, done = 0, bad = 0;
    const one = async () => {
      while (next < jobs.length && !stop) {
        const j = jobs[next++];
        // 依次试原图、原图的 JPEG、显示的那一档：HEIC 很多软件打不开，有 JPEG 就用 JPEG，都没有才存 HEIC
        let got = null, heic = null;
        for (const u of j.urls) {
          try {
            const data = bytesOf(await send({ t: 'fetch-data', url: u }));
            const ext = fileExt(data);
            if (ext === 'heic' && !j.live) { heic = heic || { name: `${j.base}.heic`, data, ext }; continue; }
            if (ext) { got = { name: `${j.base}.${ext}`, data, ext }; break; }
          } catch { /* 这一档取不到：换下一档 */ }
        }
        got = got || heic;
        if (got) files.push(got);
        else if (!j.live) bad++;
        done++;
        status.textContent = tr('正在下载图片 {done}/{n}', { done, n: jobs.length });
      }
    };
    status.textContent = tr('正在下载图片 {done}/{n}', { done: 0, n: jobs.length });
    try {
      await Promise.all([one(), one(), one(), one()]);
      if (stop) return;
      if (!files.length) {
        dockOut(el);
        return noteCard(tr('图片没取到'), siteMod === 'xhs' ? tr('小红书的图片服务器没有回应，过一会儿再试。') : tr('网站的图片服务器没有回应，过一会儿再试。'), { tone: 'warn', ico: 'alert', ms: 5200 });
      }
      const A = await lib('article');
      // 从几张里只下一张：名字后面带上是第几张
      const name = A.safeName(m.name) + (pick.length === 1 && m.list.length > 1 ? ` (${pick[0].n})` : '');
      files.sort((a, b) => a.name.localeCompare(b.name));
      let file;
      if (files.length === 1) {
        file = `${name}.${files[0].ext}`;
        saveFile(new Blob([files[0].data]), file);
      } else {
        const { zip } = await lib('zip');
        file = `${name}.zip`;
        saveFile(zip(files.map(f => ({ name: f.name, data: f.data }))), file);
      }
      el._busy = false;
      // replaceChildren 会把 null 变成一行字「null」（2026-12-18 Devin 在 X 图片帖上看到）：没有的那一项不放进去
      el.replaceChildren(...[
        topBar(tr('图片下载好了'), { mark: doneMark(true, 18), tone: 'ok', onX: () => dockOut(el) }).el,
        note('ok', 'done', tr('「{file}」在浏览器的下载文件夹里。', { file })),
        bad ? note('warn', 'alert', tr('有{n}张没取到，其余的已经存好。', { n: bad })) : null].filter(Boolean));
      autoClose(el, 7000);
    } catch (e) {
      dockOut(el);
      problem(e, () => saveImages(m, idx));
    }
  }

  /* ---------------- 字幕（菜单里「字幕」那一节，docs/DESIGN.md 第 8 节） ----------------
   * 读清晰度时 Captae 顺便带回字幕列表（人工字幕全列，自动字幕只列原始语言；YouTube 机翻的语言常被 429 拦，不列）。
   * 先放 3 条：界面语言、视频原语言、英文，同一种语言人工的在前；其余收进「更多字幕（N 种）」，点开在同一个菜单里换成完整列表。
   * 设置里填了「AI 模型」时多一条「翻译成（界面语言）」：先下原语言的字幕再翻。界面语言已经有人工字幕时不给。 */
  /* 字幕的名字按界面语言写（浏览器自带的语言名，yt-dlp 给的是英文「Chinese (China)」）；认不出的用 yt-dlp 给的名字。
   * 语言代码先去掉 -orig 和 B 站 AI 字幕的 ai-（lib/subs.js）：原来 ai-zh 显示成「ai（ZH）」；AI 字幕算自动生成，名字后面照样写「自动生成」 */
  let dn = null;
  const subName = t => {
    const code = langCode(t.code);
    try {
      if (!dn || dn.lang !== lang()) dn = { lang: lang(), f: new Intl.DisplayNames([lang()], { type: 'language' }) };
      const n = dn.f.of(code);
      if (n && n !== code) return n;
    } catch { /* 不是合法的语言代码 */ }
    return t.name || t.code;
  };
  /* 中文分简繁：界面是简体时 zh-Hans、zh-CN、zh-SG 排前面，繁体时 zh-Hant、zh-TW、zh-HK、zh-MO 排前面 */
  const HANT = /^zh[-_](hant|tw|hk|mo)\b/i;
  function subOrder(list, vlang) {
    const ui = langBase(lang()), v = langBase(vlang);
    const uiHant = /^zh-TW$/i.test(lang());
    const score = t => {
      const b = langBase(t.code);
      if (b === ui) return b === 'zh' && HANT.test(t.code) !== uiHant ? 0.5 : 0;
      return v && b === v ? 1 : b === 'en' ? 2 : 3;
    };
    return list.map((t, i) => ({ t, i })).sort((a, b) => score(a.t) - score(b.t) || (a.t.auto - b.t.auto) || a.i - b.i).map(x => x.t);
  }
  /** 菜单里先放的 3 条：一种语言只放一条（不然中国、香港、台湾三种中文就占满了），不够 3 种再按顺序补 */
  function subTop(order) {
    const seen = new Set(), top = [];
    for (const t of order) { const b = langBase(t.code); if (!seen.has(b)) { seen.add(b); top.push(t); } if (top.length === 3) break; }
    for (const t of order) { if (top.length === 3) break; if (!top.includes(t)) top.push(t); }
    return top;
  }
  const subItem = t => ({ track: t, label: subName(t), fmt: 'SRT', sub: t.auto ? tr('自动生成') : '' });
  function subOptions(p, all) {
    const list = (p && p.subs) || [];
    if (!list.length) return [];
    const order = subOrder(list, p.lang);
    const out = [];
    if (!all) out.push({ head: tr('字幕'), sep: true });
    out.push(...(all ? order : subTop(order)).map(subItem));
    if (!all && order.length > 3) out.push({ more: 'subs', label: tr('更多字幕（{n} 种）', { n: order.length - 3 }) });
    const ui = langBase(lang());
    const from = order.find(t => p.lang && langBase(t.code) === langBase(p.lang)) || order[0];
    // 界面语言已经有人工字幕、或者要翻的那一条本来就是界面语言（只有中文的自动字幕、B 站的 AI 中文字幕）时不给
    if (p.canTranslate && !list.some(t => !t.auto && langBase(t.code) === ui) && langBase(from.code) !== ui) {
      out.push({ track: from, translate: true, label: tr('翻译成中文§字幕翻译成界面语言：每种语言都写「翻译成这种语言」（英文 Translate to English）'), fmt: 'SRT', sub: tr('先下{name}，再用设置里的 AI 模型翻译', { name: subName(from) }) });
    }
    return out;
  }
  /** 完整的列表（全部字幕、全部清晰度和格式）：最上面「返回」回到第一页 */
  function renderAll(mm, had, head, list) {
    const { el } = mm;
    const opts = [{ back: true, label: tr('返回') }, { head, sep: true }, ...list];
    mm.opts = opts;
    const kids = [];
    opts.forEach((o, k) => {
      if (o.sep) kids.push(h('div', { class: 'cx-sep', attrs: { role: 'separator' } }));
      if (o.head) { kids.push(h('div', { class: 'h' }, h('span', { class: 't', text: o.head }))); return; }
      if (o.back) {
        const ch = icon('chevron', 16);
        ch.style.transform = 'rotate(90deg)';
        kids.push(h('button', { class: 'cx-item', attrs: { type: 'button', role: 'menuitem' }, data: { k } }, h('span', { class: 'l' }, ch, h('span', { text: o.label })), h('span', { class: 'size' })));
        return;
      }
      const l = h('span', { class: 'l' }, h('span', { text: o.label }), o.fmt ? h('small', { text: o.fmt }) : null);
      kids.push(h('button', { class: 'cx-item', attrs: { type: 'button', role: 'menuitem' }, data: { k } }, o.sub ? h('span', null, l, h('span', { class: 'sub', text: o.sub })) : l, h('span', { class: 'size', text: o.size || '' })));
    });
    el.replaceChildren(...kids);
    place();
    if (had != null) el.querySelector(`[data-k="${had}"]`)?.focus({ preventScroll: true });
  }
  /* 「在访达中显示」这一类按系统说（和桌面端 lib/os.ts 的 REVEAL 一样） */
  const revealLabel = () => OS === 'mac' ? tr('在访达中显示') : OS === 'win' ? tr('在文件资源管理器中显示') : tr('在文件管理器中显示');
  /** 下一条字幕：交给 Captae 的后台任务（种类 subtitle），右下角卡片跟着任务进度，和「发给 AI」一样轮询 */
  async function startSubs(m, t, translate) {
    endIntro();
    const el = card();
    let over = false, task = null, timer = 0;
    const cancel = () => {
      if (over) return;
      over = true;
      clearInterval(timer);
      if (task) send({ t: 'task-cancel', id: task }).catch(() => {});
      dockOut(el);
    };
    const status = h('span');
    const what = translate ? tr('翻译成中文§字幕翻译成界面语言：每种语言都写「翻译成这种语言」（英文 Translate to English）') : subName(t) + (t.auto ? ' · ' + tr('自动生成') : '');
    el.append(
      topBar(tr('正在下载字幕'), { mark: icon('doc', 18), onX: cancel, xLabel: tr('取消') }).el,
      mediaRow(m.name || tr('这条帖子的视频'), [what, 'SRT'].join(' · '), m.img).el,
      h('div', { class: 'cx-wait' }, spinner(), status));
    status.textContent = tr('正在下载字幕…');
    el._busy = true;
    el._close = cancel;
    dockIn(el);
    try {
      task = (await send({ t: 'subs', url: m.url, code: t.code, title: m.name || '', translate })).task;
    } catch (e) {
      over = true;
      dockOut(el);
      return problem(e, () => startSubs(m, t, translate));
    }
    if (over) { send({ t: 'task-cancel', id: task }).catch(() => {}); return; }
    timer = setInterval(async () => {
      if (over || !el.isConnected) return clearInterval(timer);
      let st;
      try { st = await send({ t: 'task', id: task }); } catch { return; }
      if (over || !st) return;
      if (st.st === 'run') {
        // 任务自己说现在在做什么（Captae 按界面语言写好的「正在下载字幕…」「正在翻译字幕…」）；老版本 Captae 不说，照原来按进度猜（下好原文字幕是 30）
        if (st.note) status.textContent = st.note;
        else if (translate && st.pct >= 30) status.textContent = tr('正在翻译…');
        return;
      }
      over = true;
      clearInterval(timer);
      el._busy = false;
      if (st.st === 'cancel') return dockOut(el);
      if (st.st !== 'ok') {
        dockOut(el);
        return noteCard(tr('字幕没下成'), st.err || tr('没办成'), { tone: 'warn', ico: 'alert', ms: 6500 });
      }
      const r = st.result || {};
      const cp = btn(tr('复制文字'), () => copyText(r.text || '', cp), { ico: icon('copy', 14) });
      const see = btn(revealLabel(), () => open({ task }), { primary: true });
      el.replaceChildren(
        topBar(tr('字幕下载好了'), { mark: doneMark(true, 18), tone: 'ok', onX: () => dockOut(el) }).el,
        note('ok', 'done', r.assetId != null
          ? tr('「{file}」放在视频旁边，文字也写进了 Captae 里的这条素材。', { file: r.file || '' })
          : tr('「{file}」在 Captae 的保存位置里。', { file: r.file || '' })),
        h('div', { class: 'cx-foot' }, r.text ? cp : null, see));
      if (DEBUG) el.dataset.captaeSubs = JSON.stringify({ file: r.file, lang: r.lang, cues: r.cues, path: r.path });
      focusIfKey(see);
      autoClose(el, 9000);
    }, TICK);
  }

  function wireMenu(mm) {
    const { el } = mm;
    el.addEventListener('click', e => {
      e.stopPropagation();
      const b = e.target.closest('[data-k]');
      if (!b || !mm.m) return;
      const m = mm.m;
      if (b.dataset.k === 'got') { closeMenu(byKey); open({ asset: mm.o.got.assetId, srv: !!mm.o.got.srv }); return; }
      const o = mm.opts[+b.dataset.k];
      if (o && (o.more || o.back)) {
        mm.all = o.more || '';
        renderMenu(mm);
        el.scrollTop = 0;
        mm.el.querySelector('[data-k]')?.focus({ preventScroll: true });
        return;
      }
      closeMenu(byKey);
      if (!o) return;
      if (o.open) { window.open(o.open, '_blank', 'noopener'); return; }
      if (o.ai) { aiFor(mm.v, mm.probe); return; }
      if (o.track) { startSubs(m, o.track, !!o.translate); return; }
      if (o.imgs) { saveImages(m, o.imgs); return; }
      if (o.cover) {
        startDownload({ url: o.cover }, {}, { name: tr('{name} · 封面图', { name: m.name }), img: o.cover, kind: 'image', label: tr('封面图'), size: o.size });
        return;
      }
      // 在完整列表里点名的那一路只管这一次，不当成常用的清晰度记
      if (!o.choose && o.ch.q && o.ch.q !== 'audio' && !o.ch.stream) send({ t: 'settings', patch: { qpref: o.ch.q } }).catch(() => {});
      const info = { post: m.own ? m.url : '', name: o.name || m.name || (m.own ? tr('这条帖子的视频') : ''), img: m.img, label: o.choose ? '' : o.ch.q === 'audio' ? tr('只要声音 · MP3') : [o.label, o.fmt].filter(Boolean).join(' '), size: o.size };
      // 整个合集：地址是合集的，和网页上这个视频下没下过没关系；还要在 Captae 里选条目，这里不问「下载过了」
      const target = o.group ? { url: o.group } : m.item ? { itemId: m.item.id } : { url: o.ch.uri || m.url };
      // 菜单上已经说了「下载过了」，用户还是选了一档：就是要再下一次
      startDownload(target, o.ch, info, !!o.group || !!mm.o.got);
    });
    /* 悬停的那一项拿到焦点：鼠标和键盘的高亮是同一个（课程：高亮即时，不渐变） */
    el.addEventListener('pointermove', e => {
      const b = e.target.closest('[data-k]');
      if (b && root.activeElement !== b) b.focus({ preventScroll: true });
    });
    el.addEventListener('pointerleave', () => { if (el.contains(root.activeElement)) el.focus({ preventScroll: true }); });
    el.addEventListener('keydown', e => {
      const items = [...el.querySelectorAll('[data-k]')];
      const i = items.indexOf(root.activeElement);
      // 焦点换到的那一项要在菜单里看得见（菜单限高滚动时；focus 用了 preventScroll，网页不会跟着滚）
      const go = j => {
        e.preventDefault();
        const it = items[(j + items.length) % items.length];
        if (!it) return;
        it.focus({ preventScroll: true });
        if (it.offsetTop < el.scrollTop + 6) el.scrollTop = it.offsetTop - 6;
        else if (it.offsetTop + it.offsetHeight > el.scrollTop + el.clientHeight - 6) el.scrollTop = it.offsetTop + it.offsetHeight - el.clientHeight + 6;
      };
      if (e.key === 'ArrowDown') go(i + 1);
      else if (e.key === 'ArrowUp') go(i < 0 ? -1 : i - 1);
      else if (e.key === 'Home') go(0);
      else if (e.key === 'End') go(-1);
      else if (e.key === 'Tab') closeMenu();
      else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeMenu(true); }
    });
  }

  /** 关菜单：退场动画放完再移除（配方 f1）；refocus 时焦点回到「下载」按钮 */
  function closeMenu(refocus, instant) {
    const mm = menu;
    if (!mm) return;
    menu = null;
    mm.open = false;
    mm.o.dl.setAttribute('aria-expanded', 'false');
    const kb = refocus && mm.el.contains(root.activeElement) && mm.el.querySelector(':focus-visible');
    if (refocus) mm.o.dl.focus({ preventScroll: true });
    if (instant || kb || mm.el.dataset.instant != null) { mm.el.remove(); hover(); return; }
    mm.el.dataset.state = 'closed';
    mm.el.addEventListener('animationend', () => mm.el.remove(), { once: true });
    setTimeout(() => mm.el.remove(), 300);
    hover();
  }

  /* ---------------- 放进网站操作栏的下载按钮（站点模块的 slots，docs/DESIGN.md 第 8 节） ----------------
   * 按钮在网站自己的 DOM 里（<captae-nb>，封闭的 Shadow DOM，网站的样式进不来），样子照旁边的按钮（站点模块的 CSS）；点开是同一个清晰度菜单。
   * 有它的视频不再出浮动按钮组（一条帖子几个视频时除外：每个视频上的浮动按钮组只下那一个）。找不到操作栏时什么都不加，浮动按钮组照旧。
   * 网站重绘（YouTube、X 换内容时会重建操作栏）后每次扫描都重新放回去。 */
  const natives = new Map(); // 操作栏元素 → 按钮
  const tools = new Map(); // X、Threads、Instagram：操作栏元素 → 「做成图片」按钮（站点模块的 toolSlots）
  let toolPosts = new Set(); // 操作栏里有「做成图片」的帖子：鼠标停上去不再浮出「做成图片」胶囊
  let covered = new Set(); // 有原生按钮的视频：不出浮动按钮组
  const postJobs = new Map(); // 帖子地址 → {p, busy}：按钮上的进度环
  /* 所有网站共用的部分；动效（docs/MOTION.md）：悬停颜色 120ms ease；图标换状态（下载 → 进度 → 下载过了）100ms，新图标 scale .5 + 4px 模糊进来（配方 c7），
   * 减少动效时只淡入、进度环的呼吸点停住。按钮一直在操作栏里，没有进场动画 */
  const NB_BASE = `
/* --ink-3：进度环的呼吸点（kit.js 的 ring）用它。浮动按钮组在 ui.css 里定义成灰色，这里的 Shadow DOM 里原来没有，退回成黑色，深色网页上看不见；
 * 按钮的字色本来就照旁边的按钮（深色网页上是白的），点和底圈都跟着字色 */
:host { --accent: currentColor; --ink-3: currentColor; }
.cx-ring .bg { stroke: currentColor; stroke-opacity: 0.2; }
.cx-ring .dot { fill: currentColor; }
.b { all: unset; box-sizing: border-box; display: inline-flex; align-items: center; justify-content: center; cursor: pointer;
  -webkit-tap-highlight-color: transparent; -webkit-user-select: none; user-select: none; transition: color 120ms ease, background-color 120ms ease; }
.b .c { transition: background-color 120ms ease; }
.b:focus-visible { outline: 2px solid rgba(0, 122, 255, 0.55); outline-offset: 2px; }
.b.x { --accent: rgb(29, 155, 240); }
.b.bili { --accent: #00aeec; }
.b.xhs { --accent: #ff2442; }
/* 竖的一列、横的一排：图标大小、字、颜色、阴影都照旁边那一项（nbTheme 从网页上量了写进变量）；悬停稍微淡一点（这几个网站自己的就是这样） */
.b.col, .b.row { color: var(--c, currentColor); font: var(--fw, 400) var(--fs, 12px) / var(--lh, normal) var(--ff, system-ui, sans-serif); text-shadow: var(--ts, none); white-space: nowrap; transition: opacity 120ms ease; }
.b.col { flex-direction: column; gap: var(--g, 4px); width: 100%; height: 100%; }
.b.row { flex-direction: row; gap: var(--g, 6px); }
.b.col .ico, .b.col .ico > svg, .b.row .ico, .b.row .ico > svg { width: var(--isz, 24px); height: var(--isz, 24px); }
.b.col .ico > svg:not(.cx-ring), .b.row .ico > svg:not(.cx-ring) { filter: var(--fx, none); }
/* 图标外面那一圈底（Facebook Reels 是深灰的圆）：照旁边那一项量的大小、圆角、底色；没有就不占地方 */
.b.col .c, .b.row .c { display: flex; align-items: center; justify-content: center; flex: none; width: var(--cw, auto); height: var(--chh, auto); border-radius: var(--cr, 0); background-color: var(--cb, transparent); }
.b.col .t[hidden], .b.row .t[hidden] { display: none; }
.b.col[aria-expanded="true"], .b.row[aria-expanded="true"] { opacity: 0.75; }
@media (hover: hover) and (pointer: fine) {
  .b.col:hover, .b.row:hover { opacity: 0.75; }
}
.cx-same { display: inline-grid; justify-items: center; }
.cx-same > span { grid-area: 1 / 1; }
.cx-same > span:not([data-on]) { visibility: hidden; }
.ico { display: inline-flex; align-items: center; justify-content: center; flex: none; }
svg { display: block; flex: none; }
.ico svg.cx-ring { transform: scale(0.8); }
.ico[data-swap] > * { animation: nb-in 100ms cubic-bezier(0.23, 1, 0.32, 1); }
@keyframes nb-in { from { opacity: 0; transform: scale(0.5); filter: blur(4px); } }
.cx-ring .fg { transition: stroke-dasharray 900ms linear; }
.cx-ring[data-busy] .fg { display: none; }
.cx-ring:not([data-busy]) .dot { display: none; }
.cx-ring .dot { animation: nb-pulse 1s cubic-bezier(0.645, 0.045, 0.355, 1) infinite alternate; }
@keyframes nb-pulse { from { opacity: 0.45; } to { opacity: 1; } }
@keyframes nb-fade { from { opacity: 0; } }
@media (prefers-reduced-motion: reduce) {
  .ico[data-swap] > * { animation-name: nb-fade; }
  .cx-ring .dot { animation-play-state: paused; animation-delay: -0.4s; }
}
`;
  function nbIcon(style, done, fill) {
    if (style === 'yt') return logo(20);
    if (style === 'bili' || fill) return icon(done ? 'dlFillDone' : 'dlFill', 28);
    return icon(done ? 'dlDone' : 'dlLine', style === 'x' ? 19 : 24, style === 'x' ? 2 : 1.8);
  }
  function nbMake(s) {
    const host = document.createElement('captae-nb');
    const sr = host.attachShadow({ mode: 'closed' });
    const st = document.createElement('style');
    st.textContent = NB_BASE + (site.CSS || '');
    const ico = h('span', { class: 'ico' });
    const label = ['yt', 'shorts', 'bili', 'col', 'row'].includes(s.style) ? sameWidth([tr('下载'), tr('下载过了')]) : null;
    const kids = s.style === 'yt' ? [ico, label, h('span', { class: 'chev' }, icon('chevron', 16))]
      : s.style === 'shorts' || s.style === 'col' || s.style === 'row' ? [h('span', { class: 'c' }, ico), label]
      : label ? [ico, label] : [ico];
    const btn = h('button', { class: 'b ' + s.style, attrs: { type: 'button', 'aria-haspopup': 'menu', 'aria-expanded': 'false' } }, ...kids);
    sr.append(st, btn);
    const nb = { host, box: host, dl: btn, ico, label, native: true, style: s.style, fill: s.icon === 'fill', image: !!s.image, v: null, url: '', got: null, key: '', st: '' };
    // 网站在帖子、操作栏上的点击和快捷键收不到（X 点帖子任何地方都会打开帖子页）
    for (const ev of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'keydown', 'keyup']) btn.addEventListener(ev, stopEv);
    btn.addEventListener('click', e => {
      if (menu && menu.o === nb && menu.open) closeMenu(true);
      else openMenu(nb, e.detail === 0);
    });
    nbPaint(nb);
    return nb;
  }
  /** 放到站点模块说的位置；已经在那里就不动（不然网页每变一次都会多一次变动、再扫一次） */
  function nbPlace(nb, s) {
    const el = nb.host;
    const ok = el.parentElement === s.parent && (s.first ? s.parent.firstElementChild === el : s.before ? el.nextElementSibling === s.before : s.after ? el.previousElementSibling === s.after : true);
    if (ok) return;
    if (s.first) s.parent.prepend(el);
    else if (s.before) s.parent.insertBefore(el, s.before);
    else if (s.after) s.after.after(el);
    else s.parent.append(el);
  }
  /** 颜色跟旁边的按钮（X 的浅色、暗色、黑色，小红书、B 站的颜色）：--c 平时的颜色，--ch 悬停时更深（深色网页上更亮） */
  function nbTheme(nb, s) {
    if (s.ref && s.ref.isConnected) {
      const c = getComputedStyle(s.ref).color;
      if (c && c !== nb.c) {
        nb.c = c;
        const m = c.match(/[\d.]+/g) || [0, 0, 0];
        const lum = (0.2126 * m[0] + 0.7152 * m[1] + 0.0722 * m[2]) / 255;
        nb.host.style.setProperty('--c', c);
        nb.host.style.setProperty('--ch', lum > 0.5 ? '#fff' : '#000');
      }
    }
    if (s.style === 'xhs' && s.before) {
      const g = getComputedStyle(s.before).marginLeft;
      if (g && g !== '0px' && g !== nb.gap) { nb.gap = g; nb.host.style.setProperty('--gap', g); }
    }
    if (s.height && Math.round(s.height) + 'px' !== nb.host.style.height) nb.host.style.height = Math.round(s.height) + 'px';
    if ((s.style === 'col' || s.style === 'row') && s.ref && s.ref.isConnected) nbCopy(nb, s.ref, s.style);
  }
  /** 竖的一列、横的一排：照旁边那一项量出图标大小、字、颜色、阴影、外边距和大小，写进按钮的变量（网站换了浅色深色、窗口变了也跟着） */
  function nbCopy(nb, ref, style) {
    const svg = [...ref.querySelectorAll('svg, img, i')].find(e => e.getBoundingClientRect().width > 0);
    const txt = [...ref.querySelectorAll('*')].filter(e => !e.children.length && (e.textContent || '').trim() && e.getBoundingClientRect().width > 0).pop();
    const rr = ref.getBoundingClientRect(), ir = svg ? svg.getBoundingClientRect() : null, tr0 = txt ? txt.getBoundingClientRect() : null;
    const rs = getComputedStyle(ref), ts = txt ? getComputedStyle(txt) : rs, is = svg ? getComputedStyle(svg) : null;
    // 图标外面那一圈底：从图标往上到这一项之间，第一个有底色的（Facebook 的深灰圆）
    let bg = null;
    for (let e = svg && svg.parentElement; e && e !== ref.parentElement; e = e.parentElement) {
      const b = getComputedStyle(e).backgroundColor;
      if (b && b !== 'transparent' && !/rgba\(.*,\s*0\)$/.test(b)) { bg = e; break; }
    }
    const br = bg ? bg.getBoundingClientRect() : null, bs = bg ? getComputedStyle(bg) : null;
    const v = {
      '--cw': br ? `${Math.round(br.width)}px` : '', '--chh': br ? `${Math.round(br.height)}px` : '', '--cr': bs ? bs.borderRadius : '', '--cb': bs ? bs.backgroundColor : '',
      '--isz': ir ? `${Math.round(Math.max(ir.width, ir.height))}px` : '',
      '--c': ts.color || rs.color,
      '--fs': ts.fontSize, '--fw': ts.fontWeight, '--lh': ts.lineHeight, '--ff': ts.fontFamily, '--ts': ts.textShadow,
      // 只照抄阴影（TikTok、抖音盖在视频上的白图标带阴影）；Facebook 用 filter 给图标上色，抄过来会把我们的图标变灰
      '--fx': is && /drop-shadow/.test(is.filter) ? (is.filter.match(/drop-shadow\([^)]*\)[^)]*\)?/g) || []).join(' ') : '',
      '--g': (br || ir) && tr0 ? `${Math.max(0, Math.round(style === 'col' ? tr0.top - (br || ir).bottom : tr0.left - (br || ir).right))}px` : '',
    };
    const key = JSON.stringify(v) + rs.margin + `${style === 'row' ? Math.round(rr.width) : ''}x${Math.round(rr.height)}`;
    if (key === nb.copied) return;
    nb.copied = key;
    for (const [k, x] of Object.entries(v)) if (x) nb.host.style.setProperty(k, x); else nb.host.style.removeProperty(k);
    nb.host.style.margin = rs.margin;
    // 旁边那一项只有图标、没有字（Instagram 帖子下面那一排）：我们也只放图标，「下载」写在鼠标停上去的提示里
    if (nb.label) { nb.label.hidden = !txt; nb.iconOnly = !txt; nbPaint(nb); }
    nb.host.style.display = 'flex';
    nb.host.style.flex = 'none';
    // 点得到的地方和旁边那一项一样大（Instagram 帖子下面那一排的图标 24px、按钮 40px）。
    // 竖的一列只抄高度、不抄宽度：那一列的宽度是按最宽的那一项撑开的，抄了宽度会一圈圈越撑越宽（抖音实测 8 秒撑到 5000 多像素）
    nb.host.style.height = `${Math.round(rr.height)}px`;
    if (style === 'row') { nb.host.style.width = `${Math.round(rr.width)}px`; nb.host.style.alignItems = 'center'; nb.host.style.justifyContent = 'center'; }
  }
  /** 按钮的样子：平时 / 正在下（进度环）/ 下载过了 */
  function nbPaint(nb) {
    const job = nb.url ? postJobs.get(nb.url) : null;
    const st = job ? 'dl' : nb.got ? 'got' : 'idle';
    if (st !== nb.st) {
      nb.ico.replaceChildren(st === 'dl' ? ring(job.p, job.busy) : nbIcon(nb.style, st === 'got', nb.fill));
      // 只在用户点了下载以后（进度环出现、下完换成「下载过了」）做图标互换；打开网页时查出来「下载过了」直接换，不弹一下
      if (nb.st === 'dl' || st === 'dl') {
        nb.ico.removeAttribute('data-swap');
        void nb.ico.offsetWidth;
        nb.ico.setAttribute('data-swap', '');
      }
      nb.st = st;
    } else if (st === 'dl') setRing(nb.ico.firstChild, job.p, job.busy);
    if (nb.label) nb.label.say(st === 'dl' && !job.busy ? Math.round(job.p * 100) + '%' : st === 'got' ? tr('下载过了') : tr('下载'));
    const say = st === 'dl' ? tr('正在用 Captae 下载') : st === 'got' ? tr('下载过了 · 用 Captae 再下一次') : nb.image ? tr('用 Captae 下载图片') : tr('用 Captae 下载');
    nb.dl.setAttribute('aria-label', say);
    // 只有图标的（X、小红书、Instagram 帖子下面那一排）鼠标停上去有个提示，和网站自己的按钮一样
    if (!nb.label || nb.iconOnly) nb.dl.title = say;
    if (DEBUG) { nb.host.dataset.captaeState = st; nb.host.dataset.captaeSay = say; }
  }
  function scanNative() {
    if (!site || !site.slots) return;
    scanTools();
    let list = [];
    if (S.inj) { try { list = site.slots(document) || []; } catch { list = []; } }
    const live = new Set();
    const cov = new Set();
    for (const s of list) {
      live.add(s.bar);
      let nb = natives.get(s.bar);
      if (!nb) { nb = nbMake(s); natives.set(s.bar, nb); }
      // 同一排里有「做成图片」：下载排在它前面（书签、下载、做成图片、分享）。两个都按「排在谁前面」放，不会互相挤来挤去
      const t = tools.get(s.bar);
      nbPlace(nb, t && t.host.parentElement === s.parent ? { ...s, before: t.host } : s);
      Object.assign(nb, { s, v: s.videos[0] || null, multi: !!s.multi, unsure: !!s.unsure, align: s.align, side: s.side, image: !!s.image, noteBox: s.box || null });
      if (DEBUG) nb.host.dataset.captaeStyle = `${s.style}|${s.side || ''}|${s.align || ''}`;
      if (!s.multi) for (const v of s.videos) cov.add(v);
      nbTheme(nb, s);
      const ow = nb.v ? ownerOf(nb.v) : null;
      const url = ow ? ow.url : '';
      if (url !== nb.url) { nb.url = url; nbPaint(nb); }
      if (nb.v) checkGot(nb);
    }
    covered = cov;
    if (DEBUG) for (const v of document.querySelectorAll('video')) v.dataset.captaeCovered = cov.has(v) ? '1' : '';
    for (const [bar, nb] of natives) {
      if (live.has(bar)) continue;
      if (menu && menu.o === nb) closeMenu(false, true);
      nb.host.remove();
      natives.delete(bar);
    }
  }
  /** 操作栏里的「做成图片」（X、Threads、Instagram，站点模块的 toolSlots）：和下载按钮一样放在网站自己的 DOM 里、样子照旁边的按钮（只有图标，鼠标停上去有提示），
   *  一直在那一排里，没有进场动画；点了和原来浮出来的胶囊一样，右下角开帖子图片的卡片（xImage）。设置里关掉「在网页上显示下载按钮」时一起收起 */
  function scanTools() {
    if (!site.toolSlots) return;
    let list = [];
    if (S.inj) { try { list = site.toolSlots(document) || []; } catch { list = []; } }
    const live = new Set(), posts = new Set();
    for (const s of list) {
      const id = s.id || postId(s.post);
      if (!id) continue;
      live.add(s.bar);
      posts.add(s.post);
      let t = tools.get(s.bar);
      if (!t) { t = toolMake(s.style); tools.set(s.bar, t); }
      t.post = s.post;
      // 按「排在谁后面」放的（Threads、Instagram）：有下载按钮时排在它后面，两个不会互相挤
      const nb = s.after && natives.get(s.bar);
      nbPlace(t, nb && nb.host.parentElement === s.parent ? { ...s, after: nb.host } : s);
      nbTheme(t, s);
      if (DEBUG) t.host.dataset.captaePost = id;
    }
    toolPosts = posts;
    for (const [bar, t] of tools) {
      if (live.has(bar)) continue;
      t.host.remove();
      tools.delete(bar);
    }
  }
  function toolMake(style) {
    const host = document.createElement('captae-ximg');
    const sr = host.attachShadow({ mode: 'closed' });
    const st = document.createElement('style');
    st.textContent = NB_BASE + (site.CSS || '');
    const say = tr('把这条帖子做成图片');
    const btn = h('button', { class: 'b ' + style, attrs: { type: 'button', 'aria-label': say, title: say } }, h('span', { class: 'ico' }, icon('image', style === 'x' ? 19 : 24, style === 'x' ? 2 : 1.8)));
    sr.append(st, btn);
    const t = { host, btn, post: null };
    // X 点帖子任何地方都会打开帖子页：网站收不到我们按钮上的点击和按键
    for (const ev of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick', 'keydown', 'keyup']) btn.addEventListener(ev, stopEv);
    btn.addEventListener('click', () => { if (t.post) xImage(t.post); });
    return t;
  }
  /** 下载卡片收到的任务进度 → 这条帖子的按钮上的进度环；下完了重新查「下载过了」 */
  function postJob(url, j) {
    if (!url) return;
    const over = !j || ['done', 'failed', 'stopped', 'gone', 'chosen', 'lost'].includes(j.state);
    if (over) postJobs.delete(url);
    else postJobs.set(url, { p: j.size > 0 ? Math.min(0.99, (j.got || 0) / j.size) : 0, busy: !(j.size > 0) || j.state !== 'run' });
    for (const nb of natives.values()) {
      if (nb.url !== url) continue;
      if (j && j.state === 'done') { nb.key = ''; checkGot(nb); }
      nbPaint(nb);
    }
  }
  /** 浮动按钮组和原生按钮的「下载过了」 */
  function gotPaint(o) {
    if (o.native) nbPaint(o);
    else o.label.say(o.got ? tr('下载过了') : tr('下载'));
  }

  /* ---------------- 位置 ---------------- */
  let tip = null;
  /** 视频整个在外层的裁剪框左边或右边（轮播里没轮到的那一张）：网页上看不见它，按钮组画出来会盖住旁边别的东西。
   *  会裁掉内容的外层一秒找一次就够，位置每次现量 */
  function clippedAway(v, o, r) {
    const now = Date.now();
    if (!o.clips || now - o.clipsAt > 1000) {
      o.clipsAt = now;
      o.clips = [];
      for (let p = v.parentElement; p && p !== document.body; p = p.parentElement) if (getComputedStyle(p).overflowX !== 'visible') o.clips.push(p);
    }
    return o.clips.some(p => { const c = p.getBoundingClientRect(); return c.width > 0 && (r.left >= c.right - 1 || r.right <= c.left + 1); });
  }
  function place() {
    for (const [v, o] of overlays) {
      if (!v.isConnected || !S.inj) { o.box.remove(); overlays.delete(v); continue; }
      const r = v.getBoundingClientRect();
      // 藏着（hidden）的时候量不出宽度：先取消隐藏再量，下面按位置重新决定藏不藏
      o.box.hidden = false;
      const w = o.box.offsetWidth || 205;
      const y = Math.max(r.top + 12, 8);
      // 贴着视频露在窗口里的那部分的右上角：视频比窗口宽、右边超出去时，按钮组不跟着跑到窗口外
      const right = Math.min(r.right, document.documentElement.clientWidth || innerWidth);
      o.box.hidden = r.bottom < y + 44 || r.top > innerHeight - 44 || r.width < 240 || right - r.left < w + 24 || clippedAway(v, o, r);
      o.box.style.translate = `${Math.round(Math.max(r.left + 12, right - 12 - w))}px ${Math.round(y)}px`;
    }
    // 按钮一时看不见（抖音鼠标离开那一列一会儿就把整列藏起来）：菜单留在原地，不跳到窗口左上角
    const ar = menu ? menu.o.box.getBoundingClientRect() : null;
    if (menu && (ar.width || ar.height)) {
      const r = ar;
      const el = menu.el;
      const mh = el.offsetHeight, mw = el.offsetWidth;
      const vw = document.documentElement.clientWidth || innerWidth;
      if (menu.o.side === 'left') {
        // Shorts：按钮在视频右边那一列，菜单往左开，底边和按钮底边对齐，从按钮那里长出来
        const top = Math.max(8, Math.min(r.bottom - mh, innerHeight - mh - 8));
        el.style.transformOrigin = `right ${Math.round(Math.min(mh, Math.max(0, r.top + r.height / 2 - top)))}px`;
        el.style.translate = `${Math.round(Math.max(8, r.left - 8 - mw))}px ${Math.round(top)}px`;
      } else {
        // 下面放得下就放下面，不然放上面；两边都放不下（字幕的完整列表）时放在空间大的那一边、限高在里面滚动，不盖住按钮。
        // 两边都不到 200px 时照原来的办法（贴着窗口边，会盖住按钮）
        const natural = el.scrollHeight;
        const below = innerHeight - 8 - (r.bottom + 8), up = r.top - 8 - 8;
        let h = natural, above = false;
        if (natural > below) {
          if (natural <= up) above = true;
          else if (Math.max(below, up) >= 200) { above = up > below; h = Math.max(below, up); }
        }
        const cap = h < natural ? `${Math.floor(h)}px` : '';
        if (el.style.maxHeight !== cap) el.style.maxHeight = cap;
        // 不限高时就是内容本来的高度（mh 是改限高之前量的，可能还是上一次限过的高度）
        const mh2 = cap ? h : natural;
        let top = above ? r.top - 8 - mh2 : r.bottom + 8;
        top = Math.max(8, Math.min(top, innerHeight - mh2 - 8));
        const left = menu.o.align === 'left';
        el.style.transformOrigin = `${above ? 'bottom' : 'top'} ${left ? 'left' : 'right'}`;
        el.style.translate = `${Math.round(left ? Math.max(8, Math.min(r.left, vw - mw - 8)) : Math.max(8, r.right - mw))}px ${Math.round(top)}px`;
      }
    }
    placeTool();
    if (tip && tip.o) {
      const r = tip.o.box.getBoundingClientRect();
      tip.el.style.translate = `${Math.round(Math.max(8, r.right - tip.el.offsetWidth))}px ${Math.round(r.bottom + 10)}px`;
    }
  }
  function scan() {
    if (dead) return;
    // 插件被重新加载、停用以后这个旧脚本还在网页里：原来要等它下一次和后台说话失败才收起，不碰它的话放进操作栏的按钮一直留着、点不动
    // （2026-12-18 Devin 的 Windows、macOS：B 站视频页重新加载插件后旧按钮还在）。网页一有变动就扫，扫之前先看一眼
    if (!chrome.runtime?.id) return teardown();
    stay();
    reportPosts();
    if (!S.inj) {
      for (const o of overlays.values()) o.box.remove();
      overlays.clear();
      closeMenu(false, true);
      scanNative();
      endIntro(true);
      return;
    }
    for (const v of document.querySelectorAll('video')) if (!overlays.has(v) && eligible(v)) makeOverlay(v);
    if (DEBUG) for (const v of overlays.keys()) ownerOf(v);
    scanNative();
    place();
  }
  let raf = 0;
  const schedule = () => { if (!raf) raf = requestAnimationFrame(() => { raf = 0; place(); }); };
  addEventListener('scroll', schedule, true);
  // 滚动时鼠标没动、底下换了一条帖子：「做成图片」跟着换（只在 X 和文章页上有用）
  addEventListener('scroll', () => { if (tool && tool.el && !hoverT) hoverT = requestAnimationFrame(() => { hoverT = 0; hover(); }); }, { capture: true, passive: true });
  addEventListener('resize', schedule);
  /* 网页变了就重新找 <video>：有变动时最多每 300ms 扫一次，最后一次变动之后也一定会扫到。
   * 原来是「安静 400ms 才扫」：小红书、抖音的播放器（xgplayer）每 250ms 左右改一次时间文字，视频一播起来就永远等不到安静，弹窗里的视频一直没有按钮组。
   * 另外视频开始播、读到尺寸时马上扫（捕获阶段，网站拦不住；这些事件不冒泡，只能在捕获阶段听） */
  let scanT = 0, scanAt = 0;
  const scanSoon = () => {
    if (scanT || dead) return;
    scanT = setTimeout(() => { scanT = 0; scanAt = performance.now(); scan(); }, Math.max(0, scanAt + 300 - performance.now()));
  };
  // 也盯着 data-server-rendered 被去掉：服务端渲染的网页（B 站视频页）要等网站的主程序接管以后才放原生按钮（lib/sites/bili.js 的 slots，issue #27），
  // 接管只是去掉这个属性，不一定马上有增删节点，不盯的话按钮要等到下一次网页变动才补上
  new MutationObserver(scanSoon).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-server-rendered'] });
  for (const ev of ['play', 'playing', 'loadedmetadata']) addEventListener(ev, e => { if (e.target instanceof HTMLVideoElement && !overlays.has(e.target)) scanSoon(); }, true);
  /* 图片载完也扫一次（外部贡献 PR #10，作者 iF2007）：图片帖的按钮看帖子里的 <img> 地址（站点模块的 images），网站先放一个空的 <img>、后来才填地址的话，
   * 观察器只看增删节点、看不到属性变化，按钮要等下一次网页变动才出来。2026-12-17 没登录的 X 帖子页上没见到这种情况（<img> 插进来时就带着地址），当个保险；
   * load 不冒泡，只能在捕获阶段听。只在有图片帖菜单的网站（X、小红书）上听：YouTube 这类一页几百张缩略图的不用为它多扫 */
  if (site?.images) addEventListener('load', e => { if (e.target instanceof HTMLImageElement) scanSoon(); }, true);

  /* 鼠标在视频上停一下（100ms，免得划过就闪）才显示按钮组；菜单开着、焦点在按钮上时一直显示（配方 l1） */
  let pt = { x: -1, y: -1 }, hoverT = 0;
  function hover() {
    for (const [v, o] of overlays) {
      if (covered.has(v) && !(menu && menu.o === o)) { clearTimeout(o.intent); showBox(o, false); continue; }
      const r = v.getBoundingClientRect();
      const inside = pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom && !clippedAway(v, o, r);
      const keep = (menu && menu.v === v) || (tip && tip.o === o) || o.box.contains(root.activeElement) || o.box.matches(':hover');
      if (keep || (inside && o.box.hasAttribute('data-show'))) showBox(o, true);
      else if (inside) {
        clearTimeout(o.intent);
        o.intent = setTimeout(() => { if (o.box.isConnected) showBox(o, true); }, 100);
      } else {
        clearTimeout(o.intent);
        showBox(o, false);
      }
    }
    hoverTool();
  }
  addEventListener('mousemove', e => {
    // 只认真的鼠标：网页自己造的移动能让按钮组在它想要的地方出来
    if (!e.isTrusted) return;
    pt = { x: e.clientX, y: e.clientY };
    if (!hoverT) hoverT = requestAnimationFrame(() => { hoverT = 0; hover(); });
  }, { passive: true });
  document.documentElement.addEventListener('mouseleave', () => { pt = { x: -1, y: -1 }; hover(); });

  /* 点菜单和「下载」按钮以外的地方：关菜单（「下载」按钮自己负责开关）。
   * 封闭的 Shadow DOM 里的事件，外面只看得到宿主元素：网页上的点击在 window 上判断，我们自己界面里的点击在 Shadow 根上判断 */
  addEventListener('pointerdown', e => { if (e.isTrusted && menu && e.target !== hostEl && e.target !== menu.o.host) closeMenu(); }, true);
  root.addEventListener('pointerdown', e => {
    if (!menu) return;
    const path = e.composedPath();
    if (!path.includes(menu.el) && !path.includes(menu.o.dl)) closeMenu();
  }, true);
  /* 菜单开着时 Esc 只关菜单：在 window 的捕获阶段拦下，网站收不到（小红书按 Esc 会把整个笔记弹窗关掉，X 会关掉媒体查看器）。
   * 小红书是松开 Esc 时关弹窗（2026-11-28 实测），所以紧跟着的那次松开也拦下 */
  let escUp = false;
  addEventListener('keydown', e => {
    if (!e.isTrusted || e.key !== 'Escape' || !menu) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    escUp = true;
    closeMenu(true);
  }, true);
  addEventListener('keyup', e => {
    if (!e.isTrusted || e.key !== 'Escape' || !escUp) return;
    escUp = false;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);
  /* Esc：再关最新的一张卡片（在输入框里打字时不抢） */
  addEventListener('keydown', e => {
    if (!e.isTrusted || e.key !== 'Escape') return;
    if (menu) { closeMenu(true); return; }
    const t = e.composedPath()[0];
    if (t && t !== hostEl && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName || ''))) return;
    const last = stack[stack.length - 1];
    if (!last) return;
    last._close ? last._close() : dockOut(last);
  });

  /* 单页应用换了视频（YouTube 不刷新页面）：清掉按钮上的「下载过了」，重新报一次页面信息 */
  let href = location.href;
  setInterval(() => {
    if (location.href === href) return;
    href = location.href;
    closeMenu(false, true);
    for (const o of overlays.values()) { o.key = ''; o.got = null; o.label.say(tr('下载')); }
    for (const nb of natives.values()) { nb.key = ''; nb.got = null; nbPaint(nb); }
    setTimeout(reportPage, 1500);
    scan();
    place();
  }, 1000);

  /* ---------------- X 帖子做成图片、文章存成 Markdown ----------------
   * 鼠标停在 X 的帖子上：帖子右上角（X 自己的按钮左边）出一个「做成图片」；停在公众号文章、X 长文章的正文上：正文右上角出「存成 Markdown」。
   * 同一时间只有一个，跟着鼠标换位置；出现、消失和视频上的按钮组一样（.cx-inj，配方 l1：停 100ms 才出现，150ms 进、100ms 出）。
   * 打开一条普通帖子（/status/ 页）时，停在这条帖子上也出「存成 Markdown」；信息流里每条都出太吵，从右键菜单存。
   * 右键菜单里也有（background.js 的 captae-ximg、captae-md），其他网页的文章也能从右键菜单存。
   * 帖子数据、卡片和出图在 lib/xcard.js，读文章、转 Markdown 在 lib/article.js，打包在 lib/zip.js（用到时才加载）。 */
  const onX = /(^|\.)(x|twitter)\.com$/.test(location.hostname);
  // X 长文的正文（新版、旧版网页的标记不一样，见 x.js）。站点模块没读到时只认新版
  const X_BODY = site?.ARTICLE_BODY || '.x-article-body';
  // X 长文：单独的文章页，或者文章嵌在帖子里的帖子页（/status/，网页上有长文的正文）
  const isArticlePage = () => (/(^|\.)mp\.weixin\.qq\.com$/.test(location.hostname) && /^\/s/.test(location.pathname)) || (onX && (/\/article\/\d+/.test(location.pathname) || !!document.querySelector(X_BODY)));
  /** 鼠标停在哪一块上出「存成 Markdown」。公众号：正文（#js_content，上面再多算 120px 的标题和作者）。
   *  X 长文：文章嵌在帖子里时是整条帖子（<article>，帖子头、帖子文字、封面、标题、正文都在里面；这时不出「做成图片」，
   *  那张图只有帖子开头几行和一个链接，用处不大，要的话右键菜单里还有）；单独的文章页往上找到包着标题的那一栏（封面图、标题、作者、正文）。
   *  正文离页面顶上有 500 多像素，只认正文的话鼠标停在封面和标题上不出按钮 */
  const articleRoot = () => {
    const b = document.querySelector(onX ? X_BODY : '#js_content');
    if (!b || !onX) return b;
    const post = b.closest('article');
    if (post) return post;
    const view = b.closest('[data-testid="twitterArticleReadView"]');
    if (view) return view;
    for (let e = b.parentElement; e && e !== document.body; e = e.parentElement) if (e.querySelector('h1')) return e;
    return b;
  };
  const libs = {};
  const lib = async n => libs[n] || (libs[n] = await import(chrome.runtime.getURL(`lib/${n}.js`)));
  /** 交给浏览器下载（存到浏览器的下载文件夹，和网页上点下载链接一样） */
  function saveFile(blob, name) {
    const u = URL.createObjectURL(blob);
    h('a', { href: u, download: name }).click();
    setTimeout(() => URL.revokeObjectURL(u), 60000);
  }
  /** 后台取回的 data URL → 字节 */
  function bytesOf(d) {
    const s = atob(d.slice(d.indexOf(',') + 1));
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b;
  }
  /** 帖子的编号：用站点模块认（x.js 的 note，跳过引用帖和它外面那层盖满整块的链接）。
   *  帖子页上引用了别的帖子的主帖，第一个帖子链接是引用帖外层那个（2026-12-02 实测），原来取第一个链接会做成被引用的那条。
   *  站点模块还没加载好时退回第一个「/用户名/status/数字」的链接；都认不出时只有最外层的帖子用网址里的编号 */
  function postId(a) {
    if (site?.note) {
      const own = site.note(a)?.key;
      if (own) return own;
    } else {
      for (const l of a.querySelectorAll('a[href*="/status/"]')) {
        const m = (l.getAttribute('href') || '').match(/^\/\w{1,15}\/status\/(\d+)$/);
        if (m) return m[1];
      }
    }
    if (a.parentElement?.closest('article')) return '';
    return (location.pathname.match(/\/status\/(\d+)/) || [])[1] || '';
  }
  /** 右键点的链接（没点在链接上时是网址）是哪条帖子：X、Threads、Instagram */
  const cardId = u => postFromUrl(u) || (!onX && site?.toolSlots && (site.postOf || site.codeOf)?.(u)?.code) || '';
  const postFromUrl = u => (String(u || '').match(/\/status(?:es)?\/(\d+)/) || [])[1] || '';

  // var：place() 可能在脚本跑完之前就被调用（设置变了、网页变了），那时 tool 还是 undefined，placeTool 里判断
  var tool = { el: null, btn: null, target: null, kind: '', intent: 0 };
  function toolBox() {
    if (tool.el) return tool.el;
    tool.btn = h('button', { class: 'cx-pill plain', attrs: { type: 'button' } });
    tool.el = h('div', { class: 'cx cx-inj' }, tool.btn);
    tool.el.addEventListener('pointerdown', stopEv);
    tool.btn.addEventListener('click', e => {
      e.stopPropagation();
      if (tool.kind === 'ximg') xImage(tool.target);
      else saveArticle(plainPost(tool.target) ? tool.target : null);
    });
    tool.el.addEventListener('focusout', () => setTimeout(() => { if (!tool.el.contains(root.activeElement)) hover(); }, 0));
    put(tool.el);
    return tool.el;
  }
  function hoverTool() {
    if (!(onX || isArticlePage())) return;
    const box = toolBox();
    if (!S.inj) { tool.target = null; box.removeAttribute('data-show'); return; }
    if (box.matches(':hover') || box.contains(root.activeElement)) return;
    let target = null, kind = '';
    if (pt.x >= 0) {
      const ar = isArticlePage() && articleRoot();
      if (ar) {
        const r = ar.getBoundingClientRect();
        // 公众号：正文上面一点（标题、作者那几行）也算；X 长文的那一栏已经从封面图开始
        if (pt.x >= r.left && pt.x <= r.right && pt.y >= r.top - (onX ? 0 : 120) && pt.y <= r.bottom) { target = ar; kind = 'md'; }
      }
      if (!target && onX) {
        const a = document.elementFromPoint(pt.x, pt.y)?.closest?.('article');
        // 操作栏里已经有「做成图片」的帖子（连同它引用的帖子）不再浮出胶囊；找不到操作栏的照旧浮出来
        let top = a;
        while (top && top.parentElement?.closest('article')) top = top.parentElement.closest('article');
        // 停在引用的帖子上做的也是外面这条，和操作栏里的按钮一样（长帖在引用框里只显示开头）
        if (top && postId(top) && !toolPosts.has(top)) { target = top; kind = 'ximg'; }
        // 打开的这一条帖子（回复不算）
        else if (top && plainPost(top) && postId(top) === postFromUrl(location.pathname)) { target = top; kind = 'md'; }
      }
    }
    clearTimeout(tool.intent);
    if (!target) { tool.target = null; box.removeAttribute('data-show'); return; }
    if (target === tool.target && box.hasAttribute('data-show')) return;
    const show = () => {
      if (tool.kind !== kind) {
        tool.kind = kind;
        tool.btn.replaceChildren(icon(kind === 'ximg' ? 'image' : 'doc', 15), kind === 'ximg' ? tr('做成图片') : tr('存成 Markdown'));
      }
      tool.target = target;
      placeTool();
      box.toggleAttribute('data-show', true);
    };
    // 已经显示着、只是换到另一条帖子：直接挪过去；刚出现时停 100ms，划过不闪
    if (box.hasAttribute('data-show')) show();
    else tool.intent = setTimeout(show, 100);
  }
  function placeTool() {
    const box = tool && tool.el;
    if (!box || !tool.target) return;
    if (!tool.target.isConnected) { tool.target = null; box.removeAttribute('data-show'); return; }
    const r = tool.target.getBoundingClientRect();
    const w = box.offsetWidth || 120;
    const vw = document.documentElement.clientWidth || innerWidth;
    let x, y;
    if (tool.kind === 'ximg' || (onX && tool.target.tagName === 'ARTICLE')) {
      // X 的帖子右上角是「解释这个帖子」和「更多」两个 32px 的按钮（约 72px 宽），放在它们左边、同一行。
      // 嵌着长文的帖子很长：往下滚时停在窗口顶上（X 顶上有一条 53px 的标题栏），帖子快结束时跟着走
      x = Math.min(r.right, vw) - 76 - w;
      y = tool.kind === 'ximg' ? r.top - 8 : Math.min(Math.max(r.top - 8, 64), r.bottom - 44);
    } else {
      // 公众号：正文右上角、作者那一行的高度；X 长文：封面图右上角往里 12px（和视频上的按钮组一样浮在图上）。
      // 往下滚时停在窗口顶上（X 顶上有一条 53px 的标题栏），文章快结束时跟着走
      x = Math.min(r.right, vw - 12) - w - (onX ? 12 : 0);
      y = Math.min(Math.max(onX ? r.top + 12 : r.top - 44, onX ? 64 : 12), r.bottom - 44);
    }
    box.style.translate = `${Math.round(Math.max(8, x))}px ${Math.round(y)}px`;
  }

  /** 页面是深色的（X 的「深色」「黑色」显示模式）：图片也先用深色 */
  const pageDark = () => {
    const c = (getComputedStyle(document.body).backgroundColor.match(/\d+/g) || []).map(Number);
    return c.length >= 3 && c[0] + c[1] + c[2] < 200 && c[3] !== 0;
  };
  /** 网页上帖子的正文：2026 年改版后是 [dir=auto].whitespace-pre-wrap，旧版是 data-testid="tweetText"。第一块是这条帖子自己的（引用的帖子在后面） */
  const postTextEl = art => art && art.querySelector('[data-testid="tweetText"], [dir="auto"].whitespace-pre-wrap');
  /** 正文上面 X 的翻译条（登录后 Grok 自动翻译）：显示译文时是「翻译自 英语 · 显示原文」，显示原文时只有「显示翻译」，右边都有一个「关于自动翻译」的小按钮。
   *  不认文字（跟着 X 的界面语言变）：正文前面紧挨着的一块，里面没有链接、图片（帖子头有头像、名字的链接），有一个不是 X 按钮组件的按钮（切换），
   *  还要有点开对话框的 X 按钮或者「翻译自 英语」那段字。没登录时只有一个「显示翻译」，点了弹登录框、不出译文，不算。
   *  返回 {toggle, label}，label 是「翻译自 英语」（正在显示译文时才有）；没有翻译条时 null */
  function transBar(art) {
    const bar = postTextEl(art)?.previousElementSibling;
    if (!bar || bar.querySelector('a, img')) return null;
    const toggle = bar.querySelector('button:not([data-slot])');
    if (!toggle) return null;
    const lab = [...bar.querySelectorAll('span')].find(s => !s.closest('button') && s.innerText.trim());
    if (!lab && !bar.querySelector('button[data-slot][aria-haspopup="dialog"]')) return null;
    return { toggle, label: lab ? lab.innerText.trim() : '' };
  }
  /** 网页上这条帖子现在显示的正文：{text, trans, label}。trans：显示的是 X 的译文 */
  function pageText(art) {
    const el = postTextEl(art);
    const bar = transBar(art);
    return { text: el ? el.innerText.trim() : '', trans: !!(bar && bar.label), label: bar ? bar.label : '' };
  }
  /** 点一下翻译条上的切换，等正文换过来（没取过的译文 X 要现取，最多等 8 秒）。返回换过来以后的 pageText；没有翻译条、没换过来时 null。
   *  帖子元素可能被 X 重新画过：每次按编号重新找 */
  async function flipText(art, id) {
    const find = () => (art && art.isConnected ? art : [...document.querySelectorAll('article')].find(a => postId(a) === id));
    const a0 = find(), bar = transBar(a0);
    if (!bar) return null;
    const was = pageText(a0);
    bar.toggle.click();
    for (let i = 0; i < 160; i++) {
      await new Promise(r => setTimeout(r, 50));
      const now = pageText(find());
      if (now.trans !== was.trans && now.text && now.text !== was.text) return now;
    }
    return null;
  }
  /** 网页上编号是 id 的那条帖子。引用框里嵌着的那条不算：长帖在里面只显示开头，照它做出来的是半截 */
  const pagePost = id => !onX && site?.toolSlots ? site.toolSlots(document).find(s => s.id === id)?.post : [...document.querySelectorAll('article')].find(a => !a.parentElement?.closest('article') && postId(a) === id);
  /** 网页上的这条帖子。展开、切换译文以后帖子元素可能被 X 重新画过：每次按编号重新找 */
  function findPost(art, id) {
    const a = art.isConnected ? art : pagePost(id);
    if (!a) throw new Error(tr('读不到这条帖子'));
    return a;
  }
  /** 折叠的长帖先替用户点「显示更多」，等它展开；8 秒没展开就报错：做出来的是半截，用户看不出来。A 是 lib/article.js，stopped()：用户点了取消 */
  async function expandPost(A, art, id, stopped) {
    const b = A.moreButton(findPost(art, id));
    if (!b) return;
    b.click();
    for (let i = 0; i < 160; i++) {
      await new Promise(r => setTimeout(r, 50));
      if (stopped()) return;
      // 旧版网页上点了可能是打开这条帖子：换页的那一会儿找不到，接着等
      let a = null;
      try { a = findPost(art, id); } catch { continue; }
      if (!A.moreButton(a)) return;
    }
    throw new Error(tr('读不到这条帖子'));
  }

  /** 一条帖子做成图片：右下角一张卡片，预览、换浅色深色、复制、下载 PNG（3 倍，约 2000 像素宽） */
  const shots = new Map();
  async function xImage(target) {
    const id = typeof target === 'string' ? target : !target ? '' : onX ? postId(target) : site.toolSlots(document).find(s => s.post === target)?.id;
    const art = typeof target === 'string' ? pagePost(id) : target;
    if (!id) return noteCard(tr('没找到帖子'), tr('在帖子上点右键，或者打开这条帖子再试。'), { tone: 'warn', ico: 'alert', ms: 5000 });
    // 点的链接指向的帖子不在这一页上（或者只是引用框里的一段）：网页上没有可读的
    if (!art) return noteCard(tr('这一页上没有这条帖子'), tr('图片是照网页上显示的帖子做的。打开那条帖子，等它显示出来再试。'), { tone: 'warn', ico: 'alert', ms: 6000 });
    // 同一条已经有卡片了：不再开一张
    const had = shots.get(id);
    if (had && had.isConnected && had.dataset.out == null) { focusIfKey(had.querySelector('.cx-b')); return; }
    const el = card('cx-shot');
    shots.set(id, el);
    const tb = topBar(tr('帖子图片'), { mark: icon('image', 18), onX: () => dockOut(el) });
    el.append(tb.el, h('div', { class: 'cx-wait' }, spinner(), tr('正在读取帖子…')));
    el._busy = true;
    dockIn(el);
    let post, xc, readOther, text = 'orig', canTrans = false;
    const imgs = {}, stopped = () => el.dataset.out != null;
    try {
      let A;
      [A, xc] = await Promise.all([lib('article'), lib('xcard')]);
      const find = () => findPost(art, id), expand = () => expandPost(A, art, id, stopped);
      const got = p => { if (!p) throw new Error(tr('读不到这条帖子')); return p; };
      const read = () => got(xc.readCard(find()));
      // 读另一种（显示译文时读原文，反之亦然），读完切回去，网页上还是原来的样子。没切过去时 null
      readOther = async () => {
        if (!await flipText(find(), id)) return null;
        try { await expand(); return { post: read(), label: pageText(find()).label }; } finally { await flipText(find(), id); }
      };
      // 展开长帖、切换译文只有 X 上有；Instagram 要问一次接口
      if (onX) await expand(); else post = got(await site.card(find()));
      if (stopped()) return;
      if (onX) post = read();
      canTrans = onX && !!transBar(find());
      const shown = canTrans ? pageText(find()) : {};
      if (shown.trans && shown.text) {
        // 网页上显示的是 X 的译文（Grok 自动翻译）：原文切过去读。读不到原文时只写译文，不给「原文 / 双语」
        const trans = post.segs, o = await readOther();
        if (stopped()) return;
        if (o) post = o.post; else canTrans = false;
        setTrans(trans, shown.label);
        text = 'trans';
      }
      // 头像、配图由后台取成 data URL，最多 6 路同时
      const urls = [...new Set(xc.imageUrls(post))];
      const worker = async () => { for (let u; (u = urls.shift());) imgs[u] = await send({ t: 'fetch-data', url: u }).catch(() => ''); };
      await Promise.all(Array.from({ length: 6 }, worker));
      // 网页上没写宽高的（视频封面、旧版网页的图）：量取回来的图
      await Promise.all([...post.media, ...(post.quote?.media || [])].filter(m => !(m.w && m.h) && imgs[m.url]).map(async m => {
        const im = new Image();
        im.src = imgs[m.url];
        await im.decode().catch(() => {});
        m.w = im.naturalWidth;
        m.h = im.naturalHeight;
      }));
      if (stopped()) return;
    } catch (e) {
      if (stopped()) return;
      dockOut(el);
      return problem(e, () => xImage(target));
    }
    // 译文里原文中蓝色的那些照样标蓝
    function setTrans(segs, label) { post.trans = { segs: xc.textSegs(segs.map(x => x.s).join(''), [...post.segs, ...segs]), label }; }
    let theme = (S.xtheme === 'light' || S.xtheme === 'dark') ? S.xtheme : (pageDark() ? 'dark' : 'light'), orig = !!S.xorig, png = null, seq = 0, url = '', cp = null;
    const prev = h('div', { class: 'cx-shot-prev' });
    const render = async () => {
      const my = ++seq;
      if (cp) cp.replaceChildren(icon('copy', 14), tr('复制图片'));
      const holder = h('div', { class: 'cx-measure' });
      // cardHTML 里网页来的文字都转义过，图片是后台取回的 data URL；放在我们自己的封闭 Shadow DOM 里，网页碰不到
      holder.innerHTML = xc.cardHTML(post, imgs, { theme, lang: lang(), text, orig });
      put(holder);
      try {
        await Promise.all([...holder.querySelectorAll('img')].map(i => i.decode().catch(() => {})));
        const out = await xc.rasterize(holder.firstElementChild, 3);
        if (my !== seq) return;
        png = out;
        if (url) URL.revokeObjectURL(url);
        url = URL.createObjectURL(out.blob);
        prev.replaceChildren(h('img', { src: url, alt: tr('帖子图片预览') }));
      } finally {
        holder.remove();
      }
    };
    try {
      await render();
    } catch (e) {
      el._busy = false;
      el.replaceChildren(topBar(tr('没做出图片'), { mark: icon('alert', 18), tone: 'err', onX: () => dockOut(el) }).el, note('err', 'alert', tr('这条帖子没能画成图片。')), h('div', { class: 'cx-foot' }, btn(tr('好的'), () => dockOut(el))));
      return;
    }
    // 浅色 / 深色：两个按钮的单选组，换了马上重画预览（按钮本身不加动画，同桌面端分段控件用键盘时）
    const seg = h('div', { class: 'cx-seg lead', attrs: { role: 'radiogroup', 'aria-label': tr('配色') } });
    const pick = k => {
      if (theme === k) return;
      theme = k;
      S.xtheme = k;
      for (const b of seg.children) b.setAttribute('aria-checked', String(b.dataset.k === k));
      send({ t: 'settings', patch: { xtheme: k } }).catch(() => {});
      render().catch(() => {});
    };
    for (const [k, label] of [['light', tr('浅色')], ['dark', tr('深色')]]) {
      seg.append(h('button', { attrs: { type: 'button', role: 'radio', 'aria-checked': String(theme === k) }, data: { k }, on: { click: () => pick(k) } }, label));
    }
    // 原文 / 译文 / 双语（帖子在 X 上有翻译时） + 填满 / 原比例（有配图时，记进插件设置）
    let tseg = null, fseg = null;
    if (canTrans) {
      tseg = h('div', { class: 'cx-seg', attrs: { role: 'radiogroup', 'aria-label': tr('帖子文字') } });
      const mark = () => { for (const b of tseg.children) b.setAttribute('aria-checked', String(b.dataset.k === text)); };
      const pickText = async k => {
        if (text === k || tseg.dataset.busy) return;
        if (k !== 'orig' && !post.trans) {
          tseg.dataset.busy = '1';
          const got = await readOther().catch(() => null);
          delete tseg.dataset.busy;
          if (!got || !got.label) return noteCard(tr('没读到 X 的译文'), tr('在 X 的这条帖子上点「显示翻译」，等译文出来再试。'), { tone: 'warn', ico: 'alert', ms: 5000 });
          setTrans(got.post.segs, got.label);
        }
        text = k;
        mark();
        render().catch(() => {});
      };
      for (const [k, label] of [['orig', tr('原文')], ['trans', tr('译文')], ['both', tr('双语')]]) {
        tseg.append(h('button', { attrs: { type: 'button', role: 'radio', 'aria-checked': String(text === k) }, data: { k }, on: { click: () => pickText(k) } }, label));
      }
    }
    // 自己没图、引用的帖子有图时也给（引用帖的图同样按这个选项画，没有这一组就改不回来）
    if (post.media.length || post.quote?.media?.length) {
      fseg = h('div', { class: 'cx-seg', attrs: { role: 'radiogroup', 'aria-label': tr('图片比例') } });
      const pickFit = v => {
        if (orig === v) return;
        orig = v;
        S.xorig = v;
        for (const b of fseg.children) b.setAttribute('aria-checked', String((b.dataset.k === 'orig') === v));
        send({ t: 'settings', patch: { xorig: v } }).catch(() => {});
        render().catch(() => {});
      };
      for (const [k, label] of [['fill', tr('填满')], ['orig', tr('原比例')]]) {
        fseg.append(h('button', { attrs: { type: 'button', role: 'radio', 'aria-checked': String((k === 'orig') === orig) }, data: { k }, on: { click: () => pickFit(k === 'orig') } }, label));
      }
    }
    const opts = (tseg || fseg) ? h('div', { class: 'cx-shot-opts' }, ...(tseg ? [tseg] : []), ...(fseg ? [fseg] : [])) : null;
    cp = btn(tr('复制图片'), async () => {
      try {
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': png.blob })]);
        cp.replaceChildren(icon('tick', 14), tr('已复制'));
      } catch {
        cp.textContent = tr('复制不了');
      }
    }, { ico: icon('copy', 14) });
    const dl = btn(tr('下载'), () => png && saveFile(png.blob, `${(post.from || 'x').toLowerCase()}-${post.handle}-${post.id}.png`), { primary: true, ico: icon('download', 14) });
    el._busy = false;
    el.replaceChildren(
      topBar(tr('帖子图片'), { mark: icon('image', 18), onX: () => { if (url) URL.revokeObjectURL(url); dockOut(el); } }).el,
      prev,
      ...(opts ? [opts] : []),
      h('div', { class: 'cx-foot' }, seg, cp, dl));
    focusIfKey(dl);
  }

  /** X 上不带长文的普通帖子（最外层的） */
  const plainPost = a => onX && !!a && a.tagName === 'ARTICLE' && !a.querySelector(X_BODY);
  // 右键菜单只告诉后台点了哪个网页、哪个链接：点在哪条帖子上由网页部件自己记
  let ctxAt = null;
  if (onX) document.addEventListener('contextmenu', e => { ctxAt = e.target; }, true);
  /** 右键菜单「存成 Markdown」。X 上：点在帖子的链接上是那条帖子，点在帖子里是那条（引用的帖子跟着外面这条一起存），
   *  帖子页上点在别处是打开的那一条；带长文的帖子、单独的文章页存长文。
   *  工具栏面板里也有这一项，它不带 url（右键菜单没点在链接上时是 ''）：存的是打开的这一页，不看上次右键点在哪 */
  function saveFromMenu(url) {
    if (!onX || (/\/article\/\d+/.test(location.pathname) && !url)) return saveArticle();
    const byId = id => (id ? [...document.querySelectorAll('article')].find(a => !a.parentElement?.closest('article') && postId(a) === id) : null);
    const at = url != null && ctxAt && ctxAt.isConnected ? ctxAt : null, want = postFromUrl(url);
    let a = byId(want);
    // 点的链接指向的帖子不在这一页上（正文里贴的别的帖子的链接）：不能拿外面这条顶替。点在引用的帖子里、或者它外面那层链接上例外，跟着外面这条一起存
    const inQuote = () => {
      let o = at?.closest?.('article');
      while (o?.parentElement?.closest('article')) o = o.parentElement.closest('article');
      return !!o && !!site?.quoteBox?.(o)?.contains(at);
    };
    if (!a && (!want || inQuote())) a = at?.closest?.('article') || byId(postFromUrl(location.pathname));
    while (a && a.parentElement?.closest('article')) a = a.parentElement.closest('article');
    if (!a) return noteCard(tr('没找到帖子'), tr('在帖子上点右键，或者打开这条帖子再试。'), { tone: 'warn', ico: 'alert', ms: 5000 });
    return saveArticle(plainPost(a) ? a : null);
  }

  /** 帖子的正文等 → {md, images}。折叠的长帖先展开；网页上显示着译文时，切到原文读完再切回来，译文和原文都存。
   *  stopped()：用户点了取消，不再等、不再点，返回 null；已经切到原文的照样切回来 */
  async function postBody(A, art, id, url, stopped) {
    const find = () => findPost(art, id), expand = () => expandPost(A, art, id, stopped);
    await expand();
    if (stopped()) return null;
    const photos = a => (site?.images ? site.images(a).list.map(x => x.shown) : []);
    const bar = A.postText(find()) && transBar(find());
    const label = bar ? bar.label : '';
    const read = orig => A.postMarkdown(find(), { url, photos, orig, label });
    // 先读译文；原文读不到时至少有译文
    const shown = read(null);
    if (!label) return shown;
    let orig = null;
    if (await flipText(find(), id)) {
      try { if (!stopped()) { await expand(); orig = A.toMarkdown(A.postText(find())); } } finally { await flipText(find(), id); }
    }
    if (stopped()) return null;
    if (!orig) return shown;
    await expand();
    return stopped() ? null : read(orig);
  }

  /** 这一页的文章（post：X 的这条帖子）存成 Markdown：有图片时连图片打成 .zip（解压后 Markdown 和 images/ 在一起），没有图片就是一个 .md */
  let mdBusy = false;
  async function saveArticle(post = null) {
    if (mdBusy) return;
    const A = await lib('article').catch(() => null);
    const p = post && site?.note ? site.note(post) : null;
    const a = A && (post ? p && !A.articleCard(post, p.key) && A.readPost(post, p) : A.readArticle());
    if (!a) return noteCard(tr('这个网页上没找到文章'), tr('打开文章本身的网页再试：公众号文章、X 的长文章，或者正文在一块里的博客。'), { tone: 'warn', ico: 'alert', ms: 5000 });
    mdBusy = true;
    const el = card();
    let stop = false;
    const status = h('span');
    el.append(
      topBar(tr('正在存成 Markdown'), { mark: icon('doc', 18), onX: () => { stop = true; dockOut(el); }, xLabel: tr('取消') }).el,
      mediaRow(a.title, [a.author, host(location.href)].filter(Boolean).join(' · '), a.cover, 'doc').el,
      h('div', { class: 'cx-wait' }, spinner(), status));
    status.textContent = tr('正在整理文字…');
    el._busy = true;
    dockIn(el);
    try {
      const got = post ? await postBody(A, post, p.key, p.url, () => stop) : A.toMarkdown(a.root, { skip: a.skipTitle });
      if (stop) return;
      const { md, images } = got;
      // X 长文章标题上面那张大图是文章的一部分，放在最前面；公众号的封面只在分享卡片上，正文里没有，不加
      let body = md;
      if (a.kind === 'x' && a.cover) { images.push({ url: a.cover, alt: '' }); body = `![](\u0000IMG${images.length - 1}\u0000)\n\n` + md; }
      const local = [], files = [];
      const EXT = { 'image/jpeg': 'jpg', 'image/png': 'png', 'image/webp': 'webp', 'image/gif': 'gif', 'image/avif': 'avif', 'image/svg+xml': 'svg' };
      let next = 0, done = 0;
      const one = async () => {
        while (next < images.length && !stop) {
          const k = next++;
          try {
            const d = await send({ t: 'fetch-data', url: images[k].url });
            const ext = EXT[d.slice(5, d.indexOf(';'))];
            if (ext) { local[k] = `images/${String(k + 1).padStart(2, '0')}.${ext}`; files.push({ name: local[k], data: bytesOf(d) }); }
          } catch { /* 这一张取不到：Markdown 里留网上的地址 */ }
          done++;
          status.textContent = tr('正在下载图片 {done}/{n}', { done, n: images.length });
        }
      };
      if (images.length) status.textContent = tr('正在下载图片 {done}/{n}', { done: 0, n: images.length });
      await Promise.all([one(), one(), one(), one()]);
      if (stop) return;
      const head = A.frontMatter(a);
      const remote = head + A.finishImages(body, images) + '\n';
      const name = A.safeName(a.title);
      const mdBlob = s => new Blob([s], { type: 'text/markdown;charset=utf-8' });
      if (files.length) {
        const { zip } = await lib('zip');
        files.sort((x, y) => x.name.localeCompare(y.name));
        saveFile(zip([{ name: `${name}.md`, data: head + A.finishImages(body, images, local) + '\n' }, ...files]), `${name}.zip`);
      } else {
        saveFile(mdBlob(remote), `${name}.md`);
      }
      el._busy = false;
      const cp = btn(tr('复制 Markdown'), () => copyText(remote, cp), { ico: icon('copy', 14) });
      el.replaceChildren(
        topBar(tr('已存成 Markdown'), { mark: doneMark(true, 18), tone: 'ok', onX: () => dockOut(el) }).el,
        note('ok', 'done', files.length
          ? tr('「{name}.zip」在浏览器的下载文件夹里，解压后 Markdown 和图片在一起。', { name })
          : tr('「{name}.md」在浏览器的下载文件夹里。', { name })),
        h('div', { class: 'cx-foot' },
          files.length ? btn(tr('只下载 .md'), () => saveFile(mdBlob(remote), `${name}.md`), { label: tr('只下载 .md（图片用网上的地址）') }) : null,
          cp));
      autoClose(el, 8000);
    } catch (e) {
      dockOut(el);
      if (!stop) problem(e, () => saveArticle(post));
    } finally {
      mdBusy = false;
    }
  }

  /* ---------------- 存网页 ----------------
   * 整个网页定格成一个 HTML（lib/snapshot.js）。Captae 开着就放进素材库（带一张当前画面做缩略图），没开就存到浏览器的下载文件夹。 */

  /** 一段长文字切成几块，不在一个字（代理对）中间切开 */
  function chunks(s, n) {
    const out = [];
    for (let i = 0; i < s.length;) {
      let j = Math.min(s.length, i + n);
      if (j < s.length && /[\uD800-\uDBFF]/.test(s[j - 1])) j--;
      out.push(s.slice(i, j));
      i = j;
    }
    return out.length ? out : [''];
  }
  /** 文件交给 Captae：经插件宿主一块一块地写进暂存文件夹（宿主一条消息最多 8 MB），最后让桌面端放进素材库（后台等它挪完）。
   *  parts：[{ path, text } | { path, dataUrl }]，返回 { id }（素材库里的编号）。没交成（调用方改存到下载文件夹）时暂存的也删掉 */
  async function toCaptae(session, meta, parts) {
    try {
      await putParts(session, parts);
      return await send({ t: 'web-import', session, meta });
    } catch (e) {
      send({ t: 'web-cancel', session }).catch(() => {});
      throw e;
    }
  }
  async function putParts(session, parts) {
    for (const p of parts) {
      if (p.text != null) {
        // 一个汉字在 UTF-8 里 3 个字节，宿主一条最多 8 MB；不在代理对中间切开，每块再去掉孤立的代理项
        const cs = chunks(p.text, 1e6);
        for (let i = 0; i < cs.length; i++) await send({ t: 'web-put', session, path: p.path, text: cs[i].toWellFormed(), append: i > 0 });
      } else {
        const b64 = p.dataUrl.slice(p.dataUrl.indexOf(',') + 1);
        for (let i = 0, k = 0; i < b64.length || k === 0; i += 6e6, k++) await send({ t: 'web-put', session, path: p.path, b64: b64.slice(i, i + 6e6), append: k > 0 });
      }
    }
  }
  /** 当前画面（Captae 自己的部件先藏起来） */
  async function shotNow() {
    hostEl.style.visibility = 'hidden';
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    try { return await send({ t: 'shot' }); } catch { return ''; } finally { hostEl.style.visibility = ''; }
  }

  let pageBusy = false;
  async function savePage() {
    if (pageBusy) return;
    pageBusy = true;
    // 用标签页上的标题：og:title 常常只写一截（anthropic.com 是「Home」，标签页上是「Home \ Anthropic」）
    const title = ((document.title || '').replace(/\s+/g, ' ').trim() || pageTitle()).toWellFormed();
    const conn = await send({ t: 'conn' }).catch(() => null);
    const toLib = conn && conn.conn === 'ok';
    const thumb = toLib ? await shotNow() : '';
    // 编号由后台发（lib/saves.js），只收存网页的那两个文件。一开始就要：只发给用户正看着的标签页，存的过程中用户可以切走
    const begun = toLib ? await send({ t: 'web-begin' }).catch(() => null) : null;
    const ac = new AbortController();
    const el = card();
    const status = h('span', { text: tr('正在整理网页…') });
    el.append(
      topBar(tr('正在存网页'), { mark: icon('doc', 18), onX: () => { ac.abort(); dockOut(el); }, xLabel: tr('取消') }).el,
      mediaRow(title, host(location.href), pageImg(), 'doc').el,
      h('div', { class: 'cx-wait' }, spinner(), status));
    el._busy = true;
    dockIn(el);
    try {
      const S2 = await lib('snapshot');
      const r = await S2.snapshot({
        fetchData: url => send({ t: 'fetch-data', url }),
        fetchText: url => send({ t: 'fetch-text', url }),
        // 跨域 iframe、画不下来的视频用当前画面里的那一块
        shot: shotNow,
        signal: ac.signal,
        onProgress: p => {
          status.textContent = p.step === 'warm' ? tr('正在滚动网页，让懒加载的内容出来…')
            : p.step === 'files' ? tr('正在下载图片和字体 {done}/{n}', { done: p.done, n: p.total })
            : tr('正在整理网页…');
        },
      });
      if (!r || ac.signal.aborted) return;
      const name = (await lib('article')).safeName(title);
      let saved = null;
      if (begun) {
        status.textContent = tr('正在放进素材库…');
        const parts = [{ path: 'page.html', text: r.html }];
        if (thumb) parts.push({ path: 'thumb.jpg', dataUrl: thumb });
        saved = await toCaptae(begun.session, { title, url: location.href, desc: S2.excerpt(), image: pageImg(), name }, parts).catch(() => null);
      }
      if (ac.signal.aborted) return;
      if (!saved) saveFile(new Blob([r.html], { type: 'text/html;charset=utf-8' }), `${name}.html`);
      el._busy = false;
      el.replaceChildren(...[
        topBar(saved ? tr('已存到素材库') : tr('已存成网页'), { mark: doneMark(true, 18), tone: 'ok', onX: () => dockOut(el) }).el,
        note('ok', 'done', saved
          ? tr('在 Captae 的素材库里，断网也能打开。')
          : tr('「{name}.html」在浏览器的下载文件夹里，断网也能打开。', { name })),
        r.missed ? note('warn', 'alert', tr('有 {n} 个图片或字体太大、取不到，打开时联网才显示。', { n: r.missed })) : null,
        saved ? h('div', { class: 'cx-foot' }, btn(tr('在 Captae 里查看'), () => open({ asset: saved.id }), { primary: true })) : null,
      ].filter(Boolean));
      autoClose(el, 8000);
    } catch (e) {
      dockOut(el);
      if (!ac.signal.aborted) problem(e, savePage);
    } finally {
      pageBusy = false;
    }
  }

  /* ---------------- 复刻整站 ----------------
   * 录制在后台跑（lib/clone.js）：开一个录制窗口，自动打开、滚动网页，把每个请求原样录下来交给 Captae。
   * 这里只管卡片：先问录多少，再显示进度（取消 / 停止并保存），最后「打开」（Captae 在这台电脑上回放，见 crates/captae-core/src/site.rs）和「在 Captae 里查看」。 */
  let cloneEl = null;
  const cloneTitle = () => (document.title || '').replace(/\s+/g, ' ').trim() || pageTitle();
  const sizeOf = b => mbOf(Math.max(b / 1e6, 0.1));
  async function cloneSite() {
    if (cloneEl && cloneEl.isConnected) return;
    const c = await send({ t: 'conn' }).catch(() => null);
    if (!c || c.conn !== 'ok') {
      const code = c && c.conn === 'nohost' ? 'HOST_MISSING' : c && c.conn === 'broken' ? 'HOST_BROKEN' : 'APP_NOT_RUNNING';
      return problem(Object.assign(new Error(code), { code, reason: c && c.reason }), cloneSite);
    }
    const el = cloneEl = card();
    let scope = 'page';
    const seg = h('div', { class: 'cx-seg lead', attrs: { role: 'radiogroup', 'aria-label': tr('录多少') } });
    for (const [k, label] of [['page', tr('只这一页')], ['site', tr('也录链接到的同站网页')]]) {
      seg.append(h('button', { attrs: { type: 'button', role: 'radio', 'aria-checked': String(scope === k) }, data: { k }, on: { click: () => {
        scope = k;
        for (const b of seg.children) b.setAttribute('aria-checked', String(b.dataset.k === k));
      } } }, label));
    }
    const go = btn(tr('开始'), () => start(), { primary: true });
    el.append(
      topBar(tr('复刻整站'), { mark: icon('doc', 18), onX: () => dockOut(el) }).el,
      mediaRow(cloneTitle(), host(location.href), pageImg(), 'doc').el,
      seg,
      note('info', 'info', tr('会开一个新窗口，自动打开、滚动网页，把每个请求原样录下来，录完自己关掉。以后打开时由 Captae 在这台电脑上回放，原网站的代码照样运行。'),
        h('small', { text: tr('录的时候浏览器顶上会出现「正在调试」的提示，录完就消失。同站网页最多录 30 页。') })),
      h('div', { class: 'cx-foot' }, btn(tr('取消'), () => dockOut(el)), go));
    dockIn(el);
    focusIfKey(go);
    async function start() {
      el._busy = true;
      const status = h('span', { text: tr('正在打开录制窗口…') });
      const stop = btn(tr('停止并保存'), () => {
        stop.disabled = true;
        status.textContent = tr('正在保存录到的…');
        send({ t: 'clone-stop', how: 'save' }).catch(() => {});
      });
      const cancel = () => { status.textContent = tr('正在取消…'); send({ t: 'clone-stop', how: 'cancel' }).catch(() => {}); };
      el._status = status;
      el._stop = stop;
      el.replaceChildren(
        topBar(tr('正在复刻整站'), { mark: icon('doc', 18), onX: cancel, xLabel: tr('取消') }).el,
        mediaRow(cloneTitle(), host(location.href), pageImg(), 'doc').el,
        h('div', { class: 'cx-wait' }, spinner(), status),
        h('div', { class: 'cx-foot' }, btn(tr('取消'), cancel), stop));
      try {
        await send({ t: 'clone-start', scope });
      } catch (e) {
        el._busy = false;
        dockOut(el);
        problem(e);
      }
    }
  }
  /** 后台发来的进度和结果。卡片被关掉了也照样告诉一声（录完了、没录成） */
  function cloneUpdate(m) {
    let el = cloneEl && cloneEl.isConnected ? cloneEl : null;
    if (m.t === 'clone-progress') {
      if (el && el._status && !(el._stop && el._stop.disabled)) {
        el._status.textContent = m.verify ? tr('网站要人机验证：在录制窗口里完成验证，Captae 接着录（最多等 2 分钟）。')
          : m.pages > 1
          ? tr('正在录第 {page}/{n} 页 · {files} 个文件 · {size}', { page: m.page, n: m.pages, files: m.files, size: sizeOf(m.bytes) })
          : tr('正在录这一页 · {files} 个文件 · {size}', { files: m.files, size: sizeOf(m.bytes) });
      }
      return;
    }
    if (el) el._busy = false;
    if (m.t === 'clone-cancelled') { if (el) dockOut(el); return; }
    // 录完了、放进素材库没成：录到的留着，给重试
    if (m.t === 'clone-failed' && m.retry) return cloneKept(m, el);
    if (m.t === 'clone-failed') { if (el) dockOut(el); problem(Object.assign(new Error(m.e || tr('没复刻成')), { code: m.code })); return; }
    if (!el) { el = cloneEl = card(); dockIn(el); }
    const openB = btn(tr('打开'), async () => {
      openB.disabled = true;
      try { await send({ t: 'web-open', id: m.id }); } catch (e) { problem(e); } finally { openB.disabled = false; }
    }, { primary: true, label: tr('打开复刻的网站（由 Captae 在这台电脑上回放）') });
    const foot = h('div', { class: 'cx-foot' }, btn(tr('在 Captae 里查看'), () => open({ asset: m.id })), openB);
    el.replaceChildren(...[
      topBar(tr('已复刻到素材库'), { mark: doneMark(true, 18), tone: 'ok', onX: () => dockOut(el) }).el,
      note('ok', 'done', tr('录了 {n} 页、{files} 个文件（{size}），断网也能打开。', { n: m.pages, files: m.files, size: sizeOf(m.bytes) })),
      m.full ? note('warn', 'alert', tr('录到 1 GB 自动停下了，后面的没有录。')) : null,
      foot,
    ].filter(Boolean));
    autoClose(el, 15000);
    // 这台电脑上有 magpie：还能用 AI 把它重写成可改的工程（插件里的 popup/ai.html）
    send({ t: 'magpie' }).then(() => {
      if (!el.isConnected) return;
      foot.prepend(btn(tr('用 AI 复刻…'), () => { dockOut(el); send({ t: 'ai-open', id: m.id }).catch(e => problem(e)); }, { ico: icon('ai', 14), label: tr('用 AI 把它重写成可改的 HTML / CSS 工程（经这台电脑上的 magpie）') }));
    }, () => {});
  }
  /** 录完了、放进素材库没成（录的几分钟里 Captae 退出了、更新重启了，连不上宿主……）：录到的留在暂存里（一天内），
   *  「打开 Captae 并放进素材库」重交一次（Captae 没开就打开它），「不要了」删掉暂存 */
  function cloneKept(m, el) {
    if (!el) { el = cloneEl = card(); dockIn(el); }
    el._busy = false;
    const why = h('span', { text: keptWhy(m) });
    const go = btn(tr('打开 Captae 并放进素材库'), async () => {
      go.disabled = drop.disabled = true;
      go.replaceChildren(spinner(), tr('正在放进素材库…'));
      el._busy = true;
      try {
        const v = await send({ t: 'clone-retry', session: m.retry });
        cloneUpdate({ t: 'clone-done', ...v });
      } catch (e) {
        el._busy = false;
        go.disabled = drop.disabled = false;
        go.textContent = tr('再试一次');
        why.textContent = keptWhy({ e: e.message, code: e.code });
      }
    }, { primary: true });
    const drop = btn(tr('不要了'), () => { send({ t: 'clone-discard', session: m.retry }).catch(() => {}); dockOut(el); });
    el.replaceChildren(
      topBar(tr('还没放进素材库'), { mark: icon('alert', 18), tone: 'warn', onX: () => dockOut(el) }).el,
      mediaRow(cloneTitle(), host(location.href), pageImg(), 'doc').el,
      note('warn', 'alert', why, h('small', { text: tr('录到的 {n} 页、{files} 个文件（{size}）先留在 Captae 的暂存文件夹里，一天内都能放进素材库。', { n: m.pages || 1, files: m.files || 0, size: sizeOf(m.bytes || 0) }) })),
      h('div', { class: 'cx-foot' }, drop, go));
    focusIfKey(go);
  }
  function keptWhy(m) {
    const c = m.code || m.e || '';
    if (/APP_NOT_RUNNING|HOST_GONE/.test(c)) return tr('Captae 在录的时候关掉了。');
    if (/HOST_MISSING|HOST_BROKEN/.test(c)) return tr('连不上 Captae。');
    if (/TIMEOUT/.test(c)) return tr('Captae 很久没把它放进素材库。');
    return m.e || tr('出了点问题');
  }
  /** 录制窗口里：这一页的定格版（lib/snapshot.js，已经滚过一遍了，不再滚）和网页大纲（lib/outline.js，AI 复刻用），写进后台给的暂存文件夹 */
  async function snapForClone(m) {
    // 大纲先做：定格版要取文件、等得久，网页上的动画会接着变
    let outlined = false;
    if (m.outline) {
      try {
        const O = await lib('outline');
        await putParts(m.session, [{ path: m.outline, text: JSON.stringify(O.outline(), (k, x) => (typeof x === 'string' ? x.toWellFormed() : x)) }]);
        outlined = true;
      } catch { /* 这一页没有大纲 */ }
    }
    const S2 = await lib('snapshot');
    const r = await S2.snapshot({
      warm: false,
      fetchData: url => send({ t: 'fetch-data', url }),
      fetchText: url => send({ t: 'fetch-text', url }),
      shot: shotNow,
    });
    if (!r) return { ok: false, outline: outlined };
    await putParts(m.session, [{ path: m.path, text: r.html }]);
    return { ok: true, outline: outlined };
  }

  /* ---------------- 第一次看到按钮时的说明 ---------------- */
  function showIntro(o) {
    if (tip || S.intro) return;
    const el = h('div', { class: 'cx cx-tip cx-glass', attrs: { role: 'note' } },
      h('b', { text: tr('Captae 加的按钮') }),
      tr('点「下载」选清晰度，或者把视频发给 AI 帮你看。'),
      h('div', { class: 'cx-foot' }, btn(tr('知道了'), () => { endIntro(); focusIfKey(o.dl); }, { primary: true })));
    el.addEventListener('pointerdown', stopEv);
    tip = { el, o };
    put(el);
    place();
  }
  function endIntro(silent) {
    if (!tip) return;
    tip.el.remove();
    tip = null;
    if (silent) return;
    S.intro = true;
    send({ t: 'settings', patch: { intro: true } }).catch(() => {});
  }

  /* ---------------- 复制了视频链接 ----------------
   * 复制的那一刻什么都不弹（原来右下角会弹卡片问要不要下载，用户觉得打扰：复制链接多半是要发给别人）。
   * 只告诉 Captae 一声（后台判断是视频链接，经宿主记下什么链接、什么时候）：1 分钟内打开 Captae 时，它在下载页问一句。
   * Captae 开着时它自己看得到剪贴板什么时候变了，这一声是给 Captae 没开的时候用的。
   * 两个来源：copy 事件（选中文字复制、execCommand），和 page-hook.js 转来的 navigator.clipboard.writeText（网站自己的「复制链接」按钮）。
   * 都只认用户自己做的（lib/guard.js）：网页里的脚本自己造一个 copy 事件、自己发一条消息不算。 */
  let lastCopy = { text: '', at: 0 };
  function copied(text) {
    text = (text || '').trim();
    if (!text || text.length > 2048) return;
    if (text === lastCopy.text && Date.now() - lastCopy.at < 2000) return;
    lastCopy = { text, at: Date.now() };
    send({ t: 'copied', text }).catch(() => {});
  }
  document.addEventListener('copy', e => {
    if (!copyEventOk(e)) return;
    const a = document.activeElement;
    const text = a && (a.tagName === 'TEXTAREA' || a.tagName === 'INPUT') && typeof a.selectionStart === 'number'
      ? a.value.slice(a.selectionStart, a.selectionEnd)
      : String(document.getSelection() || '');
    copied(text);
  });
  addEventListener('message', e => {
    if (!copyMessageOk(e, window, navigator.userActivation)) return;
    copied(e.data.text);
  });

  reportPage();
  setTimeout(reportPage, 2500);
  scan();
})();
