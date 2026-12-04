// 画面那一块（.pl-hole）：macOS 上 libmpv 的画面是网页下面的原生层，网页在这一块不画东西，画面从下面透上来。
// 这个文件做两件事：
// 1. 把这一块现在的位置报给原生视图（命令 player_rect）。每一帧量一次，变了才发；窗口缩放、侧栏收起展开、右栏换成浮卡、
//    进出放大后的预览都走这一条。这一块不放在会滚动的容器里（滚动在另一条线程上，脚本知道得晚）：右栏的详情卡在播放时
//    预览固定在上面、下面那一截自己滚（player.css 的 .lib-dscroll）。
//    时间上的两条规矩（都是在真窗口里逐帧量出来的，数在 docs/DESIGN.md 第 9.4 节）：
//    - 跟着走的时候（拖窗口边、侧栏展开收起）：量到就发，不等、不补偿。原生层和网页那一帧谁先上屏定不死（差不到一帧），
//      故意晚 1、2 帧发试过，侧栏动画时错位的帧数是 3、4 倍。
//    - 换地方、藏起来的时候：先等网页把新画面画出来（WAIT 帧），再动原生层。原生层一发就到，网页那一帧（卸掉整页、换上素材库）
//      要晚几帧才上屏；不等的话老地方会空 2–7 帧，露出窗口的底色。
// 2. 给挡着它的几层底色开一个同样大小的圆角洞。从这一块往上到窗口，画着不透明的底的有：
//    - 画面的外框（.ws-screen、.cp-preview）和播放器自己（.pl）：整块就是画面，直接不画底（[data-hole-frame]、.pl[data-hole]）
//    - 右栏的卡片（.cp-dcard）、主区的面板（.cp-main）：底改由 ::before 来画，按这里算的路径裁掉画面那一块（[data-hole] + --hole-clip）。
//      圆角也在这条路径里，所以画面四个角露出来的是卡片、面板自己的底色，不用另外补角
//    - 右栏是浮卡时（窄窗口），卡片底下还压着会滚的素材网格（.cp-listwrap）：整个裁掉那一块（[data-hole-cut]）
//    - body 和窗口骨架（.cp-window）：它们的底色和窗口本身的背景色是同一个（tauri.conf.json 的 backgroundColor = theme.css 的 --side），
//      这一块挂着的时候不画（:root[data-under]），露出来的还是那个颜色
//    样式都在 player.css 的「原生画面层」一段。
// 3. 全屏（这一块带 data-fill）：原生层不再跟着这一块走，直接钉在整个窗口上、跟着窗口变大小（player_rect 带 fill），
//    黑边由 mpv 自己画。窗口进出系统全屏有半秒的过渡，这段时间里窗口大小由系统一路在改；位置要是还靠网页量了再报，
//    每一步都晚一拍（就是拖窗口边时画面边上那条缝）。钉住以后这段时间和网页无关，不会露出窗口的底色。
//    钉上、放开的先后（和上面「换地方」是同一个道理：原生层比网页快）：
//    - 钉上：窗口已经是全屏的（用户自己点过绿色按钮）马上钉；窗口正要进全屏时带 wait，原生那头等系统开始进全屏、
//      把窗口的内容区变成全屏那么大了才钉（实测是 willEnter 以后几毫秒的事，这条请求多半到得比它还晚一点，那就是马上钉）。
//      不等的话，窗口还是原来大小、还看得见的时候原生层先变大了，旧版式的洞里露出来的是放大了一圈的画面。
//      等到窗口进完（didEnter）才钉又太晚：系统把窗口亮出来比 didEnter 早 50–360 毫秒（2026-12-04 逐帧量的）。
//    - 放开（变小）：先等网页把普通版式画出来（WAIT 帧）再让原生层缩回去。反过来的话，网页还是全屏版式（整个窗口都不画底）的那几帧里
//      原生层已经缩回去了，四周露出窗口的底色，整个窗口闪一下。
import { invoke } from "@/lib/bridge";
import { fullscreenState } from "./engine";

