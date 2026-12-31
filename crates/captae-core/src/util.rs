use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// 给文件、文件夹起名用的编号：平时就是毫秒时间，同一毫秒里再要一个就往后加一，这个进程里不会给出两个一样的。
/// 原来直接拿 `now_ms` 起名，两条下载在同一毫秒做封面会写进同一个文件（一条的封面成了另一条的画面，删一条带走另一条的封面）
pub fn stamp() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = now_ms();
    let next = |last: i64| now.max(last + 1);
    LAST.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |last| Some(next(last))).map(next).unwrap_or(now)
}

/// 秒数 → "9:56" / "1:02:03"，和设计稿缩略图角标一致。
pub fn clock(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return String::new();
    }
    let s = secs.round() as u64;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// 毫秒时间戳 → "今天 10:12" / "昨天 22:15" / "3 天前"（跟着界面语言）。
pub fn when(ts_ms: i64) -> String {
    use crate::tr;
    let now = now_ms();
    let off = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    let to_local = |ms: i64| {
        time::OffsetDateTime::from_unix_timestamp(ms / 1000)
            .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
            .to_offset(off)
    };
    let (t, n) = (to_local(ts_ms), to_local(now));
    let days = (n.date() - t.date()).whole_days();
    let hm = format!("{:02}:{:02}", t.hour(), t.minute());
    match days {
        d if d <= 0 => {
            if now - ts_ms < 60_000 {
                tr!("刚刚")
            } else {
                tr!("今天 {time}", time = hm)
            }
        }
        1 => tr!("昨天 {time}", time = hm),
        d => tr!("{n} 天前", n = d),
    }
}

pub fn mb(bytes: f64) -> f64 {
    bytes / 1_000_000.0
}

/// 用户主目录（unix 的 HOME；Windows 先看 USERPROFILE：Git Bash 之类会设一个 HOME），都没有时是空路径
pub fn home_dir() -> std::path::PathBuf {
    let (a, b) = if cfg!(windows) { ("USERPROFILE", "HOME") } else { ("HOME", "USERPROFILE") };
    std::path::PathBuf::from(std::env::var_os(a).filter(|v| !v.is_empty()).or_else(|| std::env::var_os(b)).unwrap_or_default())
}

/// `safe_name` 出来的名字最多多少字节（UTF-8）。ext4、APFS 单个文件名最多 255 字节，一个汉字 3 字节：
/// 原来只按 120 个字截，中文长标题 360 字节，Linux 上存不下（File name too long）。
/// 和下载引擎的输出模板 `%(title).150B` 一样留 150，剩下 105 字节给调用方拼的后缀：
/// `.zh-Hans.srt`、`.f137.mp4.part-Frag123`、`.temp.mp4`、同名时的 ` (2)`
pub const NAME_BYTES: usize = 150;

/// 按 UTF-8 字节截到最多 `max` 字节，不切开一个字
pub fn cut_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// 文件名里不能出现的字符替换掉，长度截到 120 个字、`NAME_BYTES` 字节以内（不切开一个字）。三个平台都按 Windows 的规矩来（文件可能被拷到别的电脑、同步盘上）：
/// 不许 `<>:"/\|?*` 和控制字符，开头结尾不留点和空格（Windows 会悄悄去掉结尾的点和空格，文件名就对不上了），
/// 不用 CON、PRN、AUX、NUL、COM1～9、LPT1～9 这些保留名（带扩展名也不行，比如 `con.mp4`），前面加 `_`
pub fn safe_name(s: &str) -> String {
    clean_name(s, 120, NAME_BYTES)
}

/// 文件夹名：规矩和 `safe_name` 一样，只是最多 60 个字。Windows 上整条路径超过 260 个字就打不开，
/// 要给里面的文件名留地方；后面不用接扩展名，字节数可以放宽到一个汉字 3 字节也装得下
pub fn safe_dir_name(s: &str) -> String {
    clean_name(s, 60, 200)
}

fn clean_name(s: &str, chars: usize, bytes: usize) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let edge = |c: char| c == '.' || c.is_whitespace();
    let t: String = cleaned.trim_matches(edge).chars().take(chars).collect();
    // 截断以后结尾可能又是点或空格；保留名前面加的 `_` 也算在字节数里
    let t = cut_bytes(&t, bytes - 1).trim_matches(edge).to_string();
    if t.is_empty() {
        return "captae".into();
    }
    if reserved_name(&t) {
        return format!("_{t}");
    }
    t
}

