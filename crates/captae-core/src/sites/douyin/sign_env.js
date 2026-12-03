// 抖音详情请求的签名：给抖音网页自己的签名脚本搭一个假的浏览器环境（Captae 自己写的，AGPL-3.0-or-later）。
//
// 这个文件不单独运行。`sign.rs` 把一行 `const CFG = {...};` 拼在它前面，从标准输入交给 deno：
//   deno run --no-prompt --no-config --no-lock --no-npm --no-remote --ext=js -
// 不给任何权限（不能联网、不能读写文件、不能读环境变量、不能起进程）：CFG.script 是运行时从抖音取来的、混淆过的别人的代码。
//
// 做法：不读脚本里的算法。照网页的样子放好 window / document / navigator / XMLHttpRequest，把脚本当 <script> 执行一遍，
// 它会把 XMLHttpRequest 包一层；再用假的 XMLHttpRequest「发」一次详情请求，看它交给原来的 open / send 的地址，
// 后面多出来的参数（timestamp、x-secsdk-web-signature）就是签名。假的 XMLHttpRequest 只记账，什么都不发。
//
// 输出一行 `CAPTAE-SIGN|{...}`：{ ok, url, cookie, added, missing, error }。
// missing 是脚本要了而这里没有的环境项：抖音改了脚本以后签不出来时，照它补。

const print = console.log.bind(console);
const quit = Deno.exit.bind(Deno);
const MARK = "CAPTAE-SIGN|";
const page = new URL(CFG.page);
const UA = CFG.ua;

// ---- 记账：脚本要了什么这里没有 ----
const missing = new Set();
function watch(obj, name) {
  return new Proxy(obj, {
    get(t, p, r) {
      if (typeof p === "string" && !(p in t)) missing.add(`${name}.${p}`);
      return Reflect.get(t, p, r);
    },
  });
}
const noop = () => {};

