//! 歌词：内部格式、几种来源的读写。
//!
//! 内部格式是「若干行」：每行有开始、结束（可能没有）、文字，可选的逐字（逐词、逐音节）时间、和声、翻译、罗马音。
//! 读：AMLL / Apple 的 TTML（[`ttml`]）、LRC 和增强 LRC（[`lrc`]）、LRCLIB 的 lyricsfile（[`lyricsfile`]）、网站字幕（VTT / SRT，复用 `subtitle::parse`）。
//! 写：TTML（逐字时间存下来）和纯文本（写进 MP4 的 `©lyr`，Apple Music 对本地文件只显示纯文本）。
//! 从哪里取：[`amll`]（AMLL TTML 歌词库）、[`lrclib`]（LRCLIB）、视频自带的人工字幕、用户粘贴的。

pub mod amll;
pub mod lrc;
pub mod lrclib;
pub mod lyricsfile;
pub mod ttml;

use serde::{Deserialize, Serialize};

/// 时间精确到哪一级，从粗到细排（可以比大小）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Timing {
    /// 没有歌词
    #[default]
    None,
    /// 只有文字
    Text,
    /// 每行有时间
    Line,
    /// 每个词有时间（拼音文字）
    Word,
    /// 比词更细：中日文每个字、拼音文字一个词拆成几个音节
    Syllable,
}

impl Timing {
    pub fn timed(self) -> bool {
        self >= Timing::Line
    }
}

/// 一个有时间的小段：一个字、一个词或一个音节。`text` 照原样存，词后面的空格也在里面（拼回整行时直接连起来）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Syl {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// 主唱这一行的文字
    pub text: String,
    /// 逐字时间；只有逐行时间或只有文字时是空的
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub syls: Vec<Syl>,
    /// 和声（AMLL 的 `x-bg`）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bg: Vec<Syl>,
    /// 翻译：（语言, 文字）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trans: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roman: Option<String>,
    /// 谁唱的（TTML 的 `ttm:agent`，对唱时有两个）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// 新的一段从这一行开始（纯文本歌词在它前面空一行）
    #[serde(default)]
    pub stanza: bool,
}

/// 歌词从哪来
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// AMLL TTML 歌词库（人工校对的逐音节歌词）
    Amll,
    Lrclib,
    /// 视频自带的人工字幕
    Subs,
    /// 用户粘贴或改过的
    #[default]
    User,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub timing: Timing,
    pub source: Source,
    /// 歌词的作者（AMLL 的 GitHub 名，他们要求写出来）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// 来源里记的歌名（AMLL 的 musicName 可能有几个），拿来核对是不是这首歌
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<String>,
    /// 来源里记的时长（秒）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

/// 按什么找歌词：认歌（或按标题搜）得到的这首歌
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 原曲的时长（秒），不是这段音频的（MV 常常更长）
    pub duration: Option<f64>,
    pub apple_id: Option<String>,
    pub isrc: Option<String>,
    /// 这首歌别的写法（Shazam 给的名字、视频标题拆出来的），核对歌词库里的歌名时也认
    pub alt_titles: Vec<String>,
}

/// 两行之间空这么久（秒）算新的一段（来源里没有分段的记号时用）
const STANZA_GAP: f64 = 6.0;

impl Lyrics {
    /// 只有文字的歌词（用户粘贴的）：一行一句，空行是分段
    pub fn from_text(text: &str, source: Source) -> Lyrics {
        let mut lines = vec![];
        let mut gap = false;
        for l in text.lines() {
            let t = l.trim();
            if t.is_empty() {
                gap = !lines.is_empty();
                continue;
            }
            lines.push(Line { text: t.to_string(), stanza: gap, ..Default::default() });
            gap = false;
        }
        let timing = if lines.is_empty() { Timing::None } else { Timing::Text };
        Lyrics { lines, timing, source, ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|l| l.text.trim().is_empty())
    }

