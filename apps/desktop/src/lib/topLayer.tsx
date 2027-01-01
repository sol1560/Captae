import { useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** macOS 12、13 自带的 WebKit（Safari 17 以前）没有 popover，弹层进不了浏览器的顶层。单独更新 Safari 也没用：别的 App 用的还是系统自带的那份 */
const HAS_POPOVER = typeof HTMLElement === "undefined" || "showPopover" in HTMLElement.prototype;

/** 把弹层放进顶层（popover），再让浏览器重新排一次它的位置。
 *  WebKitGTK 2.52（Ubuntu 24.04 更新后的版本，2026-12-30 查到）：弹层写在带 backdrop-filter 的元素里（输入框、玻璃菜单）时，进了顶层还按那个元素里原来的位置画，
 *  left、top 写了不算，菜单跑到窗口左上角、点不着。`display` 关一下再打开就按窗口算了；在画出来之前做，看不出来，别的浏览器上没有影响。 */
export function openLayer(el: HTMLElement) {
  if (!("showPopover" in el) || el.matches(":popover-open")) return;
  el.showPopover();
  const was = el.style.display;
  el.style.display = "none";
  void el.offsetWidth;
  el.style.display = was;
}

type LayerProps = {
  /** 从哪个元素打开的：触发按钮、右键点到的那一项、子菜单的上一级 */
  from: () => Element | null | undefined;
  /** 组件根元素的 class。颜色、字体的变量写在它上面，挪出去以后要带着 */
  className?: string;
  children: ReactNode;
};

/** 包住带 popover 的弹层。有 popover 时原样放着；没有时挪到页面最外层（在模态弹窗里打开的挪到那个弹窗的最外层）。
 *  留在原处不行：祖先有 container-type、backdrop-filter 时 position: fixed 按那个祖先算，弹层会偏出去侧栏那么宽、顶栏那么高，
 *  还会被后面的卡片盖住、被卡片边缘剪掉（2027-01-01 群友「龙崎」选浏览器的下拉框）。 */
export function Layer(props: LayerProps) {
  return HAS_POPOVER ? <>{props.children}</> : <Moved {...props} />;
}

/** 挪出去的弹层 → 打开它的元素 */
const openers = new WeakMap<Element, Element>();

function Moved({ from, className, children }: LayerProps) {
  // 打开时定下来，开着的时候不再换地方
  const [at] = useState(() => {
    const opener = from() ?? null;
    return { opener, host: opener?.closest("dialog") ?? document.body };
  });
  return createPortal(
    <div
      ref={(el) => {
        if (el && at.opener) openers.set(el, at.opener);
      }}
      data-layer=""
      className={className}
      style={{ display: "contents" }}
    >
      {children}
    </div>,
    at.host,
  );
}

/** `root` 里有没有 `node`。挪出去的弹层算在打开它的元素里面：在子菜单、弹层里的下拉框上点一下，不算点了外面 */
export function holds(root: Element | null | undefined, node: EventTarget | null): boolean {
  let at = node instanceof Node ? node : null;
  while (root && at) {
    if (root.contains(at)) return true;
    const moved: Element | null = (at instanceof Element ? at : at.parentElement)?.closest("[data-layer]") ?? null;
    at = (moved && openers.get(moved)) ?? null;
  }
  return false;
}

/** 弹层写在哪个元素里。挪出去以后从弹层往上找不到，所以没有 popover 时在原处留一个不显示的记号 */
export const NEEDS_MARK = !HAS_POPOVER;
