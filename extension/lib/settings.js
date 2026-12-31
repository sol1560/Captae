/* 插件的几样设置（存在 chrome.storage.local 里）和它们的默认值。
 * qpref：用户上次选的清晰度；没选过是空的，界面默认选「推荐」那档（1080p 及以下最高的）
 * xorig：X 帖子图片卡片是否按原始比例完整显示（默认 false：填满宫格）
 * xtheme：X 帖子图片卡片上次选的配色（'light' | 'dark'；空时跟随网页浅深） * small：面板里列不列小图片（默认 false：只在下面写有多少张） */
export const DEF = { inj: true, intro: false, qpref: '', xorig: false, xtheme: '', small: false };

/** `settings` 消息里要改的那几样，只留这张表里有的、类型和默认值一样的（字符串最多 32 个字）；别的键一律丢掉。
 *  这条消息网页里的部件也在发（记住清晰度、卡片配色）。原来整个 patch 原样写进 storage.local，
 *  拿到网页部件环境的脚本能借它改 dest（下载的去向）、server（那时服务器的地址和令牌也在 storage.local 里）、loginOff 这些只该面板改的东西 */
export function settingsPatch(patch) {
  const out = {};
  if (!patch || typeof patch !== 'object') return out;
  for (const k of Object.keys(DEF)) {
    if (!Object.hasOwn(patch, k)) continue;
    const v = patch[k];
    if (typeof v !== typeof DEF[k]) continue;
    if (typeof v === 'string' && v.length > 32) continue;
    out[k] = v;
  }
  return out;
}
