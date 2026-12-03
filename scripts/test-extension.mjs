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
