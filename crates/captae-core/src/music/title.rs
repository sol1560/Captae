//! 从视频标题猜歌名和歌手（认不出歌、或者要和认歌的结果核对时用）。
//!
//! 「周杰伦 Jay Chou【晴天 Sunny Day】Official MV」「Adele - Rolling In The Deep (Official Music Video)」「【Hi-Res无损】邓紫棋-喜欢你「…」动态歌词」：
//! 先去掉括号里的「Official」「MV」「Hi-Res」「中字」这类词，再按《》「」【】或「 - 」拆。拆不出歌手时用上传者（去掉「 - Topic」「官方」这类后缀）。
//! 例子都在 `title_cases.json`（真实的视频标题），测试逐条核对。猜错的方向没关系：后面按标题搜歌时两种顺序都试。

use serde::Serialize;

/// 括号里出现这些词，整个括号去掉（比大小写不敏感）
const NOISE: &[&str] = &[
    "official", "music video", "lyric video", "lyrics", "lyric", "audio", "video", "mv", "m/v", "hd", "hq", "4k", "8k", "1080p", "720p", "hi-res", "hires", "remaster",
    "visualizer", "clean", "explicit", "karaoke", "instrumental", "live", "cover", "版", "无损", "無損", "高音质", "高音質", "高清", "超清", "中字", "中英", "字幕", "歌词", "歌詞", "官方",
    "动态", "動態", "完整", "伴奏", "现场", "現場", "纯享", "純享", "试听", "試聽", "录音棚", "百万", "ktv", "首发", "首發", "推荐", "合集", "教学", "教程", "dj", "edm", "remix",
    "feat", "ft.", "oficial", "音乐", "音樂", "flac", "lossless", "高品质", "完整版", "可视化", "可視化", "抖音", "鼓谱", "附谱", "翻唱", "吉他", "弹唱", "彈唱",
];

/// 去掉括号以后，标题里从这些词开始的后半截去掉（「Lemon (Live) Music Video 10億回記念」→「Lemon」）
const TAIL: &[&str] = &[
    "official music video", "official video", "official audio", "official lyric video", "official mv", "music video", "lyric video", "official", "lyrics", "audio", "mv",
    "hd", "4k", "hi-res", "ft.", "ft", "feat.", "feat", "featuring", "720p", "1080p", "2160p", "480p", "celebrating", "live at", "lyric",
    "完整版", "高音质", "高音質", "动态歌词", "動態歌詞", "原版", "修复", "修復", "歌词版", "歌詞版", "官方", "中日", "中英", "双语", "雙語", "字幕", "画质", "畫質",
];

/// 单独出现时整个去掉的英文词（「MV 鄧紫棋」→「鄧紫棋」）
const NOISE_TOKENS: &[&str] = &["mv", "m/v", "hd", "hq", "4k", "8k", "1080p", "720p", "2160p", "official", "audio", "video", "lyrics", "lyric", "hi-res", "hires", "live", "hdr", "hdr10"];

const PAIRS: &[(char, char)] = &[('(', ')'), ('[', ']'), ('【', '】'), ('（', '）'), ('「', '」'), ('『', '』'), ('《', '》'), ('〈', '〉'), ('“', '”'), ('‘', '’'), ('<', '>'), ('［', '］'), ('｛', '｝'), ('{', '}')];

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Guess {
    /// 猜的歌名（一定有，实在拆不出就是去掉杂词后的整个标题）
    pub title: String,
    /// 猜的歌手（拆不出时用上传者，上传者也没有就是 None）
    pub artist: Option<String>,
}

fn is_noise(inner: &str) -> bool {
    let l = inner.to_lowercase();
    let l = l.trim();
    if l.is_empty() {
        return true;
    }
    NOISE.iter().any(|n| {
        if n.is_ascii() {
            // 英文词按词边界认（「mv」不能把「Mvp」算进去）
            l.match_indices(n).any(|(i, _)| {
                let before = l[..i].chars().last();
                let after = l[i + n.len()..].chars().next();
                !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric())
            })
        } else {
            l.contains(n)
        }
    })
}

/// 上传者的名字去掉「 - Topic」「官方频道」这类后缀
pub fn clean_uploader(u: &str) -> Option<String> {
    let mut s = u.trim().to_string();
    for suf in [" - Topic", "VEVO", " Official Channel", " Official", "官方频道", "官方頻道", "官方", "Official", " Music"] {
        if let Some(x) = s.strip_suffix(suf) {
            s = x.trim().to_string();
        }
    }
    (!s.is_empty()).then_some(s)
}

