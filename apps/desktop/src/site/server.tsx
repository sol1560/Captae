// 构建时把页面正文写成 HTML（vite.site.pages.ts 调用，不进浏览器的包）。
// 官网原来的 HTML 是空的，正文全靠脚本画：多数 AI 助手的爬虫不执行脚本，抓到的是空页面。
// - 落地页：和浏览器里同一套组件，写好以后浏览器接着用（main.tsx 的 hydrateRoot）；
// - 对比文章、列表页、404：纯静态，不带脚本。
import { StrictMode, type ReactNode } from "react";
import { renderToString } from "react-dom/server";
import { ArrowRight02Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { CaptaeLogo, Icon } from "@/parts";
import { LinkButton } from "./bits";
import { copy } from "./copy";
import { applyLang, LANGS, lang, slugOf, type Lang } from "./i18n";
import { Footer, Root } from "./main";
import { seo, type Qa, type Seo } from "./seo";

export type { Lang, Qa };

/** 一篇文章（vite.site.pages.ts 从 articles/<语言>/<slug>.md 读出来） */
export type Article = { lang: Lang; slug: string; title: string; description: string; date: string; updated: string; faq: Qa[]; html: string };

export type Labels = { compareTitle: string; compareLede: string; updated: string; faq: string; more: string; all: string };

/** 文章页的小字。只写了有文章的语言；加别的语言的文章时在这里补一行，不补构建会报错 */
const LABELS: Partial<Record<Lang, Labels>> = {
  "zh-CN": {
    compareTitle: "视频下载器对比",
    compareLede: "Captae 和其他视频下载器的区别：功能、价格、支持的系统和网站，各自适合什么人。文章由 Captae 项目自己写，数据标明了查证日期。",
    updated: "更新于 {d}",
    faq: "常见问题",
    more: "其他对比",
    all: "全部对比",
  },
  en: {
    compareTitle: "Video downloader comparisons",
    compareLede: "How Captae compares with other video downloaders: features, price, supported systems and sites, and who each one suits. Written by the Captae project, with the date each fact was checked.",
    updated: "Updated {d}",
    faq: "Frequently asked questions",
    more: "More comparisons",
    all: "All comparisons",
  },
};

export function labelsOf(l: Lang): Labels {
  const x = LABELS[l];
  if (!x) throw new Error(`src/site/server.tsx 的 LABELS 里没有 ${l}：加了这种语言的文章，要补上文章页的小字`);
  return x;
}

/** 组件的 <style href precedence> 会写在正文最前面：挪去 <head>，和浏览器里注入的位置一样 */
function split(html: string): { styles: string; body: string } {
  let styles = "";
  const body = html.replace(/<style data-precedence[^>]*>[\s\S]*?<\/style>/g, (x) => ((styles += x), ""));
  return { styles, body };
}

export type Page = { styles: string; body: string; seo: Seo };

export async function landing(l: Lang): Promise<Page> {
  await applyLang(l);
  const html = renderToString(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
  return { ...split(html), seo };
}

/* ---------------- 静态页 ---------------- */

const nameOf = (l: Lang) => LANGS.find((x) => x.code === l)!.name;
const day = (iso: string, l: Lang) => new Intl.DateTimeFormat(l, { dateStyle: "long", timeZone: "UTC" }).format(new Date(iso));

/** langs：这一页还有哪些语言；path：语言后面那一段（"compare/xxx/"） */
function Shell({ langs, path, children }: { langs: Lang[]; path: string; children: ReactNode }) {
  const home = `/${slugOf(lang())}/`;
  return (
    <>
      {/* 不显示：带出 .ui-button 的样式，和 main.tsx 的 App 一样 */}
      <Button aria-hidden tabIndex={-1} style={{ display: "none" }} />
      <nav className="site-nav glass" aria-label={copy.a11y.nav}>
        <a className="site-brand" href={home} aria-label="Captae">
          <CaptaeLogo size={26} />
          <span>Captae</span>
        </a>
        <div className="site-nav-links">
          <a href={`${home}#features`}>{copy.nav.features}</a>
          <a href={`${home}#extension`}>{copy.nav.extension}</a>
          <a href={`${home}#ai`}>{copy.nav.ai}</a>
          <a href={`${home}#open`}>{copy.nav.opensource}</a>
        </div>
        <div className="site-nav-end">
          <span className="doc-langs">
            {langs
              .filter((x) => x !== lang())
              .map((x) => (
                <a key={x} href={`/${slugOf(x)}/${path}`} hrefLang={x} lang={x}>
                  {nameOf(x)}
                </a>
              ))}
          </span>
          <LinkButton href={`${home}#get`} size="sm">
            {copy.nav.download}
          </LinkButton>
        </div>
      </nav>
      {children}
      <Footer />
    </>
  );
}

function List({ items }: { items: Article[] }) {
  return (
    <ul className="doc-list">
      {items.map((a) => (
        <li key={a.slug}>
          <a href={`/${slugOf(a.lang)}/compare/${a.slug}/`}>
            <h2>{a.title}</h2>
            <p>{a.description}</p>
          </a>
        </li>
      ))}
    </ul>
  );
}

function End() {
  return (
    <div className="doc-end">
      <p>{seo.faq.items[0].a}</p>
      <LinkButton href={`/${slugOf(lang())}/#get`} size="md">
        {copy.hero.primary}
      </LinkButton>
    </div>
  );
}

export async function article(a: Article, langs: Lang[], others: Article[]): Promise<Page> {
  await applyLang(a.lang);
  const w = labelsOf(a.lang);
  const html = renderToString(
    <Shell langs={langs} path={`compare/${a.slug}/`}>
      <main className="doc">
        <nav className="doc-crumbs" aria-label={w.compareTitle}>
          <a href={`/${slugOf(a.lang)}/`}>Captae</a>
          <span aria-hidden>/</span>
          <a href={`/${slugOf(a.lang)}/compare/`}>{w.compareTitle}</a>
        </nav>
        <article>
          <h1>{a.title}</h1>
          <p className="doc-lede">{a.description}</p>
          <p className="doc-date">
            <time dateTime={a.updated}>{w.updated.replace("{d}", day(a.updated, a.lang))}</time>
          </p>
          <div className="doc-body" dangerouslySetInnerHTML={{ __html: a.html }} />
          {a.faq.length > 0 && (
            <div className="doc-body">
              <h2>{w.faq}</h2>
              {a.faq.map((x) => (
                <div key={x.q}>
                  <h3>{x.q}</h3>
                  <p>{x.a}</p>
                </div>
              ))}
            </div>
          )}
        </article>
        <End />
        {others.length > 0 && (
          <>
            <div className="doc-body">
              <h2>{w.more}</h2>
            </div>
            <List items={others.slice(0, 3)} />
            <a className="site-arrow-link" href={`/${slugOf(a.lang)}/compare/`}>
              {w.all}
              <Icon icon={ArrowRight02Icon} size={14} />
            </a>
          </>
        )}
      </main>
    </Shell>,
  );
  return { ...split(html), seo };
}

export async function compareIndex(l: Lang, langs: Lang[], items: Article[]): Promise<Page> {
  await applyLang(l);
  const w = labelsOf(l);
  const html = renderToString(
    <Shell langs={langs} path="compare/">
      <main className="doc">
        <nav className="doc-crumbs" aria-label="Captae">
          <a href={`/${slugOf(l)}/`}>Captae</a>
        </nav>
        <h1>{w.compareTitle}</h1>
        <p className="doc-lede">{w.compareLede}</p>
        <List items={items} />
      </main>
    </Shell>,
  );
  return { ...split(html), seo };
}

/** 没有这个页面。不知道访客用什么语言，用英文，列出各语言的首页 */
export async function notFound(): Promise<Page> {
  await applyLang("en");
  const html = renderToString(
    <Shell langs={[]} path="">
      <main className="doc">
        <h1>Page not found</h1>
        <p className="doc-lede">There is no page at this address.</p>
        <ul className="doc-list">
          {LANGS.map((x) => (
            <li key={x.code}>
              <a href={`/${slugOf(x.code)}/`} hrefLang={x.code} lang={x.code}>
                <h2>{x.name}</h2>
              </a>
            </li>
          ))}
        </ul>
      </main>
    </Shell>,
  );
  return { ...split(html), seo };
}
