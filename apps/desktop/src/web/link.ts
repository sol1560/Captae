// 网页版：把事件连接的开合（events.ts）接到浏览器上。标签页看不见时断开，看得见了再连，每次连上（第一次也算）重新取一遍快照。
// 真的连接是一条 WebSocket（wss://<这台服务器>/events），由网页版的 bridge 开（web/bridge.ts 的 openEvents），收到的事件交给 store。
// 演示构建里事件是演示后端直接推的（lib/bridge 的 mock.listen），那里的「连接」不传东西（demoOpen），
// 只是把什么时候连、什么时候断走一遍（<html data-link> 上看得到现在的状态，演示和排查用）。
import * as bridge from "@/lib/bridge";
import { resync } from "@/lib/store";
import { createEventLink, type EventLink, type Opener } from "./events";

/** 演示用的连接：下一拍就算连上，关了什么都不发生 */
const demoOpen: Opener = (h) => {
  let closed = false;
  queueMicrotask(() => !closed && h.onOpen());
  return {
    close: () => {
      closed = true;
    },
  };
};

let link: EventLink | null = null;

/** 这次构建里的事件连接：网页版的 bridge 带着真的（openEvents）；桌面端的 bridge 没有这一样，演示构建用演示的 */
function defaultOpen(): Opener {
  const real = (bridge as { openEvents?: (onResync: () => void) => Opener }).openEvents;
  return real ? real(() => void resync()) : demoOpen;
}

/** 主界面挂上以后叫一次（main.tsx，只在网页版）。再叫不会多开 */
export function startWebLink(open: Opener = defaultOpen()): EventLink {
  if (link) return link;
  link = createEventLink({
    open,
    env: {
      visible: () => document.visibilityState === "visible",
      onVisibility: (fn) => {
        document.addEventListener("visibilitychange", fn);
        // 页面被放进往返缓存、或者要关了：有的浏览器这时不发 visibilitychange
        addEventListener("pagehide", fn);
        addEventListener("pageshow", fn);
        return () => {
          document.removeEventListener("visibilitychange", fn);
          removeEventListener("pagehide", fn);
          removeEventListener("pageshow", fn);
        };
      },
      setTimeout: (fn, ms) => window.setTimeout(fn, ms),
      clearTimeout: (id) => window.clearTimeout(id as number),
    },
    onState: (s) => {
      document.documentElement.dataset.link = s;
    },
    // 没连着的时候的事件没收到（第一次连上之前的也是：启动快照到连上之间）：重新取一遍快照，任务、素材库、设置都对上。
    // 启动快照没取到、主区写着「连不上 Captae 服务器」时也靠这一次恢复
    onOpen: () => void resync(),
  });
  link.start();
  return link;
}