/// 括号：（左括号的位置, 右括号结束的位置, 里面的文字, 有多像装着歌名：3 书名号《》，2「」『』〈〉，1【】，0 别的）
fn brackets(s: &str) -> Vec<(usize, usize, String, u8)> {
    let mut out = vec![];
    let cs: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < cs.len() {
        let (pos, c) = cs[i];
        if let Some(&(_, close)) = PAIRS.iter().find(|(o, _)| *o == c) {
            if let Some(j) = cs[i + 1..].iter().position(|&(_, x)| x == close) {
                let (cpos, cc) = cs[i + 1 + j];
                let inner = s[pos + c.len_utf8()..cpos].to_string();
                let rank = match c {
                    '《' => 3,
                    '「' | '『' | '〈' => 2,
                    '【' => 1,
                    _ => 0,
                };
                out.push((pos, cpos + cc.len_utf8(), inner, rank));
                i = i + 1 + j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// 按分隔符拆成几截：有带空格的（「 - 」「 | 」「 / 」）就只按它们拆，没有再按「-」「—」「_」这些拆（「G.E.M.」「Hi-Res」在括号里已经去掉了）
fn split_parts(s: &str) -> Vec<String> {
    const SPACED: &[&str] = &[" - ", " – ", " — ", " -- ", " | ", " / ", "｜", "丨", "‖", "～"];
    const BARE: &[&str] = &["----", "—", "–", "-", "|", "/", "_", "～", "~"];
    for group in [SPACED, BARE] {
        if group.iter().any(|g| s.contains(g)) {
            let mut parts = vec![s.to_string()];
            for g in group {
                parts = parts.iter().flat_map(|p| p.split(g).map(str::to_string).collect::<Vec<_>>()).collect();
            }
            return parts;
        }
    }
    vec![s.to_string()]
}

/// 拆成的几截：各自去掉杂词，空的、整截都是杂词的不要
fn clean_parts(s: &str) -> Vec<String> {
    split_parts(s).iter().map(|p| cut_tail(p)).filter(|p| !p.is_empty() && !is_noise(p)).collect()
}

fn tidy(s: &str) -> String {
    let t: String = s.chars().filter(|c| !is_decor(*c)).collect();
    let t = t.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '|' | '｜' | '/' | ':' | '：' | ',' | '，' | '·' | '丨' | '#' | '!' | '！' | '~' | '～' | '_' | '‖' | '+'));
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// emoji 和装饰符号
fn is_decor(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0xFE0F | 0x2B50 | 0x25A0..=0x25FF | 0x2190..=0x21FF) || matches!(c, '►' | '◀' | '▶' | '◄' | '♪' | '♫' | '♬' | '★' | '☆')
}

/// 去掉后半截的杂词：找最早出现的 TAIL 词（按词边界），从那里截断（截完是空的就不截）；再去掉单独的杂词（`NOISE_TOKENS`，开头的「MV」）
fn cut_tail(s: &str) -> String {
    let t = cut_at_tail(s);
    let kept: Vec<&str> = t.split_whitespace().filter(|w| !NOISE_TOKENS.contains(&w.to_lowercase().as_str())).collect();
    if kept.is_empty() {
        t
    } else {
        tidy(&kept.join(" "))
    }
}

fn cut_at_tail(s: &str) -> String {
    // 只把 ASCII 字母变小写：字节位置和原串一一对应。整串 to_lowercase 的话，小写以后字节数会变的字符
    //（土耳其语的 İ、ẞ、开尔文符号 K）后面的位置全错开，截出来的歌名尾巴上多半个词
    let l = s.to_ascii_lowercase();
    let mut cut = s.len();
    for t in TAIL {
        for (i, _) in l.match_indices(t) {
            let before = l[..i].chars().last();
            let after = l[i + t.len()..].chars().next();
            // 英文词按词边界认（「mv」不算「Mvp」里的），中文词不用（「原版MV」里的「原版」）
            let ok = !t.is_ascii() || (!before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric()));
            if ok && i > 0 && i < cut && s.is_char_boundary(i) {
                cut = i;
            }
        }
    }
    let t = tidy(&s[..cut]);
    if t.is_empty() {
        tidy(s)
    } else {
        t
    }
}

pub fn guess(title: &str, uploader: &str) -> Guess {
    let up = clean_uploader(uploader);
    let br = brackets(title);
    // 括号外面剩下的
    let mut outside = String::new();
    let mut last = 0;
    // 装着歌名的括号：不是杂词的里面最像的那个（同样像取前面的）
    let mut named: Option<(String, u8)> = None;
    for (a, b, inner, rank) in &br {
        outside.push_str(&title[last..*a]);
        outside.push(' ');
        last = *b;
        let inner_t = tidy(inner);
        if *rank > 0 && !inner_t.is_empty() && !is_noise(&inner_t) && named.as_ref().is_none_or(|(_, r)| rank > r) {
            named = Some((inner_t, *rank));
        }
    }
    outside.push_str(&title[last..]);
    let parts = clean_parts(&tidy(&outside));
    // 哪一截像上传者
    let by_up = |ps: &[String]| up.as_deref().and_then(|u| ps.iter().position(|p| same(u, p)));
    match named {
        // 《歌名》：外面那截当歌手
        Some((t, 3)) => {
            let artist = by_up(&parts).map(|i| parts[i].clone()).or_else(|| parts.first().filter(|p| p.chars().count() <= 24).cloned()).or(up);
            return Guess { title: t, artist };
        }
        _ if parts.len() >= 2 => {
            let (a, b) = (parts[0].clone(), parts[1].clone());
            return match by_up(&parts[..2]) {
                Some(0) => Guess { title: b, artist: Some(a) },
                Some(_) => Guess { title: a, artist: Some(b) },
                // 都不像上传者：按「歌手 - 歌名」（后面按标题搜歌时两种顺序都试）
                None => Guess { title: b, artist: Some(a) },
            };
        }
        Some((t, _)) => {
            // 括号里是「歌名|歌手」
            let inner = clean_parts(&t);
            if inner.len() >= 2 {
                return match up.as_deref().and_then(|u| inner.iter().position(|p| same(u, p))) {
                    Some(0) => Guess { title: inner[1].clone(), artist: Some(inner[0].clone()) },
                    _ => Guess { title: inner[0].clone(), artist: Some(inner[1].clone()) },
                };
            }
            let artist = parts.first().filter(|p| p.chars().count() <= 24).cloned().or(up);
            return Guess { title: t, artist };
        }
        None => {}
    }
    match parts.into_iter().next() {
        Some(t) => Guess { title: t, artist: up },
        None => Guess { title: tidy(title), artist: up },
    }
}

/// 两个名字像不像（歌手名比较用）：去掉空格大小写以后一个包含另一个
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (super::norm(a), super::norm(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        title: String,
        uploader: String,
        song: String,
        artist: Option<String>,
        /// 分不出哪截是歌手（「咕叽咕叽-孙燕姿」）：两截对上就行，顺序不管
        #[serde(default, rename = "anyOrder")]
        any_order: bool,
    }

    /// 小写以后字节数会变的字符（土耳其语的 İ）后面照样截在对的地方
    #[test]
    fn tail_is_cut_at_the_right_byte_after_letters_that_change_length() {
        assert_eq!(cut_at_tail("İyi Şarkı Official Video"), "İyi Şarkı");
        assert_eq!(cut_at_tail("İİİİ Şarkı (Official Audio)").trim_end_matches(['(', ' ']), "İİİİ Şarkı");
        assert_eq!(cut_at_tail("晴天 官方 MV"), "晴天");
    }

    #[test]
    fn cases() {
        let cases: Vec<Case> = serde_json::from_str(include_str!("title_cases.json")).unwrap();
        assert!(cases.len() >= 60, "例子至少 60 条");
        let mut bad = vec![];
        for c in &cases {
            let g = guess(&c.title, &c.uploader);
            let n = |s: &str| super::super::norm(s);
            let (gs, ga) = (n(&g.title), g.artist.as_deref().map(n));
            let (ok_song, ok_artist) = if c.any_order {
                let want = (n(&c.song), c.artist.as_deref().map(n));
                let ok = (gs == want.0 && ga == want.1) || (Some(gs.clone()) == want.1 && ga == Some(want.0.clone()));
                (ok, ok)
            } else {
                (gs == n(&c.song), c.artist.as_deref().is_none_or(|a| ga.as_deref() == Some(n(a).as_str())))
            };
            if !ok_song || !ok_artist {
                bad.push(format!("{} → {:?}（要 {} / {:?}）", c.title, g, c.song, c.artist));
            }
        }
        assert!(bad.is_empty(), "拆错了 {} 条：\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn uploader_suffixes() {
        assert_eq!(clean_uploader("Mayday - Topic").as_deref(), Some("Mayday"));
        assert_eq!(clean_uploader("AdeleVEVO").as_deref(), Some("Adele"));
        assert_eq!(clean_uploader(""), None);
    }
}
