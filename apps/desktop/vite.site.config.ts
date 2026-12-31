// 官网落地页（src/site/）：和桌面端共用 theme.css 的变量、affectUI 免费组件、parts 和 App 的词表，不进程序。
// npm run dev:site 本地看；npm run build:site 输出到 apps/desktop/dist-site/（不进仓库，.gitignore 里写着），整个文件夹放到静态托管上就能用。
// 两件额外的事（下面两个小插件）：
// - 页面（vite.site.pages.ts）：根地址和每种语言（/zh-cn/、/en/……）各出一个页面，正文、标题、摘要、结构化数据都写在 HTML 里，不执行脚本的爬虫也读得到；
//   对比文章、sitemap.xml、robots.txt、llms.txt、404 也在那里写。
// - 演示版：「界面一览」嵌的是 App 的演示版（npm run build:mock 的产物 dist-mock/index.html），发布在 /demo/；本地看时开发服务器也在 /demo/ 给它。
// 另外，构建和起开发服务器时先问一次 GitHub 最新一版的安装包，写进页面（__CAPTAE_RELEASE__，页尾的下载列表用，见 src/site/download.tsx）。
// 环境变量里有 GITHUB_TOKEN 就带上（不登录每个 IP 每小时只能问 60 次）；没问到只提醒，不中断构建，页面打开后浏览器里还会再问。
import { defineConfig, type InlineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { copyFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fetchLatestRelease, installersOf, LATEST_API, type Release } from "./src/site/release";
import { compareLangs, readArticles, writePages } from "./vite.site.pages";

const src = fileURLToPath(new URL("./src", import.meta.url));
const out = fileURLToPath(new URL("./dist-site", import.meta.url));
const demoHtml = fileURLToPath(new URL("./dist-mock/index.html", import.meta.url));
/** 对比文章（src/site/articles/）；页脚的「下载器对比」链接要知道哪些语言有 */
const articles = readArticles();

function pages(release: Release | null, ssr: InlineConfig): Plugin {
  return {
    name: "captae-site-pages",
    apply: "build",
    closeBundle: () => writePages({ out, release, articles, ssr }),
  };
}

function demo(): Plugin {
  const need = () => {
    if (!existsSync(demoHtml)) throw new Error("没有演示版：先在 apps/desktop 里 npm run build:mock");
  };
  return {
    name: "captae-site-demo",
    configureServer(server) {
      server.middlewares.use("/demo", (req, res, next) => {
        if (req.url && req.url !== "/" && !req.url.startsWith("/?")) return next();
        need();
        res.setHeader("Content-Type", "text/html; charset=utf-8");
        res.end(readFileSync(demoHtml));
      });
    },
    closeBundle() {
      need();
      mkdirSync(join(out, "demo"), { recursive: true });
      copyFileSync(demoHtml, join(out, "demo", "index.html"));
    },
  };
}

/** 构建时问一次最新一版；没问到返回 null，并在终端里说一声 */
async function latestRelease() {
  const token = process.env.GITHUB_TOKEN;
  const r = await fetchLatestRelease({ headers: token ? { Authorization: `Bearer ${token}` } : {}, signal: AbortSignal.timeout(15_000) });
  if (r) console.log(`[captae-site] 下载列表用 ${r.tag}：${installersOf(r).map((x) => x.name).join("、")}`);
  else console.warn(`[captae-site] 没问到 GitHub 最新一版（${LATEST_API}），页面里的下载列表要等浏览器自己问到`);
  return r;
}

export default defineConfig(async () => {
  const release = await latestRelease();
  // 浏览器的包和写 HTML 用的那一份（ssr）要一样，画出来的才对得上
  const shared = {
    root: fileURLToPath(new URL("./src/site", import.meta.url)),
    base: "/",
    define: { __CAPTAE_RELEASE__: JSON.stringify(release), __CAPTAE_COMPARE__: JSON.stringify(compareLangs(articles)) },
    resolve: { alias: { "@": src } },
  };
  return {
    ...shared,
    plugins: [react(), pages(release, { ...shared, plugins: [react()] }), demo()],
    clearScreen: false,
    // 本机装依赖时 fsevents 的安装脚本被跳过了，开发服务器收不到文件改动的通知（改了代码页面还是旧的）：改成每 0.3 秒查一次
    server: { port: 5181, watch: { usePolling: true, interval: 300 } },
    build: {
      outDir: out,
      emptyOutDir: true,
      target: "es2022",
      chunkSizeWarningLimit: 1000,
    },
  };
});
