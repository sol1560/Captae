// 播放器本身（1.0）。整个窗口里同一时刻只有一个：macOS 上的原生画面层只有一个，右栏的小预览放大成整页是同一个播放器换位置，
// 所以状态放在模块里，不放在某个组件里；组件用 state.ts 的 usePlayer 订阅它。
//
// 三种后端，启动时就定了、不会中途换：
// - native：macOS 桌面端。libmpv 播放，画面是网页下面的原生层（hole.ts 报位置）。这里只发命令（player_open / player_cmd …），
//           位置、暂停、轨道这些由后端的事件推过来（captae://player，一秒最多十次）。
// - video： Windows、Linux 桌面端（这一版没有原生画面层）。同一套控制条，底下是系统的 <video>；逐帧按 30 帧算，没有换音轨、截一帧。
// - mock：  演示构建。不在这里，还是 state.ts 里那份只在本地记的（画面是剧照）。
//
// 跳转：拖的过程中按关键帧跳（快），一帧最多发一次；松手、点一下、键盘是精确跳。「跳完了」认后端的 restarts 加一（mpv 的 playback-restart），
// 不认位置（S1：命令发出去不到 3 毫秒位置就变成目标值了，那时一帧都还没解）。本地刚跳过以后，后端这之前推来的旧位置不认，不然进度条会往回跳一下。
//
// 音量、静音跟着播放器走，不跟着素材走，并且记下来（界面偏好 playerVol，存法同侧栏收没收起）：下次打开 Captae 还是这个数。
// native 后端在 player_open 里把它带过去，文件加载之前就设好，不会先按 100 响一下再降下来。
//
// 全屏（放大后的预览里）：窗口进系统的全屏（macOS 是全屏空间），这里只管发命令、听窗口现在是不是全屏（事件 captae://player-fs）；
// 版式怎么换在 Workspace.tsx。
//
// 网页版（http，经 HTTP 连着自己部署的服务器；1.0 第 3 阶段 D）走 video 后端，另有四处不一样：
// - 打开之前先问服务器这台浏览器放不放得了（web/playable.ts）：放不了的编码浏览器不报错，不能等 <video> 出错；
// - 全屏是浏览器的全屏（requestFullscreen / exitFullscreen，fullscreenchange 喂给 fsSet）。Esc 被浏览器拿走、页面收不到 keydown，
//   靠 fullscreenchange → off 把版式换回来。iPhone 的 Safari 页面进不了全屏，只有 <video> 自己能（webkitEnterFullscreen）；
// - 音量滑块：iPhone、iPad 的 Safari 上 <video>.volume 是只读的（归系统的音量键），触屏没有悬停、收着的滑块也出不来，这两种只留静音（VOLUME_SLIDER）；
// - 没有截一帧（那是原生播放器的命令；对象存储下 <video> 是跨源的，也画不进 canvas）。
import { listen } from "@tauri-apps/api/event";
import { t } from "@/i18n";
import { errText, fileSrc, http, invoke, listenPlayer, native, platform } from "@/lib/bridge";
import { notify } from "@/lib/notify";
import { getPref, setPref } from "@/lib/prefs";
import { askPlayable } from "@/web/playable";
import { showAsset } from "../act";
import type { Asset } from "../model";
import type { AudioTrack, PlayerCmd, PlayerInfo, PlayerPush, SubTrack } from "./model";

export type Backend = "native" | "video" | "mock";
/** 构建时可以强行指定（`VITE_PLAYER_BACKEND=video npm run build`）：在 Mac 上试 Windows、Linux 用的 <video> 壳。正式构建不设它 */
const FORCED: unknown = import.meta.env.VITE_PLAYER_BACKEND;
// 网页版（经 HTTP 连着服务器）：浏览器的 <video>，文件从服务器的 /files 取
export const BACKEND: Backend = http ? "video" : !native ? "mock" : FORCED === "video" || FORCED === "native" ? FORCED : platform === "mac" ? "native" : "video";

export type Live = {
  /** 现在开着哪条素材 */
  id: number | null;
  status: "idle" | "loading" | "ready" | "cant";
  info: PlayerInfo | null;
  dur: number;
  pos: number;
  playing: boolean;
  speed: number;
  /** 0–100 */
  volume: number;
  muted: boolean;
  /** 用键盘改了几次音量、静音（↑ ↓ M）：画面上跟着闪一下现在的音量（控制条收着的时候也看得到按了有没有用） */
  volKey: number;
  sid: number | null;
  aid: number | null;
  subs: SubTrack[];
  audio: AudioTrack[];
  seeking: boolean;
  ended: boolean;
  restarts: number;
  /** video 后端：<video> 要读的地址 */
  src: string;
};

