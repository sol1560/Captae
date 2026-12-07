//! 认出是哪首歌、拿到歌曲信息。
//!
//! 1. ShazamKit（设置「用 Shazam 认歌」开着、有桌面端时）：从 5% 到 95% 之间等距取 8 段、每段 10 秒去认，两段以上认成同一首才算（S1：20 首认对 18 首）。
//!    取 8 段（原来 3 段）：S4 里 Shivers 的 MV 在 90% 以后剪过，3 段看不出来；8 段同时用来画时间对应（`offset`）。
//!    认出来的和视频标题差得很远、而按标题能搜到时长对得上的歌时，用按标题搜到的（S1：「たぶん」三段都被认成了它的英文版）。
//! 2. iTunes 查询（`itunes.apple.com/lookup`，按界面语言选地区，见 [`countries`]）：专辑、专辑歌手、曲序、碟号、年份、流派、1400 像素的封面。
//! 3. 作曲（有 ISRC 时，尽力而为）：MusicBrainz 的录音 → 作品 → 作曲人。每秒最多一次请求。
//! 4. 认不出时按视频标题搜 iTunes，再不行搜 MusicBrainz；都对不上就用拆出来的歌名歌手。

use super::host::{MusicHost, ShazamHit};
use super::offset::{self, Hit, Mapping};
use super::title::Guess;
use super::{norm, sim, ua, By, Cover, MusicMeta};
use crate::Core;
use anyhow::Result;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// 认歌的结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identified {
    pub by: By,
    pub meta: MusicMeta,
    pub covers: Vec<Cover>,
    /// 原曲多长（秒，iTunes 给的）
    pub song_dur: Option<f64>,
    /// 这段音频和原曲的时间对应（只有 Shazam 认出来时有）
    pub mapping: Option<Mapping>,
    /// 这首歌别的写法（Shazam 给的名字），找歌词时核对歌名也认
    #[serde(default)]
    pub alt_titles: Vec<String>,
}

// ---------------------------------------------------------------- iTunes