/** 底由 ::before 画、要开洞的祖先 */
const HOLED = ".cp-dcard, .cp-main";
/** 画面的外框（圆角从它身上读） */
const FRAME = ".ws-screen, .cp-preview";

let el: HTMLElement | null = null;
/** [元素, 怎么开洞]：before = 裁它的 ::before；self = 裁它自己（连里面的东西一起） */
let cut: [HTMLElement, "before" | "self"][] = [];
let frame: HTMLElement | null = null;
let raf = 0;
let ro: ResizeObserver | null = null;

type Rect = { x: number; y: number; w: number; h: number; vh: number; fill: boolean; wait: boolean };
/** 上一次量到的（连同要开洞的几层在哪）：没变就不重算洞的路径 */
let lastClip = "";
/** 上一次发给原生层的 */
let sent = "";
/** 原生层可以跟着走了（换地方时要先等网页把新画面画出来） */
let started = false;
/** 这一块撤了、原生层还没藏（等网页先把那一块盖回去） */
let hiding = false;
/** 原生层现在钉在整个窗口上（上一次发的是 fill） */
let pinned = false;
/** 正在从钉着换回跟着这一块走：等网页先画出普通版式，这期间不发位置 */
let unpinning = false;
/** 换地方、藏起来的那一次算第几次：等的过程中又变了，老的那次就作废 */
let epoch = 0;
/** 换地方、藏起来之前等网页几帧。实测等 1 帧老地方还会空 2 帧，等 2 帧就不空了，多留一帧 */
const WAIT = 3;

/** 过 n 帧以后调一次。窗口看不见时没有帧，用定时器顶上 */
function afterFrames(n: number, fn: () => void) {
  let done = false;
  const go = () => {
    if (done) return;
    done = true;
    fn();
  };
  const step = (k: number) => (k <= 0 ? go() : requestAnimationFrame(() => step(k - 1)));
  step(n);
  window.setTimeout(go, 60 + n * 40);
}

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

/** 量一次画面那一块现在在哪，顺手把几层底色上的洞对齐（洞是网页自己的东西，和这一帧的版式一起上屏） */
function measure(): Rect | null {
  if (!el) return null;
  const b = el.getBoundingClientRect();
  const x = snap(b.left);
  const y = snap(b.top);
  const w = snap(b.right) - x;
  const h = snap(b.bottom) - y;
  const boxes = cut.map(([a]) => a.getBoundingClientRect());
  let key = `${x},${y},${w},${h}`;
  for (const a of boxes) key += `|${n(a.left)},${n(a.top)},${n(a.width)},${n(a.height)}`;
  if (key !== lastClip) {
    lastClip = key;
    const r = frame ? parseFloat(getComputedStyle(frame).borderTopLeftRadius) || 0 : 0;
    cut.forEach(([a], i) => {
      const ab = boxes[i];
      a.style.setProperty("--hole-clip", holePath(ab.width, ab.height, x - ab.left, y - ab.top, w, h, r));
    });
  }
  const fill = el.dataset.fill != null;
  // 窗口这会儿还不是全屏（正要进）：让原生那头等窗口变了大小再钉。窗口进完了（on）这里的 wait 变成假，会再发一次「现在就钉」，原生那头已经钉了就什么都不做
  return { x, y, w, h, vh: window.innerHeight, fill, wait: fill && fullscreenState() !== "on" };
}

function send(r: Rect): Promise<unknown> | null {
  // 钉在整个窗口上的时候位置由原生那头自己跟，窗口怎么变都不用再报
  const key = r.fill ? (r.wait ? "fill-wait" : "fill") : `${r.x},${r.y},${r.w},${r.h},${r.vh}`;
  if (key === sent) return null;
  sent = key;
  pinned = r.fill;
  return invoke("player_rect", { ...r }).catch(() => undefined);
}

