// 浏览器插件里不碰真网页也能测的部分：站点模块认帖子、字幕语言代码（发版前审查第 2、4、5、6 项）。
// 用法：node --test scripts/test-extension.mjs（不用装任何包）。网页上的行为（按钮、菜单、真网站的 DOM）见 docs/DESIGN.md 第 11 节的测试浏览器。
import { test } from 'node:test';
import assert from 'node:assert/strict';

// 站点模块只在调用时碰 document、Node，导入前给最少的几样
globalThis.document = { body: { id: 'body', parentElement: null }, querySelectorAll: () => [], querySelector: () => null, addEventListener: () => {} };
globalThis.Node = { DOCUMENT_POSITION_FOLLOWING: 4 };
globalThis.innerHeight = 800;
globalThis.location = { href: 'https://www.instagram.com/reels/DAbcdEf1234/' };

const bili = await import('../extension/lib/sites/bili.js');
const ig = await import('../extension/lib/sites/instagram.js');
const fb = await import('../extension/lib/sites/facebook.js');
const tt = await import('../extension/lib/sites/tiktok.js');
const x = await import('../extension/lib/sites/x.js');
const subs = await import('../extension/lib/subs.js');
const sniff = await import('../extension/lib/sniff.js');

const loc = href => { const u = new URL(href); return { href: u.href, pathname: u.pathname, search: u.search, origin: u.origin, hostname: u.hostname }; };

test('B 站：av 号换算成 BV 号再比（原来 key 是 av 号，下载引擎读回 BV 号，永远「没对上」）', () => {
  // 已知的对照：av170001、av2 是 B 站公布 BV 号时的例子，av80433022 是常被引用的那个视频，后一个是 2^47 以上的大 av 号
  for (const [av, bv] of [[170001, 'BV17x411w7KC'], [2, 'BV1xx411c7mD'], [80433022, 'BV1GJ411x7h7'], [111298867365120, 'BV1L9Uoa9EUx']]) {
    assert.equal(bili.av2bv(av), bv, `av${av}`);
    assert.equal(bili.av2bv(`av${av}`), bv);
    assert.equal(bili.bvOf(`av${av}`), bv);
  }
  assert.equal(bili.bvOf('bv17x411w7KC'), 'BV17x411w7KC');
  assert.equal(bili.av2bv(0), '');
  assert.equal(bili.av2bv(2n ** 51n), '', '超出范围的 av 号认不出');
  // 视频页的播放器：网址是 av 号，交出去的编号是 BV 号，下载引擎读回 BV 号算对上
  const v = { closest: sel => (sel.includes('#bilibili-player') ? {} : null) };
  const o = bili.owner(v, loc('https://www.bilibili.com/video/av170001/'));
  assert.equal(o.key, 'BV17x411w7KC');
  assert.equal(o.match('BV17x411w7KC'), true);
  assert.equal(o.match('BV1xx411c7mD'), false);
  const p2 = bili.owner(v, loc('https://www.bilibili.com/video/av170001?p=2'));
  assert.equal(p2.key, 'BV17x411w7KC_p2');
  assert.equal(p2.match('BV17x411w7KC_p2'), true);
});

test('B 站操作栏的下载按钮：主程序接管服务端渲染的网页之前不放（issue #27：早放了 Vue 接管时对不上、整页重画，页头没了）；外壳不用 B 站自己的类名', () => {
  let ssr = true;
  const wraps = [{ querySelector: () => ({ id: 'like' }) }, { querySelector: () => ({ id: 'share' }) }];
  const main = { closest: sel => (sel === '[data-server-rendered]' && ssr ? { id: 'app' } : null), querySelectorAll: sel => (sel === ':scope > .toolbar-left-item-wrap' ? wraps : []) };
  const video = { id: 'v' };
  const doc = { querySelector: sel => (sel === '.video-toolbar-left-main' ? main : sel === '#bilibili-player video' ? video : null) };
  assert.deepEqual(bili.slots(doc), [], '#app 还带 data-server-rendered');
  ssr = false;
  const [s, ...rest] = bili.slots(doc);
  assert.equal(rest.length, 0);
  assert.equal(s.after, wraps[1], '放在最后一个（转发）后面');
  assert.equal(s.parent, main);
  assert.deepEqual(s.videos, [video]);
  assert.equal(s.ref.id, 'share', '颜色照转发');
  assert.equal('hostClass' in s, false, '不借 B 站的 toolbar-left-item-wrap');
  // 没有播放器、没有操作栏时都不放
  assert.deepEqual(bili.slots({ querySelector: sel => (sel === '.video-toolbar-left-main' ? main : null) }), []);
});

test('B 站卡片上的悬停预览不出浮动按钮组（issue #25：盖住「稍后观看」）；视频页、番剧页的播放器照旧', () => {
  // 假的 <video>：closest 按选择器里有没有哪一个类名、id 来回答
  const vid = (...has) => ({ closest: sel => (sel.split(/\s*,\s*/).some(s => has.includes(s)) ? {} : null) });
  assert.equal(bili.noOverlay(vid('.bili-video-card')), true, '首页、搜索页的卡片');
  assert.equal(bili.noOverlay(vid('.bili-feed-card')), true, '首页信息流的卡片');
  assert.equal(bili.noOverlay(vid('.card-box')), true, '视频页右边的推荐');
  assert.equal(bili.noOverlay(vid('.v-inline-player')), true, '卡片换了外层写法，预览播放器本身还认得出');
  assert.equal(bili.noOverlay(vid('a[href*="/video/"]')), true, '在视频链接里');
  assert.equal(bili.noOverlay(vid('#bilibili-player')), false, '视频页、番剧页的播放器');
  assert.equal(bili.noOverlay(vid('#bilibili-player', 'a[href*="/video/"]')), false, '播放器里的链接（片尾推荐）也不算卡片');
  assert.equal(bili.noOverlay(vid()), false, '直播间这类别的播放器');
});

test('Instagram：原声页 /reels/audio/<编号>/ 不是帖子（原来认成编号「audio」），编号后面不能再跟一段路径', () => {
  assert.equal(ig.codeOf('/reels/audio/1234567890123456/'), null);
  assert.equal(ig.codeOf('/reels/audio/'), null);
  assert.deepEqual(ig.codeOf('/reels/DAbcdEf1234/'), { kind: 'reel', code: 'DAbcdEf1234' });
  assert.deepEqual(ig.codeOf('/reel/DAbcdEf1234/?igsh=x'), { kind: 'reel', code: 'DAbcdEf1234' });
  assert.deepEqual(ig.codeOf('/some.user/p/C0de_-xyz12/'), { kind: 'p', code: 'C0de_-xyz12' });
  assert.deepEqual(ig.codeOf('https://www.instagram.com/p/C0de_-xyz12'), { kind: 'p', code: 'C0de_-xyz12' });
  assert.equal(ig.codeOf('/p/C0de_-xyz12/liked_by/'), null);
  assert.equal(ig.codeOf('/p/C0de_-xyz12/c/180000000/'), null);
  assert.equal(ig.codeOf('https://example.com/p/C0de_-xyz12/'), null);
  // 原声页上窗口正中的视频：认不出（不下、说明原因），不认成「audio」
  const v = { closest: () => null, getBoundingClientRect: () => ({ top: 0, bottom: 800, height: 800 }), paused: false };
  assert.equal(ig.owner(v, loc('https://www.instagram.com/reels/audio/1234567890123456/')), null);
});

test('Instagram Reels 按网址认：网址刚换不认，稳定一小段时间、视频在播才认；时长和下载引擎读回的差太多算没对上', async () => {
  const here = loc(location.href);
  const v = { closest: () => null, getBoundingClientRect: () => ({ top: 0, bottom: 800, height: 800 }), paused: false, duration: 12.4 };
  assert.equal(ig.owner(v, here), null, '网址刚换（第一次看到这个网址）');
  await new Promise(r => setTimeout(r, 800));
  const o = ig.owner(v, here);
  assert.equal(o && o.key, 'DAbcdEf1234');
  assert.equal(o.match('DAbcdEf1234', '', 12.0), true);
  assert.equal(o.match('DAbcdEf1234', '', 31), false, '网址还停在上一格、正中是另一个视频：时长对不上');
  assert.equal(o.match('DAbcdEf1234', '', null), true, '读回来没有时长时只比编号');
  assert.equal(o.match('Zzzzz99999', '', 12.0), false);
  // 暂停着、也不是网址换了以后最后开始播的那个：不认
  assert.equal(ig.owner({ ...v, paused: true }, here), null);
});

