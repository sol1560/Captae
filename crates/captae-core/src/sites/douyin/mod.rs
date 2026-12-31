//! 抖音：视频、图集、分享短链、合集（`list.rs`，列出来让用户选）。作者主页读不了，`list.rs` 直接说清楚。
//!
//! yt-dlp 的抖音提取器只带视频编号去请求 `/aweme/v1/web/aweme/detail/`，抖音要网页自己算的签名参数，不带就回 403，
//! 模拟 Safari 时 504；cookies 多新、登没登录都一样（yt-dlp 源码里这里写着 TODO，2026-11-28 用 2026.11.23 实测）。
//! 所以抖音由这个模块读，分两层：
//!
//! - **取详情**（`detail.rs`）：拿到详情接口的回复。按这台机器上有什么依次试：桌面端的隐藏网页、
//!   附带的 deno 执行抖音网页自己的签名脚本再直接请求（`sign.rs`）、无界面浏览器（`webpage/cdp.rs`）
//! - **换算**（`convert.rs`）：回复换成 yt-dlp 的信息 JSON（视频）或图集。三种取法拿到的是同一个接口的回复，换算是同一份
//!
//! 直播间另有接口，不用这几种取法，在 `live.rs`。
//!
//! 一种取法都没有的机器（手机端；没有 deno 也没配浏览器的命令行）上不读，照旧交给 yt-dlp；短链要跟一次跳转才知道是不是直播间，是的话照样读（[`probe`]）。

pub mod convert;
pub mod crawler;
pub mod detail;
pub mod list;
pub mod live;
pub mod sign;

pub use convert::{to_gallery, to_info, usable};

use super::{Cx, Env, Site};
use crate::engine::ytdlp::{info_from_json, Probed};
use crate::errors::{self, ErrorCode, Failure};
use crate::tools::Toolbox;
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::time::Duration;

fn host_of(url: &str) -> Option<(String, url::Url)> {
    let u = url::Url::parse(url.trim()).ok()?;
    let h = u.host_str()?.to_ascii_lowercase();
    Some((h, u))
}

fn under(host: &str, d: &str) -> bool {
    host == d || host.ends_with(&format!(".{d}"))
}

/// 抖音的分享短链（`v.douyin.com/xxxx/`），要联网跟一次跳转才知道是哪个视频
pub fn is_short(url: &str) -> bool {
    host_of(url).is_some_and(|(h, _)| h == "v.douyin.com")
}

/// 是不是抖音的链接（视频、短链、个人主页里点开的都算）
pub fn is_douyin(url: &str) -> bool {
    host_of(url).is_some_and(|(h, _)| under(&h, "douyin.com") || under(&h, "iesdouyin.com"))
}