/* ---------------- 音量：记住上次的数 ---------------- */

const clampVol = (v: number) => Math.max(0, Math.min(100, Math.round(v)));
/** 上次的音量和静音。存的东西不对（被改坏、老版本没有）就按 100、不静音 */
export function savedVolume(): { volume: number; muted: boolean } {
  const s = getPref<{ v?: unknown; m?: unknown } | null>("playerVol", null);
  const v = Number(s?.v);
  return { volume: s && Number.isFinite(v) ? clampVol(v) : 100, muted: s?.m === true };
}
let saveTimer = 0;
/** 记下来。拖滑块时一路在变，停手 250 毫秒才写一次 */
export function saveVolume(volume: number, muted: boolean) {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => setPref("playerVol", { v: clampVol(volume), m: muted }), 250);
}
/** 每按一次 ↑ ↓ 调多少（照 mpv / IINA） */
export const VOL_STEP = 5;
/** 音量滑块（和 ↑ ↓ 调音量）管不管用。桌面端一直管用。网页版两种情况不管用，只留静音按钮：
 *  - iPhone、iPad 的 Safari：<video>.volume 是只读的（音量归系统的音量键），拖了没反应；
 *  - 触屏、没有悬停：滑块平常收着，要鼠标停上去才出来 */
export const VOLUME_SLIDER: boolean = (() => {
  if (!http) return true;
  try {
    const v = document.createElement("video");
    v.volume = 0.5;
    if (v.volume !== 0.5) return false;
  } catch {
    return false;
  }
  return !(typeof matchMedia === "function" && matchMedia("(hover: none)").matches);
})();

const IDLE: Live = { id: null, status: "idle", info: null, dur: 0, pos: 0, playing: false, speed: 1, volume: 100, muted: false, volKey: 0, sid: null, aid: null, subs: [], audio: [], seeking: false, ended: false, restarts: 0, src: "" };

let live: Live = { ...IDLE, ...savedVolume() };
/** 上一次不是 0 的音量：拖到 0 以后点「恢复」回到它 */
let lastLoud = live.volume || 50;
/** 本地刚改过音量、静音：这个时刻之前后端推来的不认（拖滑块时一路在发，回来的是前几次的值，滑块会往回跳） */
let volHold = 0;
const subs = new Set<() => void>();
function set(patch: Partial<Live>) {
  live = { ...live, ...patch };
  subs.forEach((f) => f());
}
export const subscribe = (f: () => void) => {
  subs.add(f);
  return () => {
    subs.delete(f);
  };
};
export const snapshot = () => live;

/** 第几次打开：回来得晚的结果靠它知道自己已经被后来的顶掉了 */
let gen = 0;
/** 打开的素材是带画面的视频：<video> 后端读出来却一点画面都没有（videoWidth 0）时算放不了，见 bindMedia 的 ready */
let wantPicture = false;
/** 有几个部件在用（小预览、放大后的预览各算一个） */
let holders = 0;
let closeTimer = 0;
/** 本地刚跳过：这个时刻之前，后端推来的位置不认。restarts ≥ 0 时，后端的 restarts 超过它（这次跳转做完了）就提前放开 */
let hold = { until: 0, restarts: -1 };

const cmd = (c: PlayerCmd) => invoke("player_cmd", { cmd: c }).catch(() => undefined);
const cantInfo = (a: Asset): PlayerInfo => ({ status: "cant", kind: a.type === "audio" ? "audio" : "video", dur: a.durS ?? 0, subs: [], audio: [], sid: null, aid: null });

if (BACKEND === "native") {
  listenPlayer<PlayerPush>((p) => {
    if (live.id !== p.id || live.status !== "ready") return;
    const held = performance.now() < hold.until && !(hold.restarts >= 0 && p.restarts > hold.restarts && !p.seeking);
    if (!held) hold.until = 0;
    const volHeld = performance.now() < volHold;
    set({
      pos: held ? live.pos : p.pos,
      dur: p.dur || live.dur,
      playing: !p.paused,
      speed: p.speed,
      volume: volHeld ? live.volume : clampVol(p.volume),
      muted: volHeld ? live.muted : p.muted,
      sid: p.sid,
      aid: p.aid,
      subs: p.subs,
      audio: p.audio,
      seeking: held ? live.seeking : p.seeking,
      ended: p.ended,
      restarts: p.restarts,
    });
  });
}