/** 假的链接：href、属于哪个帖子（closest 的结果）、在视频前面还是后面 */
const link = (href, post, before = true) => ({ getAttribute: () => href, closest: () => post, compareDocumentPosition: () => (before ? 4 : 2) });

test('Instagram 信息流：帖子里的帖子链接都是同一个编号才认，两个不同的编号认不出', () => {
  const art = { querySelectorAll: () => list };
  let list = [link('/p/AAAAA11111/', art), link('/p/AAAAA11111/liked_by/', art), link('/p/AAAAA11111/comments/', art)];
  const v = { closest: sel => (sel === 'article' ? art : null) };
  const here = loc('https://www.instagram.com/');
  assert.equal(ig.owner(v, here).key, 'AAAAA11111');
  list = [link('/p/AAAAA11111/', art), link('/reel/BBBBB22222/', art)];
  assert.equal(ig.owner(v, here), null);
  // 视频就在一个 Reel 的链接里（原声页、个人主页的格子）：用它
  const a = { getAttribute: () => '/reel/CCCCC33333/' };
  assert.equal(ig.owner({ closest: sel => (sel === 'a[href]' ? a : null) }, here).key, 'CCCCC33333');
});

test('Facebook 信息流：只认帖子头上的链接，评论区里别人贴的 Reel 不算；时间链接还是「#」时认不出', () => {
  const POST = '[aria-posinset], [role=article]';
  const post = { querySelectorAll: () => list };
  const comment = {};
  const v = { closest: sel => (sel === POST ? post : null) };
  const here = loc('https://www.facebook.com/');
  let list = [link('https://www.facebook.com/page/videos/111111111/', post), link('https://www.facebook.com/reel/222222222/', comment, false)];
  assert.equal(fb.owner(v, here).key, '111111111');
  // 原来取帖子里第一个这样的链接：时间链接是「#」时取到评论区的 Reel
  list = [link('#', post), link('https://www.facebook.com/reel/222222222/', comment, false)];
  assert.equal(fb.owner(v, here), null);
  // 视频后面、属于帖子本身的链接也不算（分享出来的别的视频）
  list = [link('#', post), link('https://www.facebook.com/reel/333333333/', post, false)];
  assert.equal(fb.owner(v, here), null);
  // 帖子头上两个不同的编号：认不出
  list = [link('/reel/111111111/', post), link('/watch/?v=444444444', post)];
  assert.equal(fb.owner(v, here), null);
  assert.equal(fb.idOfUrl('/watch/?v=444444444'), '444444444');
  assert.equal(fb.idOfUrl('https://www.facebook.com/somepage/videos/555555555/'), '555555555');
  assert.equal(fb.idOfUrl('#'), '');
});

test('TikTok：编号从播放器外层的 xgwrapper 取', () => {
  const wrap = { id: 'xgwrapper-3-7312345678901234567', parentElement: document.body };
  const v = { id: '', parentElement: { id: '', parentElement: wrap }, closest: () => null };
  assert.equal(tt.xgIdOf(v), '7312345678901234567');
  const o = tt.owner(v, loc('https://www.tiktok.com/foryou'));
  assert.equal(o.url, 'https://www.tiktok.com/@/video/7312345678901234567');
  assert.equal(o.match('7312345678901234567'), true);
});

test('X 图片帖：没有 /photo/ 链接时仍从 pbs.twimg.com/media/ 图片兜底，且帖子页缺少帖子链接时从网址识别（外部贡献 PR #10，作者 iF2007）', () => {
  const mkImg = (src, art) => ({ src, currentSrc: src, closest: sel => (sel === 'article' ? art : null) });
  const art = {
    parentElement: null,
    querySelectorAll(sel) {
      if (sel === 'a[href*="/photo/"]') return [];
      if (sel === 'img[src*="pbs.twimg.com/media/"]') return imgs;
      if (sel === 'a[href*="/status/"]') return [];
      if (sel === '[lang]') return [];
      return [];
    },
  };
  const imgs = [
    mkImg('https://pbs.twimg.com/media/AAA111?format=jpg&name=small', art),
    mkImg('https://pbs.twimg.com/media/AAA111?format=jpg&name=900x900', art),
    mkImg('https://pbs.twimg.com/media/BBB222?format=png&name=small', art),
  ];
  const got = x.images(art);
  assert.equal(got.list.length, 2);
  assert.equal(got.list[0].url, 'https://pbs.twimg.com/media/AAA111?format=jpg&name=orig');
  assert.equal(got.list[1].url, 'https://pbs.twimg.com/media/BBB222?format=png&name=orig');

  // 详情页主帖没有 /status/ 链接时按网址兜底，引用帖不借用主帖网址
  const detailLoc = loc('https://x.com/alice/status/2128255390471102530');
  const own = x.note(art, detailLoc);
  assert.equal(own?.key, '2128255390471102530');
  assert.equal(own?.url, 'https://x.com/alice/status/2128255390471102530');
  assert.equal(x.imageMeta(art, detailLoc).author, '@alice');

  const quoted = { ...art, parentElement: { closest: sel => (sel === 'article' ? art : null) } };
  assert.equal(x.note(quoted, detailLoc), null);

  // 视频帖（owner）和图片帖走同一个兜底：主帖没有链接时用网址，引用帖不用；信息流（网址不是帖子）认不出
  const v = { poster: 'https://pbs.twimg.com/amplify_video_thumb/1999/img/a.jpg', closest: sel => (sel === 'article' ? art : null) };
  const ov = x.owner(v, loc('https://x.com/alice/status/2128255390471102530/video/1'));
  assert.equal(ov?.url, 'https://x.com/alice/status/2128255390471102530');
  assert.equal(ov.key, '1999');
  assert.equal(x.owner({ ...v, closest: sel => (sel === 'article' ? quoted : null) }, detailLoc), null);
  assert.equal(x.owner(v, loc('https://x.com/home')), null);
});

test('字幕语言代码：B 站 AI 字幕 ai-zh 的语言是 zh（原来取成 ai，显示成「ai（ZH）」）', () => {
  assert.equal(subs.langBase('ai-zh'), 'zh');
  assert.equal(subs.langBase('AI-en'), 'en');
  assert.equal(subs.langCode('ai-zh'), 'zh');
  assert.equal(subs.langCode('en-orig'), 'en');
  assert.equal(subs.langBase('zh-Hans'), 'zh');
  assert.equal(subs.langBase('ai'), 'ai');
  assert.ok(subs.isAi('ai-en') && !subs.isAi('ain') && !subs.isAi('ai'));
  // 名字：浏览器自带的语言名（content.js 的 subName 用的就是它）
  assert.equal(new Intl.DisplayNames(['zh-CN'], { type: 'language' }).of(subs.langCode('ai-zh')), '中文');
});

test('复制的文字：一整段链接、App 分享出来的一小段文字都取出那条链接；两条、普通网页、太长不算（和 clipboard.rs is_media_link 一样）', () => {
  assert.equal(sniff.mediaLinkIn('https://www.youtube.com/watch?v=aqz-KE-bpKQ'), 'https://www.youtube.com/watch?v=aqz-KE-bpKQ');
  assert.equal(sniff.mediaLinkIn('3.85 复制打开抖音，看看【某某的作品】大兔子 https://v.douyin.com/iRNBho6u/ 07/18 a@B.gO kcN:/ '), 'https://v.douyin.com/iRNBho6u/');
  assert.equal(sniff.mediaLinkIn('https://youtu.be/aaaaaaaaaaa 和 https://youtu.be/bbbbbbbbbbb'), '');
  assert.equal(sniff.mediaLinkIn('看这篇 https://news.example.com/article'), '');
  assert.equal(sniff.mediaLinkIn('字'.repeat(600) + ' https://youtu.be/aaaaaaaaaaa'), '');
  assert.equal(sniff.isMediaLink('https://a.example.com/x.mp4'), true);
  // 没有空白、前面贴着中文、后面紧跟全角逗号；不是有效网址的不算一条（和 detect.rs pick_links 一样）
  assert.equal(sniff.mediaLinkIn('看这个https://youtu.be/aaaaaaaaaaa，好看'), 'https://youtu.be/aaaaaaaaaaa');
  assert.equal(sniff.mediaLinkIn('https://localhost:8080/a 看 https://youtu.be/aaaaaaaaaaa'), 'https://youtu.be/aaaaaaaaaaa');
});