/// 带扩展名的文件名（网站给的 `xxx.mp4`）：和 `safe_name` 一样清理；太长、截掉了扩展名时改成截前面那段，留住扩展名
pub fn safe_file_name(name: &str) -> String {
    let whole = safe_name(name);
    let long = name.trim().len() >= NAME_BYTES || name.trim().chars().count() > 120;
    match name.rsplit_once('.') {
        Some((stem, ext)) if long && !ext.is_empty() && ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric()) && !whole.ends_with(&format!(".{ext}")) => {
            let s = safe_name(stem);
            let s = cut_bytes(&s, NAME_BYTES - 2 - ext.len()).trim_end_matches(|c: char| c == '.' || c.is_whitespace());
            format!("{s}.{ext}")
        }
        _ => whole,
    }
}

/// 拼好的文件名最多多少字节：255 减去同名时 `unique_path` 加的 ` (99)`，再留一点
pub const FILE_BYTES: usize = 240;

/// 文件名「前面那段 + 后缀」（`标题` + `.zh-Hans.srt`）：前面那段按字节截短，整个名字不超过 `FILE_BYTES`。
/// 前面那段可能是磁盘上已有文件的名字（别的软件存的，不一定是 `safe_name` 截过的），拼上后缀会超过 255 字节
pub fn fit_name(stem: &str, tail: &str) -> String {
    let s = cut_bytes(stem, FILE_BYTES.saturating_sub(tail.len()).max(1));
    let s = if s.len() < stem.len() { s.trim_end_matches(|c: char| c == '.' || c.is_whitespace()) } else { s };
    format!("{s}{tail}")
}

/// Windows 的保留设备名（不分大小写；`CON.mp4`、`com1.tar.gz` 也算：看第一个点前面那段）
pub fn reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.chars().count() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem[3..].chars().all(|c| matches!(c, '1'..='9' | '¹' | '²' | '³')))
}

/// JSON 文字里孤立的代理项转义（`\ud83d` 后面没跟低位，或者单独一个低位）换成 `�`，其余原样。
/// JS 的 `JSON.stringify` 遇到截在 emoji 中间的字符串会写出这种转义，serde_json 读它直接报错（复刻整站的清单、插件发来的消息）。
/// `\\ud83d`（反斜杠本身转义了）不是转义，不动
pub fn fix_lone_surrogates(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains("\\u") && !s.contains("\\U") {
        return std::borrow::Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let hex4 = |i: usize| -> Option<u16> {
        // b[i] 是反斜杠：后面要是 u 加 4 位十六进制
        if i + 6 > b.len() || b[i + 1] != b'u' {
            return None;
        }
        u16::from_str_radix(std::str::from_utf8(&b[i + 2..i + 6]).ok()?, 16).ok()
    };
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut i = 0;
    let mut changed = false;
    while i < b.len() {
        if b[i] != b'\\' {
            i += 1;
            continue;
        }
        let Some(u) = hex4(i) else {
            // 别的转义（\\、\"、\n……）连同后面那个字节一起跳过
            i += 2;
            continue;
        };
        match u {
            0xD800..=0xDBFF if matches!(hex4(i + 6), Some(0xDC00..=0xDFFF)) && b.get(i + 6) == Some(&b'\\') => i += 12,
            0xD800..=0xDFFF => {
                out.push_str(&s[last..i]);
                out.push_str("\\ufffd");
                i += 6;
                last = i;
                changed = true;
            }
            _ => i += 6,
        }
    }
    if !changed {
        return std::borrow::Cow::Borrowed(s);
    }
    out.push_str(&s[last..]);
    std::borrow::Cow::Owned(out)
}

/// 「这个路径有没有人占着」除了看盘上，另外要问的（[`also_taken`]）
pub type Taken = dyn Fn(&std::path::Path) -> bool + Send + Sync;

static ALSO_TAKEN: std::sync::Mutex<Vec<(Vec<std::path::PathBuf>, std::sync::Weak<Taken>)>> = std::sync::Mutex::new(Vec::new());

/// 登记：`roots` 下面的路径，盘上没有也可能有人占着，问 `f`。
/// 对象存储用它：文件传完以后本地那一份会删，名字在盘上空出来了，但那条素材、桶里那个对象还用着这个路径；
/// 这时再有同名的文件落到这里，会把原来那条素材的内容和记录一起换掉（见 `storage/`）。
/// 只记一个弱引用：`f` 没人拿着了这一条自己失效
pub fn also_taken(roots: Vec<std::path::PathBuf>, f: &std::sync::Arc<Taken>) {
    let mut g = ALSO_TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(_, w)| w.strong_count() > 0);
    g.push((roots, std::sync::Arc::downgrade(f)));
}