/* ---------------- 打开、关掉 ---------------- */

export type Start = { at?: number; play?: boolean };

/** 一个部件开始用播放器。这条素材已经开着时不重新加载：给了 at 就跳过去，给了 play 就接着播 */
export function acquire(a: Asset, start?: Start) {
  holders++;
  window.clearTimeout(closeTimer);
  if (live.id === a.id && (live.status === "ready" || live.status === "loading")) {
    if (live.status === "ready") {
      if (start?.at != null && Math.abs(live.pos - start.at) > 0.3) seek(start.at);
      if (start?.play && !live.playing) toggle();
    }
    return;
  }
  open(a, start);
}

/** 一个部件不用了。等一小会儿再关：小预览放大成整页时，旧的那个先走、新的那个马上来，中间不该把文件关掉 */
export function release() {
  holders = Math.max(0, holders - 1);
  if (holders > 0) return;
  window.clearTimeout(closeTimer);
  closeTimer = window.setTimeout(() => {
    if (holders === 0) close();
  }, 250);
}

function open(a: Asset, start?: Start) {
  const g = ++gen;
  wantPicture = a.type === "video" && (a.width ?? 0) > 0;
  hold = { until: 0, restarts: -1 };
  const at = Math.max(0, start?.at ?? 0);
  // 倍速、音量跟着播放器走，不跟着素材走
  set({ ...IDLE, speed: live.speed, volume: live.volume, muted: live.muted, volKey: live.volKey, id: a.id, status: "loading", dur: a.durS ?? 0, pos: at, playing: !!start?.play });
  if (BACKEND === "native") {
    // 音量、静音跟着带过去：后端在加载文件之前设好（第一次打开时 mpv 还是默认的 100）
    volHold = performance.now() + 400;
    invoke<PlayerInfo>("player_open", { id: a.id, at, play: !!start?.play, volume: live.volume, muted: live.muted })
      .then((info) => {
        if (g !== gen) return;
        if (info.status !== "ready") set({ status: "cant", info });
        else {
          set({ status: "ready", info, dur: info.dur || live.dur, sid: info.sid, aid: info.aid, subs: info.subs, audio: info.audio });
          // 打开的时候窗口藏起来了（pause）：后端是按「打开就播」开的，让它停下
          if (start?.play && !live.playing) void cmd({ op: "pause", on: true });
        }
      })
      .catch(() => g === gen && set({ status: "cant", info: cantInfo(a) }));
    return;
  }
  openVideo(a, g);
}

function close() {
  gen++;
  window.clearTimeout(stall);
  const was = live.id;
  set({ ...IDLE, speed: live.speed, volume: live.volume, muted: live.muted, volKey: live.volKey });
  if (BACKEND === "native" && was != null) invoke("player_close").catch(() => undefined);
}

/* ---------------- 操作 ---------------- */

export function toggle() {
  if (live.status !== "ready") return;
  const play = !live.playing;
  if (refreshing && media) {
    // 正在补那一帧时按了播放：接着放就是了，只把声音还原
    refreshing = null;
    media.muted = live.muted;
  }
  set({ playing: play });
  if (BACKEND === "native") void cmd({ op: "pause", on: !play });
  else if (media) play ? void media.play().catch(() => set({ playing: false })) : media.pause();
}

/** 正在放就停下（主窗口藏到后台时，shell/CloseAsk.tsx）。还在打开的也别等打开了又放起来：把「打开就播」取消掉 */
export function pause() {
  if (live.status === "loading") set({ playing: false });
  else if (live.playing) toggle();
}

let scrubTo: number | null = null;
let scrubTick = 0;
function flushScrub() {
  scrubTick = 0;
  if (scrubTo == null) return;
  const to = scrubTo;
  scrubTo = null;
  if (BACKEND === "native") void cmd({ op: "seek", to, exact: false });
  else seekMedia(to, true);
}

/** <video> 的跳转一次只发一个：上一个还没跳完就再发，WebKitGTK（经 GStreamer）会停在黑屏上，要再跳一次才出画面
 *  （2026-12-18 Devin 的 Ubuntu，拖进度条到 6:00）。跳的时候来的只留最后一个，跳完（seeked）再发；超过 SEEK_WAIT 还没跳完就不等了 */
