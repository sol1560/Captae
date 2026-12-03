//! 哔哩哔哩：视频本身交给 yt-dlp 读，这里管分 P 的几样（FIXES 第 18 项）。
//!
//! - 链接里没写 `?p=` 的视频页：让 yt-dlp 把各 P 当列表列出来，等用户选（[`parts`]）；各 P 的名字、时长、封面从分 P 接口补上（[`name_parts`]）
//! - 写了 `?p=` 的：只读那一 P，再查一次一共几 P，界面上写「第 2 P，共 5 P」（[`set`]）
//!
//! 完整下载时按字节范围请求（`--http-chunk-size`）是下载参数，在 `engine/ytdlp.rs` 的 `download_args` 里，用这里的 [`is_link`] 认链接。

use super::{Cx, Login, Site};
use crate::engine::ytdlp::{default_entry_title, Probed};
use crate::errors::Failure;
use crate::model::{Entry, PlaylistRef};
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::time::Duration;

/// 哔哩哔哩的链接（`bilibili.com`、它的子域名、`b23.tv`）
pub fn is_link(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url.trim()) else { return false };
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    host == "bilibili.com" || host.ends_with(".bilibili.com") || host == "b23.tv"
}

/// B 站多 P 视频：链接里没写 `?p=` 时把各 P 都列出来让用户选（FIXES 第 18 项）；写了就只读那一 P
pub fn parts(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url.trim()) else { return false };
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    (host == "bilibili.com" || host.ends_with(".bilibili.com")) && u.path().starts_with("/video/") && !u.query_pairs().any(|(k, _)| k == "p")
}

/// B 站 `…/video/BV…?p=2`：这一 P 属于哪个分 P 视频（整套的地址就是去掉 p 参数）
pub fn set_of(url: &str) -> Option<PlaylistRef> {
    let mut u = url::Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    if !(host == "bilibili.com" || host.ends_with(".bilibili.com")) || !u.path().starts_with("/video/") {
        return None;
    }
    let p = u.query_pairs().find(|(k, _)| k == "p").map(|(_, v)| v.to_string())?;
    let index = p.parse::<u32>().ok()?;
    let id = u.path().trim_start_matches("/video/").trim_end_matches('/').to_string();
    let rest: Vec<(String, String)> = u.query_pairs().filter(|(k, _)| k != "p").map(|(k, v)| (k.to_string(), v.to_string())).collect();
    u.set_query(None);
    if !rest.is_empty() {
        u.query_pairs_mut().extend_pairs(rest);
    }
    Some(PlaylistRef { id, url: u.to_string(), count: None, index: Some(index) })
}

/// B 站写了 `?p=` 的链接：再读一次分 P 列表，知道一共几 P（界面上写「第 2 P，共 5 P」，可以去选别的）。
/// 只有 1 P 的（分享链接常带 `?p=1`）不算分 P 视频；列表读不到时照旧，只是不写共几 P
pub async fn set(http: &reqwest::Client, url: &str) -> Option<PlaylistRef> {
    let mut set = set_of(url)?;
    let api = format!("https://api.bilibili.com/x/player/pagelist?bvid={}", set.id);
    let v: Option<Value> = async { http.get(&api).timeout(Duration::from_secs(10)).send().await.ok()?.json::<Value>().await.ok() }.await;
    set.count = v.as_ref().and_then(pagelist_count);
    (set.count != Some(1)).then_some(set)
}

/// B 站分 P 列表接口（`x/player/pagelist`）回来的 JSON → 一共几 P
pub fn pagelist_count(v: &Value) -> Option<u32> {
    if v.get("code").and_then(Value::as_i64).unwrap_or(0) != 0 {
        return None;
    }
    let n = v.get("data")?.as_array()?.len() as u32;
    (n > 0).then_some(n)
}

/// 分 P 列表里各条的名字、时长、封面：从分 P 接口补上（yt-dlp 只给「第 n 个」）
pub async fn name_parts(http: &reqwest::Client, url: &str, entries: &mut [Entry]) {
    let Some(bv) = url::Url::parse(url).ok().and_then(|u| u.path_segments().and_then(|mut s| s.nth(1).map(str::to_string))) else { return };
    let api = format!("https://api.bilibili.com/x/player/pagelist?bvid={bv}");
    let pages: Option<Vec<Value>> = async { http.get(&api).timeout(Duration::from_secs(10)).send().await.ok()?.json::<Value>().await.ok()?.get("data")?.as_array().cloned() }.await;
    for e in entries.iter_mut() {
        let p = pages.as_ref().and_then(|ps| ps.iter().find(|x| x.get("page").and_then(Value::as_u64) == Some(e.n as u64)));
        let part = p.and_then(|x| x.get("part")).and_then(Value::as_str).filter(|s| !s.is_empty());
        e.title = match part {
            Some(t) => format!("P{} {t}", e.n),
            None if e.title == default_entry_title(e.n) => format!("P{}", e.n),
            None => e.title.clone(),
        };
        if e.dur.is_none() {
            e.dur = p.and_then(|x| x.get("duration")).and_then(Value::as_f64);
        }
        if e.thumb.is_none() {
            e.thumb = p.and_then(|x| x.get("first_frame")).and_then(Value::as_str).map(str::to_string);
        }
    }
}

/// 哔哩哔哩的站点模块：自己不读（交给 yt-dlp），只在 yt-dlp 前后补上分 P 的几样
pub struct Bilibili;

impl Site for Bilibili {
    fn key(&self) -> &'static str {
        "bilibili"
    }

    fn matches(&self, url: &str) -> bool {
        is_link(url)
    }

    fn login(&self) -> Login {
        Login::Optional
    }

    fn probe<'a>(&'a self, _cx: &'a Cx<'a>, _url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>> {
        Box::pin(async { None })
    }

    fn keeps_playlist(&self, url: &str) -> bool {
        parts(url)
    }

    fn playlist_of<'a>(&'a self, http: &'a reqwest::Client, url: &'a str) -> BoxFuture<'a, Option<PlaylistRef>> {
        Box::pin(set(http, url))
    }

    fn name_entries<'a>(&'a self, http: &'a reqwest::Client, url: &'a str, entries: &'a mut [Entry]) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if parts(url) {
                name_parts(http, url, entries).await;
            }
        })
    }
}