/// 链接里的视频编号：`douyin.com/video/<id>`、`iesdouyin.com/share/video/<id>`、`douyin.com/…?modal_id=<id>`（精选页、个人主页里点开的视频）。
/// 图集（`/note/`）、直播（`live.douyin.com`）、短链不算
pub fn video_id(url: &str) -> Option<String> {
    let (h, u) = host_of(url)?;
    if !(under(&h, "douyin.com") || under(&h, "iesdouyin.com")) || h == "live.douyin.com" || h == "v.douyin.com" {
        return None;
    }
    let digits = |s: &str| (s.len() >= 6 && s.chars().all(|c| c.is_ascii_digit())).then(|| s.to_string());
    let segs: Vec<&str> = u.path_segments().map(|s| s.filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    let from_path = match segs.as_slice() {
        ["video", id, ..] | ["share", "video", id, ..] => digits(id),
        _ => None,
    };
    from_path.or_else(|| u.query_pairs().find(|(k, _)| k == "modal_id").and_then(|(_, v)| digits(&v)))
}

/// 图集的编号：`douyin.com/note/<id>`、`iesdouyin.com/share/note/<id>`（2026-11-30，原来报「图片帖」，现在下成图集）
pub fn note_id(url: &str) -> Option<String> {
    let (h, u) = host_of(url)?;
    if !(under(&h, "douyin.com") || under(&h, "iesdouyin.com")) || h == "live.douyin.com" || h == "v.douyin.com" {
        return None;
    }
    let segs: Vec<&str> = u.path_segments().map(|s| s.filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    match segs.as_slice() {
        ["note", id, ..] | ["share", "note", id, ..] | ["share", "slides", id, ..] if id.len() >= 6 && id.chars().all(|c| c.is_ascii_digit()) => Some(id.to_string()),
        _ => None,
    }
}

/// 是抖音的视频、图集、短链、合集或作者主页（只看链接）
pub fn is_link(url: &str) -> bool {
    video_id(url).is_some() || note_id(url).is_some() || is_short(url) || list::List::of(url).is_some()
}

/// 这个链接由这里读：是抖音的视频、图集或短链，而且这台机器上有任何一种取详情的办法。
/// 下载前信息过期了要重新读时，yt-dlp 自己读不了，得从这里再读一次（`queue.rs` 下载那一步）
pub fn handles(tools: &Toolbox, url: &str) -> bool {
    is_link(url) && !detail::ways(tools).is_empty()
}

/// 短链跟一次跳转，返回落到的地址
async fn follow(http: &reqwest::Client, url: &str) -> Option<String> {
    let r = tokio::time::timeout(Duration::from_secs(15), http.get(url).send()).await.ok()?.ok()?;
    Some(r.url().to_string())
}

/// 读抖音的视频、图集。不是抖音的视频或图集（短链落到别处）、隐藏网页打不开时返回 None，照旧交给 yt-dlp
pub async fn probe(cx: &Cx<'_>, url: &str) -> Option<Result<Probed, Failure>> {
    let ways = detail::ways(cx.tools);
    if ways.is_empty() && !is_short(url) {
        return None;
    }
    let landed = if is_short(url) { follow(cx.http, url).await? } else { url.to_string() };
    // 短链落到直播间（App 里分享直播）。读直播间不用取详情的那几种办法，一种都没有的机器上也行
    if live::is_link(&landed) {
        return live::DouyinLive.probe(cx, &landed).await;
    }
    if ways.is_empty() {
        return None;
    }
    let (id, page, note) = match (video_id(&landed), note_id(&landed)) {
        (Some(id), _) => (id.clone(), format!("https://www.douyin.com/video/{id}"), false),
        (None, Some(id)) => (id.clone(), format!("https://www.douyin.com/note/{id}"), true),
        // 合集、作者主页（短链也常常落到这两种）
        _ => return list::probe(cx, &list::List::of(&landed)?).await,
    };
    let body = match detail::fetch(cx, &ways, &id, note).await {
        Ok(b) => b,
        Err(detail::Miss::NoReader) => return None,
        Err(detail::Miss::Failed(f)) => return Some(Err(f)),
    };
    let detail: Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(e) => return Some(Err(errors::by_code(ErrorCode::Unknown, &page, format!("douyin page: bad aweme detail JSON: {e}")))),
    };
    if let Some(g) = to_gallery(&detail, &page) {
        return Some(Ok(Probed::Gallery(g)));
    }
    Some(to_info(&detail, &page).map(|raw| Probed::Video { info: info_from_json(&raw), raw, playlist: list::mix_of(&detail), extra: vec![] }))
}

/// 抖音的站点模块
pub struct Douyin;

impl Site for Douyin {
    fn key(&self) -> &'static str {
        "douyin"
    }

    fn matches(&self, url: &str) -> bool {
        is_link(url)
    }

    fn env(&self) -> Env {
        Env::Script
    }

    fn probe<'a>(&'a self, cx: &'a Cx<'a>, url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>> {
        Box::pin(probe(cx, url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(video_id("https://www.douyin.com/video/7693510493986868901?previous_page=web_code_link").as_deref(), Some("7693510493986868901"));
        assert_eq!(video_id("https://www.iesdouyin.com/share/video/7704278089505695333/?region=CN").as_deref(), Some("7704278089505695333"));
        assert_eq!(video_id("https://www.douyin.com/jingxuan?modal_id=7693510493986868901").as_deref(), Some("7693510493986868901"));
        assert_eq!(video_id("https://www.douyin.com/user/MS4wLjABAAAA?modal_id=7693510493986868901").as_deref(), Some("7693510493986868901"));
        // 图集、直播、短链、别的网站：不算
        for u in ["https://www.douyin.com/note/7657170973843024753", "https://live.douyin.com/747833069881", "https://v.douyin.com/AbCd1234/", "https://www.tiktok.com/@a/video/7693510493986868901", "https://www.douyin.com/video/abc"] {
            assert_eq!(video_id(u), None, "{u}");
        }
        assert!(is_short("https://v.douyin.com/AbCd1234/") && !is_short("https://www.douyin.com/video/1"));
        // 视频、图集、短链都归这个模块；直播不归
        for u in ["https://www.douyin.com/video/7693510493986868901", "https://www.douyin.com/collection/7578784491183802387", "https://www.iesdouyin.com/share/note/7712525250918878464/", "https://v.douyin.com/AbCd1234/"] {
            assert!(is_link(u), "{u}");
        }
        assert!(!is_link("https://live.douyin.com/747833069881"));
    }

    /// 一种取详情的办法都没有（手机端）：不归这里读，照旧交给 yt-dlp
    #[test]
    fn no_way_means_not_handled() {
        let phone = Toolbox::default().with_runner(std::sync::Arc::new(crate::tools::InProcessRunner));
        assert!(detail::ways(&phone).is_empty());
        assert!(!handles(&phone, "https://www.douyin.com/video/7693510493986868901"));
    }
}
