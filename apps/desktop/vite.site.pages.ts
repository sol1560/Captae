// 官网构建的后半段：把每个页面写成带正文的 HTML，再写搜索引擎和 AI 助手要的几个文件（vite.site.config.ts 的 captae-site-pages 插件调用）。
// - 落地页：根地址和每种语言各一页，正文由 src/site/server.tsx 画好写进 #root，浏览器打开后接着用；
// - 对比文章：src/site/articles/<语言>/<slug>.md → /<语言>/compare/<slug>/，每种语言一个列表页 /<语言>/compare/。纯静态，没有脚本；
// - 每页的标题、摘要、canonical、hreflang、分享卡片（og:）、结构化数据（JSON-LD）；
// - sitemap.xml、robots.txt、llms.txt、404.html，还有静态托管用的 Caddyfile（Railway 认它）。
import { build, type InlineConfig } from "vite";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Marked } from "marked";
import { parse as parseYaml } from "yaml";
import { GITHUB, RELEASES } from "./src/site/copy";
import { installersOf, type Release } from "./src/site/release";
import type * as Server from "./src/site/server";
import type { Article, Lang, Page, Qa } from "./src/site/server";

const here = (p: string) => fileURLToPath(new URL(p, import.meta.url));
const ARTICLES = here("./src/site/articles");
const SSR_OUT = here("./node_modules/.captae-site-ssr");

export const SITE = "https://captae.app";
// 和 App 的语言一样（src/i18n/index.ts 的 LANGS）
export const LANGS: Lang[] = ["zh-CN", "zh-TW", "en", "ja", "ko", "de", "es", "fr"];
const slug = (l: string) => l.toLowerCase();
const OG_LOCALE: Record<Lang, string> = { "zh-CN": "zh_CN", "zh-TW": "zh_TW", en: "en_US", ja: "ja_JP", ko: "ko_KR", de: "de_DE", es: "es_ES", fr: "fr_FR" };

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/* ---------------- 文章 ---------------- */

const md = new Marked({
  gfm: true,
  renderer: {
    // 文章里的原始 HTML 一律当文字
    html: ({ text }) => esc(text),
    image: ({ text }) => {
      throw new Error(`文章里还不支持图片：${text}`);
    },
    table(token) {
      const cell = (tag: string, c: { tokens: Parameters<typeof this.parser.parseInline>[0] }) => `<${tag}>${this.parser.parseInline(c.tokens)}</${tag}>`;
      const head = token.header.map((c) => cell("th", c)).join("");
      const rows = token.rows.map((r) => `<tr>${r.map((c) => cell("td", c)).join("")}</tr>`).join("");
      return `<div class="doc-table"><table><thead><tr>${head}</tr></thead><tbody>${rows}</tbody></table></div>\n`;
    },
  },
});

const DAY = /^\d{4}-\d{2}-\d{2}$/;

