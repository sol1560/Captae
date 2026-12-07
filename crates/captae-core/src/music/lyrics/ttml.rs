//! TTML 歌词的读写（Apple Music 和 AMLL 都用的写法）。
//!
//! 读：AMLL TTML 歌词库的文件（`<p>` 一行，`<span begin end>` 一个字或一个词，`ttm:role="x-translation" / "x-roman" / "x-bg"` 是翻译、罗马音、和声）。
//! 写：同样的写法，逐字时间存下来（素材旁边的 `.ttml`）。只有可靠的行才写逐字的 `<span>`，其余的行只写整行时间。
//!
//! XML 用自己写的一个小解析器：TTML 歌词就是几层标签加文字，用不着完整的 XML 库（实体、CDATA、注释都认）。

use super::{Line, Lyrics, Source, Syl};
use anyhow::{bail, Result};

/// 写出来的文件里的记号：认得出是 Captae 写的（素材旁边已有同名 `.ttml` 时，Captae 写的才覆盖）
pub const MARK: &str = "<!-- Captae -->";

// ---------------------------------------------------------------- 一个小 XML 解析器

#[derive(Debug, PartialEq)]
enum Ev {
    Start { name: String, attrs: Vec<(String, String)>, empty: bool },
    End(String),
    Text(String),
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.find(';').filter(|j| *j <= 12) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..j];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn tokens(xml: &str) -> Result<Vec<Ev>> {
    let mut out = vec![];
    let mut rest = xml;
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            out.push(Ev::Text(unescape(rest)));
            break;
        };
        if i > 0 {
            out.push(Ev::Text(unescape(&rest[..i])));
        }
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("<!--") {
            let j = r.find("-->").ok_or_else(|| anyhow::anyhow!("注释没有结束"))?;
            rest = &r[j + 3..];
        } else if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let j = r.find("]]>").ok_or_else(|| anyhow::anyhow!("CDATA 没有结束"))?;
            out.push(Ev::Text(r[..j].to_string()));
            rest = &r[j + 3..];
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            let j = rest.find('>').ok_or_else(|| anyhow::anyhow!("标签没有结束"))?;
            rest = &rest[j + 1..];
        } else if let Some(r) = rest.strip_prefix("</") {
            let j = r.find('>').ok_or_else(|| anyhow::anyhow!("标签没有结束"))?;
            out.push(Ev::End(r[..j].trim().to_string()));
            rest = &r[j + 1..];
        } else {
            // 开始标签：找到不在引号里的 `>`
            let b = rest.as_bytes();
            let mut q: Option<u8> = None;
            let mut end = None;
            for (k, &c) in b.iter().enumerate().skip(1) {
                match q {
                    Some(x) if c == x => q = None,
                    Some(_) => {}
                    None if c == b'"' || c == b'\'' => q = Some(c),
                    None if c == b'>' => {
                        end = Some(k);
                        break;
                    }
                    None => {}
                }
            }
            let end = end.ok_or_else(|| anyhow::anyhow!("标签没有结束"))?;
            let mut inner = &rest[1..end];
            let empty = inner.ends_with('/');
            if empty {
                inner = &inner[..inner.len() - 1];
            }
            let inner = inner.trim();
            let (name, mut a) = match inner.find(char::is_whitespace) {
                Some(k) => (&inner[..k], inner[k..].trim_start()),
                None => (inner, ""),
            };
            let mut attrs = vec![];
            while !a.is_empty() {
                let Some(eq) = a.find('=') else { break };
                let key = a[..eq].trim().to_string();
                let v = a[eq + 1..].trim_start();
                let Some(qc) = v.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
                let Some(close) = v[1..].find(qc) else { break };
                attrs.push((key, unescape(&v[1..1 + close])));
                a = v[close + 2..].trim_start();
            }
            out.push(Ev::Start { name: name.to_string(), attrs, empty });
            rest = &rest[end + 1..];
        }
    }
    Ok(out)
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key || local(k) == key && !key.contains(':')).map(|(_, v)| v.as_str())
}

