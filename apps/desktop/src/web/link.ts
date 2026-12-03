// 网页版：把事件连接的开合（events.ts）接到浏览器上。标签页看不见时断开，看得见了再连，连上以后重新取一遍快照。
// 第 1 阶段只有演示用的连接：演示构建里事件是演示后端直接推的（lib/bridge 的 mock.listen），这里的「连接」不传东西，
// 只是把什么时候连、什么时候断走一遍（<html data-link> 上看得到现在的状态，演示和排查用）。
// 第 3 阶段接真的 WebSocket：把 demoOpen 换成开 wss://<这台服务器>/events 的那个，收到的消息交给 store；别的不用动。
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

/** 主界面挂上以后叫一次（main.tsx，只在网页版）。再叫不会多开 */
export function startWebLink(open: Opener = demoOpen): EventLink {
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
    // 断开期间的事件没收到：重新取一遍快照，任务、素材库、设置都对上
    onResume: () => void resync(),
  });
  link.start();
  return link;
}
