//! 自定义文件名（设置里的「文件名」，docs/DESIGN.md 4.1）。
//!
//! 模板是一行字，花括号里的会换掉：`{title}` 标题、`{author}` 作者、`{date}` 上传日期、`{site}` 网站、`{id}` 视频编号、`{quality}` 清晰度、
//! `{part}` 分集名（B 站分 P 的「p19 课本解读」，没有分集的就是标题）。
//! `/` 分出子文件夹（「{author}/{title}」）。空的（默认）就是标题，和没有这项设置时一样。
//!
//! 设置界面的预览（`apps/desktop/src/lib/fileName.ts`）照同一个规则算，两边用同一组例子核对（`naming_cases.json`）。

use crate::engine::MediaInfo;
use crate::util;
use std::path::PathBuf;

/// 文件夹名最多多少字节：文件夹加文件名太长，Windows 上打不开
const DIR_BYTES: usize = 80;

/// 模板里能用的
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Fields {
    pub title: String,
    pub author: String,
    /// `2026-12-30`
    pub date: String,
    pub site: String,
    pub id: String,
    /// `1080p`
    pub quality: String,
    /// 标题最后那段分集名（`p19 课本解读`），没有分集的是空的。标题太长时截前面、留住这一段
    pub part: String,
}

impl Fields {
    pub fn of(meta: Option<&MediaInfo>, title: &str, url: &str) -> Fields {
        let m = meta.cloned().unwrap_or_default();
        let site = crate::queue::site_label(url, m.webpage_url.as_deref(), m.extractor.as_deref());
        let part = crate::sites::bilibili::part_of(title, url, m.id.as_deref()).unwrap_or_default().to_string();
        Fields {
            title: title.to_string(),
            author: m.uploader.unwrap_or_default(),
            date: m.date.unwrap_or_default(),
            site: crate::i18n::dynamic(&site),
            id: m.id.unwrap_or_default(),
            quality: quality(m.width, m.height),
            part,
        }
    }

    fn get(&self, key: &str) -> Option<&str> {
        Some(match key {
            "title" => &self.title,
            "author" => &self.author,
            "date" => &self.date,
            "site" => &self.site,
            "id" => &self.id,
            "quality" => &self.quality,
            "part" if self.part.trim().is_empty() => &self.title,
            "part" => &self.part,
            _ => return None,
        })
    }
}

/// 清晰度按短边叫，和界面上一样
pub fn quality(w: Option<u32>, h: Option<u32>) -> String {
    w.zip(h).map(|(w, h)| format!("{}p", w.min(h))).unwrap_or_default()
}

/// 用不用模板：空的、只有标题的都是默认
pub fn custom(tpl: &str) -> bool {
    !matches!(tpl.trim(), "" | "{title}")
}

/// 要不要由 Captae 起名：自定义了的；没自定义、标题长得要截断、最后又有分集名的
/// （下载引擎从后面截，一套课三十集截完都一样，分不出哪个是哪个）
pub fn needed(tpl: &str, f: &Fields) -> bool {
    custom(tpl) || (!f.part.is_empty() && f.title.len() > util::NAME_BYTES)
}

/// 模板里用没用清晰度（用了的话，下完要看一眼文件实际多大）
pub fn wants_quality(tpl: &str) -> bool {
    tpl.contains("{quality}")
}

/// 文件名里不能用的字符换成长得一样的（和 yt-dlp 换的一样），控制字符换成空格
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '/' => '⧸',
            '\\' => '⧹',
            ':' => '：',
            '*' => '＊',
            '?' => '？',
            '"' => '＂',
            '<' => '＜',
            '>' => '＞',
            '|' => '｜',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// 连着两项的符号：某一项没有时跟着去掉
fn sep(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '_' | '.' | ',' | '·' | '~' | '+' | '&' | '@' | '#' | '–' | '—' | '，' | '、')
}

fn closing(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '（' => '）',
        '【' => '】',
        '「' => '」',
        '《' => '》',
        _ => return None,
    })
}

enum Part<'a> {
    Text(&'a str),
    Key(&'a str),
}

/// 一段模板拆成文字和花括号里的。不认识的花括号当成文字
fn parts<'a>(seg: &'a str, f: &Fields) -> Vec<Part<'a>> {
    let (mut out, mut from, mut at) = (vec![], 0, 0);
    while let Some(a) = seg[at..].find('{').map(|i| i + at) {
        let Some(b) = seg[a..].find('}').map(|i| i + a) else { break };
        let key = &seg[a + 1..b];
        if f.get(key).is_some() {
            out.push(Part::Text(&seg[from..a]));
            out.push(Part::Key(key));
            from = b + 1;
            at = from;
        } else {
            at = a + 1;
        }
    }
    out.push(Part::Text(&seg[from..]));
    out
}

