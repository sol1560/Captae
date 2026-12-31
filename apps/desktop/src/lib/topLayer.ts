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