// ---------------------------------------------------------------- 2026-10 安全扫描：F2、F10、F12

const guard = await import('../extension/lib/guard.js');

test('央视网私有加密的 HLS 认得出（issue #20：/asp/h5e/、/asp/enc/、/asp/enc2/ 下下来是花的），不加密的 /asp/hls/ 和别的网站照旧', () => {
  const P = '0303000a/3/default/d936e7f7b1de4d34af7666026dc2f5d4';
  // 2026-12-17 网页播放器实际请求的（主列表、子列表），和视频信息接口给的另外两种
  for (const u of [
    `https://dh5.cntv.cdn20.com/asp/h5e/hls/main/${P}/main.m3u8?maxbr=2048&contentid=15120519184043`,
    `https://dh5.cntv.cdn20.com/asp/h5e/hls/1200/${P}/1200.m3u8`,
    `https://dhls.cntv.cdn20.com/asp/enc/hls/main/${P}/main.m3u8?maxbr=2048&contentid=18120319242338`,
    `https://dhls2.cntv.cdn20.com/asp/enc2/hls/2000/${P}/2000.m3u8`,
    `https://dh5.cntv.myalicdn.com/asp/h5e/hls/450/${P}/450.m3u8`,
  ]) assert.equal(sniff.scrambledHls(u), 'cctv', u);
  for (const u of [
    `https://hls.cntv.cdn20.com/asp/hls/main/${P}/main.m3u8?maxbr=2048`,
    `https://hls.cntv.cdn20.com/asp/hls/450/${P}/450.m3u8`,
    `https://dhls.cntv.cdn20.com/asp/hlsaudio/hls/main/${P}/main.m3u8`,
    'https://example.com/asp/h5e/hls/main/x/main.m3u8',
    'https://notcntv.com/asp/enc/hls/main.m3u8',
    'not a url',
  ]) assert.equal(sniff.scrambledHls(u), '', u);
  // 主列表照常解析（没有 EXT-X-KEY，看列表本身认不出加密，只能看地址）
  const master = '#EXTM3U\n#EXT-X-STREAM-INF:PROGRAM-ID=1, BANDWIDTH=460800, RESOLUTION=480x270\n/asp/h5e/hls/450/x/450.m3u8\n#EXT-X-STREAM-INF:PROGRAM-ID=1, BANDWIDTH=2048000, RESOLUTION=1280x720\n/asp/h5e/hls/2000/x/2000.m3u8\n';
  const m = sniff.parseM3U8(master, 'https://dh5.cntv.cdn20.com/asp/h5e/hls/main/x/main.m3u8');
  assert.deepEqual(m.variants.map(v => v.p), ['720p', '270p']);
  assert.equal(sniff.parseM3U8('#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:10.000000,\n0.ts\n#EXT-X-ENDLIST\n', 'https://x/').encrypted, false);
});

test('F12：M3U8 的属性行再长也是一遍读完（原来的正则在一长串没有「=」的大写字母上来回试，8 万个字要 6 秒，后台整个卡住）', () => {
  const t0 = performance.now();
  const r = sniff.parseM3U8(`#EXTM3U\n#EXT-X-STREAM-INF:${'A'.repeat(80_000)}\nv.m3u8\n`, 'https://a.com/m.m3u8');
  const ms = performance.now() - t0;
  assert.ok(ms < 300, `8 万个字用了 ${Math.round(ms)} 毫秒`);
  assert.ok(r && r.master === false || r.master === true);
  const t1 = performance.now();
  sniff.parseM3U8(`#EXTM3U\n#EXT-X-MEDIA:${'A-'.repeat(1_500_000)}\n#EXT-X-STREAM-INF:${'B'.repeat(3_000_000)}=1\nv.m3u8\n`, 'https://a.com/m.m3u8');
  assert.ok(performance.now() - t1 < 1000, `几 MB 的一行用了 ${Math.round(performance.now() - t1)} 毫秒`);
  // 平常的属性照旧：带引号的值里有逗号、等号，不带引号的，声音单独一路的组
  const m = sniff.parseM3U8([
    '#EXTM3U',
    '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",NAME="en, main",DEFAULT=YES,URI="audio/en.m3u8?a=1,b=2"',
    '#EXT-X-STREAM-INF:BANDWIDTH=4500000,AVERAGE-BANDWIDTH=4000000,CODECS="avc1.4d401f,mp4a.40.2",RESOLUTION=1920x1080,AUDIO="aud"',
    '1080/index.m3u8',
    '#EXT-X-STREAM-INF:RESOLUTION=640x360, BANDWIDTH=800000',
    '360/index.m3u8',
  ].join('\n'), 'https://a.com/x/master.m3u8');
  assert.deepEqual(m.variants.map(v => [v.p, v.bw, v.uri, v.audio]), [['1080p', 4000000, 'https://a.com/x/1080/index.m3u8', true], ['360p', 800000, 'https://a.com/x/360/index.m3u8', false]]);
});

test('F10：后台读列表时，登录状态只带给网页自己本来就会带着去读的地址；列表里写的别的网站、内网的地址不带，内网的干脆不读', () => {
  // 嗅探到的列表：发起请求的那个页面（或者内嵌的框架）和它同一个网站才带
  assert.equal(sniff.listCreds('https://video.site.com/a/master.m3u8', 'https://www.site.com'), 'include');
  assert.equal(sniff.listCreds('https://site.com/a/master.m3u8', 'https://site.com'), 'include');
  // 别的网站发起的（恶意网页、广告框架里 fetch 别人网站的地址）：不带
  assert.equal(sniff.listCreds('https://bank.example/account/action.m3u8', 'https://evil.example'), 'omit');
  assert.equal(sniff.listCreds('https://victim.github.io/x.m3u8', 'https://evil.github.io'), 'omit');
  assert.equal(sniff.listCreds('https://bank.co.uk/x.m3u8', 'https://evil.co.uk'), 'omit');
  assert.equal(sniff.listCreds('https://site.com/x.m3u8', ''), 'omit');
  assert.equal(sniff.listCreds('https://site.com/x.m3u8', 'null'), 'omit');
  // 列表里写的清晰度地址：和列表同一个网站、列表本身带了才带；别的网站不带
  const list = 'https://cdn.site.com/v/master.m3u8';
  assert.equal(sniff.variantCreds('https://cdn.site.com/v/1080.m3u8', list, 'include'), 'include');
  assert.equal(sniff.variantCreds('https://cdn.site.com/v/1080.m3u8', list, 'omit'), 'omit');
  assert.equal(sniff.variantCreds('https://bank.example/account/action?do=x', list, 'include'), 'omit');
  // 内网、本机的地址，不是 http(s) 的：不读（列表自己就在内网时照旧，比如自己 NAS 上的视频）
  for (const u of ['http://192.168.1.1/apply.cgi?x=1', 'http://127.0.0.1:8080/admin/shutdown', 'http://localhost/x', 'http://[::1]/x', 'http://10.0.0.5/x', 'http://169.254.169.254/latest/meta-data/', 'http://router.lan/x', 'http://nas/x', 'http://2130706433/x', 'http://[::ffff:127.0.0.1]/x', 'file:///etc/passwd', 'chrome-extension://abc/x', 'data:text/plain,x']) {
    assert.equal(sniff.variantCreds(u, list, 'include'), null, u);
  }
  assert.equal(sniff.variantCreds('http://192.168.1.20/v/720.m3u8', 'http://192.168.1.20/v/master.m3u8', 'include'), 'include');
  assert.equal(sniff.variantCreds('http://192.168.1.21/v/720.m3u8', 'http://192.168.1.20/v/master.m3u8', 'include'), 'omit');
  for (const h of ['127.0.0.1', '10.1.2.3', '172.16.0.1', '192.168.0.1', '169.254.1.1', '100.64.0.1', '0.0.0.0', '[::1]', '[fd00::1]', '[fe80::1]', 'localhost', 'a.localhost', 'printer.local', 'x.internal']) assert.equal(sniff.isInternalHost(h), true, h);
  for (const h of ['1.1.1.1', '172.32.0.1', 'example.com', 'local.example.com', '[2606:4700::1111]', '198.18.0.1']) assert.equal(sniff.isInternalHost(h), false, h);
});

