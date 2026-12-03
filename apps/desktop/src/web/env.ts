// 网页版（1.0 设计稿 D2）：是不是在浏览器里打开自己部署的 Captae 服务器。
// 正式版由 HTTP 版的 bridge 在 <html> 上加 data-web（验证 S3 的原型已经这样做）；演示构建里网址带 &web 就算。
// 这个文件不引用主界面和 Tauri 的任何东西，登录前的独立页面也用它。
//
// 演示构建的网址参数（都要和 ?mock 一起用）：
//   &web                主界面按网页版画（没有窗口按钮、侧栏底部是服务器状态、设置换成网页版的几组……）
//   &web=<页面>         登录前的独立页面，见 web/first/index.tsx 的表；&st=<状态> 选这一页的某个状态
//   &store=r2           存储是对象存储（R2）；不带是服务器上的本地盘
//   &srv=low|down       服务器空间快满了 / 连不上
//   &auth=password      这台服务器开了访问密码（设置里多一行「访问密码」）
const q = new URLSearchParams(location.search);
const inTauri = "__TAURI_INTERNALS__" in window;

/** 网页版 */
export const WEB = !inTauri && (document.documentElement.hasAttribute("data-web") || q.has("web"));
if (WEB) document.documentElement.dataset.web = "";

/** 这次是不是带着演示后端（开发服务器、演示构建里网址带 ?mock）。网页版的正式构建里永远是 false，演示的那几段整个被去掉 */
export const MOCK = (import.meta.env.DEV || import.meta.env.MODE === "mock") && q.has("mock");

/** 登录前的独立页面的名字（演示构建用网址参数选；正式版由服务器按登录状态决定给哪一页，见 first/entry.tsx）。空 = 主界面 */
export const WEB_PAGE = WEB && MOCK ? (q.get("web") ?? "") : "";
/** 这一页的状态（截图用）。只在演示构建里认：正式的网页版不让网址里的参数改页面的样子 */
export const WEB_ST = MOCK ? (q.get("st") ?? "") : "";
/** 演示参数（同上，只在演示构建里认） */
export const webParam = (k: string) => (MOCK ? (q.get(k) ?? "") : "");

/** 浏览器地址栏里的服务器地址。演示构建是从 file:// 打开的，换成一个示例地址 */
export function serverOrigin(): string {
  if (location.protocol === "file:" || MOCK) return webParam("origin") || "https://captae.example.com";
  return location.origin;
}
/** 只要主机名和端口：captae.example.com、192.168.1.9:8787 */
export const serverHost = () => serverOrigin().replace(/^https?:\/\//, "");

/** 这个地址下浏览器给不给用通行密钥（验证 S3 第 4 节）：
 *  - ok        https 或者 localhost
 *  - loopback  http://127.0.0.1：是安全环境，但 IP 不能当通行密钥的域名，换成 localhost 就行
 *  - insecure  http://192.168.x.x 这类：浏览器里通行密钥的接口干脆不存在，也没有报错，只能自己先看 isSecureContext */
export type PasskeyEnv = "ok" | "loopback" | "insecure";
export function passkeyEnv(origin = serverOrigin()): PasskeyEnv {
  let u: URL;
  try {
    u = new URL(origin);
  } catch {
    return "insecure";
  }
  const h = u.hostname.replace(/^\[|\]$/g, "");
  if (/^127\./.test(h) || h === "::1") return "loopback";
  if (u.protocol === "https:" || h === "localhost" || h.endsWith(".localhost")) return "ok";
  return "insecure";
}
