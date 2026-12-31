// 官网重新部署以后跑一次：把 sitemap 里的全部地址报给 IndexNow（Bing、Yandex、Naver 等共用；Google 不参加）。
// 用法：node scripts/site-indexnow.mjs。密钥本来就是公开的：对方去 https://captae.app/<密钥>.txt 核对，证明是网站自己报的。
const KEY = '901e05dbc72f3f485c11c90452822da6';
const SITE = 'https://captae.app';

const map = await (await fetch(`${SITE}/sitemap.xml`)).text();
const urlList = [...map.matchAll(/<loc>(.*?)<\/loc>/g)].map((m) => m[1]);
if (!urlList.length) throw new Error('线上的 sitemap.xml 里没有地址：新版还没部署上去？');
const key = (await (await fetch(`${SITE}/${KEY}.txt`)).text()).trim();
if (key !== KEY) throw new Error('线上没有密钥文件：新版还没部署上去？');
const res = await fetch('https://api.indexnow.org/indexnow', {
  method: 'POST',
  headers: { 'Content-Type': 'application/json; charset=utf-8' },
  body: JSON.stringify({ host: 'captae.app', key: KEY, urlList }),
});
console.log(`报了 ${urlList.length} 个地址，IndexNow 回 ${res.status}`);
if (!res.ok) process.exit(1);