/// iTunes 查询依次按哪几个地区查：歌名、歌手按那个地区的写法回（美国区回「Sunny Day / Jay Chou」，中国区回「晴天 / 周杰伦」）。
/// 界面是中文、日文、韩文时先查对应的地区（看得懂原文的人要原文的名字，和视频标题、歌词库里的写法也一样）；再查系统的地区，最后 us
pub fn countries() -> Vec<String> {
    use crate::i18n::Lang;
    let mut out: Vec<String> = vec![];
    // 中文界面：中国区查不到的（同一首歌的另一个发行）再查台湾、香港区，名字照样是中文
    let by_lang: &[&str] = match crate::i18n::current() {
        Lang::ZhCn => &["cn", "tw", "hk"],
        Lang::ZhTw => &["tw", "hk", "cn"],
        Lang::Ja => &["jp"],
        Lang::Ko => &["kr"],
        _ => &[],
    };
    for c in by_lang.iter().map(|s| s.to_string()).chain([country(), "us".to_string()]) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// 系统的地区（「zh-Hans-CN」→「cn」）
pub fn country() -> String {
    let loc = sys_locale::get_locale().unwrap_or_default();
    loc.split(['-', '_']).skip(1).filter(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())).last().map(|s| s.to_ascii_lowercase()).unwrap_or_else(|| "us".into())
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItTrack {
    pub id: String,
    pub meta: MusicMeta,
    pub dur: Option<f64>,
    pub artwork: Option<String>,
}

pub fn it_track(v: &Value) -> Option<ItTrack> {
    if v["wrapperType"].as_str().is_some_and(|w| w != "track") || v["kind"].as_str().is_some_and(|k| k != "song" && k != "music-video") {
        return None;
    }
    let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let n = |k: &str| v[k].as_u64().map(|x| x as u32);
    let pair = |a: &str, b: &str| n(a).filter(|x| *x > 0).map(|x| [x, n(b).unwrap_or(0)]);
    let id = v["trackId"].as_u64()?.to_string();
    let artist = s("artistName");
    let album_artist = Some(s("collectionArtistName")).filter(|x| !x.is_empty()).unwrap_or_else(|| artist.clone());
    let meta = MusicMeta {
        title: s("trackName"),
        artist,
        album: s("collectionName"),
        album_artist,
        year: s("releaseDate").chars().take(4).collect(),
        genre: s("primaryGenreName"),
        composer: String::new(),
        track: pair("trackNumber", "trackCount"),
        disc: pair("discNumber", "discCount"),
        explicit: match v["trackExplicitness"].as_str() {
            Some("explicit") => Some(true),
            Some("notExplicit") | Some("cleaned") => Some(false),
            _ => None,
        },
        apple_music_id: Some(id.clone()),
        isrc: None,
    };
    let artwork = v["artworkUrl100"].as_str().map(|u| u.replace("100x100bb", "1400x1400bb"));
    Some(ItTrack { id, meta, dur: v["trackTimeMillis"].as_f64().map(|x| x / 1000.0), artwork })
}

async fn json(http: &reqwest::Client, url: &str, query: &[(&str, String)]) -> Result<Value> {
    let r = http.get(url).query(query).header("User-Agent", ua()).timeout(Duration::from_secs(20)).send().await?;
    if !r.status().is_success() {
        anyhow::bail!("{url} 回了 {}", r.status());
    }
    Ok(r.json().await?)
}

/// 按编号查（按 [`countries`] 的顺序，查到为止）
pub async fn lookup(http: &reqwest::Client, id: &str) -> Result<Option<ItTrack>> {
    for c in countries() {
        let v = json(http, "https://itunes.apple.com/lookup", &[("id", id.to_string()), ("entity", "song".into()), ("country", c)]).await?;
        if let Some(t) = v["results"].as_array().and_then(|a| a.iter().find_map(it_track)) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

pub async fn search(http: &reqwest::Client, term: &str) -> Result<Vec<ItTrack>> {
    for c in countries() {
        let v = json(http, "https://itunes.apple.com/search", &[("term", term.to_string()), ("entity", "song".into()), ("limit", "15".into()), ("country", c)]).await?;
        let list: Vec<ItTrack> = v["results"].as_array().map(|a| a.iter().filter_map(it_track).collect()).unwrap_or_default();
        if !list.is_empty() {
            return Ok(list);
        }
    }
    Ok(vec![])
}

// ---------------------------------------------------------------- MusicBrainz

/// MusicBrainz 要求每秒最多一次请求：全局记上次什么时候发的
static MB_LAST: tokio::sync::Mutex<Option<tokio::time::Instant>> = tokio::sync::Mutex::const_new(None);

async fn mb(http: &reqwest::Client, path: &str, query: &[(&str, String)]) -> Result<Value> {
    let mut last = MB_LAST.lock().await;
    if let Some(t) = *last {
        let since = t.elapsed();
        if since < Duration::from_millis(1100) {
            tokio::time::sleep(Duration::from_millis(1100) - since).await;
        }
    }
    *last = Some(tokio::time::Instant::now());
    drop(last);
    let mut q = query.to_vec();
    q.push(("fmt", "json".into()));
    json(http, &format!("https://musicbrainz.org/ws/2/{path}"), &q).await
}

/// 作曲：ISRC → 录音 → 作品 → 作曲人（composer，没有就 writer）。拿不到回 None
pub async fn composer(http: &reqwest::Client, isrc: &str) -> Option<String> {
    let go = async {
        let v = mb(http, &format!("isrc/{}", isrc.trim()), &[]).await.ok()?;
        let rec = v["recordings"].as_array()?.first()?["id"].as_str()?.to_string();
        let r = mb(http, &format!("recording/{rec}"), &[("inc", "work-rels".into())]).await.ok()?;
        let work = r["relations"].as_array()?.iter().find(|x| x["type"] == "performance")?["work"]["id"].as_str()?.to_string();
        let w = mb(http, &format!("work/{work}"), &[("inc", "artist-rels".into())]).await.ok()?;
        let rels = w["relations"].as_array()?;
        for kind in ["composer", "writer"] {
            let names: Vec<&str> = rels.iter().filter(|x| x["type"] == kind).filter_map(|x| x["artist"]["name"].as_str()).collect();
            if !names.is_empty() {
                let mut seen = vec![];
                for n in names {
                    if !seen.contains(&n) {
                        seen.push(n);
                    }
                }
                return Some(seen.join(", "));
            }
        }
        None
    };
    tokio::time::timeout(Duration::from_secs(15), go).await.ok().flatten()
}

/// 按歌名歌手搜录音（iTunes 搜不到时）：歌名、歌手、第一张发行的专辑和年份、时长；封面用 Cover Art Archive
pub async fn mb_search(http: &reqwest::Client, title: &str, artist: Option<&str>) -> Result<Vec<(MusicMeta, Option<f64>, Option<String>)>> {
    let esc = |s: &str| s.replace(['"', '\\'], " ");
    let mut q = format!("recording:\"{}\"", esc(title));
    if let Some(a) = artist.filter(|a| !a.trim().is_empty()) {
        q.push_str(&format!(" AND artist:\"{}\"", esc(a)));
    }
    let v = mb(http, "recording", &[("query", q), ("limit", "10".into())]).await?;
    let mut out = vec![];
    for r in v["recordings"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let artist = r["artist-credit"].as_array().map(|a| a.iter().map(|c| format!("{}{}", c["name"].as_str().unwrap_or(""), c["joinphrase"].as_str().unwrap_or(""))).collect::<String>()).unwrap_or_default();
        let rel = r["releases"].as_array().and_then(|a| a.first());
        let meta = MusicMeta {
            title: r["title"].as_str().unwrap_or("").to_string(),
            artist: artist.clone(),
            album_artist: artist,
            album: rel.and_then(|x| x["title"].as_str()).unwrap_or("").to_string(),
            year: rel.and_then(|x| x["date"].as_str()).unwrap_or("").chars().take(4).collect(),
            isrc: r["isrcs"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()).map(str::to_string),
            ..Default::default()
        };
        let cover = rel.and_then(|x| x["id"].as_str()).map(|id| format!("https://coverartarchive.org/release/{id}/front-500"));
        out.push((meta, r["length"].as_f64().map(|x| x / 1000.0), cover));
    }
    Ok(out)
}

// ---------------------------------------------------------------- 按标题搜

/// 一个候选和猜的歌名歌手像不像：两种顺序都试（拆标题时可能把歌手和歌名弄反），回（歌名像不像, 歌手像不像）
pub fn score(title: &str, artist: &str, g: &Guess) -> (f64, f64) {
    let ga = g.artist.as_deref().unwrap_or("");
    let a = (sim(title, &g.title), if ga.is_empty() { 0.0 } else { sim(artist, ga) });
    let b = (if ga.is_empty() { 0.0 } else { sim(title, ga) }, sim(artist, &g.title));
    if b.0 + b.1 > a.0 + a.1 {
        b
    } else {
        a
    }
}

/// 按标题能不能用：歌名几乎一样，歌手也像；或者歌名几乎一样、时长差 4 秒以内
fn acceptable(t: f64, a: f64, dur_ok: bool) -> bool {
    (t >= 0.85 && a >= 0.7) || (t >= 0.9 && dur_ok)
}

/// 按标题搜：iTunes，搜不到再 MusicBrainz。`dur` 是这段音频的时长
pub async fn by_title(http: &reqwest::Client, g: &Guess, dur: Option<f64>) -> Option<(MusicMeta, Option<f64>, Option<String>)> {
    let term = match &g.artist {
        Some(a) => format!("{a} {}", g.title),
        None => g.title.clone(),
    };
    let near = |d: Option<f64>| matches!((d, dur), (Some(a), Some(b)) if (a - b).abs() <= 4.0);
    let mut best: Option<(f64, ItTrack)> = None;
    for t in search(http, &term).await.unwrap_or_default() {
        let (ts, as_) = score(&t.meta.title, &t.meta.artist, g);
        let ok = near(t.dur);
        if acceptable(ts, as_, ok) {
            let s = ts + as_ + if ok { 0.2 } else { 0.0 };
            if best.as_ref().is_none_or(|b| s > b.0) {
                best = Some((s, t));
            }
        }
    }
    if let Some((_, t)) = best {
        return Some((t.meta, t.dur, t.artwork));
    }
    let list = mb_search(http, &g.title, g.artist.as_deref()).await.unwrap_or_default();
    list.into_iter()
        .filter_map(|(m, d, c)| {
            let (ts, as_) = score(&m.title, &m.artist, g);
            acceptable(ts, as_, near(d)).then_some((ts + as_, (m, d, c)))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

// ---------------------------------------------------------------- Shazam

/// 认歌的几段从哪里开始（秒）：5% 到 95% 之间等距 8 段，每段 12 秒；很短的就从头认一段
pub fn segments(dur: f64) -> Vec<f64> {
    if dur <= offset::SEG + 2.0 {
        return vec![0.0];
    }
    let lo = 0.05 * dur;
    let hi = (0.95 * dur - offset::SEG).max(lo).min(dur - offset::SEG);
    (0..8).map(|i| lo + (hi - lo) * i as f64 / 7.0).collect()
}

/// 认出来的几段里，两段以上认成同一首的那首（按歌名 + 歌手，不按编号：同一首歌各段给的编号可能不一样）
pub fn vote(hits: &[(f64, ShazamHit)]) -> Option<(ShazamHit, Vec<Hit>)> {
    let key = |h: &ShazamHit| format!("{}|{}", norm(&h.title), norm(&h.artist));
    let mut count: Vec<(String, usize)> = vec![];
    for (_, h) in hits {
        let k = key(h);
        match count.iter_mut().find(|c| c.0 == k) {
            Some(c) => c.1 += 1,
            None => count.push((k, 1)),
        }
    }
    let (k, n) = count.into_iter().max_by_key(|c| c.1)?;
    if n < 2 {
        return None;
    }
    let mine: Vec<&(f64, ShazamHit)> = hits.iter().filter(|(_, h)| key(h) == k).collect();
    // 最常见的编号
    let mut ids: Vec<(Option<String>, usize)> = vec![];
    for (_, h) in &mine {
        match ids.iter_mut().find(|x| x.0 == h.apple_music_id) {
            Some(x) => x.1 += 1,
            None => ids.push((h.apple_music_id.clone(), 1)),
        }
    }
    let id = ids.into_iter().max_by_key(|x| x.1).and_then(|x| x.0);
    let best = mine.iter().find(|(_, h)| h.apple_music_id == id).map(|x| x.1.clone()).unwrap_or_else(|| mine[0].1.clone());
    let pts = mine.iter().map(|(at, h)| Hit { at: *at, orig: h.match_offset }).collect();
    Some((best, pts))
}

/// 切几段、交给 ShazamKit 认（一次 4 段同时认；某段报错重试一次）
pub async fn shazam(core: &Core, host: &Arc<dyn MusicHost>, src: &Path, dur: f64, work: &Path) -> Vec<(f64, ShazamHit)> {
    let tools = core.toolbox();
    let mut segs = vec![];
    for (i, at) in segments(dur).into_iter().enumerate() {
        let w = work.join(format!("seg-{i}.wav"));
        let len = offset::SEG.min(dur - at).max(1.0);
        match super::media::segment(&tools, src, at, len, &w).await {
            Ok(()) => segs.push((at, w)),
            Err(e) => tracing::warn!("认歌的第 {i} 段切不出来：{e:#}"),
        }
    }
    let results: Vec<Option<(f64, ShazamHit)>> = futures_util::stream::iter(segs)
        .map(|(at, w)| {
            let h = host.clone();
            async move {
                for attempt in 0..2 {
                    match h.shazam(w.clone()).await {
                        Ok(r) => return r.map(|x| (at, x)),
                        Err(e) => {
                            tracing::info!("Shazam 认第 {at:.0} 秒那段报错（第 {} 次）：{e:#}", attempt + 1);
                            tokio::time::sleep(Duration::from_millis(800)).await;
                        }
                    }
                }
                None
            }
        })
        .buffered(4)
        .collect()
        .await;
    results.into_iter().flatten().collect()
}

/// 整个认歌：Shazam → iTunes → 作曲；认不出按标题搜。`dur` 是这段音频的时长
pub async fn identify(core: &Core, host: Option<&Arc<dyn MusicHost>>, src: &Path, dur: Option<f64>, guess: &Guess, thumb: Option<&Path>, work: &Path) -> Result<Identified> {
    let http = core.http();
    let mut out = Identified::default();
    let shazam_on = core.settings().music_shazam;
    let mut shazam_hit: Option<(ShazamHit, Vec<Hit>)> = None;
    if let (Some(h), Some(d), true) = (host, dur, shazam_on) {
        let hits = shazam(core, h, src, d, work).await;
        tracing::info!("Shazam 认出 {} 段", hits.len());
        shazam_hit = vote(&hits);
    }
    if let Some((hit, pts)) = shazam_hit {
        // 和视频标题差得很远：按标题搜搜看，搜到时长对得上的就用它
        let (ts, as_) = score(&hit.title, &hit.artist, guess);
        let mut replaced = false;
        if ts.max(as_) < 0.3 {
            if let Some((m, d, art)) = by_title(&http, guess, dur).await {
                if matches!((d, dur), (Some(a), Some(b)) if (a - b).abs() <= 4.0) {
                    tracing::info!("Shazam 认成「{}」，和标题「{}」差得远，用按标题搜到的「{}」", hit.title, guess.title, m.title);
                    out.by = By::Title;
                    out.meta = m;
                    out.song_dur = d;
                    if let Some(a) = art {
                        out.covers.push(Cover { kind: "itunes".into(), src: a });
                    }
                    replaced = true;
                }
            }
        }
        if !replaced {
            out.by = By::Shazam;
            out.alt_titles.push(hit.title.clone());
            out.mapping = offset::map(&pts);
            let it = match hit.apple_music_id.as_deref() {
                Some(id) => lookup(&http, id).await.unwrap_or_else(|e| {
                    tracing::warn!("iTunes 查 {id} 没成：{e:#}");
                    None
                }),
                None => None,
            };
            match it {
                Some(t) => {
                    out.meta = t.meta;
                    out.song_dur = t.dur;
                    if let Some(a) = t.artwork {
                        out.covers.push(Cover { kind: "itunes".into(), src: a });
                    }
                }
                None => {
                    out.meta = MusicMeta { title: hit.title.clone(), artist: hit.artist.clone(), album_artist: hit.artist.clone(), genre: hit.genres.first().cloned().unwrap_or_default(), apple_music_id: hit.apple_music_id.clone(), ..Default::default() };
                    if let Some(a) = &hit.artwork_url {
                        out.covers.push(Cover { kind: "itunes".into(), src: a.clone() });
                    }
                }
            }
            out.meta.isrc = hit.isrc.clone().or(out.meta.isrc);
            if out.meta.explicit.is_none() && hit.explicit {
                out.meta.explicit = Some(true);
            }
        }
    } else if let Some((m, d, art)) = by_title(&http, guess, dur).await {
        out.by = By::Title;
        out.meta = m;
        out.song_dur = d;
        if let Some(a) = art {
            out.covers.push(Cover { kind: "itunes".into(), src: a });
        }
    } else {
        out.by = By::None;
        out.meta = MusicMeta { title: guess.title.clone(), artist: guess.artist.clone().unwrap_or_default(), album_artist: guess.artist.clone().unwrap_or_default(), ..Default::default() };
    }
    if out.meta.composer.is_empty() {
        if let Some(isrc) = out.meta.isrc.clone() {
            if let Some(c) = composer(&http, &isrc).await {
                out.meta.composer = c;
            }
        }
    }
    if let Some(t) = thumb.filter(|t| t.exists()) {
        out.covers.push(Cover { kind: "frame".into(), src: t.display().to_string() });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn itunes_track() {
        let v = json!({"wrapperType": "track", "kind": "song", "trackId": 535824738u64, "artistName": "周杰伦", "collectionName": "叶惠美", "trackName": "晴天",
            "trackNumber": 3, "trackCount": 11, "discNumber": 1, "discCount": 1, "releaseDate": "2003-07-31T07:00:00Z", "primaryGenreName": "国语流行",
            "trackTimeMillis": 269500, "artworkUrl100": "https://is1-ssl.mzstatic.com/x/100x100bb.jpg", "trackExplicitness": "notExplicit"});
        let t = it_track(&v).unwrap();
        assert_eq!(t.meta.title, "晴天");
        assert_eq!(t.meta.album_artist, "周杰伦", "没有专辑歌手时用歌手");
        assert_eq!(t.meta.year, "2003");
        assert_eq!(t.meta.track, Some([3, 11]));
        assert_eq!(t.meta.explicit, Some(false));
        assert_eq!(t.dur, Some(269.5));
        assert_eq!(t.artwork.as_deref(), Some("https://is1-ssl.mzstatic.com/x/1400x1400bb.jpg"));
        assert!(it_track(&json!({"wrapperType": "collection", "collectionId": 1})).is_none());
    }

    #[test]
    fn segments_and_vote() {
        let s = segments(240.0);
        assert_eq!(s.len(), 8);
        assert!((s[0] - 12.0).abs() < 1e-9 && s[7] + offset::SEG <= 0.95 * 240.0 + 1e-9);
        assert_eq!(segments(10.0), vec![0.0]);
        let h = |t: &str, id: &str, off: f64| ShazamHit { title: t.into(), artist: "YOASOBI".into(), apple_music_id: Some(id.into()), match_offset: off, ..Default::default() };
        let hits = vec![(10.0, h("祝福", "1", 10.0)), (40.0, h("祝福", "2", 40.0)), (70.0, h("Other", "3", 5.0)), (100.0, h("祝福", "2", 100.0))];
        let (best, pts) = vote(&hits).unwrap();
        assert_eq!(best.apple_music_id.as_deref(), Some("2"), "最常见的编号");
        assert_eq!(pts.len(), 3);
        assert!(vote(&hits[..1]).is_none(), "只有一段认出来不算");
    }

    #[test]
    fn title_score_both_orders() {
        let g = Guess { title: "孙燕姿".into(), artist: Some("咕叽咕叽".into()) };
        let (t, a) = score("咕叽咕叽", "孙燕姿", &g);
        assert!(t > 0.95 && a > 0.95, "歌手和歌名拆反了也认");
        let g = Guess { title: "たぶん".into(), artist: Some("YOASOBI".into()) };
        let (t, a) = score("Haven't (English Version)", "YOASOBI", &g);
        assert!(t < 0.3 && a > 0.9);
        assert!(!acceptable(0.95, 0.2, false) && acceptable(0.95, 0.2, true) && acceptable(0.9, 0.8, false));
    }

    #[test]
    fn country_code_shape() {
        let c = country();
        assert_eq!(c.len(), 2, "{c}");
        let cs = crate::i18n::with_lang(crate::i18n::Lang::ZhCn, countries);
        assert_eq!(cs[0], "cn", "中文界面先查中国区");
        assert_eq!(cs.last().unwrap(), "us");
        let cs = crate::i18n::with_lang(crate::i18n::Lang::Ja, countries);
        assert_eq!(cs[0], "jp");
        let cs = crate::i18n::with_lang(crate::i18n::Lang::En, countries);
        assert!(!cs.contains(&"cn".to_string()) || country() == "cn");
    }

    /// 联网测（默认跳过，设 CAPTAE_TEST_NET=1 才跑）：iTunes 查编号、按标题搜、MusicBrainz 作曲
    #[tokio::test]
    async fn live_lookups() {
        if std::env::var("CAPTAE_TEST_NET").is_err() {
            return eprintln!("skip: 设 CAPTAE_TEST_NET=1 才联网");
        }
        let http = reqwest::Client::new();
        let t = lookup(&http, "1440854049").await.unwrap().expect("Counting Stars");
        assert!(t.meta.title.contains("Counting Stars"), "{t:?}");
        assert!(t.dur.unwrap() > 200.0);
        let g = super::super::title::guess("Adele - Rolling In The Deep", "Adele - Topic");
        let (m, d, art) = by_title(&http, &g, Some(228.5)).await.expect("按标题搜得到");
        assert!(sim(&m.title, "Rolling in the Deep") > 0.9, "{m:?}");
        assert!(d.is_some() && art.is_some());
        let c = composer(&http, "USUM71301306").await;
        eprintln!("Counting Stars 的作曲：{c:?}");
    }
}
