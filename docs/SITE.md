# 官网（captae.app）

代码在 `apps/desktop/src/site/`，构建配置是 `apps/desktop/vite.site.config.ts` 和 `vite.site.pages.ts`。产物 `apps/desktop/dist-site/` 是一个纯静态的文件夹。

## 页面

| 地址 | 内容 | 从哪来 |
|---|---|---|
| `/`、`/<语言>/` | 落地页，8 种语言；根地址写的是英文，打开后按浏览器语言换 | `main.tsx`，文案在 `copy.ts`、`locales/`；标题、摘要、常见问题在 `seo/<语言>.json` |
| `/<语言>/compare/` | 对比文章列表 | 有文章的语言才有 |
| `/<语言>/compare/<slug>/` | 对比文章 | `articles/<语言>/<slug>.md` |
| `/sitemap.xml`、`/robots.txt`、`/llms.txt`、`/404.html` | 给搜索引擎和 AI 助手的 | 构建时写 |

- 正文在构建时就写进 HTML（`server.tsx`）：多数 AI 助手的爬虫不执行脚本。落地页在浏览器里接着用同一份（hydrate），所以组件第一次画不能看屏幕宽度、系统、时区；要看的用 `media.ts` 的 `useMedia`。
- 每页都有 canonical、hreflang、分享卡片和结构化数据（schema.org）。结构化数据里只写页面上看得到、站得住的事实，不写评分。
- 改了产品的事实（支持的系统、网站、许可证、隐私），`seo/` 的 8 份一起改。
- 分享卡片 `public/og/<语言>.jpg` 用 `node scripts/site-og.mjs` 重新拍。

## 写对比文章

```markdown
---
title: 标题
description: 一两句摘要，也是搜索结果里的那段话
date: 2026-12-30
updated: 2026-12-30
faq:
  - q: 问题
    a: 回答，纯文字
---

正文从二级标题（##）开始，用标准 Markdown。
```

- 语言目录名照 `locales/`（`zh-CN`、`en`）；同一篇在各语言里文件名相同，会互相标成对应的语言版本。
- 站内链接写 `/zh-cn/compare/<slug>/`。原始 HTML 当文字显示，还不支持图片。
- 加新语言时在 `server.tsx` 的 `LABELS` 补一行小字，不补构建会报错。
- 对手的价格和功能写清查证日期和出处。

## 构建和部署

```bash
cd apps/desktop
npm run build:site        # 环境变量带 GITHUB_TOKEN，免得问最新版本时被限流
```

部署在 Railway（项目 captae，服务 site），没有连 GitHub，合并以后不会自动上线：把 `dist-site/` 这个文件夹传上去（在里面 `railway up`）。文件夹里带着 `Caddyfile`，没有的地址回 404。

部署以后：

1. 打开 `/en/`、`/zh-cn/`、随便一个不存在的地址（要是 404）、`/sitemap.xml`、`/llms.txt`。
2. `node scripts/site-indexnow.mjs`，把地址报给 Bing 等搜索引擎。
3. Google 要在 Search Console 里提交一次 `https://captae.app/sitemap.xml`（只用交一次）。
