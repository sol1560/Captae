// 画面那一块（.pl-hole）：macOS 上 libmpv 的画面是网页下面的原生层，网页在这一块不画东西，画面从下面透上来。
// 这个文件做两件事：
// 1. 把这一块现在的位置报给原生视图（命令 player_rect）。每一帧量一次，变了才发；窗口缩放、侧栏收起展开、右栏换成浮卡、
//    进出放大后的预览都走这一条。这一块不放在会滚动的容器里（滚动在另一条线程上，脚本知道得晚）：右栏的详情卡在播放时
//    预览固定在上面、下面那一截自己滚（player.css 的 .lib-dscroll）。
//    实测（docs/DESIGN.md 第 9.4 节）：位置一量到就发，不等、不补偿；区域大小变化时最多错 1 帧，拖窗口边时最多 6 点、1–3 帧。
// 2. 给挡着它的几层底色开一个同样大小的圆角洞。从这一块往上到窗口，画着不透明的底的有：
//    - 画面的外框（.ws-screen、.cp-preview）和播放器自己（.pl）：整块就是画面，直接不画底（[data-hole-frame]、.pl[data-hole]）
//    - 右栏的卡片（.cp-dcard）、主区的面板（.cp-main）：底改由 ::before 来画，按这里算的路径裁掉画面那一块（[data-hole] + --hole-clip）。
//      圆角也在这条路径里，所以画面四个角露出来的是卡片、面板自己的底色，不用另外补角
//    - 右栏是浮卡时（窄窗口），卡片底下还压着会滚的素材网格（.cp-listwrap）：整个裁掉那一块（[data-hole-cut]）
//    - body 和窗口骨架（.cp-window）：它们的底色和窗口本身的背景色是同一个（tauri.conf.json 的 backgroundColor = theme.css 的 --side），
//      这一块挂着的时候不画（:root[data-under]），露出来的还是那个颜色
//    样式都在 player.css 的「原生画面层」一段。
import { invoke } from "@/lib/bridge";

/** 底由 ::before 画、要开洞的祖先 */
const HOLED = ".cp-dcard, .cp-main";
/** 画面的外框（圆角从它身上读） */
const FRAME = ".ws-screen, .cp-preview";

let el: HTMLElement | null = null;
/** [元素, 怎么开洞]：before = 裁它的 ::before；self = 裁它自己（连里面的东西一起） */
let cut: [HTMLElement, "before" | "self"][] = [];
let frame: HTMLElement | null = null;
let raf = 0;
let last = "";
let ro: ResizeObserver | null = null;

const snap = (v: number) => {
  const d = window.devicePixelRatio || 1;
  return Math.round(v * d) / d;
};
const n = (v: number) => +v.toFixed(2);

/** 一个带圆角洞的整块：外面一圈是这个祖先自己，里面是画面那一块（evenodd） */
function holePath(W: number, H: number, x: number, y: number, w: number, h: number, r: number): string {
  const R = n(Math.max(0, Math.min(r, w / 2, h / 2)));
  const [x0, y0, x1, y1] = [n(x), n(y), n(x + w), n(y + h)];
  const inner = R
    ? `M${n(x + R)} ${y0}H${n(x + w - R)}A${R} ${R} 0 0 1 ${x1} ${n(y + R)}V${n(y + h - R)}A${R} ${R} 0 0 1 ${n(x + w - R)} ${y1}H${n(x + R)}A${R} ${R} 0 0 1 ${x0} ${n(y + h - R)}V${n(y + R)}A${R} ${R} 0 0 1 ${n(x + R)} ${y0}Z`
    : `M${x0} ${y0}H${x1}V${y1}H${x0}Z`;
  return `path(evenodd, "M0 0H${n(W)}V${n(H)}H0Z${inner}")`;
}

function push(force = false): Promise<unknown> | null {
  if (!el) return null;
  const b = el.getBoundingClientRect();
  const x = snap(b.left);
  const y = snap(b.top);
  const w = snap(b.right) - x;
  const h = snap(b.bottom) - y;
  let key = `${x},${y},${w},${h},${window.innerHeight}`;
  const boxes = cut.map(([a]) => a.getBoundingClientRect());
  for (const a of boxes) key += `|${n(a.left)},${n(a.top)},${n(a.width)},${n(a.height)}`;
  if (!force && key === last) return null;
  last = key;
  const r = frame ? parseFloat(getComputedStyle(frame).borderTopLeftRadius) || 0 : 0;
  cut.forEach(([a], i) => {
    const ab = boxes[i];
    a.style.setProperty("--hole-clip", holePath(ab.width, ab.height, x - ab.left, y - ab.top, w, h, r));
  });
  return invoke("player_rect", { x, y, w, h, vh: window.innerHeight }).catch(() => undefined);
}

function tick() {
  raf = 0;
  if (!el) return;
  push();
  raf = requestAnimationFrame(tick);
}
const onResize = () => void push();

/** 画面那一块挂上了。placed 在原生层第一次摆到位以后调（这之前页面还盖着封面，免得中间露一下别的）。返回摘掉时要调的函数 */
export function mountHole(node: HTMLElement, placed: () => void): () => void {
  // 同一个播放器换地方（小预览放大）：旧的那一块先撤，原生层不用藏，接着挪到新位置
  unmount(false);
  el = node;
  frame = node.closest<HTMLElement>(FRAME);
  if (frame) frame.dataset.holeFrame = "";
  cut = [];
  for (let a = node.parentElement?.closest<HTMLElement>(HOLED) ?? null; a; a = a.parentElement?.closest<HTMLElement>(HOLED) ?? null) {
    cut.push([a, "before"]);
    a.dataset.hole = "";
  }
  // 右栏是浮卡：它底下压着的素材网格也要让开
  const float = node.closest<HTMLElement>(".cp-detail.float");
  const under = float?.parentElement?.querySelector<HTMLElement>(":scope > .cp-listwrap");
  if (under) {
    cut.push([under, "self"]);
    under.dataset.holeCut = "";
  }
  document.documentElement.dataset.under = "";
  last = "";
  let live = true;
  const first = push(true);
  void Promise.resolve(first).then(() => {
    // 再等一帧：原生视图的位置在主线程上改完，下一帧才上屏。窗口看不见时没有下一帧，用定时器顶上
    let done = false;
    const go = () => {
      if (done || !live) return;
      done = true;
      placed();
    };
    requestAnimationFrame(() => requestAnimationFrame(go));
    window.setTimeout(go, 120);
  });
  ro = new ResizeObserver(onResize);
  ro.observe(node);
  cut.forEach(([a]) => ro?.observe(a));
  window.addEventListener("resize", onResize);
  raf = requestAnimationFrame(tick);
  return () => {
    live = false;
    if (el === node) unmount(true);
  };
}

function unmount(hide: boolean) {
  if (!el) return;
  el = null;
  cancelAnimationFrame(raf);
  raf = 0;
  ro?.disconnect();
  ro = null;
  window.removeEventListener("resize", onResize);
  for (const [a] of cut) {
    delete a.dataset.hole;
    delete a.dataset.holeCut;
    a.style.removeProperty("--hole-clip");
  }
  cut = [];
  if (frame) delete frame.dataset.holeFrame;
  frame = null;
  delete document.documentElement.dataset.under;
  last = "";
  // 网页这头已经把这一块盖回去了（同一次提交），原生层晚一两帧藏起来看不出来
  if (hide) invoke("player_rect", { x: 0, y: 0, w: 0, h: 0, vh: window.innerHeight }).catch(() => undefined);
}