// ---- 假的浏览器环境：只放普通 Chrome 里最基本的东西 ----
const eventTarget = { addEventListener: noop, removeEventListener: noop, dispatchEvent: () => true };
const store = () => {
  const m = new Map();
  return watch({
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => void m.set(k, String(v)),
    removeItem: (k) => void m.delete(k),
    clear: () => m.clear(),
    key: (i) => [...m.keys()][i] ?? null,
    get length() {
      return m.size;
    },
  }, "storage");
};
const jar = new Map();
for (const c of String(CFG.cookie || "").split(";")) {
  const i = c.indexOf("=");
  if (i > 0) jar.set(c.slice(0, i).trim(), c.slice(i + 1).trim());
}
const canvasCtx = watch({
  fillRect: noop, fillText: noop, strokeText: noop, beginPath: noop, arc: noop, closePath: noop, fill: noop, stroke: noop, rect: noop,
  moveTo: noop, lineTo: noop, measureText: () => ({ width: 42 }), getImageData: () => ({ data: new Uint8ClampedArray(16) }),
  isPointInPath: () => false, createLinearGradient: () => ({ addColorStop: noop }),
  getExtension: () => null, getParameter: () => null, getSupportedExtensions: () => [],
}, "canvasCtx");
function element(tag) {
  const el = {
    tagName: tag.toUpperCase(), nodeName: tag.toUpperCase(), style: {}, children: [], childNodes: [], attributes: {},
    setAttribute(k, v) { this.attributes[k] = v; },
    getAttribute(k) { return this.attributes[k] ?? null; },
    appendChild(c) { this.children.push(c); return c; },
    removeChild(c) { return c; },
    remove: noop,
    getBoundingClientRect: () => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0 }),
    ...eventTarget,
  };
  if (tag === "canvas") {
    el.width = 300;
    el.height = 150;
    el.getContext = () => canvasCtx;
    el.toDataURL = () => "data:image/png;base64,iVBORw0KGgo=";
  }
  return watch(el, `<${tag}>`);
}
// 网页里签名脚本的那个 <script> 标签：脚本靠它知道自己是哪个项目的
const tag = element("script");
tag.setAttribute("project-id", String(CFG.projectId));
tag.src = CFG.scriptUrl;
let current = null;
const document = watch({
  get cookie() {
    return [...jar].map(([k, v]) => `${k}=${v}`).join("; ");
  },
  set cookie(v) {
    const first = String(v).split(";")[0];
    const i = first.indexOf("=");
    if (i > 0) jar.set(first.slice(0, i).trim(), first.slice(i + 1).trim());
  },
  get currentScript() {
    return current;
  },
  referrer: "",
  title: "抖音",
  URL: page.href,
  domain: page.hostname,
  readyState: "complete",
  visibilityState: "visible",
  hidden: false,
  characterSet: "UTF-8",
  compatMode: "CSS1Compat",
  documentElement: element("html"),
  body: element("body"),
  head: element("head"),
  createElement: (t) => element(String(t).toLowerCase()),
  createEvent: () => ({ initEvent: noop }),
  getElementById: () => null,
  getElementsByTagName: () => [],
  getElementsByClassName: () => [],
  querySelector: (sel) => (String(sel).includes("secsdk") ? tag : null),
  querySelectorAll: () => [],
  hasFocus: () => true,
  ...eventTarget,
}, "document");
// 真浏览器里 navigator 的属性都在 Navigator.prototype 上，脚本会去那里看
const navProto = {
  userAgent: UA,
  appVersion: UA.replace(/^Mozilla\//, ""),
  appName: "Netscape",
  appCodeName: "Mozilla",
  product: "Gecko",
  productSub: "20030107",
  vendor: "Google Inc.",
  vendorSub: "",
  platform: "Linux x86_64",
  language: "zh-CN",
  languages: ["zh-CN", "zh"],
  cookieEnabled: true,
  onLine: true,
  webdriver: false,
  hardwareConcurrency: 8,
  deviceMemory: 8,
  maxTouchPoints: 0,
  doNotTrack: null,
  plugins: Object.assign([], { item: () => null, namedItem: () => null, refresh: noop }),
  mimeTypes: Object.assign([], { item: () => null, namedItem: () => null }),
  connection: { effectiveType: "4g", rtt: 50, downlink: 10, saveData: false },
  javaEnabled: () => false,
  sendBeacon: () => true,
  getBattery: () => Promise.resolve({ charging: true, level: 1, chargingTime: 0, dischargingTime: Infinity }),
  permissions: { query: () => Promise.resolve({ state: "prompt" }) },
};
const navigator = watch(Object.create(watch(navProto, "Navigator.prototype")), "navigator");
const location = watch({
  href: page.href, origin: page.origin, protocol: page.protocol, host: page.host, hostname: page.hostname, port: "", pathname: page.pathname, search: page.search, hash: "",
  toString: () => page.href, reload: noop, replace: noop, assign: noop,
}, "location");
const screen = watch({ width: 1920, height: 1080, availWidth: 1920, availHeight: 1040, colorDepth: 24, pixelDepth: 24, availLeft: 0, availTop: 0, orientation: { type: "landscape-primary", angle: 0 } }, "screen");

// 假的 XMLHttpRequest / fetch：只记下脚本最后交过来的地址，不联网
const sent = [];
class FakeXHR {
  static UNSENT = 0; static OPENED = 1; static HEADERS_RECEIVED = 2; static LOADING = 3; static DONE = 4;
  readyState = 0; status = 0; responseText = ""; response = ""; responseType = ""; responseURL = ""; withCredentials = false; timeout = 0;
  onreadystatechange = null; onload = null; onerror = null; onloadend = null;
  _u = "";
  open(_m, u) { this._u = String(u); this.readyState = 1; }
  setRequestHeader() {}
  getResponseHeader() { return null; }
  getAllResponseHeaders() { return ""; }
  overrideMimeType() {}
  abort() {}
  addEventListener() {}
  removeEventListener() {}
  send() { sent.push(this._u); }
}
const fakeFetch = (input) => {
  sent.push(typeof input === "string" ? input : input?.url ?? String(input));
  return new Promise(() => {}); // 永远不回
};

const g = globalThis;
// deno 把 Object.prototype.__proto__ 去掉了，浏览器里有，脚本要用（navigator.__proto__）：加回去
if (!("__proto__" in Object.prototype)) {
  Object.defineProperty(Object.prototype, "__proto__", {
    configurable: true,
    get() { return Object.getPrototypeOf(this); },
    set(v) { if (v === null || typeof v === "object" || typeof v === "function") Object.setPrototypeOf(this, v); },
  });
}
const define = (k, v) => Object.defineProperty(g, k, { value: v, configurable: true, writable: true });
// Deno 这个全局对象留着不动：它的功能都没有权限，脚本拿去也做不了什么；拿掉的话 deno 自己的内部代码会出错
// （deno 2.9.8 里 node: 模块初始化时要读它，拿掉以后报 ReferenceError，整个进程退出；2.8.2 没事。2026-12-03）。
// 浏览器里没人接的 Promise 出错、定时器里抛的错只在控制台记一行，网页照常；deno 默认会让进程退出。照浏览器的来
g.addEventListener("unhandledrejection", (e) => e.preventDefault());
g.addEventListener("error", (e) => e.preventDefault());
define("document", document);
define("navigator", navigator);
define("location", location);
define("screen", screen);
define("localStorage", store());
define("sessionStorage", store());
define("XMLHttpRequest", FakeXHR);
define("fetch", fakeFetch);
define("innerWidth", 1280); define("innerHeight", 713); define("outerWidth", 1280); define("outerHeight", 800);
define("devicePixelRatio", 1); define("screenX", 0); define("screenY", 0); define("pageXOffset", 0); define("pageYOffset", 0);
define("history", { length: 2, state: null, pushState: noop, replaceState: noop });
define("chrome", { runtime: {}, loadTimes: noop, csi: noop, app: {} });
define("Image", class { set src(_v) {} });
define("MutationObserver", class { observe() {} disconnect() {} });
define("requestAnimationFrame", (f) => setTimeout(() => f(performance.now()), 16));
// 脚本往 window 上挂的事件处理不真的挂（load、beforeunload 这些在这里没有意义）。dispatchEvent 留着 deno 自己的：
// 上面那两个处理要靠它收到事件
define("addEventListener", noop);
define("removeEventListener", noop);
define("top", g); define("self", g); define("parent", g); define("frames", g);
define("window", new Proxy(g, {
  get(t, p) {
    if (typeof p === "string" && !(p in t)) missing.add(`window.${p}`);
    return t[p];
  },
}));

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const out = { ok: false };
try {
  // 间接 eval：在全局作用域里执行，和 <script> 一样
  current = tag;
  (0, eval)(CFG.script);
  current = null;
  const base = new URL(CFG.api, page);
  // 脚本自己的初始化是异步的：隔一会儿试一次，签上了就停（最多等 CFG.waitMs）
  const deadline = Date.now() + Number(CFG.waitMs || 2000);
  let signed = null;
  while (!signed) {
    const before = sent.length;
    const x = new g.XMLHttpRequest();
    x.open("GET", CFG.api, true);
    x.setRequestHeader("Accept", "application/json, text/plain, */*");
    x.send(null);
    await sleep(60);
    for (const u of sent.slice(before)) {
      const q = new URL(u, page).searchParams;
      if (q.get("x-secsdk-web-signature")) {
        signed = u;
        out.added = [...q.keys()].filter((k) => !base.searchParams.has(k));
      }
    }
    if (!signed && Date.now() > deadline) break;
    if (!signed) await sleep(120);
  }
  if (signed) {
    out.ok = true;
    out.url = new URL(signed, page).href;
  } else {
    out.error = "脚本执行了，但请求上没有多出签名";
  }
  // 脚本自己还会写 cookie（x-web-secsdk-uid），请求时要带上
  out.cookie = document.cookie;
} catch (e) {
  out.error = String(e?.stack ?? e).slice(0, 800);
}
out.missing = [...missing].slice(0, 80);
print(MARK + JSON.stringify(out));
quit(0);
