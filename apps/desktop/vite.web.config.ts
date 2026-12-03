// 网页版（自己部署的 Captae 服务器给浏览器的界面）：npm run build:web，产物在 dist-web/，服务器程序（crates/captae-server）用 CAPTAE_WEB_DIR 指到它。
// 同一份界面代码，两处按构建换掉：
//   - 和后端说话的 lib/bridge.ts（Tauri 的 invoke）换成 web/bridge.ts（HTTP + WebSocket）。所有落到 lib/bridge.ts 的引用都换，界面别的地方不用改；
//   - @tauri-apps/api 换成空实现（web/tauri-stub.ts），Tauri 的包不进网页版。
// 出两份互不相干的产物（各跑一次构建，`--mode web` 和 `--mode login`）：
//   - 主界面：dist-web/index.html 和 dist-web/assets/。服务器只给登录过的；
//   - 登录前的几页（认领、设通行密钥、登录……）：dist-web/_login/。不登录就能拿，所以它自己带齐要用的东西，不引用主界面的任何文件。
// 桌面端的构建（vite.config.ts 的 build、build:mock）不经过这个文件，产物不受影响。
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

const src = fileURLToPath(new URL("./src", import.meta.url));
const desktopBridge = fileURLToPath(new URL("./src/lib/bridge.ts", import.meta.url));
const webBridge = fileURLToPath(new URL("./src/web/bridge.ts", import.meta.url));
const tauriStub = fileURLToPath(new URL("./src/web/tauri-stub.ts", import.meta.url));

/** 落到 lib/bridge.ts 的引用（"@/lib/bridge"、"./lib/bridge"、"../lib/bridge"……）一律换成 web/bridge.ts */
function swapBridge(): Plugin {
  return {
    name: "captae-web-bridge",
    enforce: "pre",
    async resolveId(source, importer, options) {
      if (!importer || !/bridge/.test(source)) return null;
      const r = await this.resolve(source, importer, { ...options, skipSelf: true });
      return r && r.id.split("?")[0] === desktopBridge ? webBridge : null;
    },
  };
}

/** index.html：<html> 上加 data-web（界面据此按网页版画，web/env.ts）；登录前那一份换入口 */
function webHtml(login: boolean): Plugin {
  return {
    name: "captae-web-html",
    transformIndexHtml: {
      order: "pre",
      handler(html) {
        const out = html.replace("<html ", "<html data-web ");
        return login ? out.replace("/src/main.tsx", "/src/web/first/entry.tsx") : out;
      },
    },
  };
}

export default defineConfig(({ mode }) => {
  const login = mode === "login";
  return {
    base: login ? "/_login/" : "/",
    plugins: [react(), swapBridge(), webHtml(login)],
    resolve: {
      alias: [
        { find: /^@tauri-apps\/api(\/.*)?$/, replacement: tauriStub },
        { find: "@", replacement: src },
      ],
    },
    clearScreen: false,
    build: {
      // 先出主界面（清空 dist-web），再出登录前那一份（只清空 dist-web/_login）
      outDir: login ? "dist-web/_login" : "dist-web",
      emptyOutDir: true,
      target: "safari16",
      // 服务器给页面的内容安全策略不许内联脚本：关掉 modulepreload 的内联补丁
      modulePreload: { polyfill: false },
      chunkSizeWarningLimit: 2000,
    },
  };
});