/// 一段（文件夹名或者文件名）填好。某一项没有时，空了的括号、多出来的「 - 」一起去掉
fn fill(seg: &str, f: &Fields) -> String {
    let mut o = String::new();
    // 前面这么多字节是标题、作者这些的内容，不当成符号去掉
    let mut keep = 0;
    // 刚去掉了一项：括号空了没有要看后面那段文字
    let mut gone = false;
    for p in parts(seg, f) {
        match p {
            Part::Key(k) => {
                let v = clean(f.get(k).unwrap_or(""));
                let v = v.trim();
                if v.is_empty() {
                    gone = true;
                } else {
                    o.push_str(v);
                    keep = o.len();
                }
            }
            Part::Text(t) => {
                let t = clean(t);
                let mut t = t.as_str();
                if std::mem::take(&mut gone) {
                    let open = o[keep..].chars().last().and_then(closing);
                    if let Some(rest) = open.and_then(|c| t.strip_prefix(c)) {
                        o.pop();
                        t = rest;
                    }
                    let inside = o[keep..].chars().last().and_then(closing).is_some();
                    if o.is_empty() || inside {
                        let rest = t.trim_start_matches(sep);
                        // 括号里连着几项都没有：等看完再决定括号去不去
                        gone = rest.is_empty();
                        t = rest;
                    } else {
                        let cut = keep + o[keep..].trim_end_matches(sep).len();
                        o.truncate(cut);
                    }
                }
                o.push_str(t);
            }
        }
    }
    o.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string()
}

/// 标题截到 `max` 字节。最后有分集名的留住分集名，截它前面那段：「初中英语暑假预习… p19 课本解读」
fn shorten(title: &str, part: &str, max: usize) -> String {
    const DOTS: &str = "… ";
    let head = title.strip_suffix(part).filter(|_| !part.is_empty()).map(str::trim_end);
    let Some(head) = head else { return util::cut_bytes(title, max).trim_end().to_string() };
    let head = util::cut_bytes(head, max.saturating_sub(part.len() + DOTS.len())).trim_end();
    if head.is_empty() {
        return util::cut_bytes(part, max).trim_end().to_string();
    }
    format!("{head}{DOTS}{part}")
}

/// 填好的一段截到 `max` 字节：先截标题，编号、日期这些尽量留着
fn fit(seg: &str, f: &Fields, max: usize) -> String {
    let s = fill(seg, f);
    if s.len() <= max {
        return guard(s);
    }
    let title = clean(&f.title);
    let mut f = f.clone();
    let left = title.trim().len().saturating_sub(s.len() - max);
    if (seg.contains("{title}") || (seg.contains("{part}") && f.part.trim().is_empty())) && left > 0 {
        f.title = shorten(title.trim(), clean(&f.part).trim(), left);
    }
    let s = fill(seg, &f);
    guard(util::cut_bytes(&s, max).trim_end_matches(|c: char| c == '.' || c.is_whitespace()).to_string())
}

/// Windows 的保留名（CON、NUL……）前面加 `_`
fn guard(s: String) -> String {
    if util::reserved_name(&s) {
        format!("_{s}")
    } else {
        s
    }
}

/// 照模板算出来的相对路径，不带扩展名。`tail` 接在文件名最后（只下一段时的时间）。不会跑到保存位置外面去
pub fn render(tpl: &str, f: &Fields, tail: &str) -> PathBuf {
    let tpl = tpl.trim();
    let tpl = if tpl.is_empty() { "{title}" } else { tpl };
    let segs: Vec<&str> = tpl.split(['/', '\\']).collect();
    let (name, dirs) = segs.split_last().expect("split 至少有一段");
    let mut out: PathBuf = dirs.iter().map(|d| fit(d, f, DIR_BYTES)).filter(|d| !d.is_empty()).collect();
    let max = util::NAME_BYTES.saturating_sub(tail.len());
    let mut last = fit(name, f, max);
    if last.is_empty() {
        last = fit("{title}", f, max);
    }
    if last.is_empty() {
        last = "captae".into();
    }
    out.push(last + tail);
    out
}