const SEEK_WAIT = 1500;
let nextSeek: { to: number; fast: boolean } | null = null;
let seekSent = 0;
let seekTimer = 0;
function seekMedia(to: number, fast: boolean) {
  if (!media) return;
  window.clearTimeout(seekTimer);
  const wait = seekSent + SEEK_WAIT - performance.now();
  if (media.seeking && wait > 0) {
    nextSeek = { to, fast };
    seekTimer = window.setTimeout(flushSeek, wait);
    return;
  }
  nextSeek = null;
  seekSent = performance.now();
  if (fast && "fastSeek" in media) media.fastSeek(to);
  else (media as HTMLMediaElement).currentTime = to;
}
/** 发出等着的那一个；没有等着的返回 false */
function flushSeek(): boolean {
  window.clearTimeout(seekTimer);
  const s = nextSeek;
  nextSeek = null;
  if (!s) return false;
  seekSent = 0;
  seekMedia(s.to, s.fast);
  return true;
}

/* WebKitGTK（Linux 桌面端）：停着拖进度，松手后的那一帧有时不出来，画面是黑的，时间是对的（那一帧解出来了，是内核合成时丢了。没有显卡加速的机器上十次里黑一两次，
 * 连着跳得越多越容易；逐帧、点一下不会）。再跳一次照样可能黑；静音放出一帧马上停，24 次一次没黑（2026-12-24，云端的 Ubuntu 22.04 上各种做法比过）。
 * 只在停着拖完时做。画面会往后多走一两帧，位置（live.pos）照旧是松手的那一秒，逐帧、剪辑的点都按它算，不受影响。这一下的 play、pause 不算用户的 */
let dragged = false;
let settle = false;
let settleTimer = 0;
/** 正在补那一帧：调它就收尾（停下、声音还原）。空 = 没在补 */
let refreshing: (() => void) | null = null;
function refreshFrame(el: HTMLVideoElement) {
  window.clearTimeout(settleTimer);
  settleTimer = window.setTimeout(() => {
    if (media !== el || !el.paused || el.seeking || live.playing || el.duration - el.currentTime < 0.5) return;
    const end = () => {
      if (refreshing !== end) return;
      window.clearTimeout(settleTimer);
      el.muted = live.muted;
      if (el.paused) refreshing = null;
      else el.pause(); // pause 事件到了再清 refreshing（bindMedia）
    };
    refreshing = end;
    el.muted = true;
    if ("requestVideoFrameCallback" in el) el.requestVideoFrameCallback(end);
    settleTimer = window.setTimeout(end, 400);
    void el.play().catch(end);
  }, 120);
}

/** 跳到某一秒。scrub = 正在拖：按关键帧跳，一帧最多发一次；松手时调用方再不带 scrub 调一次，精确落到那一帧 */
export function seek(to: number, scrub = false) {
  if (live.status !== "ready") return;
  const x = Math.max(0, live.dur > 0 ? Math.min(live.dur, to) : to);
  refreshing?.();
  settle = !scrub && dragged && WEBKIT_GTK;
  dragged = scrub;
  if (scrub) {
    hold = { until: performance.now() + 400, restarts: -1 };
    set({ pos: x });
    scrubTo = x;
    if (!scrubTick) {
      // 窗口看不见时 requestAnimationFrame 不来，用定时器顶上
      scrubTick = 1;
      let done = false;
      const go = () => {
        if (!done) {
          done = true;
          flushScrub();
        }
      };
      requestAnimationFrame(go);
      window.setTimeout(go, 50);
    }
    return;
  }
  scrubTo = null;
  hold = { until: performance.now() + 2000, restarts: live.restarts };
  set({ pos: x, seeking: true, ended: false });
  if (BACKEND === "native") void cmd({ op: "seek", to: x, exact: true });
  else seekMedia(x, false);
}

/** 往后（正）往前（负）走几帧，走完停着 */
export function step(frames: number) {
  if (live.status !== "ready" || !frames) return;
  if (BACKEND === "native") {
    hold.until = 0;
    set({ playing: false });
    void cmd({ op: "step", frames });
    return;
  }
  if (media) {
    media.pause();
    seek(live.pos + frames / (live.info?.fps || 30));
  }
}