    /// 纯文本歌词（写进 MP4 的 `©lyr`）：一行一句，分段的地方空一行，不带翻译、罗马音
    pub fn plain(&self) -> String {
        let mut out = String::new();
        let mut prev_end: Option<f64> = None;
        for l in &self.lines {
            let t = l.text.trim();
            if t.is_empty() {
                continue;
            }
            if !out.is_empty() {
                let gap = matches!((prev_end, l.start), (Some(a), Some(b)) if b - a >= STANZA_GAP);
                out.push('\n');
                if l.stanza || gap {
                    out.push('\n');
                }
            }
            out.push_str(t);
            prev_end = l.end.or(l.start);
        }
        out
    }

    /// 前几行（弹窗里「看看」用）
    pub fn preview(&self, n: usize) -> Vec<String> {
        self.lines.iter().map(|l| l.text.trim().to_string()).filter(|t| !t.is_empty()).take(n).collect()
    }

    /// 整份往后挪 `d` 秒（`d` 可以是负的），挪到 0 以前的夹在 0
    pub fn shift(&mut self, d: f64) {
        let f = |t: f64| (t + d).max(0.0);
        for l in &mut self.lines {
            l.start = l.start.map(f);
            l.end = l.end.map(f);
            for s in l.syls.iter_mut().chain(l.bg.iter_mut()) {
                s.start = f(s.start);
                s.end = f(s.end);
            }
        }
    }

    /// 去掉所有时间，只留文字
    pub fn drop_times(&mut self) {
        for l in &mut self.lines {
            l.start = None;
            l.end = None;
            l.syls.clear();
            l.bg.clear();
        }
        self.timing = if self.is_empty() { Timing::None } else { Timing::Text };
    }

    /// 按内容重算精度：八成以上的行（不算空行）有逐字时间才算逐字（逐词、逐音节看拆得多细），每行都有开始时间算逐行，否则只有文字。
    /// 逐字的那几成以外的行在 TTML 里照样只写逐行时间（不硬猜）
    pub fn recompute_timing(&mut self) {
        let lines: Vec<&Line> = self.lines.iter().filter(|l| !l.text.trim().is_empty()).collect();
        if lines.is_empty() {
            self.timing = Timing::None;
            return;
        }
        let timed = lines.iter().filter(|l| l.start.is_some()).count();
        let fine: Vec<&&Line> = lines.iter().filter(|l| l.start.is_some() && real_syls(l)).collect();
        self.timing = if fine.len() * 10 >= lines.len() * 8 {
            if fine.iter().any(|l| split_inside_words(l)) {
                Timing::Syllable
            } else {
                Timing::Word
            }
        } else if timed == lines.len() {
            Timing::Line
        } else {
            Timing::Text
        };
    }

    /// 第一行的开始、最后一行的结束（秒）
    pub fn span(&self) -> Option<(f64, f64)> {
        let a = self.lines.iter().filter_map(|l| l.start).fold(f64::INFINITY, f64::min);
        let b = self.lines.iter().filter_map(|l| l.end.or(l.start)).fold(f64::NEG_INFINITY, f64::max);
        (a.is_finite() && b.is_finite()).then_some((a, b))
    }

    /// 补上缺的行结束时间：用下一行的开始（最多 10 秒），最后一行用开始 + 5 秒
    pub fn fill_ends(&mut self) {
        let starts: Vec<Option<f64>> = self.lines.iter().map(|l| l.start).collect();
        for i in 0..self.lines.len() {
            let Some(s) = self.lines[i].start else { continue };
            if self.lines[i].end.is_none() {
                let next = starts[i + 1..].iter().flatten().next().copied();
                let e = self.lines[i].syls.last().map(|x| x.end).or(next.map(|n| n.min(s + 10.0))).unwrap_or(s + 5.0);
                self.lines[i].end = Some(e.max(s));
            }
        }
    }
}

/// 这一行的逐字时间是不是真的逐字：一行只有一个「词」、就是整行的（LRCLIB 的中文歌常见，S4）不算。
/// 中日韩文字平均每段不超过 3 个字；拼音文字的段数不少于按空格分出来的词数的八成
pub fn real_syls(l: &Line) -> bool {
    if l.syls.is_empty() {
        return false;
    }
    let text: String = l.syls.iter().map(|s| s.text.as_str()).collect();
    let cjk = text.chars().filter(|c| is_cjk(*c)).count();
    if cjk > 0 && cjk * 2 >= text.chars().filter(|c| !c.is_whitespace()).count() {
        return cjk as f64 / l.syls.len() as f64 <= 3.0;
    }
    let words = text.split_whitespace().count().max(1);
    l.syls.len() * 10 >= words * 8
}