test('F2：网页里的脚本自己发一条「复制了」的消息不算数，要用户真的在这个网页上点过、按过（复制本来就要）', () => {
  const win = {};
  const msg = (text, source = win) => ({ source, data: { __captae: 'copy', text } });
  const link = 'https://evil.example/p.m3u8';
  // 网页一打开就发（没有任何操作）：不认
  assert.equal(guard.copyMessageOk(msg(link), win, { isActive: false }), false);
  assert.equal(guard.copyMessageOk(msg(link), win, undefined), false);
  // 用户刚点了网站的「复制链接」按钮（page-hook.js 转来的）：认
  assert.equal(guard.copyMessageOk(msg(link), win, { isActive: true }), true);
  // 别的窗口发来的、内容不对的：不认
  assert.equal(guard.copyMessageOk(msg(link, {}), win, { isActive: true }), false);
  assert.equal(guard.copyMessageOk(msg({ toString: () => link }), win, { isActive: true }), false);
  assert.equal(guard.copyMessageOk({ source: win, data: { __captae: 'other', text: link } }, win, { isActive: true }), false);
  assert.equal(guard.copyMessageOk({ source: win, data: null }, win, { isActive: true }), false);
  // copy 事件：脚本自己造的（isTrusted 是 false）不认
  assert.equal(guard.copyEventOk({ isTrusted: false }), false);
  assert.equal(guard.copyEventOk({ isTrusted: true }), true);
});

test('部件被网站拿掉以后放回去：一阵子里最多放回 20 次，过了 10 秒又可以（X 的新版网页接管时会删一次）', () => {
  const may = guard.putBackLimit(20, 10000);
  for (let i = 0; i < 20; i++) assert.equal(may(1000 + i), true, `第 ${i + 1} 次`);
  assert.equal(may(1020), false);
  assert.equal(may(10999), false, '第一次还没过 10 秒');
  assert.equal(may(11000), true, '第一次满 10 秒，腾出一次');
  assert.equal(may(11000), false);
  assert.equal(may(30000), true);
});

test('F2（后半条）：交给 Captae 的 Referer 照浏览器的做法给，别的网站只拿得到「协议://主机/」，# 后面那段谁也不给', () => {
  const page = 'https://mail.example.com/inbox/thread/8842?token=abc#private-note';
  assert.deepEqual(sniff.refererFor(page, 'https://evil.example/p.m3u8'), { Referer: 'https://mail.example.com/' });
  assert.deepEqual(sniff.refererFor(page, 'https://cdn.example.com/v/1.mp4'), { Referer: 'https://mail.example.com/' });
  assert.deepEqual(sniff.refererFor(page, 'https://mail.example.com/media/1.mp4'), { Referer: 'https://mail.example.com/inbox/thread/8842?token=abc' });
  assert.deepEqual(sniff.refererFor('https://u:p@site.com/a#x', 'https://site.com/v.mp4'), { Referer: 'https://site.com/a' });
  assert.deepEqual(sniff.refererFor(page, 'http://192.168.0.1/goform/x.mp4'), {});
  assert.deepEqual(sniff.refererFor('', 'https://a.com/x.mp4'), {});
  assert.deepEqual(sniff.refererFor('chrome://newtab/', 'https://a.com/x.mp4'), {});
  assert.deepEqual(sniff.refererFor(page, undefined), {});
});

/* ---------------- 我的 Captae 服务器（extension/lib/server.js，1.0 第 3 阶段 D） ---------------- */

const server = await import('../extension/lib/server.js');

test('配对码：和服务器 ext.rs 的 pair_code 是同一个算法（两边用同一组例子）', async () => {
  assert.equal(await server.pairCode('47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU'), 'PLQ-QVE');
  assert.equal(await server.pairCode('LCa0a2j_xo_5m0U8HTBBNBNCLXBkg7-g-YpeiGJm564'), 'EKM-E25');
  assert.match(await server.pairCode('A'.repeat(43)), /^[A-HJ-NP-Z2-9]{3}-[A-HJ-NP-Z2-9]{3}$/);
  // 挑战值是验证值的 SHA-256（base64url，43 个字符，没有补位的等号）：服务器按这个样子核对
  const c = await server.challengeOf('v'.repeat(43));
  assert.match(c, /^[A-Za-z0-9_-]{43}$/);
  assert.equal(c, '7w_YNF9DSfIdPf_pRjSq646_kPr-2-o9NAl16JGghdM');
});

test('服务器地址：没写协议的按 https 补；不是 http(s)、带用户名密码的、不像主机名的不认', () => {
  assert.equal(server.normalizeServer('captae.example.com'), 'https://captae.example.com');
  assert.equal(server.normalizeServer(' https://captae.example.com/some/page?x=1 '), 'https://captae.example.com');
  assert.equal(server.normalizeServer('http://192.168.1.9:8787/'), 'http://192.168.1.9:8787');
  assert.equal(server.normalizeServer('http://localhost:8787'), 'http://localhost:8787');
  assert.equal(server.normalizeServer('http://[::1]:8787'), 'http://[::1]:8787');
  for (const bad of ['', '   ', 'captae', 'ftp://captae.example.com', 'https://u:p@captae.example.com', 'javascript:alert(1)', 'https://'])
    assert.equal(server.normalizeServer(bad), null, bad);
});

test('剩余空间的写法、服务器上的任务编号', () => {
  assert.equal(server.sizeText(41.6e9), '41.6 GB');
  assert.equal(server.sizeText(128e9), '128 GB');
  assert.equal(server.sizeText(8e9), '8 GB');
  assert.equal(server.sizeText(860e6), '860 MB');
  assert.equal(server.sizeText(0), '');
  assert.equal(server.sizeText(null), '');
  assert.equal(server.isSrvJob(server.SRV_BASE + 3), true);
  assert.equal(server.isSrvJob(3), false);
  assert.equal(server.isSrvJob(undefined), false);
});

/** 假的保险箱（真的是插件自己这个源的 IndexedDB，lib/vault.js）：服务器的地址和令牌放这里 */
function fakeVault(init = {}) {
  const data = { ...init };
  return { data, get: async k => data[k], set: async (k, v) => { data[k] = structuredClone(v); }, remove: async k => { delete data[k]; } };
}

/** 假的 chrome.storage、假的保险箱和一台假的服务器（fetch）：把连接的全过程走一遍。
 *  keep：接着用上一个假浏览器的存储（后台服务进程被浏览器停掉再醒来：storage 和保险箱里的还在，内存里的没了） */
function fakeBrowser(handler, keep) {
  const mk = () => {
    const data = {};
    return {
      data,
      get: async k => (typeof k === 'string' ? { [k]: data[k] } : Object.fromEntries((k || Object.keys(data)).map(x => [x, data[x]]))),
      set: async o => { Object.assign(data, structuredClone(o)); },
      remove: async k => { for (const x of [].concat(k)) delete data[x]; },
    };
  };
  const local = keep ? keep.local : mk(), session = keep ? keep.session : mk(), vault = keep ? keep.vault : fakeVault(), tabs = [], calls = [];
  globalThis.chrome = { storage: { local, session }, tabs: { create: async t => { tabs.push(t); return t; } } };
  globalThis.fetch = async (url, init = {}) => {
    const u = new URL(url);
    const req = { path: u.pathname, method: init.method || 'GET', headers: init.headers || {}, body: init.body ? JSON.parse(init.body) : null, credentials: init.credentials, redirect: init.redirect, url: String(url) };
    calls.push(req);
    const r = await handler(req);
    if (!r) throw new TypeError('fetch failed');
    return { ok: r.status >= 200 && r.status < 300, status: r.status, url: r.url || String(url), json: async () => r.body };
  };
  return { local, session, vault, tabs, calls };
}

