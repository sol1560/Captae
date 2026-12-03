// 网页版主界面：这台服务器现在的状态（侧栏底部那一行、设置里「保存位置」共用一份），和「下载到这台设备」。
import { useEffect, useSyncExternalStore } from "react";
import { decimal, t } from "@/i18n";
import { invoke } from "@/lib/bridge";
import { bytes } from "@/lib/format";
import { notify } from "@/lib/notify";
import { MOCK, webParam } from "./env";
import type { ServerStatus } from "./types";

/** undefined 还没查到；null 连不上 */
let cur: ServerStatus | null | undefined;
const subs = new Set<() => void>();
let timer = 0;

function load() {
  // 演示：&srv=down 当成连不上
  const p = webParam("srv") === "down" ? Promise.reject(new Error("down")) : invoke<ServerStatus>("server_status");
  p.then(
    (s) => (cur = s),
    () => (cur = null),
  ).finally(() => subs.forEach((f) => f()));
}

/** 服务器状态：第一次用时取，之后一分钟看一次（剩余空间会变）。标签页看不见时不看（和事件连接一个道理：
 *  定时去问会让按用量计费的服务器一直醒着，见 events.ts），看得见了马上补看一次 */
export function useServer(): ServerStatus | null | undefined {
  useEffect(() => {
    if (cur === undefined) load();
    if (!timer) {
      timer = window.setInterval(() => !document.hidden && load(), 60_000);
      document.addEventListener("visibilitychange", () => !document.hidden && load());
    }
  }, []);
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => {
        subs.delete(f);
      };
    },
    () => cur,
  );
}

/** 现在手上的服务器状态（不在组件里时用；还没查到、连不上都是 null） */
export const serverNow = (): ServerStatus | null => cur ?? null;

/** 空间快满了：本地盘剩不到 5 GB 或不到一成 */
export function lowSpace(s: ServerStatus): boolean {
  const { free, total } = s.storage;
  return free != null && (free < 5e9 || (total != null && free / total < 0.1));
}

/** 磁盘的大小：「41.6 GB」「128 GB」「860 MB」。到 GB 只留一位小数（文件大小那种两位小数在这里太碎） */
export function size(n?: number | null): string {
  if (!n || n <= 0) return "0 MB";
  if (n < 1e9) return bytes(n);
  const gb = n / 1e9;
  return `${gb >= 100 ? Math.round(gb) : decimal(gb, 1).replace(/[.,]0$/, "")} GB`;
}

/** 下载到这台设备：让浏览器把服务器上的文件存下来（验证 S3 的原型里是 /files?p=…&dl=1，要登录过）。演示里只提示一句 */
export function saveToDevice(path: string, name: string) {
  if (MOCK) {
    notify(t("开始下载到这台设备"), name);
    return;
  }
  const a = document.createElement("a");
  a.href = `/files?p=${encodeURIComponent(path)}&dl=1`;
  a.download = name;
  a.click();
}

/** 在新标签页里打开服务器上的文件（浏览器自己能显示的：图片、存下的网页、能放的视频） */
export function openInTab(path: string) {
  if (MOCK) return;
  window.open(`/files?p=${encodeURIComponent(path)}`, "_blank", "noopener");
}

/** 打开设置并滚到网页版的某一组（侧栏底部那一行去「保存位置」，上手清单去「手机」）。设置弹窗挂好后取走 */
export type WebSection = "storage" | "passkeys" | "cookies" | "proxy" | "phone" | "about";
let settingsAt: WebSection | null = null;
export function setWebSettingsAt(x: WebSection) {
  settingsAt = x;
}
export function takeWebSettingsAt(): WebSection | null {
  const x = settingsAt;
  settingsAt = null;
  return x;
}
