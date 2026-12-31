// 媒体查询。页面的正文在构建时就写进 HTML（server.tsx），浏览器打开后接着用同一份（hydrate）：
// 第一次画要和构建时一样，所以先按 server 那个值画，接上以后再换成这台设备的真实结果。
import { useCallback, useSyncExternalStore } from "react";

export function useMedia(query: string, server = false): boolean {
  const sub = useCallback(
    (on: () => void) => {
      const m = matchMedia(query);
      m.addEventListener("change", on);
      return () => m.removeEventListener("change", on);
    },
    [query],
  );
  return useSyncExternalStore(
    sub,
    () => matchMedia(query).matches,
    () => server,
  );
}

/** 够宽够高，能放下窗口演示（stack.tsx）；desk.tsx 也用它决定要不要放窄屏的截图 */
export const WIDE = "(min-width: 1001px) and (min-height: 640px)";
export const REDUCE = "(prefers-reduced-motion: reduce)";