function readArticle(l: Lang, name: string): Article {
  const file = join(ARTICLES, l, name);
  const bad = (why: string): never => {
    throw new Error(`${file}：${why}`);
  };
  const m = /^---\r?\n([\s\S]*?)\r?\n---\r?\n([\s\S]*)$/.exec(readFileSync(file, "utf8")) ?? bad("开头要有 --- 包着的 front matter");
  // failsafe：全部当字符串，日期不会被换成 Date
  const f = parseYaml(m[1], { schema: "failsafe" }) as Record<string, unknown>;
  const str = (k: string) => (typeof f[k] === "string" && f[k].trim() ? f[k].trim() : bad(`缺 ${k}`));
  const s = name.replace(/\.md$/, "");
  if (!/^[a-z0-9-]+$/.test(s)) bad("文件名只能用小写字母、数字和 -");
  if (f.slug !== undefined && f.slug !== s) bad(`slug 是 ${String(f.slug)}，和文件名对不上`);
  const date = str("date");
  const updated = f.updated === undefined ? date : str("updated");
  if (!DAY.test(date) || !DAY.test(updated)) bad("date、updated 要写成 2026-12-30 这样");
  const faq = (f.faq ?? []) as Qa[];
  if (!Array.isArray(faq) || faq.some((x) => typeof x?.q !== "string" || typeof x?.a !== "string")) bad("faq 要是 q、a 两个键的数组");
  if (/^# /m.test(m[2].replace(/^(```|~~~)[\s\S]*?^\1/gm, ""))) bad("正文从 ## 开始，一级标题由 title 生成");
  return { lang: l, slug: s, title: str("title"), description: str("description"), date, updated, faq, html: md.parse(m[2], { async: false }) };
}

/** 全部文章，新的在前 */
export function readArticles(): Article[] {
  const all: Article[] = [];
  for (const l of LANGS) {
    const dir = join(ARTICLES, l);
    if (!existsSync(dir)) continue;
    for (const n of readdirSync(dir)) if (n.endsWith(".md")) all.push(readArticle(l, n));
  }
  return all.sort((a, b) => b.updated.localeCompare(a.updated) || a.slug.localeCompare(b.slug));
}

/** 有文章的语言 */
export const compareLangs = (all: Article[]) => LANGS.filter((l) => all.some((a) => a.lang === l));

/* ---------------- 结构化数据 ---------------- */

type Json = Record<string, unknown>;
const ORG = { "@type": "Organization", "@id": `${SITE}/#org`, name: "Captae", url: `${SITE}/`, logo: `${SITE}/icon-512.png`, sameAs: [GITHUB] };

const faqOf = (url: string, items: Qa[]): Json[] =>
  items.length ? [{ "@type": "FAQPage", "@id": `${url}#faq`, mainEntity: items.map((x) => ({ "@type": "Question", name: x.q, acceptedAnswer: { "@type": "Answer", text: x.a } })) }] : [];

function appOf(description: string, release: Release | null): Json {
  return {
    "@type": "SoftwareApplication",
    "@id": `${SITE}/#app`,
    name: "Captae",
    url: `${SITE}/`,
    description,
    applicationCategory: "MultimediaApplication",
    applicationSubCategory: "Video downloader",
    operatingSystem: "macOS 12.3+, Windows 10, Windows 11, Linux",
    isAccessibleForFree: true,
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
    license: "https://www.gnu.org/licenses/agpl-3.0.html",
    downloadUrl: RELEASES,
    installUrl: `${SITE}/#get`,
    softwareHelp: `${GITHUB}#readme`,
    screenshot: `${SITE}/og/en.jpg`,
    inLanguage: LANGS,
    author: { "@id": ORG["@id"] },
    publisher: { "@id": ORG["@id"] },
    sameAs: [GITHUB],
    ...(release ? { softwareVersion: release.tag.replace(/^v/, ""), dateModified: release.published, releaseNotes: release.page } : {}),
  };
}

/* ---------------- 一页 HTML ---------------- */

type Head = {
  lang: Lang;
  title: string;
  description: string;
  /** 这一页自己的地址，从 / 开始 */
  path: string;
  /** 其他语言的同一页 */
  alternates: { lang: string; path: string }[];
  type: "website" | "article";
  graph: Json[];
};

function headOf(h: Head): string {
  const url = SITE + h.path;
  const og = `${SITE}/og/${slug(h.lang)}.jpg`;
  return [
    `<link rel="canonical" href="${url}" />`,
    ...h.alternates.map((a) => `<link rel="alternate" hreflang="${a.lang}" href="${SITE}${a.path}" />`),
    `<link rel="apple-touch-icon" href="/icon-512.png" />`,
    `<meta property="og:type" content="${h.type}" />`,
    `<meta property="og:site_name" content="Captae" />`,
    `<meta property="og:locale" content="${OG_LOCALE[h.lang]}" />`,
    `<meta property="og:url" content="${url}" />`,
    `<meta property="og:title" content="${esc(h.title)}" />`,
    `<meta property="og:description" content="${esc(h.description)}" />`,
    `<meta property="og:image" content="${og}" />`,
    `<meta property="og:image:width" content="1200" />`,
    `<meta property="og:image:height" content="630" />`,
    `<meta name="twitter:card" content="summary_large_image" />`,
    // 「<」写成 \u003c：正文里出现 </script> 也不会提前结束
    `<script type="application/ld+json">${JSON.stringify({ "@context": "https://schema.org", "@graph": h.graph }).replace(/</g, "\\u003c")}</script>`,
  ].join("\n    ");
}

/** 根地址写的是英文，打开后按浏览器的语言换。用别的语言的访客先不显示正文，换好再显示（site.css 的 html[data-wait]，main.tsx 的 boot 去掉）；
 *  4 秒还没好（脚本没下来）就把英文放出来 */
const WAIT = `<script>(function(){for(var a=navigator.languages||[navigator.language],i=0;i<a.length;i++){var m=/^(zh|en|ja|ko|de|es|fr)\\b/i.exec(a[i]);if(m){if(m[1].toLowerCase()!=="en"){var d=document.documentElement;d.dataset.wait="";setTimeout(function(){delete d.dataset.wait},4000)}return}}})()</script>`;

/** 把标题、摘要、head 和正文放进构建出来的 index.html。用函数当替换值：正文里的 $ 不会被当成占位符 */
function fill(base: string, h: { lang: string; title: string; description: string; head: string }, p: Page, root: string): string {
  const put = (s: string, re: RegExp, v: string) => {
    if (!re.test(s)) throw new Error(`index.html 里没有 ${re}`);
    return s.replace(re, () => v);
  };
  let s = put(base, /<html lang="[^"]*">/, `<html lang="${h.lang}">`);
  s = put(s, /<title>.*?<\/title>/, `<title>${esc(h.title)}</title>`);
  s = put(s, /<meta name="description" content=".*?" \/>/, `<meta name="description" content="${esc(h.description)}" />`);
  s = put(s, /<\/head>/, `    ${h.head}\n    ${p.styles}\n  </head>`);
  return put(s, /<div id="root"><\/div>/, root);
}

/** 静态页不要脚本 */
const noScript = (base: string) => base.replace(/\s*<script type="module"[^>]*><\/script>/g, "").replace(/\s*<link rel="modulepreload"[^>]*>/g, "");

/* ---------------- 全部写出来 ---------------- */

export async function writePages(o: { out: string; release: Release | null; articles: Article[]; ssr: InlineConfig }) {
  rmSync(SSR_OUT, { recursive: true, force: true });
  await build({
    ...o.ssr,
    configFile: false,
    logLevel: "warn",
    build: { ssr: here("./src/site/server.tsx"), outDir: SSR_OUT, emptyOutDir: true, target: "node22", copyPublicDir: false, rollupOptions: { output: { entryFileNames: "server.mjs" } } },
  });
  // 和桌面端共用的 src/lib/bridge.ts 一加载就看 location 和 <html>（认系统、演示参数）：给个空的，免得为官网去改它
  const g = globalThis as Record<string, unknown>;
  g.location ??= { search: "", hash: "", pathname: "/" };
  g.document ??= { documentElement: { dataset: {} } };
  const server = (await import(pathToFileURL(join(SSR_OUT, "server.mjs")).href + `?t=${Date.now()}`)) as typeof Server;

  const base = readFileSync(join(o.out, "index.html"), "utf8");
  const plain = noScript(base);
  const write = (path: string, s: string) => {
    const f = join(o.out, path);
    mkdirSync(dirname(f), { recursive: true });
    writeFileSync(f, s);
  };
  /** sitemap 里的一条 */
  const urls: { path: string; lastmod?: string; alternates: Head["alternates"] }[] = [];

  // 落地页
  const homes = [...LANGS.map((l) => ({ lang: l as string, path: `/${slug(l)}/` })), { lang: "x-default", path: "/" }];
  let en: Page | null = null;
  for (const l of LANGS) {
    const p = await server.landing(l);
    if (l === "en") en = p;
    const { title, description } = p.seo.meta;
    const page = (path: string) => {
      const url = SITE + path;
      const graph = [ORG, { "@type": "WebSite", "@id": `${SITE}/#site`, name: "Captae", url: `${SITE}/`, inLanguage: LANGS, publisher: { "@id": ORG["@id"] } }, appOf(p.seo.faq.items[0].a, o.release), ...faqOf(url, p.seo.faq.items)];
      return fill(base, { lang: l, title, description, head: headOf({ lang: l, title, description, path, alternates: homes, type: "website", graph }) }, p, `<div id="root" data-lang="${l}">${p.body}</div>`);
    };
    write(`${slug(l)}/index.html`, page(`/${slug(l)}/`));
    urls.push({ path: `/${slug(l)}/`, alternates: homes });
    if (l === "en") {
      write("index.html", page("/").replace("</head>", () => `  ${WAIT}\n  </head>`));
      urls.unshift({ path: "/", alternates: homes });
    }
  }

  // 对比文章和列表页
  const langs = compareLangs(o.articles);
  const alt = (ls: Lang[], tail: string) => {
    const a: Head["alternates"] = ls.map((l) => ({ lang: l, path: `/${slug(l)}/${tail}` }));
    return ls.includes("en") ? [...a, { lang: "x-default", path: `/en/${tail}` }] : a;
  };
  const crumbs = (items: [string, string][]): Json => ({ "@type": "BreadcrumbList", itemListElement: items.map(([name, path], i) => ({ "@type": "ListItem", position: i + 1, name, item: SITE + path })) });
  for (const l of langs) {
    const mine = o.articles.filter((a) => a.lang === l);
    const w = server.labelsOf(l);
    const list = `/${slug(l)}/compare/`;
    const p = await server.compareIndex(l, langs, mine);
    const title = `${w.compareTitle} · Captae`;
    const graph = [ORG, crumbs([["Captae", `/${slug(l)}/`], [w.compareTitle, list]]), { "@type": "CollectionPage", name: w.compareTitle, url: SITE + list, inLanguage: l, hasPart: mine.map((a) => ({ "@type": "Article", headline: a.title, url: `${SITE}${list}${a.slug}/` })) }];
    write(`${list.slice(1)}index.html`, fill(plain, { lang: l, title, description: w.compareLede, head: headOf({ lang: l, title, description: w.compareLede, path: list, alternates: alt(langs, "compare/"), type: "website", graph }) }, p, `<div id="root">${p.body}</div>`));
    urls.push({ path: list, lastmod: mine[0].updated, alternates: alt(langs, "compare/") });

    for (const a of mine) {
      const ls = LANGS.filter((x) => o.articles.some((b) => b.lang === x && b.slug === a.slug));
      const path = `${list}${a.slug}/`;
      const alternates = alt(ls, `compare/${a.slug}/`);
      const p = await server.article(a, ls, mine.filter((b) => b !== a));
      const title = `${a.title} · Captae`;
      const graph = [
        ORG,
        crumbs([["Captae", `/${slug(l)}/`], [w.compareTitle, list], [a.title, path]]),
        { "@type": "Article", "@id": `${SITE}${path}#article`, headline: a.title, description: a.description, url: SITE + path, mainEntityOfPage: SITE + path, inLanguage: l, datePublished: a.date, dateModified: a.updated, image: `${SITE}/og/${slug(l)}.jpg`, author: { "@id": ORG["@id"] }, publisher: { "@id": ORG["@id"] } },
        ...faqOf(SITE + path, a.faq),
      ];
      write(`${path.slice(1)}index.html`, fill(plain, { lang: l, title, description: a.description, head: headOf({ lang: l, title, description: a.description, path, alternates, type: "article", graph }) }, p, `<div id="root">${p.body}</div>`));
      urls.push({ path, lastmod: a.updated, alternates });
    }
  }

  // 404
  const nf = await server.notFound();
  write("404.html", fill(plain, { lang: "en", title: "Page not found · Captae", description: "There is no page at this address.", head: `<meta name="robots" content="noindex" />` }, nf, `<div id="root">${nf.body}</div>`));

  write(
    "sitemap.xml",
    `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n${urls
      .map((u) => `  <url>\n    <loc>${SITE}${u.path}</loc>\n${u.lastmod ? `    <lastmod>${u.lastmod}</lastmod>\n` : ""}${u.alternates.map((a) => `    <xhtml:link rel="alternate" hreflang="${a.lang}" href="${SITE}${a.path}" />\n`).join("")}  </url>`)
      .join("\n")}\n</urlset>\n`,
  );
  // 搜索引擎和 AI 助手的爬虫都放行。/demo/ 是窗口演示用的，不拦（拦了搜索引擎画不出首页），用响应头 noindex 不让它单独出现在搜索结果里
  write("robots.txt", `User-agent: *\nAllow: /\n\nSitemap: ${SITE}/sitemap.xml\n`);
  write("llms.txt", llms(en!, o.release, o.articles));
  copyFileSync(here("./src/site/Caddyfile"), join(o.out, "Caddyfile"));
  console.log(`[captae-site] ${urls.length} 个页面，其中对比文章 ${o.articles.length} 篇`);
}

/** llms.txt（llmstxt.org 的写法）：给 AI 助手读的一页纯文字，英文 */
function llms(en: Page, release: Release | null, articles: Article[]): string {
  const { faq } = en.seo;
  const files = release ? installersOf(release).map((x) => `- [${x.name}](${x.url})`) : [];
  const arts = articles.map((a) => `- [${a.title}](${SITE}/${slug(a.lang)}/compare/${a.slug}/) (${a.lang}): ${a.description}`);
  return [
    "# Captae",
    "",
    `> ${faq.items[0].a}`,
    "",
    ...(release ? [`Latest version: ${release.tag.replace(/^v/, "")}, released ${release.published.slice(0, 10)}.`, ""] : []),
    ...faq.items.slice(1).flatMap((x) => [`## ${x.q}`, "", x.a, ""]),
    "## Official links",
    "",
    `- [Website](${SITE}/): overview and downloads, in 8 languages`,
    `- [Source code](${GITHUB}): Rust, Tauri and React, AGPL-3.0`,
    `- [Latest release](${RELEASES}): installers, release notes and SHA-256 checksums`,
    `- [Full guide in English](${GITHUB}/blob/main/README.en.md): features, installation, browser extension, AI assistants`,
    `- [Self-hosting guide](${GITHUB}/blob/main/docs/DEPLOY.en.md): Docker, Railway, Cloudflare`,
    "",
    ...(files.length ? ["## Installers", "", ...files, ""] : []),
    ...(arts.length ? ["## Comparisons with other downloaders", "", ...arts, ""] : []),
  ].join("\n");
}
