/* 网页部件（content.js）里「这次复制是不是用户自己做的」的判断。单独放一个文件：不碰 DOM，scripts/test-extension.mjs 直接测。
 *
 * 复制的消息有两个来源：copy 事件，和 page-hook.js（跑在网页自己的环境里）用 postMessage 转来的 navigator.clipboard.writeText。
 * 后一种网页里任何脚本都能照着发（2026-10 安全扫描 F2：网页一打开就伪造一条「刚复制了某个链接」塞给 Captae）。
 * 所以只认用户真的在这个网页上点过、按过以后几秒内的：浏览器的「用户激活」（navigator.userActivation.isActive），
 * 真的复制本来就要它（writeText、execCommand('copy') 没有用户操作会被浏览器拒掉），网页自己造不出来。
 * 认了也只是告诉 Captae 一声：Captae 被拿到前面、系统剪贴板里确实还是这条链接时才问一句，问之前不读它（clipboard.rs）。 */

/** page-hook.js 转来的消息算不算数。e：message 事件；win：这个网页的 window；activation：navigator.userActivation */
export function copyMessageOk(e, win, activation) {
  return !!e && e.source === win && !!e.data && e.data.__captae === 'copy' && typeof e.data.text === 'string' && !!activation && activation.isActive === true;
}

/** copy 事件算不算数：脚本自己造的（dispatchEvent）不认 */
export function copyEventOk(e) {
  return !!e && e.isTrusted === true;
}

/** 部件被网站从网页上拿掉以后，还放不放回去（content.js 的 stay）：ms 毫秒里最多放回 max 次，再多就先停手。返回的函数每问一次、答应了就算一次 */
export function putBackLimit(max = 20, ms = 10000) {
  let at = [];
  return now => {
    at = at.filter(t => now - t < ms);
    if (at.length >= max) return false;
    at.push(now);
    return true;
  };
}