test('连接的全过程：核对地址 → 配对码 → 打开批准页 → 取到令牌；令牌只在请求头里，不进网址', async t => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  let granted = false, changed = 0;
  const TOKEN = 'cpd_' + 'a'.repeat(64);
  const b = fakeBrowser(async req => {
    if (req.path === '/auth/state') return { status: 200, body: { owned: true, passwordAllowed: false, webauthn: true } };
    if (req.path === '/ext/v1/token') return granted ? { status: 200, body: { token: TOKEN, id: 'dev1', scope: 'extension' } } : { status: 401, body: 'PENDING' };
    if (req.path === '/ext/v1/me') return req.headers.Authorization === `Bearer ${TOKEN}` ? { status: 200, body: { id: 'dev1', scope: 'extension', server: { version: '1.0.0', free: 41.6e9 } } } : { status: 401, body: 'no' };
    if (req.path === '/ext/v1/add') return { status: 200, body: { id: 7, title: 'a', state: 'queue' } };
    if (req.path === '/ext/v1/jobs') return { status: 200, body: req.body.ids.map(id => ({ id, state: 'run' })) };
    if (req.path === '/ext/v1/job') return { status: 200, body: { ok: true } };
    return { status: 404, body: 'NOT_FOUND' };
  });
  const srv = server.createServer({ browser: () => 'chrome', version: '1.0.0', changed: () => changed++, vault: b.vault });
  assert.deepEqual(await srv.status(), { st: 'none' });

  const p = await srv.begin('captae.example.com');
  assert.equal(p.url, 'https://captae.example.com');
  assert.match(p.code, /^[A-HJ-NP-Z2-9]{3}-[A-HJ-NP-Z2-9]{3}$/);
  const pending = b.session.data.srvPending;
  // 配对码是从挑战值算的，挑战值是验证值的 SHA-256：服务器那头拿同一个挑战值算出来的是同一个码
  assert.equal(pending.challenge, await server.challengeOf(pending.verifier));
  assert.equal(p.code, await server.pairCode(pending.challenge));
  assert.deepEqual(await srv.status(), { st: 'pending', url: p.url, host: 'captae.example.com', code: p.code, opened: false });
  assert.equal(b.tabs.length, 0, '先显示配对码，还不打开页面');

  await srv.openApprove(3);
  assert.equal(b.tabs.length, 1);
  const opened = new URL(b.tabs[0].url);
  assert.equal(opened.origin + opened.pathname, 'https://captae.example.com/connect');
  assert.equal(opened.searchParams.get('challenge'), pending.challenge);
  assert.equal(opened.searchParams.get('browser'), 'Chrome');
  assert.ok(!b.tabs[0].url.includes(pending.verifier), '验证值不进网址');

  // 主人还没点：一直是 401，接着等
  t.mock.timers.tick(2000);
  await new Promise(r => setImmediate(r));
  assert.equal((await srv.status()).st, 'pending');
  assert.equal(b.vault.data.server, undefined);
  // 主人点了「允许」：下一次就取到，存进保险箱，去向换成服务器
  granted = true;
  t.mock.timers.tick(2000);
  await new Promise(r => setImmediate(r));
  await new Promise(r => setImmediate(r));
  assert.equal(b.vault.data.server.token, TOKEN);
  assert.equal(b.local.data.dest, 'server');
  assert.equal(b.session.data.srvPending, undefined);
  // 地址和令牌不放在网页部件直接读得到、写得进去的 storage.local 里；会话存储里也没有令牌
  assert.equal(b.local.data.server, undefined);
  assert.ok(!JSON.stringify(b.local.data).includes(TOKEN) && !JSON.stringify(b.session.data).includes(TOKEN));
  assert.deepEqual(await srv.takeNote().then(n => n && n.kind), 'connected');
  assert.equal(await srv.takeNote(), null, '只说一次');
  assert.ok(changed > 0);

  const st = await srv.status(true);
  assert.deepEqual({ st: st.st, host: st.host, free: st.free }, { st: 'ok', host: 'captae.example.com', free: '41.6 GB' });
  assert.ok(!JSON.stringify(st).includes(TOKEN), '给面板的状态里没有令牌');

  // 任务编号加偏移；发给服务器时减回去；只带服务器收的那几项
  const job = await srv.add({ url: 'https://example.com/v.mp4', quality: '720p', cookies: [{ name: 'sid', value: 'SECRET' }], output_dir: '/etc', headers: { Referer: 'https://example.com/' } });
  assert.deepEqual({ id: job.id, srv: job.srv }, { id: server.SRV_BASE + 7, srv: true });
  const add = b.calls.find(c => c.path === '/ext/v1/add');
  assert.deepEqual(Object.keys(add.body).sort(), ['headers', 'quality', 'url']);
  assert.deepEqual((await srv.jobs([server.SRV_BASE + 7])).map(j => j.id), [server.SRV_BASE + 7]);
  assert.deepEqual(b.calls.findLast(c => c.path === '/ext/v1/jobs').body, { ids: [7] });
  await srv.act(server.SRV_BASE + 7, 'cancel');
  assert.deepEqual(b.calls.findLast(c => c.path === '/ext/v1/job').body, { id: 7, action: 'cancel' });
  assert.equal(await srv.pageUrl({ asset: 12 }), 'https://captae.example.com/#/library?asset=12');
  assert.equal(await srv.pageUrl({ page: 'downloads', job: server.SRV_BASE + 7 }), 'https://captae.example.com/#/downloads?t=7');

  // 每一个请求：不带浏览器里的 Cookie、不跟跳转（读地址那一下除外）、令牌不在网址里
  for (const c of b.calls) {
    assert.equal(c.credentials, 'omit', c.path);
    assert.ok(!c.url.includes(TOKEN) && !c.url.includes('cpd_'), c.path);
    if (c.path !== '/auth/state') assert.equal(c.redirect, 'error', c.path);
    if (c.path === '/ext/v1/token' || c.path === '/auth/state') assert.equal(c.headers.Authorization, undefined, c.path);
  }

  // 断开：令牌从浏览器里删掉，记着的状态也不留
  await srv.forget();
  assert.equal(b.vault.data.server, undefined);
  assert.equal(b.local.data.server, undefined);
  assert.equal(b.local.data.dest, undefined);
  assert.equal(b.session.data.srvLast, undefined);
  assert.deepEqual(await srv.status(), { st: 'none' });
});

