// 官网的分享卡片（发到微信、X、Discord 时显示的那张图），每种语言一张：apps/desktop/src/site/public/og/<语言>.jpg，1200×630。
// 用法：node scripts/site-og.mjs（要能 require 到 playwright）。改了标题（copy.ts、locales/）或界面截图（img/shots/）以后重新跑一遍。
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';

const { chromium } = createRequire(import.meta.url)('playwright');
const site = fileURLToPath(new URL('../apps/desktop/src/site/', import.meta.url));
const data = (f, type) => `data:${type};base64,${readFileSync(f).toString('base64')}`;
const font = data(join(site, '../assets/fonts/geist-latin.woff2'), 'font/woff2');
const logo = data(join(site, 'public/favicon.svg'), 'image/svg+xml');

const zh = /"hero": \{[\s\S]*?"title": "([^"]+)"/.exec(readFileSync(join(site, 'copy.ts'), 'utf8'))[1];
const ZH = '免费开源的视频下载器 · macOS、Windows、Linux';
const SUB = {
  'zh-TW': '免費開源的影片下載器 · macOS、Windows、Linux',
  en: 'Free, open-source video downloader · macOS, Windows, Linux',
  ja: '無料・オープンソースの動画ダウンローダー · macOS、Windows、Linux',
  ko: '무료 오픈소스 동영상 다운로더 · macOS, Windows, Linux',
  de: 'Kostenloser Open-Source-Video-Downloader · macOS, Windows, Linux',
  es: 'Descargador de vídeos gratis y de código abierto · macOS, Windows, Linux',
  fr: 'Téléchargeur de vidéos gratuit et open source · macOS, Windows, Linux',
};
const cards = [['zh-CN', zh, ZH], ...Object.entries(SUB).map(([l, sub]) => [l, JSON.parse(readFileSync(join(site, `locales/${l}.json`), 'utf8')).hero.title, sub])];

mkdirSync(join(site, 'public/og'), { recursive: true });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1200, height: 630 } });
for (const [l, title, sub] of cards) {
  const slug = l.toLowerCase();
  await page.setContent(`<!doctype html><html lang="${l}"><style>
    @font-face { font-family: Geist; src: url(${font}) format("woff2"); font-weight: 100 900; }
    body { margin: 0; width: 1200px; height: 630px; overflow: hidden; background: #f7f7f7; color: #171717; font-family: Geist, "PingFang SC", "Noto Sans CJK SC", "Noto Sans SC", sans-serif; text-align: center; }
    .b { display: flex; justify-content: center; align-items: center; gap: 12px; margin-top: 44px; font-size: 30px; font-weight: 600; }
    h1 { margin: 20px 60px 0; font-size: 54px; line-height: 1.15; font-weight: 650; letter-spacing: -.025em; text-wrap: balance; }
    p { margin: 14px 40px 0; font-size: 24px; color: #525252; }
    img.s { display: block; width: 920px; margin: 34px auto 0; border-radius: 16px; box-shadow: 0 0 0 .5px rgba(0,0,0,.08), 0 24px 70px -16px rgba(0,0,0,.3); }
  </style><div class="b"><img src="${logo}" width="44" height="44">Captae</div><h1>${title}</h1><p>${sub}</p><img class="s" src="${data(join(site, `img/shots/${slug}/downloads.jpg`), 'image/jpeg')}"></html>`);
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: join(site, `public/og/${slug}.jpg`), type: 'jpeg', quality: 86 });
}
await browser.close();