/// 这个路径有没有人占着：盘上有，或者登记过的地方说有（[`also_taken`]）。取新文件名时用它，不直接看 `exists()`
pub fn taken(p: &std::path::Path) -> bool {
    if p.exists() {
        return true;
    }
    let asks: Vec<std::sync::Arc<Taken>> = {
        let mut g = ALSO_TAKEN.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|(_, w)| w.strong_count() > 0);
        g.iter().filter(|(roots, _)| roots.iter().any(|r| p.starts_with(r))).filter_map(|(_, w)| w.upgrade()).collect()
    };
    asks.iter().any(|f| f(p))
}

/// 同名文件已存在（或者名字有人占着，[`taken`]）时加 " (2)"、" (3)"。
pub fn unique_path(p: std::path::PathBuf) -> std::path::PathBuf {
    if !taken(&p) {
        return p;
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    for n in 2.. {
        let c = dir.join(format!("{stem} ({n}){ext}"));
        if !taken(&c) {
            return c;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 几条下载同时要编号（同一毫秒里要很多个），一个都不能重
    #[test]
    fn stamps_never_repeat() {
        let all: Vec<i64> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| s.spawn(|| (0..2000).map(|_| stamp()).collect::<Vec<_>>())).collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), 16_000);
        assert!(all.iter().all(|t| *t >= 1_700_000_000_000), "还是毫秒时间的样子");
    }
    #[test]
    fn clock_formats() {
        assert_eq!(clock(596.0), "9:56");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(0.0), "");
    }
    #[test]
    fn names() {
        assert_eq!(safe_name("a/b:c?"), "a_b_c_");
        assert_eq!(safe_name("  "), "captae");
        // Windows 不许的：结尾的点和空格、保留名
        assert_eq!(safe_name("abc . "), "abc");
        assert_eq!(safe_name("..hidden"), "hidden");
        assert_eq!(safe_name("CON"), "_CON");
        assert_eq!(safe_name("con.mp4"), "_con.mp4");
        assert_eq!(safe_name("Lpt3"), "_Lpt3");
        assert_eq!(safe_name("COM10"), "COM10");
        assert_eq!(safe_name("Console"), "Console");
        // 截到 120 个字以后结尾又是空格
        let long = format!("{} x", "a".repeat(119));
        assert_eq!(safe_name(&long), "a".repeat(119));
    }
    /// 孤立的代理项转义换成 U+FFFD，成对的、反斜杠本身转义了的、别的转义不动
    #[test]
    fn lone_surrogates() {
        let bad = r#"{"t":"标题\ud83d","d":"\ude00尾","ok":"\ud83d\ude00","esc":"\\ud83d","q":"\"\u4e2d"}"#;
        assert!(serde_json::from_str::<serde_json::Value>(bad).is_err());
        let fixed = fix_lone_surrogates(bad);
        let v: serde_json::Value = serde_json::from_str(&fixed).unwrap();
        assert_eq!(v["t"], "标题\u{fffd}");
        assert_eq!(v["d"], "\u{fffd}尾");
        assert_eq!(v["ok"], "😀");
        assert_eq!(v["esc"], "\\ud83d");
        assert_eq!(v["q"], "\"中");
        // 结尾正好是半个
        assert_eq!(fix_lone_surrogates(r#""\ud83d""#), r#""\ufffd""#);
        // 没有要改的：原样借用
        assert!(matches!(fix_lone_surrogates(r#"{"a":"\u00e9\n"}"#), std::borrow::Cow::Borrowed(_)));
    }

    /// 中文长标题：原来只按 120 个字截（360 字节），拼上「.语言.srt」超过 ext4 单个文件名的 255 字节，Linux 上存不下字幕（发版前审查第 3 项）。
    /// 现在同时按 UTF-8 字节截到 NAME_BYTES 以内，不切开一个字；拼上常见的后缀都在 255 字节以内
    #[test]
    fn names_fit_in_255_bytes() {
        let zh = "中".repeat(130);
        let n = safe_name(&zh);
        assert!(n.len() <= NAME_BYTES && n.chars().all(|c| c == '中'), "{} 字节", n.len());
        assert_eq!(n.chars().count(), (NAME_BYTES - 1) / 3);
        // 4 字节的字（emoji）、混着英文：截在字和字之间
        let mixed = format!("{}{}", "a".repeat(100), "😀".repeat(30));
        let n = safe_name(&mixed);
        assert!(n.len() <= NAME_BYTES && std::str::from_utf8(n.as_bytes()).is_ok() && n.ends_with('😀'), "{n}");
        // 截完结尾是空格或点：照样去掉
        let n = safe_name(&format!("{}。 .{}", "中".repeat(48), "中".repeat(10)));
        assert!(!n.ends_with(' ') && !n.ends_with('.') && n.len() <= NAME_BYTES, "{n:?}");
        // 下载、字幕、转换会拼的后缀：整个名字在 255 字节以内（unique_path 再加「 (2)」也在）
        for tail in [".zh-Hans.srt", ".ai-zh.srt", ".f137.mp4.part-Frag123", ".temp.mp4", ".mp4"] {
            let full = format!("{}{tail} (99)", safe_name(&zh));
            assert!(full.len() <= 255, "{tail}: {} 字节", full.len());
        }
        // 短名字和原来一样
        assert_eq!(safe_name("我的视频"), "我的视频");
        assert_eq!(cut_bytes("中文", 4), "中");
        assert_eq!(cut_bytes("中文", 2), "");
    }
    #[test]
    fn dir_names_are_short_and_plain() {
        // 群里反馈的那套课：名字整个装得下
        let set = "【初中英语暑假预习】一个暑假学完人教版英语七上  人教版英语七年级上册全书精讲 2026秋季人教版英语提前学";
        assert_eq!(safe_dir_name(set), set);
        assert_eq!(safe_dir_name(&"课".repeat(100)).chars().count(), 60);
        assert!(safe_dir_name(&"🎬".repeat(100)).len() <= 200);
        // 写什么都只是一层普通的文件夹
        for (s, want) in [("..", "captae"), ("../../etc", "_.._etc"), ("/a/b", "_a_b"), ("C:\\x", "C__x"), (" 名字. ", "名字"), ("con", "_con"), ("", "captae")] {
            assert_eq!(safe_dir_name(s), want, "{s}");
        }
    }
    #[test]
    fn file_names_keep_extension() {
        // 网站给的文件名很长：截前面那段，留住扩展名
        let n = safe_file_name(&format!("{}.mp4", "视".repeat(100)));
        assert!(n.ends_with(".mp4") && n.len() <= NAME_BYTES, "{n}");
        // 短的和 safe_name 一样
        assert_eq!(safe_file_name("a/b.mp4"), "a_b.mp4");
        assert_eq!(safe_file_name("con.mp4"), "_con.mp4");
        assert_eq!(safe_file_name("..hidden"), "hidden");
        assert_eq!(safe_file_name("没有扩展名"), "没有扩展名");
        // 拼后缀：前面那段截短，整个名字不超过 FILE_BYTES
        let stem = "长".repeat(84); // 252 字节：别的软件存的文件，名字已经快到 255
        let n = fit_name(&stem, ".zh-Hans.srt");
        assert!(n.len() <= FILE_BYTES && n.ends_with(".zh-Hans.srt"), "{} 字节", n.len());
        assert_eq!(fit_name("短", ".en.srt"), "短.en.srt");
    }
    /// 相对时间跟着界面语言（docs/I18N.md 2.5）
    #[test]
    fn when_follows_language() {
        let now = now_ms();
        assert_eq!((when(now), when(now - 3 * 86_400_000)), ("刚刚".to_string(), "3 天前".to_string()));
        crate::i18n::with_lang(crate::i18n::Lang::En, || {
            assert_eq!((when(now), when(now - 3 * 86_400_000)), ("Just now".to_string(), "3 days ago".to_string()));
        });
    }
}

/// 按链接算一个抗碰撞的名字：SHA-256 的前 32 位十六进制（128 位）。目录里的东西会被当成「这条链接自己的」来接着用时用它
/// （M3U8 的分片目录，engine/hls.rs）：`url_key` 是 FNV-1a，可以照着一条链接构造出另一条同名的（2026-10 安全扫描 F13、F14）
pub fn url_digest(s: &str) -> String {
    use sha2::Digest;
    hex::encode(&sha2::Sha256::digest(s.as_bytes())[..16])
}

/// 按链接算一个稳定的短名字，用来命名临时目录。
/// 任务编号每次启动都从 1 开始，用编号命名会把别的任务留下的分片当成自己的。
/// 不抗碰撞（FNV-1a）：只用在名字撞了也不要紧的地方；要紧的用 `url_digest`
pub fn url_key(s: &str) -> String {
    // FNV-1a 64
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}