/// TTML 的时间：`29.231`、`00:29.231`、`1:02:03.5`、`29.231s`
pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('s');
    if s.is_empty() {
        return None;
    }
    let mut t = 0.0;
    for part in s.split(':') {
        t = t * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    (t.is_finite() && t >= 0.0).then_some(t)
}

/// 写成 AMLL 的样子：`mm:ss.mmm`，一小时以上 `h:mm:ss.mmm`
pub fn fmt_time(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    let (h, m, s, f) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{f:03}")
    } else {
        format!("{m:02}:{s:02}.{f:03}")
    }
}

// ---------------------------------------------------------------- 读

/// 读 TTML 歌词。`source` 记这份是从哪来的（AMLL 库、或者 Captae 自己写的）
pub fn parse(xml: &str, source: Source) -> Result<Lyrics> {
    let evs = tokens(xml)?;
    if !evs.iter().any(|e| matches!(e, Ev::Start { name, .. } if local(name) == "tt")) {
        bail!("不是 TTML 歌词");
    }
    let mut ly = Lyrics { source, ..Default::default() };
    // 读到哪一层：p 里面、span 里面（主唱 / 翻译 / 罗马音 / 和声）
    #[derive(Clone, Copy, PartialEq)]
    enum Role {
        Main,
        Trans,
        Roman,
        Bg,
        Other,
    }
    let mut line: Option<Line> = None;
    // span 的栈：（角色，开始，结束，翻译的语言）
    let mut stack: Vec<(Role, Option<f64>, Option<f64>, String)> = vec![];
    let mut new_div = false;
    let mut buf = String::new();
    for ev in evs {
        match ev {
            Ev::Start { name, attrs, empty } => match local(&name) {
                "meta" => {
                    let (k, v) = (attr(&attrs, "key").unwrap_or(""), attr(&attrs, "value").unwrap_or(""));
                    match k {
                        "musicName" if !v.is_empty() => ly.titles.push(v.to_string()),
                        "ttmlAuthorGithubLogin" if !v.is_empty() && ly.author.is_none() => ly.author = Some(v.to_string()),
                        _ => {}
                    }
                }
                "body" => ly.duration = attr(&attrs, "dur").and_then(parse_time),
                "div" => new_div = true,
                "p" if !empty => {
                    line = Some(Line {
                        start: attr(&attrs, "begin").and_then(parse_time),
                        end: attr(&attrs, "end").and_then(parse_time),
                        agent: attr(&attrs, "ttm:agent").or_else(|| attr(&attrs, "agent")).map(str::to_string),
                        stanza: std::mem::take(&mut new_div) && !ly.lines.is_empty(),
                        ..Default::default()
                    });
                }
                "span" if line.is_some() && !empty => {
                    let parent = stack.last().map(|s| s.0).unwrap_or(Role::Main);
                    let role = match attr(&attrs, "ttm:role").or_else(|| attr(&attrs, "role")) {
                        Some("x-translation") => Role::Trans,
                        Some("x-roman") => Role::Roman,
                        Some("x-bg") => Role::Bg,
                        Some(_) => Role::Other,
                        None if parent == Role::Bg => Role::Bg,
                        None if parent == Role::Main => Role::Main,
                        None => Role::Other,
                    };
                    // 和声里面的翻译、罗马音不要
                    let role = if parent == Role::Bg && matches!(role, Role::Trans | Role::Roman) { Role::Other } else { role };
                    let lang = attr(&attrs, "xml:lang").unwrap_or("").to_string();
                    stack.push((role, attr(&attrs, "begin").and_then(parse_time), attr(&attrs, "end").and_then(parse_time), lang));
                    buf.clear();
                }
                _ => {}
            },
            Ev::Text(t) => {
                let Some(l) = line.as_mut() else { continue };
                // 排版用的换行和缩进（格式化过的 TTML）不是歌词里的空格
                if t.trim().is_empty() && t.contains('\n') {
                    continue;
                }
                match stack.last() {
                    // 和声那一层里、两个词之间的空格：挂在前一个词后面（和主唱一样）。
                    // 原来它进了 buf，下一个词的 span 一开始就被清掉，写回去两个词连成一串（「(oh yeah)」成了「(ohyeah)」）
                    Some((Role::Bg, ..)) if buf.is_empty() && t.trim().is_empty() && !l.bg.is_empty() => {
                        if let Some(s) = l.bg.last_mut() {
                            s.text.push_str(&t);
                        }
                    }
                    Some(_) => buf.push_str(&t),
                    // p 里直接的文字：词和词之间的空格，或者整行就是一段文字（只有逐行时间）
                    None => {
                        if let Some(s) = l.syls.last_mut() {
                            s.text.push_str(&t);
                        }
                        l.text.push_str(&t);
                    }
                }
            }
            Ev::End(name) => match local(&name) {
                "span" => {
                    let Some((role, b, e, lang)) = stack.pop() else { continue };
                    let Some(l) = line.as_mut() else { continue };
                    let text = std::mem::take(&mut buf);
                    match role {
                        Role::Main => {
                            l.text.push_str(&text);
                            match (b, e) {
                                (Some(b), Some(e)) => l.syls.push(Syl { start: b, end: e.max(b), text }),
                                // 没有时间的 span：接在上一段后面
                                _ => {
                                    if let Some(s) = l.syls.last_mut() {
                                        s.text.push_str(&text);
                                    }
                                }
                            }
                        }
                        Role::Bg => {
                            if let (Some(b), Some(e), false) = (b, e, text.is_empty()) {
                                l.bg.push(Syl { start: b, end: e.max(b), text });
                            }
                        }
                        Role::Trans if !text.trim().is_empty() => l.trans.push((lang, text.trim().to_string())),
                        Role::Roman if !text.trim().is_empty() => l.roman = Some(text.trim().to_string()),
                        _ => {}
                    }
                }
                "p" => {
                    if let Some(mut l) = line.take() {
                        l.text = l.text.split_whitespace().collect::<Vec<_>>().join(" ");
                        if l.start.is_none() {
                            l.start = l.syls.first().map(|s| s.start);
                        }
                        if l.end.is_none() {
                            l.end = l.syls.last().map(|s| s.end);
                        }
                        stack.clear();
                        if !l.text.trim().is_empty() {
                            ly.lines.push(l);
                        }
                    }
                }
                _ => {}
            },
        }
    }
    ly.recompute_timing();
    Ok(ly)
}