export function setSpeed(v: number) {
  set({ speed: v });
  if (BACKEND === "native") void cmd({ op: "speed", v });
  else if (media) media.playbackRate = v;
}
/** 改音量（0–100）。调到 0 以上顺带取消静音；keepMute = 静着音往下调时不取消 */
export function setVolume(v: number, keepMute = false) {
  const x = clampVol(v);
  const muted = x > 0 && !keepMute ? false : live.muted;
  if (x > 0) lastLoud = x;
  volHold = performance.now() + 400;
  set({ volume: x, muted });
  saveVolume(x, muted);
  if (BACKEND === "native") {
    void cmd({ op: "volume", v: x });
    void cmd({ op: "mute", on: muted });
  } else if (media) {
    media.volume = x / 100;
    media.muted = muted;
  }
}
export function setMuted(on: boolean) {
  // 音量是 0 时点「恢复」：光取消静音还是没声，回到上一次不是 0 的音量
  if (!on && live.volume === 0) return setVolume(lastLoud || 50);
  volHold = performance.now() + 400;
  set({ muted: on });
  saveVolume(live.volume, on);
  if (BACKEND === "native") void cmd({ op: "mute", on });
  else if (media) media.muted = on;
}
/** 键盘 ↑ ↓：调一档。往上调顺带取消静音，往下调不取消（静着音按 ↓ 不该突然出声）。音量调不了的浏览器里不动（见 VOLUME_SLIDER） */
export function nudgeVolume(d: number) {
  if (!VOLUME_SLIDER) return;
  setVolume(live.volume + d, d < 0);
  set({ volKey: live.volKey + 1 });
}
/** 键盘 M：静音 / 恢复 */
export function toggleMute() {
  setMuted(!live.muted);
  set({ volKey: live.volKey + 1 });
}
export function setSid(id: number | null) {
  set({ sid: id });
  if (BACKEND === "native") void cmd({ op: "sid", id });
}
export function setAid(id: number) {
  set({ aid: id });
  if (BACKEND === "native") void cmd({ op: "aid", id });
}
/** 控制条出来时，mpv 画的字幕往上让多少（占画面高度的几分之几；0 放回原位） */
export function setSubLift(frac: number) {
  if (BACKEND === "native" && live.status === "ready") void cmd({ op: "subLift", frac });
}

/** 截现在这一帧存进素材库，挂在这条素材下面 */
export function shot(a: Asset) {
  if (BACKEND !== "native" || live.id !== a.id || live.status !== "ready") return;
  invoke<{ assetId: number }>("player_shot", { id: a.id })
    .then((r) => notify(t("这一帧存进素材库了"), t("放在「{title}」下面", { title: a.title }), { label: t("去看"), run: () => showAsset(r.assetId) }))
    .catch((e) => notify(t("没有存成"), errText(e)));
}

/** 给时间轴这类不走 React 的地方用：现在播到哪 */
export const now = () => live.pos;

/* ---------------- 全屏（主窗口） ---------------- */

/** 主窗口现在的样子：off 平常的窗口；entering / exiting 正在进、出全屏（macOS 的全屏过渡有半秒左右）；on 全屏 */
export type FsState = "off" | "entering" | "on" | "exiting";
let fsState: FsState = "off";
const fsSubs = new Set<(s: FsState) => void>();
const fsSet = (s: unknown) => {
  if ((s !== "off" && s !== "entering" && s !== "on" && s !== "exiting") || s === fsState) return;
  fsState = s;
  fsSubs.forEach((f) => f(s));
};
if (native) {
  // 窗口进出全屏不一定是这里发起的（macOS 的绿色按钮、菜单「进入全屏幕」、调度中心）：后端每次变化都说一声
  void listen<{ state: FsState }>("captae://player-fs", (e) => fsSet(e.payload?.state)).catch(() => undefined);
  void invoke<FsState>("player_cmd", { cmd: { op: "fsState" } })
    .then(fsSet)
    .catch(() => undefined);
}
export const fullscreenState = () => fsState;
/** 窗口进出全屏时调 f。返回取消订阅的函数 */
export const onFullscreen = (f: (s: FsState) => void) => {
  fsSubs.add(f);
  return () => {
    fsSubs.delete(f);
  };
};
/** 让主窗口进、出全屏（macOS：系统的全屏空间；Windows、Linux：窗口铺满屏幕）。演示构建里没有窗口可言，直接当成做完了。
 *  网页版：浏览器的全屏 */
export function setFullscreen(on: boolean) {
  if (http) return void webFullscreen(on);
  if (!native) return fsSet(on ? "on" : "off");
  void cmd({ op: "fullscreen", on });
}

/* ---------------- 网页版：浏览器的全屏 ---------------- */

