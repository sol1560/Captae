// 界面里指到部署文档的链接。文档有中文（docs/DEPLOY.md）和英文（docs/DEPLOY.en.md）两份，小节的锚点两份是一样的（文档里显式写的 <a id>）：
// 简体、繁体中文的界面指到中文那份，别的语言指到英文那份。
// 要在画的时候调（界面语言会换），不要在模块最外面先算好。这个文件不引用主界面的东西，登录前那几页也用它。
import { lang } from "@/i18n";

const BASE = "https://github.com/sol1560/Captae/blob/main/docs/";

/** 部署文档里的一节。anchor 是文档里 <a id="…"> 的那个名字（reverse-proxy、cloudflare-tunnel、tailscale、speech-to-text、extension……） */
export function deployDoc(anchor: string): string {
  return `${BASE}${lang().startsWith("zh") ? "DEPLOY.md" : "DEPLOY.en.md"}#${anchor}`;
}
