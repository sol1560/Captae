//! AMLL TTML 歌词库（`amll-dev/amll-ttml-db`）：社区人工校对的逐音节歌词，投稿人写的部分 CC0。按 Apple Music 编号存在 `am-lyrics/` 下。
//!
//! 先在本地缓存的索引 `am-lyrics/index.jsonl`（4 MB 多、约 2900 条，`<数据目录>/cache/`，一天最多更新一次，带 ETag）里找这首歌，按三个键依次对：
//! Shazam 给的编号在不在某条的 Apple Music 编号列表里 → ISRC → 歌名 + 歌手。S1：Shazam 给的编号 20 首只有 4 首和 AMLL 收录的一样，前两个键一起对上 15 首。
//! 取到以后拿 TTML 里的歌名再核对一次（S4：索引里有编号写错的，`905226304` 写的是《我怀念的》，实际是《咕叽咕叽》）。

use super::{ttml, Lyrics, Query, Source};
use crate::music::{norm, sim};
use crate::Core;
use anyhow::{bail, Result};
use serde_json::Value;

const BASE: &str = "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/refs/heads/main/am-lyrics";
/// 索引多久更新一次
const FRESH_MS: i64 = 24 * 3600 * 1000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    /// 文件名用的编号（`am-lyrics/<id>.ttml`）
    pub id: String,
    pub apple_ids: Vec<String>,
    pub isrcs: Vec<String>,
    pub names: Vec<String>,
    pub artists: Vec<String>,
}

/// 读索引：一行一条，同一个编号出现几次的取最后一条
pub fn parse_index(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    let mut at = std::collections::HashMap::new();
    for l in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        let Some(id) = v["id"].as_str() else { continue };
        let mut e = Entry { id: id.to_string(), ..Default::default() };
        for kv in v["metadata"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let (Some(k), Some(vals)) = (kv[0].as_str(), kv[1].as_array()) else { continue };
            let vals: Vec<String> = vals.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
            match k {
                "appleMusicId" => e.apple_ids = vals,
                "isrc" => e.isrcs = vals.into_iter().map(|s| s.to_uppercase()).collect(),
                "musicName" => e.names = vals,
                "artists" => e.artists = vals,
                _ => {}
            }
        }
        if !e.apple_ids.contains(&e.id) {
            e.apple_ids.push(e.id.clone());
        }
        match at.get(&e.id) {
            Some(&i) => out[i] = e,
            None => {
                at.insert(e.id.clone(), out.len());
                out.push(e);
            }
        }
    }
    out
}

/// 怎么对上的：ISRC 是一个录音的编号，最可靠；索引里的 Apple Music 编号有写错的（S4）
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    AppleId,
    Isrc,
    Name,
}

/// 在索引里找这首歌：编号 → ISRC → 歌名 + 歌手（歌名几乎一样、歌手也对得上才算）
pub fn find<'a>(idx: &'a [Entry], q: &Query) -> Option<&'a Entry> {
    find_by(idx, q).map(|x| x.0)
}