// ---------------------------------------------------------------- 写

/// 写进 TTML 的歌曲信息（AMLL 的 `amll:meta`）
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub apple_music_id: Option<String>,
    pub isrc: Option<String>,
}

/// 写成 TTML。只有逐行或更细的歌词才写（只有文字的不写这个文件）
pub fn write(ly: &Lyrics, meta: &Meta) -> Result<String> {
    if !ly.timing.timed() {
        bail!("没有时间的歌词不写 TTML");
    }
    // 逐字的 <span> 按行写：可靠的行（`real_syls`）就写，整首够不够「逐字」（八成以上的行）不影响。
    // 只装语音识别时常有两三成的行对不上、整首只算逐行，对上的那几行照样把逐字时间存下来（12-07 定的）；对不上的行只写整行时间
    let word = ly.lines.iter().any(super::real_syls);
    let mut agents: Vec<String> = vec![];
    for l in &ly.lines {
        if let Some(a) = &l.agent {
            if !agents.contains(a) {
                agents.push(a.clone());
            }
        }
    }
    if agents.is_empty() {
        agents.push("v1".into());
    }
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str(MARK);
    x.push('\n');
    x.push_str(&format!(
        "<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" xmlns:amll=\"http://www.example.com/ns/amll\" itunes:timing=\"{}\">",
        if word { "Word" } else { "Line" }
    ));
    x.push_str("<head><metadata>");
    for a in &agents {
        x.push_str(&format!("<ttm:agent type=\"person\" xml:id=\"{}\"/>", escape(a)));
    }
    let mut m = |k: &str, v: &str| {
        if !v.trim().is_empty() {
            x.push_str(&format!("<amll:meta key=\"{k}\" value=\"{}\"/>", escape(v.trim())));
        }
    };
    m("musicName", &meta.title);
    m("artists", &meta.artist);
    m("album", &meta.album);
    m("appleMusicId", meta.apple_music_id.as_deref().unwrap_or(""));
    m("isrc", meta.isrc.as_deref().unwrap_or(""));
    m("ttmlAuthorGithubLogin", ly.author.as_deref().unwrap_or(""));
    x.push_str("</metadata></head>");
    let lines: Vec<&Line> = ly.lines.iter().filter(|l| l.start.is_some() && !l.text.trim().is_empty()).collect();
    let (b0, e0) = ly.span().unwrap_or((0.0, 0.0));
    x.push_str(&format!("<body dur=\"{}\">", fmt_time(ly.duration.unwrap_or(e0).max(e0))));
    let mut open = false;
    for (i, l) in lines.iter().enumerate() {
        if !open || l.stanza {
            if open {
                x.push_str("</div>");
            }
            // 这一段从哪到哪
            let end = lines[i..].iter().skip(1).take_while(|n| !n.stanza).last().copied().unwrap_or(l);
            let (db, de) = (l.start.unwrap_or(b0), end.end.or(end.start).unwrap_or(e0));
            x.push_str(&format!("<div begin=\"{}\" end=\"{}\">", fmt_time(db), fmt_time(de)));
            open = true;
        }
        let (b, e) = (l.start.unwrap_or(0.0), l.end.or(l.start).unwrap_or(0.0));
        x.push_str(&format!(
            "<p begin=\"{}\" end=\"{}\" ttm:agent=\"{}\" itunes:key=\"L{}\">",
            fmt_time(b),
            fmt_time(e.max(b)),
            escape(l.agent.as_deref().unwrap_or(&agents[0])),
            i + 1
        ));
        if word && super::real_syls(l) {
            for s in &l.syls {
                let t = s.text.trim_end();
                let tail = &s.text[t.len()..];
                if !t.is_empty() {
                    x.push_str(&format!("<span begin=\"{}\" end=\"{}\">{}</span>", fmt_time(s.start), fmt_time(s.end.max(s.start)), escape(t)));
                }
                if !tail.is_empty() {
                    x.push(' ');
                }
            }
        } else {
            x.push_str(&escape(l.text.trim()));
        }
        if !l.bg.is_empty() && word {
            x.push_str("<span ttm:role=\"x-bg\">");
            for s in &l.bg {
                let t = s.text.trim_end();
                if !t.is_empty() {
                    x.push_str(&format!("<span begin=\"{}\" end=\"{}\">{}</span>", fmt_time(s.start), fmt_time(s.end.max(s.start)), escape(t)));
                }
                if t.len() < s.text.len() {
                    x.push(' ');
                }
            }
            x.push_str("</span>");
        }
        for (lang, t) in &l.trans {
            if lang.is_empty() {
                x.push_str(&format!("<span ttm:role=\"x-translation\">{}</span>", escape(t)));
            } else {
                x.push_str(&format!("<span ttm:role=\"x-translation\" xml:lang=\"{}\">{}</span>", escape(lang), escape(t)));
            }
        }
        if let Some(r) = &l.roman {
            x.push_str(&format!("<span ttm:role=\"x-roman\">{}</span>", escape(r)));
        }
        x.push_str("</p>");
    }
    if open {
        x.push_str("</div>");
    }
    x.push_str("</body></tt>\n");
    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::lyrics::Timing;

    const AMLL: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:amll="http://www.example.com/ns/amll"><head><metadata xmlns=""><ttm:agent type="person" xml:id="v1"/><amll:meta key="musicName" value="晴天"/><amll:meta key="artists" value="周杰伦"/><amll:meta key="ttmlAuthorGithubLogin" value="Sikz1218"/></metadata></head><body dur="04:25.541"><div xmlns="" begin="00:29.231" end="04:25.541"><p begin="00:29.231" end="00:32.723" ttm:agent="v1" itunes:key="L1"><span begin="00:29.231" end="00:29.692">故</span><span begin="00:29.692" end="00:30.057">事</span></p><p begin="00:32.723" end="00:36.238" ttm:agent="v1" itunes:key="L2"><span begin="00:32.723" end="00:33.132">从</span><span begin="00:33.132" end="00:33.571">出</span></p></div></body></tt>"#;

    const EN: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal"><body><div><p begin="27.173" end="28.516" itunes:key="L1" ttm:agent="v1"><span begin="27.173" end="27.407">I&apos;ve</span> <span begin="27.407" end="27.510">been</span> <span begin="27.510" end="27.899">tryna</span><span ttm:role="x-translation" xml:lang="zh-CN">我一直心存向往</span><span ttm:role="x-bg"><span begin="28.0" end="28.4">(oh</span> <span begin="28.4" end="28.5">yeah)</span><span ttm:role="x-translation">哦</span></span></p><p begin="29.0" end="30.0" ttm:agent="v2"><span begin="29.0" end="29.4">Ma</span><span begin="29.4" end="29.8">ybe</span><span ttm:role="x-roman">may-bee</span></p></div></body></tt>"#;

    #[test]
    fn reads_amll() {
        let l = parse(AMLL, Source::Amll).unwrap();
        assert_eq!(l.titles, vec!["晴天"]);
        assert_eq!(l.author.as_deref(), Some("Sikz1218"));
        assert_eq!(l.duration, Some(265.541));
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].text, "故事");
        assert_eq!(l.lines[1].syls[1], Syl { start: 33.132, end: 33.571, text: "出".into() });
        assert_eq!(l.timing, Timing::Syllable);
    }

    #[test]
    fn reads_words_bg_translation_roman() {
        let l = parse(EN, Source::Amll).unwrap();
        let a = &l.lines[0];
        assert_eq!(a.text, "I've been tryna");
        assert_eq!(a.syls.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), vec!["I've ", "been ", "tryna"]);
        assert_eq!(a.trans, vec![("zh-CN".to_string(), "我一直心存向往".to_string())]);
        assert_eq!(a.bg.len(), 2, "和声里的翻译不算");
        assert_eq!(l.lines[1].text, "Maybe");
        assert_eq!(l.lines[1].roman.as_deref(), Some("may-bee"));
        assert_eq!(l.lines[1].agent.as_deref(), Some("v2"));
    }

    #[test]
    fn writes_and_reads_back() {
        for src in [AMLL, EN] {
            let a = parse(src, Source::Amll).unwrap();
            let x = write(&a, &Meta { title: "晴天 & <x>".into(), artist: "周杰伦".into(), ..Default::default() }).unwrap();
            assert!(x.contains(MARK));
            let b = parse(&x, Source::Amll).unwrap();
            assert_eq!(b.lines.len(), a.lines.len());
            for (p, q) in a.lines.iter().zip(&b.lines) {
                assert_eq!(p.text, q.text);
                assert_eq!(p.syls.len(), q.syls.len());
                for (s, t) in p.syls.iter().zip(&q.syls) {
                    assert!((s.start - t.start).abs() < 0.001 && (s.end - t.end).abs() < 0.001);
                    assert_eq!(s.text.trim(), t.text.trim());
                }
                assert_eq!(p.trans, q.trans);
                assert_eq!(p.roman, q.roman);
                assert_eq!(p.bg.len(), q.bg.len());
                // 和声里词和词之间的空格读得到、写回去还在
                let words = |v: &[Syl]| v.iter().map(|s| s.text.clone()).collect::<String>();
                assert_eq!(words(&p.bg).split_whitespace().count(), p.bg.len(), "{:?}", p.bg);
                assert_eq!(words(&p.bg).trim(), words(&q.bg).trim());
            }
            assert_eq!(b.titles, vec!["晴天 & <x>"]);
            assert_eq!(b.timing, a.timing);
        }
    }

    #[test]
    fn line_timing_and_entities() {
        let mut l = Lyrics::from_text("a & b\nc", Source::User);
        l.lines[0].start = Some(1.0);
        l.lines[1].start = Some(3661.5);
        l.fill_ends();
        l.timing = Timing::Line;
        let x = write(&l, &Meta::default()).unwrap();
        assert!(x.contains("itunes:timing=\"Line\""));
        assert!(x.contains("1:01:01.500"));
        let b = parse(&x, Source::User).unwrap();
        assert_eq!(b.lines[0].text, "a & b");
        assert_eq!(b.timing, Timing::Line);
        assert!(write(&Lyrics::from_text("x", Source::User), &Meta::default()).is_err(), "只有文字不写 TTML");
        assert_eq!(parse_time("1:02:03.5"), Some(3723.5));
        assert_eq!(parse_time("29.2s"), Some(29.2));
        assert_eq!(unescape("a&#x4E2D;&#25991;&bogus;&"), "a中文&bogus;&");
    }

    #[test]
    fn reliable_lines_keep_word_timing_when_the_song_is_line_level() {
        // 三行里只有一行对上（不到八成，整首只算逐行）：对上的那行照样写逐字，别的行写整行时间
        let mut l = Lyrics::from_text("故事的\n小黄花\n从出生", Source::User);
        for (i, line) in l.lines.iter_mut().enumerate() {
            line.start = Some(i as f64 * 3.0);
            line.end = Some(i as f64 * 3.0 + 2.0);
        }
        l.lines[0].syls = vec![Syl { start: 0.0, end: 0.5, text: "故".into() }, Syl { start: 0.5, end: 1.2, text: "事".into() }, Syl { start: 1.2, end: 2.0, text: "的".into() }];
        l.recompute_timing();
        assert_eq!(l.timing, Timing::Line);
        let x = write(&l, &Meta::default()).unwrap();
        assert!(x.contains("itunes:timing=\"Word\""), "{x}");
        assert!(x.contains(">事</span>") && x.contains(">小黄花</p>"), "{x}");
        let b = parse(&x, Source::User).unwrap();
        assert_eq!(b.lines[0].syls.len(), 3);
        assert!(b.lines[1].syls.is_empty() && b.lines[1].start == Some(3.0));
        assert_eq!(b.timing, Timing::Line, "读回来照样只算逐行");
        // 一行一个「词」、就是整行的（LRCLIB 中文歌那种）不算对上，不写 span
        let mut w = Lyrics::from_text("故事的小黄花从出生那年就飘着", Source::Lrclib);
        w.lines[0].start = Some(1.0);
        w.lines[0].end = Some(5.0);
        w.lines[0].syls = vec![Syl { start: 1.0, end: 5.0, text: "故事的小黄花从出生那年就飘着".into() }];
        w.recompute_timing();
        let x = write(&w, &Meta::default()).unwrap();
        assert!(x.contains("itunes:timing=\"Line\"") && !x.contains("<span begin"), "{x}");
    }

    /// 测试歌曲里的 AMLL 文件都读得了（work/apple-music/songs，维护者本机才有，没有就跳过）
    #[test]
    fn reads_real_amll_files() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/apple-music/songs");
        let Ok(rd) = std::fs::read_dir(&dir) else { return eprintln!("skip: 没有测试歌曲") };
        let mut n = 0;
        for e in rd.flatten() {
            let f = e.path().join("amll.ttml");
            let Ok(s) = std::fs::read_to_string(&f) else { continue };
            let l = parse(&s, Source::Amll).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            assert!(l.lines.len() > 5, "{}", f.display());
            assert!(l.timing >= Timing::Word, "{}: {:?}", f.display(), l.timing);
            let back = parse(&write(&l, &Meta::default()).unwrap(), Source::Amll).unwrap();
            assert_eq!(back.lines.len(), l.lines.len(), "{}", f.display());
            n += 1;
        }
        eprintln!("读了 {n} 份 AMLL 歌词");
    }
}
