//! LRC 和增强 LRC（行里带 `<mm:ss.xx>` 的逐词时间）。LRCLIB 的 `syncedLyrics` 就是 LRC。

use super::{Line, Lyrics, Source, Syl, Timing};

/// `[mm:ss.xx]` / `<mm:ss.xx>` 里面的时间：`01:02.34`、`1:02`、`01:02:03.5`、`01:02.345`
fn time(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || !s.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let mut t = 0.0;
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    for p in parts {
        // 有的写成 `01:02:34`（最后一段是百分之一秒）的不认，只认点号
        t = t * 60.0 + p.trim().parse::<f64>().ok()?;
    }
    t.is_finite().then_some(t)
}

pub fn parse(text: &str, source: Source) -> Lyrics {
    let mut offset = 0.0;
    let mut length = None;
    // (开始, 行)，同一行带几个时间的拆成几行，最后按时间排
    let mut rows: Vec<(f64, Line)> = vec![];
    let mut plain: Vec<String> = vec![];
    let mut blank_before = false;
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = vec![];
        while let Some(r) = rest.strip_prefix('[') {
            let Some(j) = r.find(']') else { break };
            let tag = &r[..j];
            if let Some(t) = time(tag) {
                stamps.push(t);
            } else if let Some((k, v)) = tag.split_once(':') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "offset" => offset = v.trim().parse::<f64>().unwrap_or(0.0) / 1000.0,
                    "length" => length = time(v),
                    _ => {}
                }
            }
            rest = r[j + 1..].trim_start();
        }
        let rest = rest.trim();
        if stamps.is_empty() {
            if !rest.is_empty() && !raw.trim_start().starts_with('[') {
                plain.push(rest.to_string());
            }
            continue;
        }
        if rest.is_empty() || strip_word_tags(rest).trim().is_empty() {
            // 只有时间没有字：间奏，下一句另起一段
            blank_before = !rows.is_empty();
            continue;
        }
        let (text, syls) = words(rest);
        for &t in &stamps {
            let shift = t - syls.first().map(|s| s.start).unwrap_or(t);
            let syls = syls.iter().map(|s| Syl { start: (s.start + shift - offset).max(0.0), end: (s.end + shift - offset).max(0.0), text: s.text.clone() }).collect();
            rows.push((t - offset, Line { start: Some((t - offset).max(0.0)), text: text.clone(), syls, stanza: blank_before, ..Default::default() }));
        }
        blank_before = false;
    }
    let mut ly = Lyrics { source, duration: length, ..Default::default() };
    if rows.is_empty() {
        // 没有时间的 LRC：当文字
        return Lyrics { duration: length, ..Lyrics::from_text(&plain.join("\n"), source) };
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    ly.lines = rows.into_iter().map(|r| r.1).collect();
    // 行结束：下一行的开始
    for i in 0..ly.lines.len() {
        if ly.lines[i].end.is_none() {
            let next = ly.lines.get(i + 1).and_then(|n| n.start);
            let last_syl = ly.lines[i].syls.last().map(|s| s.end);
            let s = ly.lines[i].start.unwrap_or(0.0);
            ly.lines[i].end = Some(last_syl.or(next.map(|n| n.min(s + 10.0))).unwrap_or(s + 5.0).max(s));
        }
    }
    ly.recompute_timing();
    if ly.timing < Timing::Line {
        ly.timing = Timing::Line;
    }
    ly
}

fn strip_word_tags(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j) if time(&rest[i + 1..i + j]).is_some() => rest = &rest[i + j + 1..],
            _ => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// 一行的文字和逐词时间：`<00:12.00>word <00:12.50>word2 <00:13.00>`（最后那个时间是最后一个词的结束）
fn words(s: &str) -> (String, Vec<Syl>) {
    let mut marks: Vec<(f64, usize, usize)> = vec![]; // 时间、标签开头、标签结尾
    let mut k = 0;
    while let Some(i) = s[k..].find('<') {
        let i = k + i;
        match s[i..].find('>') {
            Some(j) => {
                if let Some(t) = time(&s[i + 1..i + j]) {
                    marks.push((t, i, i + j + 1));
                }
                k = i + j + 1;
            }
            None => break,
        }
    }
    let text = strip_word_tags(s).split_whitespace().collect::<Vec<_>>().join(" ");
    if marks.is_empty() {
        return (text, vec![]);
    }
    let mut syls = vec![];
    for (n, &(t, _, after)) in marks.iter().enumerate() {
        let until = marks.get(n + 1).map(|m| m.1).unwrap_or(s.len());
        let piece = &s[after..until];
        if piece.trim().is_empty() {
            // 结尾的那个时间：上一个词的结束
            if let Some(last) = syls.last_mut() {
                let last: &mut Syl = last;
                last.end = t.max(last.start);
            }
            continue;
        }
        let end = marks.get(n + 1).map(|m| m.0).unwrap_or(t);
        let piece = if piece.ends_with(char::is_whitespace) { format!("{} ", piece.trim()) } else { piece.trim_start().to_string() };
        syls.push(Syl { start: t, end: end.max(t), text: piece });
    }
    (text, syls)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_lrc() {
        let l = parse("[ti:晴天]\n[00:29.36] 故事的小黃花\n[00:32.77] 從出生那年就飄著\n[00:50.00]\n[00:51.10][01:40.00]副歌\n", Source::Lrclib);
        assert_eq!(l.timing, Timing::Line);
        assert_eq!(l.lines.len(), 4, "同一行两个时间拆成两行");
        assert_eq!(l.lines[0].start, Some(29.36));
        assert_eq!(l.lines[0].end, Some(32.77));
        assert!(l.lines[2].stanza, "空的时间行后面另起一段");
        assert_eq!(l.lines[3].start, Some(100.0));
        assert_eq!(l.lines[3].text, "副歌");
    }

    #[test]
    fn enhanced_lrc_and_offset() {
        let l = parse("[offset:500]\n[00:10.00]<00:10.00>I've <00:10.40>been <00:10.80>tryna<00:11.50>\n[00:12.00]<00:12.00>call <00:12.30>you<00:13.00>\n", Source::Lrclib);
        assert_eq!(l.timing, Timing::Word);
        assert_eq!(l.lines[0].text, "I've been tryna");
        let s = &l.lines[0].syls;
        assert_eq!(s.len(), 3);
        assert!((s[0].start - 9.5).abs() < 1e-9, "offset 500 表示提前半秒");
        assert!((s[2].end - 11.0).abs() < 1e-9);
        assert_eq!(s[0].text, "I've ");
    }

    #[test]
    fn untimed_lrc_is_text() {
        let l = parse("[ar:x]\n第一行\n第二行", Source::Lrclib);
        assert_eq!(l.timing, Timing::Text);
        assert_eq!(l.lines.len(), 2);
    }
}