pub fn find_by<'a>(idx: &'a [Entry], q: &Query) -> Option<(&'a Entry, Key)> {
    if let Some(id) = q.apple_id.as_deref().filter(|s| !s.is_empty()) {
        if let Some(e) = idx.iter().find(|e| e.apple_ids.iter().any(|a| a == id)) {
            return Some((e, Key::AppleId));
        }
    }
    if let Some(isrc) = q.isrc.as_deref().filter(|s| !s.is_empty()) {
        let isrc = isrc.to_uppercase();
        if let Some(e) = idx.iter().find(|e| e.isrcs.contains(&isrc)) {
            return Some((e, Key::Isrc));
        }
    }
    if norm(&q.title).is_empty() || norm(&q.artist).is_empty() {
        return None;
    }
    idx.iter()
        .filter_map(|e| {
            let t = e.names.iter().map(|n| exact_title(n, &q.title)).fold(0.0, f64::max);
            let a = e.artists.iter().map(|n| sim(n, &q.artist)).fold(0.0, f64::max).max(sim(&e.artists.join(" & "), &q.artist));
            (t >= 0.95 && a >= 0.8).then_some((t + a, e))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|x| (x.1, Key::Name))
}

/// 歌名按名字对：去掉括号里的（「光年之外 (电影《太空旅客》主题曲)」）以后要一样
fn exact_title(a: &str, b: &str) -> f64 {
    let strip = |s: &str| norm(&s.split(['(', '（', '[', '【']).next().unwrap_or(s).to_string());
    let (x, y) = (strip(a), strip(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    if x == y {
        1.0
    } else {
        strsim::normalized_levenshtein(&x, &y)
    }
}

fn cache_paths(core: &Core) -> (std::path::PathBuf, std::path::PathBuf) {
    let d = core.paths.data.join("cache");
    (d.join("amll-am-index.jsonl"), d.join("amll-am-index.json"))
}

/// 本地缓存的索引；一天以前的先问一次 GitHub（带 ETag，没变就只回 304），问不到就用旧的
pub async fn index(core: &Core) -> Result<Vec<Entry>> {
    let (file, meta) = cache_paths(core);
    let m: Value = std::fs::read(&meta).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let fresh = m["at"].as_i64().is_some_and(|at| crate::util::now_ms() - at < FRESH_MS);
    if fresh && file.exists() {
        return Ok(parse_index(&std::fs::read_to_string(&file)?));
    }
    // 索引 4 MB 多：网慢时 30 秒下不完（M2 在虚拟机里碰到过，结果退到了 LRCLIB），给 3 分钟；真下不来 lookup 会按编号直接取
    let mut req = core.http().get(format!("{BASE}/index.jsonl")).header("User-Agent", super::super::ua()).timeout(std::time::Duration::from_secs(180));
    if let (Some(etag), true) = (m["etag"].as_str(), file.exists()) {
        req = req.header("If-None-Match", etag);
    }
    let r = req.send().await;
    std::fs::create_dir_all(file.parent().unwrap())?;
    match r {
        Ok(r) if r.status() == reqwest::StatusCode::NOT_MODIFIED => {
            std::fs::write(&meta, serde_json::json!({"etag": m["etag"], "at": crate::util::now_ms()}).to_string())?;
        }
        Ok(r) if r.status().is_success() => {
            let etag = r.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
            // 索引 4 MB 多（2026-11），留足以后长大的余地
            let body = String::from_utf8_lossy(&crate::net::read_body(r, 64 << 20).await?).into_owned();
            if parse_index(&body).is_empty() {
                bail!("AMLL 的索引读不出东西");
            }
            let tmp = file.with_extension("part");
            std::fs::write(&tmp, &body)?;
            std::fs::rename(&tmp, &file)?;
            std::fs::write(&meta, serde_json::json!({"etag": etag, "at": crate::util::now_ms()}).to_string())?;
        }
        Ok(r) if file.exists() => tracing::warn!("AMLL 索引更新不了（{}），用旧的", r.status()),
        Err(e) if file.exists() => tracing::warn!("AMLL 索引更新不了（{e}），用旧的"),
        Ok(r) => bail!("AMLL 的索引取不到：{}", r.status()),
        Err(e) => return Err(e.into()),
    }
    Ok(parse_index(&std::fs::read_to_string(&file)?))
}

/// 取一份歌词文件（`am-lyrics/<编号>.ttml`）；没有回 None
async fn fetch(core: &Core, id: &str) -> Result<Option<Lyrics>> {
    let r = core.http().get(format!("{BASE}/{id}.ttml")).header("User-Agent", super::super::ua()).timeout(std::time::Duration::from_secs(30)).send().await?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        bail!("AMLL 的歌词取不到：{}", r.status());
    }
    Ok(Some(ttml::parse(&String::from_utf8_lossy(&crate::net::read_body(r, 8 << 20).await?), Source::Amll)?))
}

/// 找这首歌的 AMLL 歌词；没有回 None。取到的歌名和要的对不上也当没有。
/// 索引取不到（第一次用、网又慢）时退一步：按 Apple Music 编号直接取那份文件（只认编号一样的，ISRC、歌名对的那两条路要索引），歌名照样核对
pub async fn lookup(core: &Core, q: &Query) -> Result<Option<Lyrics>> {
    let idx = match index(core).await {
        Ok(i) => Some(i),
        Err(e) => {
            tracing::warn!("AMLL 的索引取不到（{e:#}），按编号直接找");
            None
        }
    };
    let found = lookup_with(core, idx.as_deref(), q).await?;
    if found.is_none() && idx.is_none() {
        // 没有索引时只按编号找过，ISRC、歌名那两条路没走：不是「查了没有」，回错误（调用方记成这次的结果不全，过十分钟再认）
        bail!("AMLL 的索引这次没取到，只按编号找过");
    }
    Ok(found)
}

async fn lookup_with(core: &Core, idx: Option<&[Entry]>, q: &Query) -> Result<Option<Lyrics>> {
    let Some((id, check_title)) = pick(idx, q) else { return Ok(None) };
    let Some(ly) = fetch(core, &id).await? else { return Ok(None) };
    if check_title && !title_ok(&ly, q) {
        tracing::info!("AMLL 的 {id} 歌名是 {:?}，和要的「{}」对不上，不用", ly.titles, q.title);
        return Ok(None);
    }
    Ok(Some(ly))
}

/// 取哪份文件、取到以后要不要核对歌名。有索引：按索引对（按 ISRC 对上的不核对歌名，同一个录音，名字可能是别的地区的写法）；
/// 没有索引：只能按 Apple Music 编号直接取，要核对歌名（编号是纯数字才取，不拿别的东西拼网址）
pub fn pick(idx: Option<&[Entry]>, q: &Query) -> Option<(String, bool)> {
    match idx {
        Some(idx) => find_by(idx, q).map(|(e, key)| (e.id.clone(), key != Key::Isrc)),
        None => q.apple_id.as_deref().filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())).map(|id| (id.to_string(), true)),
    }
}