/// 一个词被拆成了几段（逐音节）：中日韩文字每段一个字也算
fn split_inside_words(l: &Line) -> bool {
    let n = l.syls.len();
    for (i, s) in l.syls.iter().enumerate() {
        let t = s.text.trim_end();
        if t.chars().count() == 1 && t.chars().all(is_cjk) {
            return true;
        }
        // 这一段后面没有空格、下一段也是字母开头：同一个词拆开了
        if i + 1 < n && !s.text.ends_with(char::is_whitespace) {
            let next = l.syls[i + 1].text.chars().next();
            if t.chars().last().is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric) {
                return true;
            }
        }
    }
    false
}

/// 中日韩的字（汉字、假名、谚文）
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F | 0x20000..=0x2FA1F)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: f64, end: f64, syls: &[(&str, f64, f64)]) -> Line {
        Line {
            start: Some(start),
            end: Some(end),
            text: syls.iter().map(|s| s.0).collect(),
            syls: syls.iter().map(|(t, a, b)| Syl { start: *a, end: *b, text: t.to_string() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn timing_and_plain() {
        let mut l = Lyrics {
            lines: vec![
                line(1.0, 2.0, &[("故", 1.0, 1.5), ("事", 1.5, 2.0)]),
                line(2.0, 3.0, &[("的", 2.0, 2.5), ("花", 2.5, 3.0)]),
                line(20.0, 21.0, &[("新", 20.0, 20.5), ("段", 20.5, 21.0)]),
            ],
            ..Default::default()
        };
        l.recompute_timing();
        assert_eq!(l.timing, Timing::Syllable);
        assert_eq!(l.plain(), "故事\n的花\n\n新段", "隔了 6 秒以上的另起一段");
        l.shift(-1.5);
        assert_eq!(l.lines[0].start, Some(0.0), "挪到 0 以前的夹在 0");
        assert_eq!(l.lines[2].syls[1].start, 19.0);
        l.drop_times();
        assert_eq!(l.timing, Timing::Text);
        assert!(l.lines.iter().all(|x| x.start.is_none() && x.syls.is_empty()));
    }

    #[test]
    fn whole_line_word_is_not_word_sync() {
        // LRCLIB 中文歌常见的样子：一行只有一个「词」，就是整行（S4）
        let mut l = Lyrics { lines: (0..5).map(|i| line(i as f64, i as f64 + 1.0, &[("故事的小黃花從出生那年就飄著", i as f64, i as f64 + 1.0)])).collect(), ..Default::default() };
        l.recompute_timing();
        assert_eq!(l.timing, Timing::Line);
        // 英文逐词：Word，不是 Syllable
        let mut e = Lyrics { lines: (0..5).map(|i| line(i as f64, i as f64 + 1.0, &[("I've ", 0.0, 0.2), ("been ", 0.2, 0.4), ("tryna", 0.4, 0.8)])).collect(), ..Default::default() };
        e.recompute_timing();
        assert_eq!(e.timing, Timing::Word);
        // 一个词拆成两段：Syllable
        let mut s = Lyrics { lines: (0..5).map(|i| line(i as f64, i as f64 + 1.0, &[("Ma", 0.0, 0.2), ("ybe ", 0.2, 0.4), ("you", 0.4, 0.8)])).collect(), ..Default::default() };
        s.recompute_timing();
        assert_eq!(s.timing, Timing::Syllable);
    }

    #[test]
    fn pasted_text() {
        let l = Lyrics::from_text("第一行\n第二行\n\n\n第二段\n", Source::User);
        assert_eq!(l.lines.len(), 3);
        assert!(l.lines[2].stanza);
        assert_eq!(l.plain(), "第一行\n第二行\n\n第二段");
        assert_eq!(l.timing, Timing::Text);
        assert_eq!(Lyrics::from_text("  \n", Source::User).timing, Timing::None);
    }
}