/// `file`（保存位置下的相对路径，带扩展名）是不是照模板起成 `want` 的：一样，或者因为重名在后面加了「 [编号]」「 (2)」
pub fn is_named(file: &std::path::Path, want: &std::path::Path) -> bool {
    static TAIL: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"^(?: \[[^\[\]]+\])?(?: \(\d+\))?$").unwrap());
    let (Some(stem), Some(name)) = (file.file_stem().map(|s| s.to_string_lossy()), want.file_name().map(|s| s.to_string_lossy())) else { return false };
    file.parent() == want.parent() && stem.strip_prefix(&*name).is_some_and(|t| TAIL.is_match(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 和设置界面的预览（fileName.ts）共用的例子
    #[test]
    fn shared_cases() {
        let all: serde_json::Value = serde_json::from_str(include_str!("naming_cases.json")).unwrap();
        let base: Fields = serde_json::from_value(all["fields"].clone()).unwrap();
        for c in all["cases"].as_array().unwrap() {
            let mut v = all["fields"].clone();
            for (k, x) in c["fields"].as_object().into_iter().flatten() {
                v[k] = x.clone();
            }
            let f: Fields = serde_json::from_value(v).unwrap_or(base.clone());
            let got = render(c["template"].as_str().unwrap(), &f, c["tail"].as_str().unwrap_or(""));
            let got: Vec<String> = got.iter().map(|s| s.to_string_lossy().to_string()).collect();
            assert_eq!(got.join("/"), c["want"].as_str().unwrap(), "{c}");
        }
    }

    #[test]
    fn long_titles_give_way_to_the_rest() {
        let f = Fields { title: "中".repeat(200), author: "作者".into(), id: "BV1xx411c7mD".into(), ..Default::default() };
        let p = render("{author}/{title} [{id}]", &f, " 1.23-4.56");
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.len() <= util::NAME_BYTES && name.starts_with("中中") && name.ends_with("中 [BV1xx411c7mD] 1.23-4.56"), "{name}");
        // 作者特别长：文件夹截短，文件名还在
        let f = Fields { title: "T".into(), author: "长".repeat(100), ..Default::default() };
        let p = render("{author}/{title}", &f, "");
        assert!(p.parent().unwrap().as_os_str().len() <= DIR_BYTES && p.ends_with("T"));
        // 没有标题可截：整段截
        assert!(render("{author}", &f, "").as_os_str().len() <= util::NAME_BYTES);
    }

    /// 一套课每一集的标题前面都一样、只有最后不同：截完还分得出是哪一集（2026-12-30 群里反馈的那套）
    #[test]
    fn parts_stay_apart() {
        let set = "【初中英语暑假预习】一个暑假学完人教版英语七上  人教版英语七年级上册全书精讲 2026秋季人教版英语提前学";
        let of = |n: u32, name: &str| {
            let m = MediaInfo { id: Some(format!("BV1jRNkz5Eo8_p{n}")), ..Default::default() };
            Fields::of(Some(&m), &format!("{set} p{n:02} {name}"), &format!("https://www.bilibili.com/video/BV1jRNkz5Eo8?p={n}"))
        };
        let f = of(19, "新人教版 七年级上册 1单元 01 课本解读");
        assert!(needed("", &f));
        let name = |tpl: &str, f: &Fields, tail: &str| render(tpl, f, tail).to_string_lossy().to_string();
        assert_eq!(name("", &f, ""), "【初中英语暑假预习】一个暑假学完人教版英语七上  人教版英语七… p19 新人教版 七年级上册 1单元 01 课本解读");
        assert_eq!(name("{part}", &f, ""), "p19 新人教版 七年级上册 1单元 01 课本解读");
        let t = name("{title} [{id}]", &f, " 1.23-4.56");
        assert!(t.len() <= util::NAME_BYTES && t.ends_with("… p19 新人教版 七年级上册 1单元 01 课本解读 [BV1jRNkz5Eo8_p19] 1.23-4.56"), "{t}");
        assert_ne!(name("", &of(2, ""), ""), name("", &of(3, ""), ""));
        // 分集名自己就很长：留它的开头
        let long = name("", &of(7, &"长".repeat(100)), "");
        assert!(long.len() <= util::NAME_BYTES && long.starts_with("p07 长长"), "{long}");
        // 标题不长、没有分集的：和原来一样，下载引擎自己起名
        assert!(!needed("", &Fields { title: "短 p02 二".into(), part: "p02 二".into(), ..Default::default() }));
        assert!(!needed("", &Fields { title: "长".repeat(100), ..Default::default() }));
        assert_eq!(name("{author} - {part}", &Fields { title: "单个视频".into(), author: "甲".into(), ..Default::default() }, ""), "甲 - 单个视频");
    }

    /// 标题、作者、模板都是外面来的：不管写什么，都是保存位置下面的普通名字
    #[test]
    fn never_leaves_the_folder() {
        for t in ["../../etc/passwd", "/abs", "C:\\Windows\\x", "..", ".", "", "con", "a\0b\nc", "~/x"] {
            let f = Fields { title: t.into(), author: t.into(), ..Default::default() };
            for tpl in ["{title}", "{author}/{title}", "../{title}", "/{author}//../{title}", "C:\\{title}", "..", "/", "\\\\{author}\\{title}"] {
                let p = render(tpl, &f, "");
                assert!(p.components().all(|c| matches!(c, std::path::Component::Normal(_))) && p.components().count() >= 1, "{tpl} {t}: {p:?}");
                assert!(!p.to_string_lossy().contains(['\\', ':', '\0', '\n']), "{p:?}");
            }
        }
    }

    #[test]
    fn recognises_its_own_names() {
        let p = std::path::Path::new;
        for f in ["A/T.mp4", "A/T [id_1].mp4", "A/T (2).mp4", "A/T [id] (3).mp4"] {
            assert!(is_named(p(f), p("A/T")), "{f}");
        }
        for f in ["T.mp4", "B/T.mp4", "A/T 2.mp4", "A/T 1.23-4.56.mp4", "A/B/T.mp4"] {
            assert!(!is_named(p(f), p("A/T")), "{f}");
        }
        // 名字里有点的
        assert!(is_named(p("v1.5 介绍.mp4"), p("v1.5 介绍")));
    }

    #[test]
    fn defaults_are_not_custom() {
        assert!(!custom("") && !custom(" {title} ") && custom("{author} - {title}"));
        assert_eq!(quality(Some(1080), Some(1920)), "1080p");
        assert_eq!(quality(None, Some(720)), "");
    }
}
