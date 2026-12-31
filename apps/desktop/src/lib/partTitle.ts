// 分 P 视频的标题拆成两段：整套的标题、这一 P 自己的（「p19 课本解读」）。
// 一套课每一集前面都一样，一行里只看得到开头时分不出是哪一集，所以界面上截前面那段、留住后面的（parts/PartTitle.tsx）。
// 和核心库 sites/bilibili.rs 的 part_of 同一个规则：第几 P 看地址里的 ?p=，标题里找对应的「 p19 」。

export function splitPart(title: string, ...urls: (string | null | undefined)[]): [head: string, part: string] | null {
  for (const url of urls) {
    const n = url && /^https?:\/\/([\w-]+\.)*bilibili\.com\/video\/[^?#]+\?(?:[^#]*&)?p=(\d+)(?:[&#]|$)/i.exec(url)?.[2];
    if (!n) continue;
    const at = title.search(new RegExp(`\\sp${String(+n).padStart(2, "0")}(?=\\s|$)`));
    if (at > 0) return [title.slice(0, at).trimEnd(), title.slice(at).trim()];
  }
  return null;
}
