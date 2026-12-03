// 登录前那一份构建的入口（vite.web.config.ts 的 --mode login，产物在 dist-web/_login/）。
// 服务器在没登录时给的就是这一页（不管打开的是哪个地址）；浏览器插件来连接时（/connect）登录以后给的也是它。
// 先问服务器现在的状态（GET /auth/state），由它决定画哪一页：没人认领 → 认领；认领了没设密钥 → 通行密钥
//（地址是局域网 IP → 访问密码或说明页；127.0.0.1 → 换成 localhost）；设好了没登录 → 登录页。
// 界面语言按浏览器的（服务器在容器里，它的系统语言没有意义）。
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@/theme.css";
import { loadAndSetLang, parseLang, setCatalogs, t } from "@/i18n";
import { Button } from "@/components/ui/button";
import { fetchState, pageFor } from "./api";
import { FirstRun } from "./index";
import { Elsewhere } from "./Login";
import "../web.css";

setCatalogs(import.meta.glob("../../i18n/locales/*/*.json", { import: "default" }));

/** 连不上服务器（正在重启、断网了）：一句话和「再试一次」 */
function Offline() {
  return (
    <div className="cp wb">
      <div className="cp-offline">
        <b>{t("连不上 Captae 服务器")}</b>
        <span>{t("服务器可能正在重启，或者这台设备断网了。连上以后这一页会自己恢复；一直不行的话，看看服务器的日志。")}</span>
        <Button variant="secondary" size="sm" className="cp-pill" onClick={() => location.reload()}>
          {t("再试一次")}
        </Button>
      </div>
    </div>
  );
}

async function start() {
  await loadAndSetLang(parseLang(navigator.language) ?? "en").catch((e) => console.error(e));
  const root = createRoot(document.getElementById("root")!);
  const st = await fetchState();
  if (!st) {
    root.render(<Offline />);
    // 服务器回来了就自己恢复
    const timer = window.setInterval(async () => (await fetchState()) && (window.clearInterval(timer), location.reload()), 5000);
    return;
  }
  // 打开的地址和服务器认的对外地址对不上：登录的请求都会被拒，先说明该用哪个地址
  if (st.origin && st.origin !== location.origin) {
    root.render(
      <StrictMode>
        <Elsewhere origin={st.origin} />
      </StrictMode>,
    );
    return;
  }
  const page = pageFor(st);
  // 已经登录了（在别的标签页登录的、按了后退）：去主界面
  if (!page) return location.replace("/");
  root.render(
    <StrictMode>
      <FirstRun page={page} />
    </StrictMode>,
  );
}

start();
