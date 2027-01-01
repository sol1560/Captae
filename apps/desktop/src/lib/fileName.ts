// 设置里「文件名」的预览：照模板算出一个例子。规则和核心库的 naming.rs 一样（真正起名字的是核心库），
// 两边用同一组例子核对（crates/captae-core/src/naming_cases.json；这边的测试是同目录的 fileName.test.mjs）。

export type NameFields = { title: string; author: string; date: string; site: string; id: string; quality: string; part?: string };
export const NAME_KEYS = ["title", "author", "date", "site", "id", "quality", "part"] as const;

const NAME_BYTES = 150;
const DIR_BYTES = 80;

const WIDE: Record<string, string> = { "/": "⧸", "\\": "⧹", ":": "：", "*": "＊", "?": "？", '"': "＂", "<": "＜", ">": "＞", "|": "｜" };
const CLOSE: Record<string, string> = { "(": ")", "[": "]", "{": "}", "（": "）", "【": "】", "「": "」", "《": "》" };
const SEP = "[\\s\\-_.,·~+&@#–—，、]*";
const SEP_START = new RegExp(`^${SEP}`);
const SEP_END = new RegExp(`${SEP}$`);
const RESERVED = /^(con|prn|aux|nul|conin\$|conout\$|(com|lpt)[1-9¹²³])$/i;

// eslint-disable-next-line no-control-regex
const clean = (s: string) => s.replace(/[/\\:*?"<>|]/g, (c) => WIDE[c]).replace(/[\u0000-\u001f\u007f-\u009f]/g, " ");
const bytes = (s: string) => new TextEncoder().encode(s).length;
const edge = (s: string) => s.replace(/^[.\s]+|[.\s]+$/g, "");

/** 按 UTF-8 字节截短，不切开一个字 */
function cut(s: string, max: number): string {
  let n = 0;
  let o = "";
  for (const c of s) {
    n += bytes(c);
    if (n > max) break;
    o += c;
  }
  return o;
}

/** 一段（文件夹名或者文件名）填好。某一项没有时，空了的括号、多出来的「 - 」一起去掉 */
function fill(seg: string, f: NameFields): string {
  let o = "";
  let keep = 0; // 前面这么长是标题、作者这些的内容，不当成符号去掉
  let gone = false;
  const last = () => (o.length > keep ? o[o.length - 1] : "");
  // 奇数项是花括号里的名字
  seg.split(/\{(title|author|date|site|id|quality|part)\}/).forEach((part, k) => {
    if (k % 2) {
      const v = clean((part === "part" && f.part?.trim()) || f[part === "part" ? "title" : (part as "title")]).trim();
      if (!v) gone = true;
      else {
        o += v;
        keep = o.length;
      }
      return;
    }
    let s = clean(part);
    if (gone) {
      gone = false;
      const c = CLOSE[last()];
      if (c && s.startsWith(c)) {
        o = o.slice(0, -1);
        s = s.slice(1);
      }
      if (!o || CLOSE[last()]) {
        s = s.replace(SEP_START, "");
        gone = !s;
      } else o = o.slice(0, keep) + o.slice(keep).replace(SEP_END, "");
    }
    o += s;
  });
  return edge(o);
}

/** 标题截到 `max` 字节。最后有分集名的留住分集名，截它前面那段 */
function shorten(title: string, part: string, max: number): string {
  if (!part || !title.endsWith(part)) return cut(title, max).trimEnd();
  const head = cut(title.slice(0, -part.length).trimEnd(), max - bytes(part) - bytes("… ")).trimEnd();
  return head ? `${head}… ${part}` : cut(part, max).trimEnd();
}

function fit(seg: string, f: NameFields, max: number): string {
  let s = fill(seg, f);
  if (bytes(s) > max) {
    const title = clean(f.title).trim();
    const left = bytes(title) - (bytes(s) - max);
    const part = clean(f.part ?? "").trim();
    if ((seg.includes("{title}") || (seg.includes("{part}") && !part)) && left > 0) s = fill(seg, { ...f, title: shorten(title, part, left) });
    s = cut(s, max).replace(/[.\s]+$/, "");
  }
  return RESERVED.test(s.split(".")[0].trimEnd()) ? `_${cut(s, max - 1).replace(/[.\s]+$/, "")}` : s;
}

/** 照模板算出来的文件夹和文件名（最后一个是文件名），不带扩展名。`tail` 接在文件名最后 */
export function renderName(template: string, f: NameFields, tail = ""): string[] {
  const segs = (template.trim() || "{title}").split(/[/\\]/);
  const name = segs.pop() ?? "";
  const max = NAME_BYTES - bytes(tail);
  const file = fit(name, f, max) || fit("{title}", f, max) || "captae";
  return [...segs.map((s) => fit(s, f, DIR_BYTES)).filter(Boolean), file + tail];
}