type FsDoc = Document & { webkitFullscreenElement?: Element | null; webkitExitFullscreen?: () => Promise<void> | void };
type FsEl = HTMLElement & { webkitRequestFullscreen?: () => Promise<void> | void };
type FsVideo = HTMLVideoElement & { webkitEnterFullscreen?: () => void; webkitExitFullscreen?: () => void; webkitDisplayingFullscreen?: boolean };
/** 页面现在是不是在浏览器的全屏里（按 F11 让整个浏览器全屏不算：那时没有全屏的元素，页面也不知道） */
const webFsOn = () => !!(document.fullscreenElement || (document as FsDoc).webkitFullscreenElement);
if (http) {
  // 进出全屏不一定是这里发起的（Esc、浏览器自己的提示条、别的标签页抢走）：浏览器每次变化都说一声
  const sync = () => fsSet(webFsOn() ? "on" : "off");
  document.addEventListener("fullscreenchange", sync);
  document.addEventListener("webkitfullscreenchange", sync);
}
/** 进、出浏览器的全屏。整页一起进（版式在 Workspace.tsx 换成只有画面，侧栏那些是藏起来的，不是只把 <video> 放大：控制条、字幕都是页面画的）。
 *  浏览器不让进（没有用户的操作、被策略关了）：状态留在 off，Workspace 那头的版式照样是「只有画面」，铺满标签页，再按一次就回来。
 *  页面进不了全屏的浏览器（iPhone 的 Safari）：让 <video> 自己全屏（系统的播放器界面），它退出来时版式跟着换回来 */
async function webFullscreen(on: boolean) {
  const doc = document as FsDoc;
  if (!on) {
    if (!webFsOn()) return fsSet("off");
    try {
      await (doc.exitFullscreen ? doc.exitFullscreen() : doc.webkitExitFullscreen?.());
    } catch {
      fsSet(webFsOn() ? "on" : "off");
    }
    return;
  }
  const root = document.documentElement as FsEl;
  const req = root.requestFullscreen ? () => root.requestFullscreen({ navigationUI: "hide" }) : root.webkitRequestFullscreen ? () => root.webkitRequestFullscreen!() : null;
  if (req) {
    try {
      await req();
    } catch {
      /* 不让进：见上 */
    }
    return;
  }
  const v = media as FsVideo | null;
  if (v && typeof v.webkitEnterFullscreen === "function") {
    const end = () => {
      v.removeEventListener("webkitendfullscreen", end);
      fsSet("off");
    };
    v.addEventListener("webkitendfullscreen", end);
    try {
      v.webkitEnterFullscreen();
      fsSet("on");
    } catch {
      end();
    }
  }
}

/* ---------------- 菜单栏转过来的「撤销 / 重做」（macOS） ---------------- */

/** macOS 上 ⌘Z、⇧⌘Z 先到菜单栏的「撤销」「重做」，页面收不到 keydown（原因见 src-tauri/src/player/mod.rs 的 menu_undo）。
 *  剪辑页开着时告诉后端「这两个键归我」，菜单就把它们转成事件 captae://player-undo 发过来。Windows、Linux 没有这层菜单，照旧是 keydown。
 *  f(redo)：true = 重做。返回收尾的函数（不再要了） */
export function claimUndoKeys(f: (redo: boolean) => void): () => void {
  if (!native || platform !== "mac") return () => undefined;
  let off: (() => void) | null = null;
  let dead = false;
  void listen<{ redo: boolean }>("captae://player-undo", (e) => f(!!e.payload?.redo)).then((u) => {
    if (dead) u();
    else off = u;
  });
  void cmd({ op: "undoKeys", on: true });
  return () => {
    dead = true;
    off?.();
    void cmd({ op: "undoKeys", on: false });
  };
}

/* ---------------- video 后端（Windows、Linux）：系统的 <video> ---------------- */

let media: HTMLMediaElement | null = null;
let unbind: (() => void) | null = null;
let stall = 0;
/** 点了以后多久还没读出画面就算放不了（同 Detail.tsx 的 STALL_MS：有的格式不报错、只是一直停着） */
const STALL_MS = 6000;
/** 桌面端的 <video>：在播、时间却这么久一动不动，算放不了（见 bindMedia 里的 watch） */
const STUCK_MS = 8000;
/** Linux 桌面端：<video> 是 WebKitGTK（经 GStreamer）放的，它有几处自己的毛病要绕开（2026-12-24 用它自带的 MiniBrowser 也一样，不是 Captae 引起的）：
 *  - 有的 MP4（索引在末尾、几 MB 大的）preload="auto" 时一放就停在 0.17 秒，一直等数据；preload="metadata" 不停。读到时长以后它照样把第一帧画出来
 *  - 万一还是停住了：往后跳千分之一秒就接着放（bindMedia 的 watch） */