/// TTML 里记的歌名和要的像不像（没记歌名的不拦）
pub fn title_ok(ly: &Lyrics, q: &Query) -> bool {
    let want: Vec<&str> = std::iter::once(q.title.as_str()).chain(q.alt_titles.iter().map(String::as_str)).filter(|t| !t.trim().is_empty()).collect();
    ly.titles.is_empty() || ly.titles.iter().any(|t| want.iter().any(|w| sim(t, w) >= 0.6 || exact_title(t, w) >= 0.8))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDX: &str = r#"{"id":"1645308331","metadata":[["album",["祝福"]],["appleMusicId",["1645308331","1707581520"]],["artists",["YOASOBI"]],["isrc",["JPP302200613"]],["musicName",["祝福"]]]}
{"id":"535824738","metadata":[["appleMusicId",["535824738"]],["artists",["周杰伦"]],["isrc",["TWK970300503"]],["musicName",["晴天"]]]}
{"id":"535824738","metadata":[["appleMusicId",["535824738","1721464906"]],["artists",["周杰伦"]],["isrc",["TWK970300503"]],["musicName",["晴天"]]]}
{"id":"1190070744","metadata":[["appleMusicId",["1190070744"]],["artists",["邓紫棋"]],["musicName",["光年之外 (电影《太空旅客》主题曲)"]]]}
not json"#;

    #[test]
    fn finds_by_id_isrc_and_name() {
        let idx = parse_index(IDX);
        assert_eq!(idx.len(), 3, "同一个编号取最后一条，坏行跳过");
        let q = |id: Option<&str>, isrc: Option<&str>, t: &str, a: &str| Query { apple_id: id.map(str::to_string), isrc: isrc.map(str::to_string), title: t.into(), artist: a.into(), ..Default::default() };
        assert_eq!(find(&idx, &q(Some("1707581520"), None, "", "")).unwrap().id, "1645308331", "Shazam 给的是另一个发行的编号");
        assert_eq!(find(&idx, &q(Some("1721464906"), None, "", "")).unwrap().id, "535824738", "取的是最后一条");
        assert_eq!(find(&idx, &q(Some("999"), Some("jpp302200613"), "", "")).unwrap().id, "1645308331", "ISRC 不分大小写");
        assert_eq!(find(&idx, &q(None, None, "光年之外", "G.E.M. 邓紫棋")).map(|e| e.id.as_str()), Some("1190070744"), "括号里的不算");
        assert!(find(&idx, &q(None, None, "晴天", "五月天")).is_none(), "歌手对不上");
        assert!(find(&idx, &q(None, None, "晴天了", "周杰伦")).is_none(), "歌名要几乎一样");
    }

    #[test]
    fn pick_with_and_without_index() {
        let idx = parse_index(IDX);
        let q = Query { apple_id: Some("999".into()), isrc: Some("TWK970300503".into()), title: "Sunny Day".into(), ..Default::default() };
        assert_eq!(pick(Some(&idx), &q), Some(("535824738".into(), false)), "按 ISRC 对上的不核对歌名");
        assert_eq!(pick(Some(&idx), &Query { apple_id: Some("1707581520".into()), ..Default::default() }), Some(("1645308331".into(), true)));
        assert_eq!(pick(Some(&idx), &Query { apple_id: Some("999".into()), ..Default::default() }), None, "有索引时索引里没有就是没有");
        // 索引取不到：按编号直接取，要核对歌名
        assert_eq!(pick(None, &q), Some(("999".into(), true)));
        assert_eq!(pick(None, &Query { apple_id: Some("../x".into()), ..Default::default() }), None, "编号不是纯数字不取");
        assert_eq!(pick(None, &Query::default()), None);
    }

    #[test]
    fn title_check() {
        let ly = Lyrics { titles: vec!["我怀念的".into()], ..Default::default() };
        assert!(!title_ok(&ly, &Query { title: "咕叽咕叽".into(), ..Default::default() }));
        let ly = Lyrics { titles: vec!["光年之外".into()], ..Default::default() };
        assert!(title_ok(&ly, &Query { title: "光年之外 (电影《太空旅客》主题曲)".into(), ..Default::default() }));
        // iTunes 回的是英文名、Shazam 给的是原名
        let ly = Lyrics { titles: vec!["晴天".into()], ..Default::default() };
        assert!(title_ok(&ly, &Query { title: "Sunny Day".into(), alt_titles: vec!["晴天".into()], ..Default::default() }));
        assert!(find_by(&parse_index(IDX), &Query { isrc: Some("TWK970300503".into()), ..Default::default() }).unwrap().1 == Key::Isrc);
    }

    /// 联网测（设 CAPTAE_TEST_NET=1 才跑）：索引取不到时按编号直接取，歌名照样核对
    #[tokio::test]
    async fn live_without_index() {
        if std::env::var("CAPTAE_TEST_NET").is_err() {
            return eprintln!("skip: 设 CAPTAE_TEST_NET=1 才联网");
        }
        let d = tempfile::tempdir().unwrap();
        let paths = crate::Paths::portable(d.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
        let core = Core::open(crate::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let q = Query { apple_id: Some("535824738".into()), title: "晴天".into(), ..Default::default() };
        let ly = lookup_with(&core, None, &q).await.unwrap().expect("按编号取得到晴天");
        assert!(ly.timing >= crate::music::lyrics::Timing::Word && ly.lines.len() > 10, "{:?}", ly.timing);
        // 编号对、歌名对不上（索引里写错编号那种）：不用
        let wrong = Query { apple_id: Some("535824738".into()), title: "咕叽咕叽".into(), ..Default::default() };
        assert!(lookup_with(&core, None, &wrong).await.unwrap().is_none());
        // 没有这份文件
        assert!(lookup_with(&core, None, &Query { apple_id: Some("1".into()), title: "x".into(), ..Default::default() }).await.unwrap().is_none());
    }

    /// 真的索引（S1 存过一份，维护者本机才有）：测试歌曲按 Shazam 给的编号 + ISRC 能对上
    #[test]
    fn real_index() {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/apple-music/spikes/s1/amll/am-index.jsonl");
        let Ok(s) = std::fs::read_to_string(&f) else { return eprintln!("skip: 没有存下的索引") };
        let idx = parse_index(&s);
        assert!(idx.len() > 2000, "{}", idx.len());
        // S1：Shazam 认《告白气球》给的是 1721456393，AMLL 收的是 1118757877
        let e = find(&idx, &Query { apple_id: Some("1721456393".into()), ..Default::default() }).unwrap();
        assert!(e.apple_ids.contains(&"1118757877".to_string()) || e.id == "1721456393");
    }
}