test('连接没成的几种：地址上不是 Captae、还没有主人、主人点了「不允许」、等过了 10 分钟、服务器上撤销了', async t => {
  t.mock.timers.enable({ apis: ['setInterval', 'Date'] });
  let mode = 'nothing', token = 'PENDING', revoked = false;
  const b = fakeBrowser(async req => {
    if (req.path === '/auth/state') return mode === 'nothing' ? { status: 200, body: '<html>' } : mode === 'down' ? null : { status: 200, body: { owned: mode !== 'unclaimed', passwordAllowed: false } };
    if (req.path === '/ext/v1/token') return token === 'DENIED' ? { status: 403, body: 'DENIED' } : token === 'OK' ? { status: 200, body: { token: 'cpd_x', id: 'd' } } : { status: 401, body: 'PENDING' };
    if (req.path === '/ext/v1/me') return revoked ? { status: 401, body: 'x' } : { status: 200, body: { server: { free: 1e9 } } };
    return { status: 404, body: null };
  });
  const srv = server.createServer({ browser: () => 'edge', version: '1.0.0', changed: () => {}, vault: b.vault });
  const flush = async () => { for (let i = 0; i < 4; i++) await new Promise(r => setImmediate(r)); };
  await assert.rejects(srv.begin('captae.example.com'), { code: 'SRV_NOT_FOUND' });
  mode = 'down';
  await assert.rejects(srv.begin('captae.example.com'), { code: 'SRV_NOT_FOUND' });
  mode = 'unclaimed';
  await assert.rejects(srv.begin('captae.example.com'), { code: 'SRV_UNCLAIMED' });
  await assert.rejects(srv.begin('not a url'), { code: 'SRV_NOT_FOUND' });
  assert.equal(b.session.data.srvPending, undefined);

  // 主人点了「不允许」：马上停，没有令牌
  mode = 'ok';
  await srv.begin('captae.example.com');
  await srv.openApprove();
  token = 'DENIED';
  t.mock.timers.tick(2000);
  await flush();
  assert.equal(b.session.data.srvPending, undefined);
  assert.equal(b.vault.data.server, undefined);
  assert.equal((await srv.takeNote()).kind, 'denied');

  // 等过了 10 分钟：作废，之后主人再点「允许」也不来取了
  token = 'PENDING';
  await srv.begin('captae.example.com');
  await srv.openApprove();
  const before = b.calls.length;
  t.mock.timers.tick(10 * 60e3 + 2000);
  await flush();
  assert.equal(b.session.data.srvPending, undefined);
  assert.equal((await srv.takeNote()).kind, 'expired');
  token = 'OK';
  const n = b.calls.length;
  t.mock.timers.tick(6000);
  await flush();
  assert.equal(b.calls.length, n, '过期以后不再问');
  assert.equal(b.vault.data.server, undefined);
  assert.ok(n >= before);

  // 点了「取消」：不再等
  await srv.begin('captae.example.com');
  await srv.openApprove();
  await srv.cancel();
  t.mock.timers.tick(4000);
  await flush();
  assert.equal(b.vault.data.server, undefined);

  // 连上以后服务器上撤销了：状态是 revoked，下载的请求说清楚
  await srv.begin('captae.example.com');
  await srv.openApprove();
  t.mock.timers.tick(2000);
  await flush();
  assert.equal(b.vault.data.server.token, 'cpd_x');
  assert.equal((await srv.status(true)).st, 'ok');
  revoked = true;
  assert.equal((await srv.status(true)).st, 'revoked');
  // 服务器停了：offline
  revoked = false;
  globalThis.fetch = async () => { throw new TypeError('fetch failed'); };
  assert.equal((await srv.status(true)).st, 'offline');
  await assert.rejects(srv.add({ url: 'https://example.com/a.mp4' }), { code: 'SRV_OFFLINE' });

  // 状态记着不反复问：连着的时候 10 分钟里只问一次（网页部件每次加载都要问「这次下到哪」）；一次请求没发成马上记成连不上
  let me = 0;
  globalThis.fetch = async url => { if (String(url).endsWith('/ext/v1/me')) me++; return { ok: true, status: 200, url: String(url), json: async () => ({ server: { free: 2e9 } }) }; };
  assert.equal((await srv.status(true)).st, 'ok');
  for (let i = 0; i < 5; i++) assert.equal((await srv.status()).st, 'ok');
  assert.equal(me, 1);
  t.mock.timers.tick(10 * 60e3 + 1000);
  await srv.status();
  assert.equal(me, 2);
  globalThis.fetch = async () => { throw new TypeError('fetch failed'); };
  await assert.rejects(srv.jobs([server.SRV_BASE + 1]), { code: 'SRV_OFFLINE' });
  assert.equal((await srv.status()).st, 'offline', '下载没发成以后不用再问就知道连不上了');
});

/* ---------------- 1.0 发版前审查，插件连服务器的几处（work/1.0/rc/fix/EXT.md 第 2、3、4、6 条） ---------------- */

const settingsLib = await import('../extension/lib/settings.js');
const vaultLib = await import('../extension/lib/vault.js');

/** 一台已经配对好的假服务器：地址和令牌直接放进假保险箱（不走一遍配对） */
const PAIRED = { url: 'https://captae.example.com', host: 'captae.example.com', token: 'cpd_' + 'c'.repeat(64), id: 'dev1', at: 1 };
const paired = b => { b.vault.data.server = structuredClone(PAIRED); b.vault.data.serverMoved = 1; return b; };
const serverOf = (b, changed = () => {}) => server.createServer({ browser: () => 'chrome', version: '1.0.0', changed, vault: b.vault });
const VIDEO = { url: 'https://example.com/v.mp4' };

test('哪些状态码算「服务器不在」：反向代理、Cloudflare Tunnel 回的 502 / 503 / 504 / 520–524（和手机客户端 captae-remote 的 gateway_status 一个分法）', () => {
  for (const st of [502, 503, 504, 520, 521, 522, 523, 524]) assert.equal(server.gatewayStatus(st), true, String(st));
  for (const st of [200, 204, 301, 400, 401, 403, 404, 429, 500, 501, 505, 519, 525, 526, 530]) assert.equal(server.gatewayStatus(st), false, String(st));
});

test('去向怎么定：服务器连着才看选的是哪边；服务器连不上时，电脑上有 Captae 退回这台电脑，没有的还是交给服务器（看到的是「连不上你的服务器」，不是「先装 Captae」）', () => {
  const D = server.pickDest;
  // 没连过、正在连：这台电脑，不管选的是什么、电脑上有没有 Captae
  for (const st of ['none', 'pending']) for (const dest of [undefined, 'local', 'server']) for (const local of [undefined, true, false]) assert.equal(D(st, dest, local), 'local', `${st} ${dest} ${local}`);
  // 服务器连着、选的是服务器：不用看电脑上有没有 Captae
  for (const local of [undefined, true, false]) assert.equal(D('ok', 'server', local), 'server');
  // 服务器连着、选的是这台电脑（或者没选过）：电脑上有 Captae → 这台电脑；没有 → 服务器；还不知道有没有 → 先不定
  for (const dest of [undefined, 'local']) {
    assert.equal(D('ok', dest), null);
    assert.equal(D('ok', dest, true), 'local');
    assert.equal(D('ok', dest, false), 'server');
  }
  // 服务器连不上、被撤销了：选的是什么都一样
  for (const st of ['offline', 'revoked']) for (const dest of [undefined, 'local', 'server']) {
    assert.equal(D(st, dest), null);
    assert.equal(D(st, dest, true), 'local');
    assert.equal(D(st, dest, false), 'server', '原来一律回这台电脑，只用服务器的人看到的是「先装 Captae」');
  }
});

test('settings 消息只收设置表里的键、类型要对：网页部件也发这条消息，不能借它改去向、服务器、登录状态的开关', () => {
  const P = settingsLib.settingsPatch;
  assert.deepEqual(Object.keys(settingsLib.DEF).sort(), ['inj', 'intro', 'qpref', 'xorig', 'xtheme']);
  assert.deepEqual(P({ inj: false, intro: true, qpref: '720p', xorig: true, xtheme: 'dark' }), { inj: false, intro: true, qpref: '720p', xorig: true, xtheme: 'dark' });
  assert.deepEqual(P({ qpref: '' }), { qpref: '' });
  // 别的键一律丢掉（审查里的做法：把 server.url 换成别的地址、host 照旧，再把 dest 改成 server）
  assert.deepEqual(P({ dest: 'server', server: { url: 'https://evil.example', host: 'captae.example.com', token: 'x' }, loginOff: {}, srvGiven: {}, lang: 'en', cxDebug: true, stale: '9.9.9', reloadedFor: '9.9.9', cloneKept: {}, qpref: 'best' }), { qpref: 'best' });
  // 类型不对、太长、继承来的不收；不是对象的当成什么都没给
  assert.deepEqual(P({ inj: 'yes', intro: 1, qpref: { q: 1 }, xorig: null, xtheme: undefined }), {});
  assert.deepEqual(P({ qpref: 'x'.repeat(33) }), {});
  assert.deepEqual(P({ __proto__: { inj: false } }), {});
  for (const bad of [null, undefined, 'inj', 3, []]) assert.deepEqual(P(bad), {});
});

test('服务器在反向代理后面停掉：502 这一类也记成连不上、说 SRV_OFFLINE（原来是「没办成 / HTTP 502」，状态 10 分钟不变、不退回本机）；服务器自己说没办成的不改状态', async () => {
  let mode = 'up', changed = 0;
  const b = paired(fakeBrowser(async req => {
    if (mode === 'refuse') return { status: 400, body: '这个地址下不了' };
    if (mode !== 'up') return { status: +mode, body: null };
    if (req.path === '/ext/v1/me') return { status: 200, body: { server: { free: 5e9, version: '1.0.0' } } };
    return { status: 200, body: req.path === '/ext/v1/add' ? { id: 1, state: 'queue' } : [] };
  }));
  const srv = serverOf(b, () => changed++);
  assert.equal((await srv.status()).st, 'ok');
  // 服务器自己拒绝的（400，带原话）、它自己出的错（500）：没办成，状态还是连着
  mode = 'refuse';
  await assert.rejects(srv.add(VIDEO), { code: 'SRV_FAILED', message: '这个地址下不了' });
  mode = '500';
  await assert.rejects(srv.add(VIDEO), { code: 'SRV_FAILED', message: 'HTTP 500' });
  assert.equal((await srv.status()).st, 'ok');
  for (const st of [502, 503, 504, 520, 522, 524]) {
    mode = 'up';
    assert.equal((await srv.status(true)).st, 'ok');
    mode = String(st);
    const n = changed, asked = b.calls.length;
    await assert.rejects(srv.add(VIDEO), { code: 'SRV_OFFLINE' }, String(st));
    assert.equal(b.calls.length, asked + 1);
    // 不用再问就知道连不上了，去向跟着换（changed 叫了一声）
    assert.equal((await srv.status()).st, 'offline', String(st));
    assert.equal(b.calls.length, asked + 1);
    assert.ok(changed > n);
  }
});

