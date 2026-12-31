// 网页标题、摘要和「常见问题」：给搜索引擎和 AI 助手看的说明文字，照 README 的事实写，和落地页的营销文案（copy.ts）分开放。
// 每种语言一份，在 seo/<语言>.json。改了产品的事实（支持的系统、网站、许可证、隐私）时，8 份一起改。
// 用在三处：<title> 和 <meta name="description">（构建时写进每个页面）、页面上的「常见问题」、结构化数据（vite.site.pages.ts）。
import type { Lang } from "@/i18n";

export type Qa = { q: string; a: string };
export type Seo = {
  meta: { title: string; description: string };
  /** 页脚里去对比文章列表的链接 */
  compare: string;
  faq: { title: string; items: Qa[] };
};

const files = import.meta.glob<Seo>("./seo/*.json", { import: "default" });
export const loadSeo = (l: Lang): Promise<Seo> => files[`./seo/${l}.json`]!();

/** 现在这种语言的那一份；换语言时 i18n.ts 的 applyLang 换掉它 */
export let seo: Seo = { meta: { title: "", description: "" }, compare: "", faq: { title: "", items: [] } };
export function setSeo(s: Seo) {
  seo = s;
}

declare const __CAPTAE_COMPARE__: Lang[];
const HAS_COMPARE: Lang[] = typeof __CAPTAE_COMPARE__ === "undefined" ? [] : __CAPTAE_COMPARE__;

/** 看这种语言的人该去哪种语言的对比文章：有本语言的用本语言，繁体中文退回简体，其他退回英文；都没有返回 null */
export function compareLang(l: Lang): Lang | null {
  const order: Lang[] = l === "zh-TW" ? ["zh-TW", "zh-CN", "en"] : [l, "en"];
  return order.find((x) => HAS_COMPARE.includes(x)) ?? null;
}