function tick() {
  raf = 0;
  if (!el) return;
  follow();
  raf = requestAnimationFrame(tick);
}
/** 量一次；原生层已经可以跟着走了就把新位置发过去 */
const follow = () => {
  const r = measure();
  if (!r || !started) return;
  if (pinned && !r.fill) {
    // 出全屏：版式刚换回来。原生层先留着钉在窗口上，等网页画完再缩回这一块
    if (unpinning) return;
    unpinning = true;
    // 钉着时窗口的底色是黑的：趁网页还没把普通版式画出来（这会儿整个窗口还被原生层盖着，底色看不见）先换回去，
    // 不然普通版式画出来到原生层缩回去的那几帧里，主区面板四周那一圈露出来的是黑的
    void invoke("player_rect", { ...r, fill: true, wait: false, bg: false }).catch(() => undefined);
    // 这以后不管发什么都要真的发出去（等的过程中又进了全屏的话，要重新钉一次把底色换回黑的）
    sent = "";
    const at = epoch;
    afterFrames(WAIT, () => {
      unpinning = false;
      if (at !== epoch || !el) return;
      const now = measure();
      // 等的过程中又进了全屏：照旧钉着
      if (now && !now.fill) void send(now);
    });
    return;
  }
  void send(r);
};

/** 版式刚换（进、出全屏）：马上量一次、报一次，不等下一帧。看得见的窗口里每帧本来就量，这是给窗口没在画的时候兜底
 *  （被完全挡住、在别的桌面上：那时没有帧，原生层会一直停在老地方） */
export const refitHole = () => follow();

/** 画面那一块挂上了。placed 在原生层第一次摆到位以后调（这之前页面还盖着封面，免得中间露一下别的）。返回摘掉时要调的函数 */
export function mountHole(node: HTMLElement, placed: () => void): () => void {
  // 原生层这会儿还摆在别处（同一个播放器换地方：小预览放大、从放大的回来）
  const moving = !!el || hiding;
  detach();
  hiding = false;
  const mine = ++epoch;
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
  measure();
  const begin = () => {
    if (mine !== epoch || el !== node) return;
    started = true;
    const r = measure();
    void Promise.resolve(r ? send(r) : null).then(() =>
      // 再等两帧：原生视图的位置在主线程上改完，下一帧才上屏
      afterFrames(2, () => mine === epoch && el === node && placed()),
    );
  };
  // 换地方：原生层先留在老地方，等网页把新画面画出来（老地方已经盖回去、新地方垫着封面）再挪。
  // 原生层挪得比网页快：网页量到新位置的那一帧自己还没上屏，马上挪的话老地方会空几帧，露出窗口的底色
  if (moving) afterFrames(WAIT, begin);
  else {
    // 原生层这会儿是藏着的（刚打开，或者上次藏起来以后）：位置和上次一样也要再发一遍
    sent = "";
    begin();
  }
  ro = new ResizeObserver(follow);
  ro.observe(node);
  cut.forEach(([a]) => ro?.observe(a));
  window.addEventListener("resize", follow);
  raf = requestAnimationFrame(tick);
  return () => {
    if (el !== node) return;
    detach();
    // 藏原生层也要等网页先把这一块盖回去（理由同上）；等的过程中又挂上了新的一块，就不藏了
    hiding = true;
    const at = ++epoch;
    afterFrames(WAIT, () => {
      if (at !== epoch || !hiding) return;
      hiding = false;
      sent = "";
      pinned = false;
      invoke("player_rect", { x: 0, y: 0, w: 0, h: 0, vh: window.innerHeight, fill: false }).catch(() => undefined);
    });
  };
}

/** 网页这头撤掉：洞、标记、每帧的测量。原生层不在这里动 */
function detach() {
  if (!el) return;
  el = null;
  started = false;
  unpinning = false;
  lastClip = "";
  cancelAnimationFrame(raf);
  raf = 0;
  ro?.disconnect();
  ro = null;
  window.removeEventListener("resize", follow);
  for (const [a] of cut) {
    delete a.dataset.hole;
    delete a.dataset.holeCut;
    a.style.removeProperty("--hole-clip");
  }
  cut = [];
  if (frame) delete frame.dataset.holeFrame;
  frame = null;
  delete document.documentElement.dataset.under;
}