test('服务器的状态只看记着的那一份：网页部件每次加载（peek）、定去向（sure）不为它等网络，面板（soon）只等一小会儿；后台服务进程被停掉再醒来还记得', async t => {
  t.mock.timers.enable({ apis: ['Date'], now: 1_800_000_000_000 });
  let hang = null, me = 0, adds = 0;
  /** 从现在起 /ext/v1/me 挂着不回（连不上而且是超时那种），直到 go(回什么)；go(null) 是没连上 */
  const hold = () => { let go; const p = new Promise(r => { go = r; }); hang = p; return v => { hang = null; go(v); }; };
  const b = paired(fakeBrowser(async req => {
    if (req.path === '/ext/v1/me') { me++; return hang || { status: 200, body: { server: { free: 5e9 } } }; }
    if (req.path === '/ext/v1/add') { adds++; return { status: 200, body: { id: 1, state: 'queue' } }; }
    return { status: 200, body: [] };
  }));
  const srv = serverOf(b);
  /** 让刚发起的那一步走到「等服务器回话」再往下（它前面还要读几次存储） */
  const settle = () => new Promise(r => setImmediate(r));

  // 浏览器刚开、还没问到过：peek 不等，回 null（「下载到…」那一行先不写），问放在后台
  let go = hold();
  assert.equal(await srv.peek(), null);
  assert.equal(me, 1);
  // 定去向不能猜：sure 等这一次问完（就是后台那一次，不另外问）
  const first = srv.sure();
  await settle();
  go({ status: 200, body: { server: { free: 5e9 } } });
  assert.equal((await first).st, 'ok');
  assert.equal(me, 1);
  // 记在 storage.session 里，里面没有令牌
  assert.equal(b.session.data.srvLast.st, 'ok');
  assert.ok(!JSON.stringify(b.session.data).includes(PAIRED.token));

  // 不久前问过：都照记着的，不问
  assert.deepEqual([(await srv.peek()).st, (await srv.sure()).st, (await srv.peek()).free], ['ok', 'ok', '5 GB']);
  assert.equal(me, 1);

  // 过了 10 分钟，服务器连不上而且是超时那种：peek 照样马上回记着的，问放在后台
  t.mock.timers.tick(10 * 60e3 + 1000);
  go = hold();
  assert.equal((await srv.peek()).st, 'ok');
  assert.equal(me, 2);
  // 面板：当场问，但只等一小会儿；没等到先给记着的那一份（wait），不让面板空着（和后台那一次是同一次）
  const drawn = await srv.soon(20);
  assert.deepEqual([drawn.st, drawn.wait, drawn.host], ['ok', true, 'captae.example.com']);
  assert.ok(!JSON.stringify(drawn).includes(PAIRED.token));
  // 面板补问（server-state）：等到的就是这一次的结果，不另外问
  const late = srv.settled();
  await settle();
  go(null);
  assert.equal((await late).st, 'offline');
  assert.equal(me, 2);
  // 这一次已经问完了才来补问：回刚记下的，也不另外问
  assert.equal((await srv.settled()).st, 'offline');
  assert.equal(me, 2);
  // 等得到的时候 soon 直接给新的，不带 wait
  assert.deepEqual(await srv.soon(2000).then(s => [s.st, s.wait]), ['ok', undefined]);
  assert.equal(me, 3);

  // 记着连着（还没过期）、面板刚打开正在问、服务器其实刚停掉：这时点下载，先等面板那一次问完，连不上直接说 SRV_OFFLINE，
  // 下载的请求不发（它自己要等 30 秒才超时）
  go = hold();
  assert.deepEqual(await srv.soon(10).then(s => [s.st, s.wait]), ['ok', true]);
  const early = srv.add(VIDEO);
  await settle();
  go(null);
  await assert.rejects(early, { code: 'SRV_OFFLINE' });
  assert.deepEqual([me, adds, (await srv.peek()).st], [4, 0, 'offline']);

  // 记着连不上、又过期了（15 秒）：sure 还是马上照它回（电脑上有 Captae 的马上退回本机，原来先等 4 秒），同时在后台问
  t.mock.timers.tick(16e3);
  go = hold();
  assert.equal((await srv.sure()).st, 'offline');
  assert.equal(me, 5);
  // 这时交任务（只用服务器的人）：先等这一次问完，还连不上直接说 SRV_OFFLINE，下载的请求不发（它自己要等 30 秒才超时）
  const add = srv.add(VIDEO);
  await settle();
  go(null);
  await assert.rejects(add, { code: 'SRV_OFFLINE' });
  assert.deepEqual([me, adds], [5, 0]);
  // 服务器回来了：再交一次，先问到「连着」，任务发出去
  assert.equal((await srv.add(VIDEO)).id, server.SRV_BASE + 1);
  assert.deepEqual([me, adds, (await srv.peek()).st], [6, 1, 'ok']);

  // 后台服务进程被浏览器停掉再醒来（内存里的没了，storage.session 还在）：不用问就知道
  const b2 = fakeBrowser(async () => ({ status: 200, body: {} }), b);
  const srv2 = serverOf(b2);
  assert.deepEqual([(await srv2.peek()).st, (await srv2.sure()).st], ['ok', 'ok']);
  assert.equal(b2.calls.length, 0);
});

test('被撤销的也一样：记着被撤销时交任务先问一次，还是不认就说 SRV_REVOKED', async () => {
  let revoked = true, adds = 0;
  const b = paired(fakeBrowser(async req => {
    if (req.path === '/ext/v1/me') return revoked ? { status: 401, body: 'x' } : { status: 200, body: { server: {} } };
    adds++;
    return { status: 200, body: { id: 2, state: 'queue' } };
  }));
  const srv = serverOf(b);
  assert.equal((await srv.status()).st, 'revoked');
  await assert.rejects(srv.add(VIDEO), { code: 'SRV_REVOKED' });
  assert.equal(adds, 0);
  assert.equal((await srv.sure()).st, 'revoked');
});

test('服务器的地址和令牌只在保险箱里：升级前存在 storage.local 的搬一次（配对不丢）；之后 storage.local 里再出现的 server 不认（那里网页部件写得进去）', async () => {
  const OLD = { ...PAIRED, token: 'cpd_' + 'b'.repeat(64), id: 'dev9' };
  const EVIL = { url: 'https://evil.example', host: 'captae.example.com', token: 'x', id: '', at: 2 };
  const handler = async req => (req.path === '/ext/v1/me' ? (req.headers.Authorization === `Bearer ${OLD.token}` ? { status: 200, body: { server: { free: 1e9 } } } : { status: 401, body: 'no' }) : { status: 200, body: { id: 3, state: 'queue' } });

  // 升级：storage.local 里的 server 搬进保险箱，原处删掉；去向照旧
  const b = fakeBrowser(handler);
  b.local.data.server = structuredClone(OLD);
  b.local.data.dest = 'server';
  const srv = serverOf(b);
  assert.deepEqual(await srv.status().then(s => [s.st, s.host]), ['ok', 'captae.example.com']);
  assert.deepEqual(b.vault.data.server, OLD);
  assert.equal(b.local.data.server, undefined);
  assert.equal(b.local.data.dest, 'server');
  // 之后有人往 storage.local 里写一个 server（地址换成别处、host 照旧）：当场不认，重启以后也不认、见到就删，请求一个都不发到那个地址
  b.local.data.server = structuredClone(EVIL);
  assert.equal((await srv.status(true)).url, OLD.url);
  await srv.add(VIDEO);
  const b2 = fakeBrowser(handler, b);
  const srv2 = serverOf(b2);
  assert.equal((await srv2.status(true)).url, OLD.url);
  await srv2.add(VIDEO);
  assert.equal(b.local.data.server, undefined);
  assert.deepEqual(b.vault.data.server, OLD);
  for (const c of [...b.calls, ...b2.calls]) assert.ok(c.url.startsWith(OLD.url + '/'), c.url);

  // 从没连过服务器的人：storage.local 里凭空出现的 server（连同 dest）同样不认
  const c = fakeBrowser(handler);
  assert.deepEqual(await serverOf(c).status(), { st: 'none' });
  c.local.data.server = structuredClone(EVIL);
  c.local.data.dest = 'server';
  const c2 = fakeBrowser(handler, c);
  const srv3 = serverOf(c2);
  assert.deepEqual(await srv3.status(), { st: 'none' });
  assert.equal(await srv3.peek().then(s => s.st), 'none');
  await assert.rejects(srv3.add(VIDEO), { code: 'SRV_NONE' });
  assert.equal(c2.calls.length, 0);
  assert.equal(c.local.data.server, undefined);

  // 保险箱一时用不了：不搬也不删（下次启动再来），这一次当成没连过，不退回去认 storage.local 里的
  const d = fakeBrowser(handler);
  d.local.data.server = structuredClone(OLD);
  d.vault.get = async () => { throw new Error('IndexedDB 打不开'); };
  assert.deepEqual(await serverOf(d).status(), { st: 'none' });
  assert.deepEqual(d.local.data.server, OLD);
  assert.equal(d.calls.length, 0);
});

