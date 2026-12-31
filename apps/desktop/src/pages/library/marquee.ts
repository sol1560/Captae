// 素材库网格的框选：按住鼠标拖出一个框，碰到的都选上（和访达、资源管理器一样）。
// 没在多选时只能从空白处开始拖（卡片上是点选）；已经在多选时从卡片上也能开始，不用去找空白。
// 拖到上下边会自己滚。框直接写在元素样式上，不走 React；选中的变了才通知一次。
import { useCallback, useEffect, useRef, type PointerEvent as ReactPointerEvent, type RefObject } from "react";
import { modKey } from "@/lib/os";

/** 按下以后移动超过这么多才算拖，手抖一下还是点击 */
const SLOP = 6;
/** 离上下边这么近开始自己滚；越靠边越快，一帧最多滚这么多 */
const EDGE = 48;
const SPEED = 18;

type Rect = { id: number; l: number; t: number; r: number; b: number };

export type MarqueeApi = {
  selecting: () => boolean;
  picked: () => number[];
  setPicked: (ids: number[]) => void;
};

/** 返回要挂在滚动的那一栏上的 onPointerDown。box 是一直在那一栏里的框（平时 hidden） */
export function useMarquee(col: RefObject<HTMLElement | null>, grid: RefObject<HTMLElement | null>, box: RefObject<HTMLElement | null>, api: MarqueeApi) {
  const live = useRef(api);
  live.current = api;
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);

  return useCallback(
    (e: ReactPointerEvent) => {
      const host = col.current;
      const g = grid.current;
      const el = e.target as HTMLElement;
      // 触屏上拖是滚动；弹层里的事件也会冒到这里来（React 的传送门），不是这一栏里的不管
      if (e.button !== 0 || e.pointerType !== "mouse" || !host || !g || !host.contains(el)) return;
      const onTile = !!el.closest(".lib-tile");
      if (onTile ? !live.current.selecting() : !el.contains(g)) return;
      const view = host.getBoundingClientRect();
      // 滚动条上按下的
      if (e.clientX >= view.left + host.clientWidth) return;

      stop.current?.();
      const x0 = e.clientX - view.left + host.scrollLeft;
      const y0 = e.clientY - view.top + host.scrollTop;
      const sx = e.clientX;
      const sy = e.clientY;
      // 多选着、按着 Shift 或 ⌘（Ctrl）时，框到的加进已经选了的
      const before = live.current.picked();
      const base = live.current.selecting() || e.shiftKey || modKey(e) ? before : [];
      const had = new Set(base);
      let cx = sx;
      let cy = sy;
      let on = false;
      let raf = 0;
      let last = "";
      let rects: Rect[] = [];
      // 拖着的时候网格里的卡片换了（滚着读进下一页、素材库刷新）：下一帧再量一次
      let moved = false;
      const watch = new MutationObserver(() => (moved = true));

      /** 卡片的位置（按滚动内容算）。卡片换了要再量，见 watch */
      const measure = () => {
        moved = false;
        const v = host.getBoundingClientRect();
        const dx = host.scrollLeft - v.left;
        const dy = host.scrollTop - v.top;
        rects = Array.from(g.children, (c) => {
          const r = c.getBoundingClientRect();
          return { id: Number((c as HTMLElement).dataset.id), l: r.left + dx, t: r.top + dy, r: r.right + dx, b: r.bottom + dy };
        });
      };

      const frame = () => {
        raf = requestAnimationFrame(frame);
        const v = host.getBoundingClientRect();
        const up = v.top + EDGE - cy;
        const down = cy - (v.bottom - EDGE);
        if (up > 0) host.scrollTop -= Math.ceil((Math.min(up, EDGE) / EDGE) * SPEED);
        else if (down > 0) host.scrollTop += Math.ceil((Math.min(down, EDGE) / EDGE) * SPEED);
        if (moved) measure();
        // 框不伸到这一栏外面，不然会把滚动的内容撑大
        const x = Math.max(0, Math.min(host.clientWidth, cx - v.left)) + host.scrollLeft;
        const y = Math.max(0, Math.min(host.clientHeight, cy - v.top)) + host.scrollTop;
        const [l, r] = x < x0 ? [x, x0] : [x0, x];
        const [t, b] = y < y0 ? [y, y0] : [y0, y];
        const s = box.current?.style;
        if (s) {
          s.transform = `translate(${l}px, ${t}px)`;
          s.width = `${r - l}px`;
          s.height = `${b - t}px`;
        }
        const hit = rects.filter((k) => k.l < r && k.r > l && k.t < b && k.b > t && !had.has(k.id)).map((k) => k.id);
        const key = hit.join();
        if (key === last) return;
        last = key;
        live.current.setPicked([...base, ...hit]);
      };

      const move = (ev: PointerEvent) => {
        cx = ev.clientX;
        cy = ev.clientY;
        if (on || Math.hypot(cx - sx, cy - sy) < SLOP) return;
        on = true;
        getSelection()?.removeAllRanges();
        host.setAttribute("data-marquee", "");
        if (box.current) box.current.hidden = false;
        watch.observe(g, { childList: true });
        measure();
        frame();
      };
      // 拖动时浏览器会顺着选中经过的文字（WebKit 连这一栏外面的工具条也选上）。按下时不能一概拦掉默认动作，那样点卡片就没有焦点了
      const noText = (ev: Event) => ev.preventDefault();
      const end = () => {
        stop.current = null;
        cancelAnimationFrame(raf);
        watch.disconnect();
        removeEventListener("pointermove", move);
        removeEventListener("pointerup", up);
        removeEventListener("pointercancel", end);
        removeEventListener("blur", end);
        removeEventListener("selectstart", noText, true);
        removeEventListener("keydown", key, true);
        host.removeAttribute("data-marquee");
        if (box.current) box.current.hidden = true;
      };
      /** 松手会再来一次 click，落在卡片上就把刚框上的又点掉了：松手时拦住这一次 */
      const noClick = () => {
        const eat = (ev: Event) => {
          ev.stopPropagation();
          ev.preventDefault();
        };
        addEventListener("click", eat, { capture: true, once: true });
        setTimeout(() => removeEventListener("click", eat, true), 0);
      };
      const up = () => {
        if (on) noClick();
        end();
      };
      const key = (ev: KeyboardEvent) => {
        if (!on || ev.key !== "Escape") return;
        // 拖到一半按 Esc：这次框的不算，回到拖之前
        ev.preventDefault();
        ev.stopImmediatePropagation();
        live.current.setPicked(before);
        end();
        // 鼠标还按着，等松手那一下
        addEventListener("pointerup", noClick, { once: true });
      };
      addEventListener("pointermove", move);
      addEventListener("pointerup", up);
      addEventListener("pointercancel", end);
      addEventListener("blur", end);
      addEventListener("selectstart", noText, true);
      addEventListener("keydown", key, true);
      stop.current = end;
    },
    [col, grid, box],
  );
}