export const WEBKIT_GTK: boolean = native && platform === "linux";
export const MEDIA_PRELOAD: "auto" | "metadata" = WEBKIT_GTK ? "metadata" : "auto";
const NUDGES = 3;
/** iPhone、iPad 上的浏览器（不管哪一家，内核都是系统的 WebKit）：用户点播放之前不取媒体数据，只读到时长和大小（loadedmetadata），
 *  preload="auto" 也一样，所以等不到 loadeddata。这两种设备上读到时长就算准备好了，点了播放以后还读不出数据才算放不了。
 *  只认这两种设备、不放宽到所有浏览器：桌面上「放不了的文件」有一种正是读得到时长、读不出画面的（一直停着），放宽了它就会被当成放得了。
 *  iPad 的 Safari 默认报自己是 Mac，靠「Mac 而且是多点触屏」认 */
export const LAZY_MEDIA: boolean = http && (/iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1));

function openVideo(a: Asset, g: number) {
  // 网页版：先问服务器这台浏览器放不放得了。放不了的直接说（Player.tsx 的遮罩里写原因和两条出路），不去试
  if (http) {
    void askPlayable(a).then((v) => {
      if (g !== gen) return;
      if (v.ok) loadVideo(a, g);
      else set({ status: "cant", info: cantInfo(a) });
    });
    return;
  }
  loadVideo(a, g);
}

function loadVideo(a: Asset, g: number) {
  // Linux 的桌面端上 WebKitGTK 放不了 asset 协议的视频，先问 Captae 要一个本机小服务的地址（media_server.rs）；网页版不管什么系统都直接用 /files
  const src = native && platform === "linux" ? invoke<string>("media_src", { path: a.path }) : Promise.resolve(fileSrc(a.path));
  // 字幕：这两个系统上是页面按逐句字幕画的，有就给一条「Captae 生成」的轨、默认开着
  const cues = invoke<{ lang: string; cues: unknown[] }>("library_cues", { id: a.id }).catch(() => ({ lang: "", cues: [] }));
  Promise.all([src, cues])
    .then(([u, c]) => {
      if (g !== gen) return;
      const track: SubTrack[] = c.cues.length ? [{ id: 1, source: "captae", lang: langName(c.lang) }] : [];
      set({ src: u, subs: track, sid: track.length ? 1 : null });
      window.clearTimeout(stall);
      stall = window.setTimeout(() => g === gen && live.status === "loading" && set({ status: "cant", info: cantInfo(a) }), STALL_MS);
    })
    .catch(() => g === gen && set({ status: "cant", info: cantInfo(a) }));
}

/** 语言代码在界面上的叫法（「中文」「英文」）：交给系统的语言名表，认不出就原样 */
function langName(code: string): string {
  if (!code) return t("字幕");
  try {
    return new Intl.DisplayNames([document.documentElement.lang || navigator.language], { type: "language" }).of(code) || code;
  } catch {
    return code;
  }
}