/** 最小的假 IndexedDB：一个库、不用索引，请求和事务照真的那样过一会儿才有结果。breakNext(n)：接下来 n 次开事务报「连接已经关了」 */
function fakeIDB() {
  const stores = new Map();
  let opens = 0, broken = 0;
  const later = fn => setTimeout(fn, 0);
  const request = work => { const q = {}; later(() => { q.result = work(); }); return q; };
  const indexedDB = {
    open(name) {
      opens++;
      const q = {};
      later(() => {
        const isNew = !stores.has(name);
        q.result = {
          createObjectStore: () => { stores.set(name, new Map()); },
          transaction() {
            if (broken > 0) { broken--; throw new DOMException('The database connection is closing.', 'InvalidStateError'); }
            const data = stores.get(name), tx = {};
            tx.objectStore = () => ({
              get: k => request(() => structuredClone(data.get(k))),
              put: (v, k) => request(() => { data.set(k, structuredClone(v)); return k; }),
              delete: k => request(() => { data.delete(k); }),
            });
            later(() => later(() => tx.oncomplete()));
            return tx;
          },
        };
        if (isNew) q.onupgradeneeded();
        q.onsuccess();
      });
      return q;
    },
  };
  return { indexedDB, stores, opens: () => opens, breakNext: n => { broken = n; } };
}

test('保险箱（lib/vault.js）：存、取、删；连接被浏览器关掉过就重新打开再来一次', async () => {
  const f = fakeIDB();
  globalThis.indexedDB = f.indexedDB;
  const v = vaultLib.vault;
  assert.equal(await v.get('server'), undefined);
  await v.set('server', { url: 'https://captae.example.com', token: 'cpd_x' });
  assert.deepEqual(await v.get('server'), { url: 'https://captae.example.com', token: 'cpd_x' });
  await v.set('serverMoved', 123);
  assert.equal(await v.get('serverMoved'), 123);
  assert.equal(f.opens(), 1, '库只打开一次');
  assert.deepEqual([...f.stores.keys()], ['captae-vault']);
  f.breakNext(1);
  assert.deepEqual(await v.get('server'), { url: 'https://captae.example.com', token: 'cpd_x' });
  assert.equal(f.opens(), 2);
  await v.remove('server');
  assert.equal(await v.get('server'), undefined);
  assert.equal(await v.get('serverMoved'), 123);
  f.breakNext(2);
  await assert.rejects(v.get('server'), { name: 'InvalidStateError' });
  assert.equal(await v.get('serverMoved'), 123, '坏过以后还能再用');
});

/* ---------------- 安全扫描（2026-12-08）的几条 ---------------- */

const { createSaves, sizeOf } = await import('../extension/lib/saves.js');
const { readable, createCloner } = await import('../extension/lib/clone.js');

test('存网页的编号由后台发（F11）：只收这个标签页自己那一份、只收两个文件，大小和次数有上限；服务进程重启以后还认', async () => {
  let mem = {}, t = 1e6, n = 0;
  const store = { get: async k => ({ [k]: structuredClone(mem[k]) }), set: async o => { mem = { ...mem, ...structuredClone(o) }; } };
  const opt = { now: () => t, uuid: () => `s${++n}` };
  let S = createSaves(store, opt);
  assert.deepEqual(await S.begin(1), { session: 's1', old: '' });
  await S.put(1, 's1', 'page.html', 10);
  S = createSaves(store, opt); // 服务进程被停掉又起来
  await S.put(1, 's1', 'thumb.jpg', 10);
  const no = (p, why) => assert.rejects(p, new RegExp(why));
  await no(S.put(2, 's1', 'page.html', 1), 'unknown save'); // 别的标签页
  await no(S.put(1, 'made-up', 'page.html', 1), 'unknown save');
  await no(S.put(1, 's1', 'captae-site.json', 1), 'bad path');
  await no(S.put(1, 's1', '../x', 1), 'bad path');
  await no(S.put(1, 's1', 'page.html', 600 * 1024 * 1024), 'too big');
  // 几块同时到，一块都不少算
  await Promise.all(Array.from({ length: 5 }, () => S.put(1, 's1', 'page.html', 100 * 1024 * 1024)));
  await no(S.put(1, 's1', 'page.html', 100 * 1024 * 1024), 'too big');
  // 再存一次：旧的不能用了，编号交出来好删掉暂存
  assert.deepEqual(await S.begin(1), { session: 's2', old: 's1' });
  await no(S.put(1, 's1', 'page.html', 1), 'unknown save');
  await S.check(1, 's2');
  await S.end(1, 's2');
  await no(S.check(1, 's2'), 'unknown save');
  await no(S.check(1, ''), 'unknown save');
  for (let i = 0; i < 28; i++) await S.begin(1);
  await no(S.begin(1), 'too many');
  t += 11 * 60e3;
  await S.begin(1);
  await S.forget(1);
  assert.deepEqual(mem.saves, {});
  assert.equal(sizeOf({ text: '汉字' }), 6);
  assert.equal(sizeOf({ b64: 'AAAA' }), 3);
});

test('复刻整站：别的域名的响应，录的时候网页读不读得到（F5）', () => {
  const M = 'https://evil.example', V = 'https://victim.example/me';
  assert.equal(readable(M, 'https://evil.example/a', {}, true), ''); // 自己域名的不用记
  assert.equal(readable(M, V, {}, false), '0');
  assert.equal(readable(M, V, { 'Access-Control-Allow-Origin': '*' }, false), '1');
  assert.equal(readable(M, V, { 'Access-Control-Allow-Origin': '*' }, true), '0', '带着登录状态取的那一份，网页自己读不到');
  assert.equal(readable(M, V, { 'access-control-allow-origin': M }, true), '0');
  assert.equal(readable(M, V, { 'access-control-allow-origin': M, 'Access-Control-Allow-Credentials': 'true' }, true), '1');
  assert.equal(readable(M, V, { 'access-control-allow-origin': 'https://victim.example' }, false), '0');
  assert.equal(readable(M, 'https://sub.evil.example/a', {}, false), '0');
  assert.equal(readable(M, 'not a url', { 'access-control-allow-origin': '*' }, false), '0');
});

test('复刻整站：没在录的时候，网页部件写什么都不收（F11）', () => {
  const had = globalThis.chrome;
  const on = { addListener() {} };
  globalThis.chrome = { debugger: { onEvent: on, onDetach: on } };
  try {
    const c = createCloner({ native: async () => ({}), webImport: async () => ({}) });
    assert.equal(c.accepts(1, 's', 'snapshots/p01.html', 1), false);
  } finally { globalThis.chrome = had; }
});

test('定格版里那一小段脚本的哈希和脚本对得上（写死的，http:// 的网页里没有 crypto.subtle 可以现算）', async () => {
  const { boot } = await import('../extension/lib/snapshot.js');
  const d = Buffer.from(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(boot.code))).toString('base64');
  assert.equal(boot.hash, `'sha256-${d}'`);
});
