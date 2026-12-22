//! LRCLIB（lrclib.net，开放的歌词库，服务器 MIT）：`/api/get` 按歌名、歌手、专辑、时长（±2 秒）精确找，找不到再 `/api/search`。
//! 每条记录有 `plainLyrics`（文字）、`syncedLyrics`（逐行 LRC）、`lyricsfile`（YAML，可能有逐词时间）。取最细的那份，精度按内容自己判断。
//! 不要密钥；请求要带认得出是谁的 User-Agent；429 照 `Retry-After` 等（最多一次、10 秒以内，再不行就当没找到）。

use super::{lrc, lyricsfile, Lyrics, Query, Source, Timing};
use crate::music::{sim, ua};
use anyhow::Result;
use serde_json::Value;
use std::time::Duration;

const BASE: &str = "https://lrclib.net/api";

/// 一条记录里最细的那份歌词；纯音乐、什么都没有回 None
pub fn from_record(v: &Value) -> Option<Lyrics> {
    if v["instrumental"].as_bool() == Some(true) {
        return None;
    }
    let mut best: Option<Lyrics> = None;
    let mut consider = |l: Lyrics| {
        if l.is_empty() {
            return;
        }
        // 同样细的时候先来的优先（lyricsfile 带行结束，比 LRC 好）
        if best.as_ref().is_none_or(|b| l.timing > b.timing) {
            best = Some(l);
        }
    };
    if let Some(y) = v["lyricsfile"].as_str().filter(|s| !s.trim().is_empty()) {
        match lyricsfile::parse(y) {
            Ok(l) => consider(l),
            Err(e) => tracing::debug!("LRCLIB 的 lyricsfile 读不了：{e}"),
        }
    }
    if let Some(s) = v["syncedLyrics"].as_str().filter(|s| !s.trim().is_empty()) {
        consider(lrc::parse(s, Source::Lrclib));
    }
    if let Some(p) = v["plainLyrics"].as_str().filter(|s| !s.trim().is_empty()) {
        consider(Lyrics::from_text(p, Source::Lrclib));
    }
    let mut l = best?;
    l.source = Source::Lrclib;
    if l.duration.is_none() {
        l.duration = v["duration"].as_f64();
    }
    if l.titles.is_empty() {
        l.titles = v["trackName"].as_str().map(|s| vec![s.to_string()]).unwrap_or_default();
    }
    Some(l)
}

/// 一次回复最多读多少（搜索一次 20 条，每条几十 KB）
const MAX_REPLY: usize = 16 << 20;

async fn get(http: &reqwest::Client, url: &str, query: &[(&str, String)]) -> Result<Option<Value>> {
    for attempt in 0..2 {
        let r = http.get(url).query(query).header("User-Agent", ua()).timeout(Duration::from_secs(20)).send().await?;
        let st = r.status();
        if st == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if st == reqwest::StatusCode::TOO_MANY_REQUESTS || st == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            let wait = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(5);
            if attempt == 0 && wait <= 10 {
                // 照 Retry-After 等，再加一点随机（文档要求）
                let jitter = rand::random::<u64>() % (wait * 300 + 1);
                tokio::time::sleep(Duration::from_millis(wait * 1000 + jitter)).await;
                continue;
            }
            // 不是「查了没有」：回错误，调用方把这次的结果记成「不全」（只存十分钟，不存一天）
            anyhow::bail!("LRCLIB 一时不让查（{st}）");
        }
        if !st.is_success() {
            anyhow::bail!("LRCLIB 回了 {st}");
        }
        return Ok(Some(serde_json::from_slice(&crate::net::read_body(r, MAX_REPLY).await?)?));
    }
    Ok(None)
}

/// 找这首歌的歌词
pub async fn lookup(http: &reqwest::Client, q: &Query) -> Result<Option<Lyrics>> {
    if q.title.trim().is_empty() {
        return Ok(None);
    }
    let mut params = vec![("track_name", q.title.clone()), ("artist_name", q.artist.clone())];
    if !q.album.trim().is_empty() {
        params.push(("album_name", q.album.clone()));
    }
    if let Some(d) = q.duration.filter(|d| *d >= 1.0 && *d <= 3600.0) {
        params.push(("duration", format!("{}", d.round() as u64)));
    }
    let direct = if q.artist.trim().is_empty() { None } else { get(http, &format!("{BASE}/get"), &params).await? };
    if let Some(l) = direct.as_ref().and_then(from_record) {
        if l.timing >= Timing::Line {
            return Ok(Some(l));
        }
    }
    // 精确找不到（或只有文字）：搜，按时长 ±2 秒挑
    let mut sp = vec![("track_name", q.title.clone())];
    if !q.artist.trim().is_empty() {
        sp.push(("artist_name", q.artist.clone()));
    }
    let list = get(http, &format!("{BASE}/search"), &sp).await?.and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let mut best: Option<Lyrics> = direct.as_ref().and_then(from_record);
    for v in list.iter().take(20) {
        let dur_ok = match (q.duration, v["duration"].as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 2.0,
            _ => true,
        };
        let name_ok = v["trackName"].as_str().is_some_and(|t| sim(t, &q.title) >= 0.8) && (q.artist.trim().is_empty() || v["artistName"].as_str().is_some_and(|a| sim(a, &q.artist) >= 0.6));
        if !dur_ok || !name_ok {
            continue;
        }
        if let Some(l) = from_record(v) {
            if best.as_ref().is_none_or(|b| l.timing > b.timing) {
                best = Some(l);
            }
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_the_finest() {
        let v = json!({"trackName": "晴天", "duration": 270.0, "instrumental": false, "plainLyrics": "a\nb", "syncedLyrics": "[00:01.00]a\n[00:02.00]b\n",
            "lyricsfile": "version: '1.0'\nlines:\n- text: a b c\n  start_ms: 1000\n  end_ms: 1900\n  words:\n  - text: a b c\n    start_ms: 1000\n- text: d e f\n  start_ms: 2000\n  end_ms: 2900\n  words:\n  - text: d e f\n    start_ms: 2000\n"});
        let l = from_record(&v).unwrap();
        assert_eq!(l.timing, Timing::Line, "一行一个词的 lyricsfile 只算逐行");
        assert_eq!(l.lines[0].end, Some(1.9), "同样是逐行，lyricsfile 带行结束，优先");
        assert_eq!(l.duration, Some(270.0));
        assert_eq!(l.titles, vec!["晴天"]);
        assert!(from_record(&json!({"instrumental": true, "plainLyrics": "x"})).is_none());
        assert_eq!(from_record(&json!({"plainLyrics": "x\ny"})).unwrap().timing, Timing::Text);
        assert!(from_record(&json!({"plainLyrics": " "})).is_none());
    }
}
