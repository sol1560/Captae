//! LRCLIB 的 lyricsfile（YAML）：每行有 `start_ms`、`end_ms`，有的行带 `words`（逐词时间）。
//!
//! 不信 LRCLIB 的 `hasWordSync`：S4 里中文歌标了逐词的 9 首有 7 首每个「词」就是整行。精度按内容自己判断（`Lyrics::recompute_timing`）。

use super::{Line, Lyrics, Source, Syl};
use anyhow::{anyhow, Result};
use yaml_rust2::{Yaml, YamlLoader};

fn ms(y: &Yaml) -> Option<f64> {
    y.as_i64().map(|v| v as f64 / 1000.0).or_else(|| y.as_f64().map(|v| v / 1000.0))
}

/// 像不像带着一堆锚点和别名的 YAML。yaml-rust2 读到别名是整段拷一份、没有上限，层层套起来不到 1 KB 就能展开成几亿个节点；
/// 歌词文件用不着这个，这样的直接不读（歌词文字里偶尔有 `&`、`*` 开头的词，所以两样都多才算）
fn alias_heavy(text: &str) -> bool {
    let count = |mark: char| {
        let mut n = 0;
        let mut prev = ' ';
        let mut it = text.chars().peekable();
        while let Some(c) = it.next() {
            if c == mark && matches!(prev, ' ' | '\n' | '\t' | '[' | ',' | '{' | ':' | '-') && it.peek().is_some_and(|x| x.is_ascii_alphanumeric() || *x == '_') {
                n += 1;
            }
            prev = c;
        }
        n
    };
    count('&') >= 2 && count('*') >= 8
}

pub fn parse(text: &str) -> Result<Lyrics> {
    if text.len() > 4 << 20 || alias_heavy(text) {
        return Err(anyhow!("lyricsfile 不像歌词文件，不读"));
    }
    let docs = YamlLoader::load_from_str(text).map_err(|e| anyhow!("lyricsfile 读不了：{e}"))?;
    let doc = docs.into_iter().next().ok_or_else(|| anyhow!("lyricsfile 是空的"))?;
    let mut ly = Lyrics { source: Source::Lrclib, ..Default::default() };
    let meta = &doc["metadata"];
    ly.duration = ms(&meta["duration_ms"]);
    if let Some(t) = meta["title"].as_str() {
        ly.titles.push(t.to_string());
    }
    let mut lines = vec![];
    for l in doc["lines"].as_vec().map(Vec::as_slice).unwrap_or(&[]) {
        let text = l["text"].as_str().unwrap_or("").trim().to_string();
        if text.is_empty() {
            // 空行：下一句另起一段（下面再换成「另起一段」的记号）
            lines.push(Line::default());
            continue;
        }
        let mut syls = vec![];
        let words = l["words"].as_vec().map(Vec::as_slice).unwrap_or(&[]);
        for (i, w) in words.iter().enumerate() {
            let (Some(s), Some(t)) = (ms(&w["start_ms"]), w["text"].as_str()) else { continue };
            let next = words.get(i + 1).and_then(|n| ms(&n["start_ms"]));
            let e = ms(&w["end_ms"]).or(next).or(ms(&l["end_ms"])).unwrap_or(s);
            syls.push(Syl { start: s, end: e.max(s), text: t.to_string() });
        }
        lines.push(Line { start: ms(&l["start_ms"]), end: ms(&l["end_ms"]), text, syls, ..Default::default() });
    }
    // 空行变成下一行的「另起一段」
    let mut out: Vec<Line> = vec![];
    let mut gap = false;
    for l in lines {
        if l.text.is_empty() {
            gap = !out.is_empty();
            continue;
        }
        out.push(Line { stanza: gap, ..l });
        gap = false;
    }
    ly.lines = out;
    ly.fill_ends();
    ly.recompute_timing();
    Ok(ly)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::lyrics::Timing;

    /// 层层套着别名的 YAML（不到 1 KB 能展开成几亿个节点）不读；歌词文字里零星的 & 和 * 不受影响
    #[test]
    fn alias_bombs_are_refused_ordinary_text_is_not() {
        let mut bomb = String::from("a: &a [x, x, x, x, x, x, x, x, x]\n");
        for (prev, cur) in ["a", "b", "c", "d", "e", "f", "g"].iter().zip(["b", "c", "d", "e", "f", "g", "h"]) {
            bomb.push_str(&format!("{cur}: &{cur} [*{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}, *{prev}]\n"));
        }
        bomb.push_str("lines: *h\n");
        assert!(alias_heavy(&bomb));
        assert!(parse(&bomb).is_err());
        let y = "metadata:\n  title: R&B *live*\nlines:\n- text: \"Rock & roll *all* night &amp; day\"\n  start_ms: 1000\n  end_ms: 2000\n- text: '*NSYNC & friends'\n  start_ms: 3000\n  end_ms: 4000\n";
        assert!(!alias_heavy(y));
        assert_eq!(parse(y).unwrap().lines.len(), 2);
    }

    #[test]
    fn whole_line_words_are_line_timing() {
        let y = "version: '1.0'\nmetadata:\n  title: 晴天\n  duration_ms: 270000\nlines:\n- text: 故事的小黃花從出生那年就飄著\n  start_ms: 29250\n  end_ms: 35697\n  words:\n  - text: 故事的小黃花從出生那年就飄著\n    start_ms: 29250\n- text: 童年的盪鞦韆\n  start_ms: 36120\n  end_ms: 42568\n  words:\n  - text: 童年的盪鞦韆\n    start_ms: 36120\n";
        let l = parse(y).unwrap();
        assert_eq!(l.timing, Timing::Line);
        assert_eq!(l.duration, Some(270.0));
        assert_eq!(l.titles, vec!["晴天"]);
        assert_eq!(l.lines[1].start, Some(36.12));
    }

    #[test]
    fn real_word_sync() {
        let mut y = String::from("version: '1.0'\nlines:\n");
        for i in 0..5 {
            let b = i * 4000;
            y.push_str(&format!("- text: I've been tryna call\n  start_ms: {b}\n  end_ms: {}\n  words:\n  - text: 'I''ve '\n    start_ms: {b}\n  - text: 'been '\n    start_ms: {}\n  - text: 'tryna '\n    start_ms: {}\n  - text: call\n    start_ms: {}\n    end_ms: {}\n", b + 3000, b + 400, b + 800, b + 1500, b + 2500));
        }
        let l = parse(&y).unwrap();
        assert_eq!(l.timing, Timing::Word);
        assert_eq!(l.lines[0].syls[0].text, "I've ");
        assert_eq!(l.lines[0].syls[0].end, 0.4, "没写结束的用下一个词的开始");
        assert_eq!(l.lines[0].syls[3].end, 2.5);
    }

    /// S4 存下来的真 lyricsfile 都读得了（维护者本机才有）
    #[test]
    fn reads_saved_lyricsfiles() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/apple-music/spikes/s4/data/lyricsfile");
        let Ok(rd) = std::fs::read_dir(&dir) else { return eprintln!("skip: 没有 S4 的数据") };
        let mut n = 0;
        for e in rd.flatten() {
            let s = std::fs::read_to_string(e.path()).unwrap();
            let l = parse(&s).unwrap_or_else(|x| panic!("{}: {x}", e.path().display()));
            assert!(!l.lines.is_empty(), "{}", e.path().display());
            n += 1;
        }
        eprintln!("读了 {n} 份 lyricsfile");
    }
}
