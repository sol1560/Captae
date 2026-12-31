// 用户交流群（微信群、QQ 群）：打开 Captae 时邀请一次，之后在「设置 › 关于 Captae」里找（界面在 shell/Community.tsx，后端 src-tauri/src/community.rs，docs/DESIGN.md 15.8）。
// - 群是中文区的，只在界面是中文时出现（自动弹的和设置里的入口都是）；网页版没有。
// - 自动弹的只有一次：关掉弹窗就算看过。上手引导、更新说明、别的弹窗开着时不弹，等它们关掉；正在输入框里打字时这次就算了，下次打开再说。
// - 微信群的二维码 7 天过期，后端从公开仓库里读现在能用的那一个，过期、读不到时只有 QQ 群。
import { useSyncExternalStore } from "react";
import { lang, t } from "@/i18n";
import { getDialog, subscribeDialog } from "@/shell/actions";
import { WEB } from "@/web/env";
import { restartAsking, subscribeUpdateDialogs, whatsNewDone } from "./appUpdate";
import { errText, invoke } from "./bridge";
import { notify } from "./notify";
import { getPref, setPref } from "./prefs";
import { getState, subscribe } from "./store";

export type Community = {
  /** until：这一天（北京时间）以前有效，2027-01-02 */
  wechat: { url: string; until: string } | null;
  qq: { url: string; number: string } | null;
};

/** 设置里要不要有这个入口、要不要自动邀请 */
export const hasCommunity = () => !WEB && lang().startsWith("zh");

const SEEN = "communityInvite";
/** 前一个弹窗关掉（退场 150ms）以后隔这么久再弹，不接着上一个的尾巴 */
const PAUSE = 700;

let shown: Community | null = null;
const subs = new Set<() => void>();
const set = (c: Community | null) => {
  shown = c;
  subs.forEach((f) => f());
};
export const useCommunity = () =>
  useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => {
        subs.delete(f);
      };
    },
    () => shown,
  );

/** 设置 › 关于 Captae 里点的 */
export async function openCommunity(): Promise<void> {
  try {
    const c = await invoke<Community>("community");
    if (c.wechat || c.qq) set(c);
    else notify(t("现在没有能加的群"));
  } catch (e) {
    notify(t("没有读到交流群的信息"), errText(e));
  }
}

export function closeCommunity() {
  setPref(SEEN, 1);
  set(null);
}

/** 现在能不能自动弹：别的都关着，也没在打字 */
function clear(): boolean {
  const s = getState();
  const up = s.appUpdate;
  if (!s.ready || s.offline || !up || !getPref("onboarded", false)) return false;
  return !getDialog() && !restartAsking() && (!up.updatedFrom || whatsNewDone());
}
const typing = () => {
  const el = document.activeElement;
  return (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) && !!el.value;
};

/** 挂在窗口上：等到能弹的时候邀请一次。返回停掉的函数 */
export function watchInvite(): () => void {
  if (!hasCommunity() || getPref(SEEN, 0)) return () => {};
  let timer = 0;
  let over = false;
  const stop = () => {
    over = true;
    window.clearTimeout(timer);
    offs.forEach((f) => f());
  };
  const check = () => {
    if (over) return;
    if (!clear()) {
      window.clearTimeout(timer);
      timer = 0;
      return;
    }
    if (!timer) timer = window.setTimeout(invite, PAUSE);
  };
  // 不归上面几个管的弹窗（关窗口时问的那句，shell/CloseAsk.tsx）开着：等它关掉，别盖在它上面
  const wait = () => {
    if (!document.querySelector("dialog[open]")) return false;
    timer = window.setTimeout(invite, PAUSE);
    return true;
  };
  const invite = async () => {
    if (wait()) return;
    const c = await invoke<Community>("community").catch(() => null);
    timer = 0;
    if (over) return;
    // 读的这一会儿又开了别的弹窗：等它关掉再来
    if (!clear() || wait()) return;
    stop();
    if (c && (c.wechat || c.qq) && !typing() && !getPref(SEEN, 0)) set(c);
  };
  const offs = [subscribe(check), subscribeDialog(check), subscribeUpdateDialogs(check)];
  check();
  return stop;
}
