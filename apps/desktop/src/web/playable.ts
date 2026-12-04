// 网页版：这条素材这台浏览器放不放得了。服务器用 ffprobe 看编码（crates/captae-server/src/play.rs），结果放在素材的 play 字段里。
// 取一页列表（library_query）时服务器只带已经看过的，没看过的放到后台去看；取一条（library_get）时当场看。
// 所以列表里来的素材可能还没有 play：这里补问一次（library_get），问到以前不给播放按钮。
// 浏览器自己不报错（HEVC 有声音没画面、AC3 有画面没声音，验证 S3 第 7 节），不能等 <video> 出错再说。
import { useEffect, useState } from "react";
import { invoke } from "@/lib/bridge";
import type { Asset } from "@/pages/library/model";
import { WEB } from "./env";
import type { Playable } from "./types";

const OK: Playable = { ok: true };
type WithPlay = Asset & { play?: Playable };
/** 问过的结果。键带着文件的大小：转换、剪辑以后换了文件就不算数了 */
const known = new Map<string, Playable>();
const asking = new Map<string, Promise<Playable>>();
const keyOf = (a: Asset) => `${a.id}:${a.bytes ?? ""}:${a.path}`;
const isMedia = (a: Asset) => a.type === "video" || a.type === "audio";

/** 手上已经有的结论；还不知道是 undefined。不是网页版、不是视频和声音的一律算能放（桌面端由播放器自己说） */
export function playableNow(a: Asset): Playable | undefined {
  if (!WEB || !isMedia(a) || !a.exists) return OK;
  return (a as WithPlay).play ?? known.get(keyOf(a));
}

/** 问服务器（问过的不再问）。问不到（断网、服务器没带这个字段）当成能放，交给 <video> 自己试 */
export function askPlayable(a: Asset): Promise<Playable> {
  const now = playableNow(a);
  if (now) return Promise.resolve(now);
  const k = keyOf(a);
  let p = asking.get(k);
  if (!p) {
    p = invoke<WithPlay | null>("library_get", { id: a.id })
      .then((x) => x?.play ?? OK)
      .catch(() => OK)
      .then((v) => {
        known.set(k, v);
        asking.delete(k);
        return v;
      });
    asking.set(k, p);
  }
  return p;
}

/** 组件里用：undefined = 还在问（这时不给播放按钮，也不说放不了） */
export function usePlayable(a: Asset): Playable | undefined {
  const [, bump] = useState(0);
  const now = playableNow(a);
  useEffect(() => {
    if (now) return;
    let live = true;
    void askPlayable(a).then(() => live && bump((n) => n + 1));
    return () => {
      live = false;
    };
  }, [a.id, a.path, a.bytes, !!now]); // eslint-disable-line react-hooks/exhaustive-deps
  return now;
}