/** <video> / <audio> 挂上、摘掉时调（Player.tsx 的 ref）。同一个播放器换地方（小预览放大）时新的元素接着原来的位置和状态 */
export function bindMedia(el: HTMLMediaElement | null) {
  if (el === media) return;
  unbind?.();
  unbind = null;
  media = el;
  nextSeek = null;
  window.clearTimeout(seekTimer);
  window.clearTimeout(settleTimer);
  settle = false;
  refreshing = null;
  if (!el) return;
  const g = gen;
  const mine = () => g === gen && media === el;
  const on = <K extends keyof HTMLMediaElementEventMap>(k: K, f: () => void) => {
    el.addEventListener(k, f);
    return () => el.removeEventListener(k, f);
  };
  /** 准备好了，能播了 */
  const ready = () => {
    window.clearTimeout(stall);
    // 素材是带画面的视频，这里却一点画面都没有：这台电脑解不了它的画面编码，只放得出声音。算放不了（遮罩写「这台电脑上没法在这里播放」、给「用默认程序打开」），
    // 不当成只有声音的文件接着放（2026-12-18 Devin 的 Windows：没装「HEVC 视频扩展」时 WebView2 放 HEVC，画面一直黑着、时间照走，原来算放得了）。
    // iPhone、iPad 读到时长就算准备好（LAZY_MEDIA），那时画面大小可能还没读出来，不在那里判断
    if (wantPicture && !LAZY_MEDIA && el instanceof HTMLVideoElement && el.videoWidth === 0) {
      el.pause();
      if (live.status !== "cant") set({ status: "cant", playing: false, info: live.info ? { ...live.info, status: "cant" } : null });
      return;
    }
    const kind = el instanceof HTMLVideoElement && el.videoWidth > 0 ? "video" : "audio";
    const dur = Number.isFinite(el.duration) ? el.duration : live.dur;
    if (live.status !== "ready") set({ status: "ready", dur, info: { status: "ready", kind, dur, subs: live.subs, audio: [], sid: live.sid, aid: null } });
  };
  const offs = [
    on("loadedmetadata", () => {
      if (!mine()) return;
      if (live.pos > 0.05) el.currentTime = live.pos;
      el.playbackRate = live.speed;
      el.volume = live.volume / 100;
      el.muted = live.muted;
      // iPhone、iPad：数据要等用户点了播放才取，读到时长就算准备好（见 LAZY_MEDIA）
      if (LAZY_MEDIA) ready();
    }),
    on("loadeddata", () => {
      if (!mine()) return;
      ready();
      if (live.playing) void el.play().catch(() => mine() && set({ playing: false }));
    }),
    on("timeupdate", () => mine() && !refreshing && performance.now() >= hold.until && set({ pos: el.currentTime })),
    on("seeked", () => {
      if (!mine()) return;
      // 跳的时候又来了新的：接着跳，这次的位置不算
      if (flushSeek()) return;
      hold.until = 0;
      set({ pos: el.currentTime, seeking: false, restarts: live.restarts + 1 });
      if (settle && el instanceof HTMLVideoElement) refreshFrame(el);
      settle = false;
    }),
    on("play", () => {
      if (!mine() || refreshing) return;
      set({ playing: true, ended: false });
      // iPhone、iPad：这时才开始取数据。过了 STALL_MS 还一点都没读出来的，和别处一样算放不了（之后读出来了，loadeddata 会把它改回来）
      if (LAZY_MEDIA && el.readyState < HTMLMediaElement.HAVE_CURRENT_DATA) {
        window.clearTimeout(stall);
        stall = window.setTimeout(() => {
          if (mine() && el.readyState < HTMLMediaElement.HAVE_CURRENT_DATA) set({ status: "cant", playing: false, info: live.info ? { ...live.info, status: "cant" } : null });
        }, STALL_MS);
      }
    }),
    on("pause", () => {
      if (!mine()) return;
      if (refreshing) refreshing = null;
      else set({ playing: false });
    }),
    on("ended", () => mine() && set({ playing: false, ended: true })),
    on("ratechange", () => mine() && set({ speed: el.playbackRate })),
    on("error", () => {
      if (!mine()) return;
      window.clearTimeout(stall);
      set({ status: "cant", info: live.info ? { ...live.info, status: "cant" } : null });
    }),
  ];
  // 桌面端（本机文件）：在播、时间却 STUCK_MS 一动不动，算放不了：浏览器内核解不了的时候常常不报错，只是卡住
  // （2026-12-18 Devin 的 Ubuntu：缺 GStreamer 的组件时 H.264 的 MP4 停在第一帧、带条纹，MJPEG 的 MOV 停在 0.17 秒，原来一直不说）。
  // 网页版不判断（网络慢时等数据是正常的）；在拖进度、暂停、播完、窗口看不见的时候不算。
  // Linux 上先救一下：WebKitGTK 等数据时会一直等下去（见 WEBKIT_GTK），往后挪千分之一秒就接着放；挪了 NUDGES 次还不动才算放不了
  let lastT = -1;
  let lastMove = performance.now();
  let nudges = 0;
  const moved = () => {
    lastT = el.currentTime;
    lastMove = performance.now();
    nudges = 0;
  };
  const watch =
    http || LAZY_MEDIA
      ? 0
      : window.setInterval(() => {
          // 0.05：自己挪的那一点不算在动（最慢的 0.25 倍速一秒也走 0.25 秒）
          const still = Math.abs(el.currentTime - lastT) < 0.05;
          if (!mine() || live.status !== "ready" || !live.playing || live.seeking || el.paused || el.ended || document.visibilityState !== "visible" || !still) return moved();
          if (performance.now() - lastMove < STUCK_MS) {
            if (WEBKIT_GTK && nudges < NUDGES) {
              nudges++;
              seekMedia(el.currentTime + 0.001, false);
            }
            return;
          }
          el.pause();
          set({ status: "cant", playing: false, info: live.info ? { ...live.info, status: "cant" } : null });
        }, 1000);
  unbind = () => {
    window.clearInterval(watch);
    offs.forEach((f) => f());
    el.pause();
  };
}
