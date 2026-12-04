// 每一页顶上的那一条：标题、一句状态、中间的分段控件、右边的圆形按钮。
// 列表从它下面滚过去，所以是毛玻璃；也是窗口的拖动区（Tauri 2 的拖动区只认属性所在的元素本身，文字上也要加）。
// 侧栏收起时左边要给红绿灯和「展开侧栏」让出位置，靠 .cp-window[data-side="off"] 上的 --top-lead。
import { useLayoutEffect, useRef, type ReactNode } from "react";

/** 第二个元素是不是被排到了第一个下面一行（顶栏允许折成两行时用） */
const below = (a: HTMLElement | null, b: HTMLElement | null) => !!a && !!b && b.offsetTop > a.offsetTop + a.offsetHeight / 2;

/** fit：顶栏放不下时按内容让位（素材库、下载页用：中间有分段控件，别的语言里分段控件、标题都比中文宽；样式在 theme.css 的 .cp-topbar[data-fit]）。
 *  那句状态（「34 / 130 项」「4 个下载中 · 11.2 MB/s」）整句放得下才显示；放不下时先丢掉里面标了 .more 的后半句（速度），
 *  还放不下就整句不显示、也不占地方（不留半句带省略号的）；再放不下，右边一组换到第二行（样式里 flex-wrap 自己折的，这里只是认出来）。
 *  只用样式做不到「要么整句、要么不占地方」（能做到的要么留半句，要么藏了还占着地方），所以量一下，从宽到窄一档一档试：
 *  1. 右边一组还在第一行的最宽的那一档 → 一行（整句 → 去掉后半句 data-short → 不显示 data-nosub）
 *  2. 都不行 → 两行（data-rows="2"，素材库的样式据此让搜索框铺满第二行）；状态照样取第一行放得下的最宽的那一档
 *  标记直接打在元素上，不走 React 状态：量的时候要连着改几次，都在画出来之前。
 *  fitKey：标题以外还有什么会让宽度变（状态里的数、「筛选」按钮上的字），变了重新量 */
export function Topbar({ title, sub, mid, end, fit, fitKey }: { title: ReactNode; sub?: ReactNode; mid?: ReactNode; end?: ReactNode; fit?: boolean; fitKey?: string }) {
  const bar = useRef<HTMLElement>(null);
  const hasSub = sub != null && sub !== "";
  useLayoutEffect(() => {
    const el = bar.current;
    if (!el || !fit) return;
    const h1 = el.querySelector<HTMLElement>(":scope > h1");
    const midEl = el.querySelector<HTMLElement>(":scope > .mid");
    const endEl = el.querySelector<HTMLElement>(":scope > .end");
    const mark = (k: "data-short" | "data-nosub" | "data-rows", on: boolean) => (on ? el.setAttribute(k, k === "data-rows" ? "2" : "") : el.removeAttribute(k));
    // 状态的几档，从宽到窄：整句、去掉后半句（有 .more 才有这一档）、不显示
    const levels: [boolean, boolean][] = !hasSub ? [[false, false]] : el.querySelector(":scope > .sub .more") ? [[false, false], [true, false], [false, true]] : [[false, false], [false, true]];
    const tryLevels = (ok: () => boolean) => {
      for (const [short, none] of levels) {
        mark("data-short", short);
        mark("data-nosub", none);
        if (ok()) return true;
      }
      return false;
    };
    const measure = () => {
      mark("data-rows", false);
      if (tryLevels(() => !below(h1, endEl))) return;
      mark("data-rows", true);
      tryLevels(() => !below(h1, midEl));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    // 字体是后到的（Geist 随程序打包，异步加载）：到了以后宽度会变
    let live = true;
    void document.fonts?.ready.then(() => live && measure());
    return () => {
      live = false;
      ro.disconnect();
    };
  }, [fit, hasSub, fitKey, typeof title === "string" ? title : "", typeof sub === "string" ? sub : ""]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <header ref={bar} className="cp-topbar" data-fit={fit || undefined} data-tauri-drag-region>
      <h1 data-tauri-drag-region>{title}</h1>
      {hasSub && (
        <span className="sub" data-tauri-drag-region>
          {sub}
        </span>
      )}
      {mid && <div className="mid">{mid}</div>}
      <div className="end" data-tauri-drag-region>
        {end}
      </div>
    </header>
  );
}
