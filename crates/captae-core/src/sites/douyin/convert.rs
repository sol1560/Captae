//! 抖音：把详情接口的回复换算成 Captae 用的样子（「换算」这一层；回复怎么取到见 `detail.rs`）。
//!
//! 网页自己请求到的详情（`/aweme/v1/web/aweme/detail/`）里有各档清晰度的 mp4 直链（不带 Referer 也能下）：
//! - 视频换成 yt-dlp 的信息 JSON（[`to_info`]，格式表照 yt-dlp `_parse_aweme_video_app` 的做法），后面选清晰度、下载、转格式、入库都照旧走 `--load-info-json`
//! - 图集换成 [`Gallery`](crate::engine::gallery::Gallery)（[`to_gallery`]）
//! - [`usable`] 判断取到的一份回复能不能用
//!
//! 这一层不联网，三种取法（隐藏网页、deno 签名、无界面浏览器）拿到的是同一个接口的回复，换算是同一份。

use super::{note_id, video_id};
use crate::errors::{self, ErrorCode, Failure};
use serde_json::{json, Map, Value};

/// 标题最多多少个字（和 yt-dlp 一样；完整的文字放在简介里）
const TITLE_CHARS: usize = 72;

/// 网页接住的这份详情能不能用：有视频的，或者明说了视频没了的（status_code 0、aweme_detail 是 null）。
/// 被拦下的（「Blocked by ArgusSecurityPlugin Sign Invalid」）、空的、别的错误都不能用
pub fn usable(body: &str) -> bool {
    let t = body.trim_start();
    if !t.starts_with('{') {
        return false;
    }
    let Ok(v) = serde_json::from_str::<Value>(t) else { return false };
    v.get("aweme_detail").is_some_and(Value::is_object) || (v.get("status_code").and_then(Value::as_i64) == Some(0) && v.get("aweme_detail").is_some_and(Value::is_null) && v.get("filter_detail").is_some())
}

fn s<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(v, |v, k| v.get(*k))?.as_str().filter(|s| !s.is_empty())
}

fn n(v: &Value, path: &[&str]) -> Option<i64> {
    let x = path.iter().try_fold(v, |v, k| v.get(*k))?;
    x.as_i64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))
}

/// 一组镜像地址里挑一个：先用 CDN 的，`www.douyin.com/aweme/v1/play/` 那种接口地址放最后（yt-dlp 说接口下载可能被拦）
fn pick_url(list: &Value) -> Option<String> {
    let urls: Vec<&str> = list.as_array()?.iter().filter_map(Value::as_str).filter(|u| u.starts_with("http")).collect();
    urls.iter().find(|u| !u.contains("aweme/v1")).or(urls.first()).map(|u| u.to_string())
}

/// 标题：简介从第一个话题（#…）或 @人 处截断，太长再截；截完是空的就用原文，原文也是空的用视频编号。
/// 话题常紧挨着前文（「撞个满怀。#虎扑俯卧撑」）；前面紧挨着英文字母、数字的 # 和 @ 不算（「C#」、邮箱）
pub(super) fn title_of(desc: &str, id: &str) -> String {
    let mut prev: Option<char> = None;
    let mut cut = desc.len();
    for (i, c) in desc.char_indices() {
        if (c == '#' || c == '@') && !prev.is_some_and(|p| p.is_ascii_alphanumeric()) {
            cut = i;
            break;
        }
        prev = Some(c);
    }
    let t = desc[..cut].split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim();
    let t = if t.is_empty() { desc.trim() } else { t };
    let t = if t.is_empty() { id } else { t };
    if t.chars().count() > TITLE_CHARS {
        format!("{}...", t.chars().take(TITLE_CHARS - 3).collect::<String>())
    } else {
        t.to_string()
    }
}

/// 攒格式表：同一个地址（url_key）只要一次
struct Formats {
    list: Vec<Value>,
    keys: Vec<String>,
    headers: Value,
}

impl Formats {
    /// `silent`：只有画面的（见 [`to_info`] 里说的 `format: "dash"`）
    fn add(&mut self, id: String, addr: &Value, h265: bool, silent: bool, tbr: Option<f64>, fps: Option<i64>) {
        let key = s(addr, &["url_key"]).map(str::to_string).unwrap_or_else(|| id.clone());
        if key.contains("bytevc2") || self.keys.contains(&key) {
            return;
        }
        let Some(url) = addr.get("url_list").and_then(pick_url) else { return };
        self.keys.push(key);
        let mut f = Map::new();
        f.insert("format_id".into(), json!(id));
        f.insert("url".into(), json!(url));
        f.insert("ext".into(), json!("mp4"));
        f.insert("protocol".into(), json!("https"));
        f.insert("vcodec".into(), json!(if h265 { "h265" } else { "h264" }));
        f.insert("acodec".into(), json!(if silent { "none" } else { "aac" }));
        f.insert("http_headers".into(), self.headers.clone());
        for (k, x) in [("width", n(addr, &["width"])), ("height", n(addr, &["height"])), ("filesize", n(addr, &["data_size"])), ("fps", fps)] {
            if let Some(x) = x.filter(|x| *x > 0) {
                f.insert(k.into(), json!(x));
            }
        }
        if let Some(t) = tbr.filter(|t| *t > 0.0) {
            f.insert("tbr".into(), json!(t));
        }
        self.list.push(Value::Object(f));
    }

    /// 单独的声音（`bit_rate_audio` 的一项）：地址在 `audio_meta.url_list` 里，是 `main_url` / `backup_url` / `fallback_url` 三个字段，不是数组
    fn add_audio(&mut self, i: usize, a: &Value) {
        let Some(m) = a.get("audio_meta") else { return };
        let urls: Vec<Value> = ["main_url", "backup_url", "fallback_url"].iter().filter_map(|k| m.get("url_list")?.get(*k)).cloned().collect();
        let Some(url) = pick_url(&Value::Array(urls)) else { return };
        let mut f = Map::new();
        f.insert("format_id".into(), json!(format!("audio_{i}")));
        f.insert("url".into(), json!(url));
        f.insert("ext".into(), json!("m4a"));
        f.insert("protocol".into(), json!("https"));
        f.insert("vcodec".into(), json!("none"));
        f.insert("acodec".into(), json!("aac"));
        f.insert("http_headers".into(), self.headers.clone());
        if let Some(x) = n(m, &["size"]).filter(|x| *x > 0) {
            f.insert("filesize".into(), json!(x));
        }
        if let Some(x) = n(m, &["bitrate"]).filter(|x| *x > 0) {
            f.insert("abr".into(), json!(x as f64 / 1000.0));
            f.insert("tbr".into(), json!(x as f64 / 1000.0));
        }
        self.list.push(Value::Object(f));
    }
}

/// 只有画面的格式（一分钟以上的视频，抖音每档再给一份画面和声音分开的）：带声音的里有一样清晰或者更清晰的就不要。
/// 剩下的（只有分开的那份才有的清晰度）留着，和单独的声音合在一起。单独的声音有就一直留着，「只要声音」时只下它，不用下整个视频；
/// 下视频时选中的那一档自己带声音的话，yt-dlp 不会再配它。
///
/// 和去掉低码率 h265（[`drop_weak_h265`]）的先后有讲究：没声音可配的、带声音的 h264 已经够清晰的，先去掉，免得反正不要的把 h265 比下去；
/// 再去掉低码率的 h265，免得反正不要的 4K 把分开的 1080p 比下去；剩下带声音的里有够清晰的，只有画面的才算多余
fn drop_silent(mut list: Vec<Value>) -> Vec<Value> {
    let is = |f: &Value, k: &str, v: &str| f.get(k).and_then(Value::as_str) == Some(v);
    let side = |f: &Value| n(f, &["width"]).unwrap_or(0).min(n(f, &["height"]).unwrap_or(0));
    let muxed = |f: &Value| !is(f, "vcodec", "none") && !is(f, "acodec", "none");
    if list.iter().any(muxed) && !list.iter().any(|f| is(f, "vcodec", "none")) {
        list.retain(muxed);
    }
    let best = |list: &[Value], h264: bool| list.iter().filter(|f| muxed(f) && (!h264 || is(f, "vcodec", "h264"))).map(side).max();
    let h = best(&list, true);
    list.retain(|f| !is(f, "acodec", "none") || h.map_or(true, |b| side(f) > b));
    let mut list = drop_weak_h265(list);
    let b = best(&list, false);
    list.retain(|f| !is(f, "acodec", "none") || b.map_or(true, |b| side(f) > b));
    list
}

/// 去掉码率比最好的 h264 还低的 h265。抖音给的 2160p、1440p 多半是低码率的 h265（`adapt_lowest_4_1`：4K 只有 2.4 Mbps，
/// 1080p 的 h264 有 5.8 Mbps，2026-11-28 实测），清晰度菜单把它们排在最前面；存成 MP4 时下载又优先选 h264（`ytdlp::download_args` 的 -S），
/// 选了「2160p」下到的是 1080p，菜单上写的大小也对不上。没有 h264 时 h265 全留着；码率更高的 h265 照留
fn drop_weak_h265(list: Vec<Value>) -> Vec<Value> {
    let tbr = |f: &Value| f.get("tbr").and_then(Value::as_f64).unwrap_or(0.0);
    let h264 = |f: &Value| f.get("vcodec").and_then(Value::as_str) == Some("h264");
    let Some(best) = list.iter().filter(|f| h264(f)).map(tbr).reduce(f64::max) else { return list };
    let audio = |f: &Value| f.get("vcodec").and_then(Value::as_str) == Some("none");
    list.into_iter().filter(|f| h264(f) || audio(f) || tbr(f) > best).collect()
}

/// 图集里一张图的地址：`url_list` 里挑 JPEG 那一档（同一张图有 webp、jpeg 几个地址，「照片」、剪辑软件都认 JPEG）；
/// `download_url_list` 带水印，不要
fn image_url(img: &Value) -> Option<String> {
    let list: Vec<&str> = img.get("url_list")?.as_array()?.iter().filter_map(Value::as_str).filter(|u| u.starts_with("http")).collect();
    list.iter().find(|u| u.split('?').next().is_some_and(|p| p.contains("jpeg") || p.ends_with(".jpg"))).or(list.first()).map(|u| u.to_string())
}

/// 网页的详情是图集（`images` 不空）时 → 图集：每张取 JPEG；实况图的小视频在 `images[i].video.play_addr`
pub fn to_gallery(detail: &Value, page: &str) -> Option<crate::engine::gallery::Gallery> {
    use crate::engine::gallery::{Gallery, Item};
    let a = detail.get("aweme_detail").filter(|a| a.is_object())?;
    let imgs = a.get("images").and_then(Value::as_array).filter(|v| !v.is_empty())?;
    let items: Vec<Item> = imgs
        .iter()
        .filter_map(|img| {
            let url = image_url(img)?;
            let live = img.get("video").and_then(|v| v.get("play_addr")).and_then(|p| p.get("url_list")).and_then(pick_url);
            Some(Item { url, alt: None, live })
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    let id = s(a, &["aweme_id"]).map(str::to_string).or_else(|| note_id(page)).unwrap_or_default();
    Some(Gallery {
        title: title_of(s(a, &["desc"]).unwrap_or(""), &id),
        author: s(a, &["author", "nickname"]).map(str::to_string),
        page: page.to_string(),
        site: "抖音".into(),
        referer: "https://www.douyin.com/".into(),
        items,
    })
}

/// 网页的详情 → yt-dlp 的信息 JSON（`--load-info-json` 用）。格式表照 yt-dlp `_parse_aweme_video_app`：
/// - 每档 `bit_rate` 一个格式，`is_h265` / `is_bytevc1` 是 h265，字节自家的 bytevc2（h266）放不了，不要
/// - `download_addr` 带水印（还是 720×720 的方块），不要；`play_addr` 和某一档重复，只有没有 `bit_rate` 时才用
/// - `format` 是 `mp4` 的带声音；是 `dash` 的只有画面，声音单独在 `bit_rate_audio` 里（2026-12-29 实测，一分钟以上的视频才有，
///   `gear_name` 和带声音的那份一样）。带声音的够清晰就不要它们（见 [`drop_silent`]）
/// - 码率比最好的 h264 还低的 h265 不要（见 [`drop_weak_h265`]）
pub fn to_info(detail: &Value, page: &str) -> Result<Value, Failure> {
    let Some(a) = detail.get("aweme_detail").filter(|a| a.is_object()) else {
        let why = s(detail, &["filter_detail", "detail_msg"]).or_else(|| s(detail, &["filter_detail", "filter_reason"])).unwrap_or("aweme_detail is null");
        return Err(errors::by_code(ErrorCode::Unavailable, page, format!("douyin page: {why}: {page}")));
    };
    let id = s(a, &["aweme_id"]).map(str::to_string).or_else(|| video_id(page)).unwrap_or_default();
    if a.get("images").and_then(Value::as_array).is_some_and(|v| !v.is_empty()) {
        return Err(errors::image_post(format!("douyin page: image post {id}: {page}")));
    }
    let v = a.get("video").cloned().unwrap_or(Value::Null);
    // 只带来源；User-Agent 交给 yt-dlp（带登录状态时它按 --impersonate / --user-agent 定，写死在这里会和模拟的浏览器对不上）
    let headers = json!({"Referer": "https://www.douyin.com/"});
    let mut t = Formats { list: vec![], keys: vec![], headers };
    let is_h265 = |b: &Value| n(b, &["is_h265"]).unwrap_or(0) != 0 || n(b, &["is_bytevc1"]).unwrap_or(0) != 0;
    for b in v.get("bit_rate").and_then(Value::as_array).into_iter().flatten() {
        let Some(addr) = b.get("play_addr") else { continue };
        let fid = s(b, &["gear_name"]).map(str::to_string).unwrap_or_else(|| format!("br{}", n(b, &["bit_rate"]).unwrap_or(0)));
        let silent = s(b, &["format"]) == Some("dash");
        let fid = if silent { format!("{fid}_dash") } else { fid };
        t.add(fid, addr, is_h265(b), silent, n(b, &["bit_rate"]).map(|x| x as f64 / 1000.0), n(b, &["FPS"]));
    }
    if t.list.is_empty() {
        if let Some(addr) = v.get("play_addr") {
            t.add("play_addr".into(), addr, is_h265(&v), false, None, None);
        }
    }
    if !t.list.is_empty() {
        for (i, x) in v.get("bit_rate_audio").and_then(Value::as_array).into_iter().flatten().enumerate() {
            t.add_audio(i, x);
        }
    }
    let formats = drop_silent(t.list);
    if formats.is_empty() {
        return Err(errors::by_code(ErrorCode::NoMedia, page, format!("douyin page: no playable address in aweme detail: {page}")));
    }
    let desc = s(a, &["desc"]).unwrap_or("");
    let nickname = s(a, &["author", "nickname"]);
    let sec_uid = s(a, &["author", "sec_uid"]);
    let cover = ["origin_cover", "cover"].iter().find_map(|k| v.get(*k).and_then(|c| c.get("url_list")).and_then(pick_url));
    let mut info = Map::new();
    info.insert("_type".into(), json!("video"));
    info.insert("id".into(), json!(id));
    info.insert("title".into(), json!(title_of(desc, &id)));
    info.insert("description".into(), json!(desc));
    info.insert("webpage_url".into(), json!(format!("https://www.douyin.com/video/{id}")));
    info.insert("original_url".into(), json!(page));
    info.insert("webpage_url_domain".into(), json!("douyin.com"));
    info.insert("extractor".into(), json!("Douyin"));
    info.insert("extractor_key".into(), json!("Douyin"));
    info.insert("ext".into(), json!("mp4"));
    info.insert("epoch".into(), json!(crate::util::now_ms() / 1000));
    let opt = [
        ("timestamp", n(a, &["create_time"]).map(|x| json!(x))),
        ("duration", n(&v, &["duration"]).filter(|d| *d > 0).map(|d| json!(d as f64 / 1000.0))),
        ("uploader", nickname.map(|x| json!(x))),
        ("channel", nickname.map(|x| json!(x))),
        ("uploader_id", s(a, &["author", "unique_id"]).or_else(|| s(a, &["author", "uid"])).map(|x| json!(x))),
        ("channel_id", sec_uid.map(|x| json!(x))),
        ("uploader_url", sec_uid.map(|x| json!(format!("https://www.douyin.com/user/{x}")))),
        ("thumbnail", cover.map(|x| json!(x))),
        ("width", n(&v, &["play_addr", "width"]).filter(|x| *x > 0).map(|x| json!(x))),
        ("height", n(&v, &["play_addr", "height"]).filter(|x| *x > 0).map(|x| json!(x))),
        ("like_count", n(a, &["statistics", "digg_count"]).map(|x| json!(x))),
        ("comment_count", n(a, &["statistics", "comment_count"]).map(|x| json!(x))),
        ("repost_count", n(a, &["statistics", "share_count"]).map(|x| json!(x))),
    ];
    for (k, x) in opt {
        if let Some(x) = x {
            info.insert(k.into(), x);
        }
    }
    info.insert("formats".into(), Value::Array(formats));
    Ok(Value::Object(info))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ytdlp::info_from_json;

    #[test]
    fn titles() {
        assert_eq!(title_of("熟悉的飞车BGM配俯卧撑，青春和力量撞个满怀。#虎扑俯卧撑 #徒手健身 @东风奕派 #奕派M8", "1"), "熟悉的飞车BGM配俯卧撑，青春和力量撞个满怀。");
        assert_eq!(title_of("#只有话题 #没有正文", "1"), "#只有话题 #没有正文");
        // 紧挨着英文字母、数字的 # @ 不是话题
        assert_eq!(title_of("三天学会C#编程 写信给a@b.com #编程", "1"), "三天学会C#编程 写信给a@b.com");
        assert_eq!(title_of("", "7693510493986868901"), "7693510493986868901");
        let long = "长".repeat(100);
        assert_eq!(title_of(&long, "1").chars().count(), TITLE_CHARS);
    }

    #[test]
    fn usable_bodies() {
        assert!(usable(r#"{"aweme_detail":{"aweme_id":"1"},"status_code":0}"#));
        assert!(usable(r#"{"aweme_detail":null,"filter_detail":{"detail_msg":"作品已失效"},"status_code":0}"#));
        assert!(!usable("Blocked by ArgusSecurityPlugin Sign Invalid"));
        assert!(!usable(""));
        assert!(!usable(r#"{"status_code":8,"status_msg":"x"}"#));
    }

    /// 2026-11-28 抖音网页里接住的详情（7693510493986868901，横屏 1080p），只留下用得到的字段、地址缩短
    fn sample() -> Value {
        let addr = |key: &str, w: i64, h: i64, size: i64| json!({"url_key": key, "width": w, "height": h, "data_size": size, "url_list": [format!("https://v5-hl-mly-ov.zjcdn.com/{key}/"), format!("https://v3-dy-o.zjcdn.com/{key}/"), format!("https://www.douyin.com/aweme/v1/play/?video_id={key}")]});
        let br = |gear: &str, h265: i64, key: &str, w: i64, h: i64, size: i64, rate: i64, fps: i64| json!({"gear_name": gear, "is_h265": h265, "is_bytevc1": h265, "format": "mp4", "FPS": fps, "bit_rate": rate, "play_addr": addr(key, w, h, size)});
        json!({"status_code": 0, "aweme_detail": {
            "aweme_id": "7693510493986868901", "aweme_type": 0, "images": null, "create_time": 1791285000,
            "desc": "熟悉的飞车BGM配俯卧撑，青春和力量撞个满怀。#虎扑俯卧撑 #徒手健身 @东风奕派",
            "author": {"nickname": "某位作者", "uid": "100000000000001", "unique_id": "author_1", "sec_uid": "MS4wLjABAAAAexample"},
            "statistics": {"digg_count": 218016, "comment_count": 8766, "share_count": 70630},
            "video": {
                "duration": 12967, "width": 3840, "height": 2160, "has_watermark": true, "is_h265": 0,
                "cover": {"url_list": ["https://p3-pc-sign.douyinpic.com/cover.jpeg"]},
                "origin_cover": {"url_list": ["https://p3-pc-sign.douyinpic.com/origin.jpeg"]},
                "play_addr": addr("v28_h264_1080p_5801956", 1920, 1080, 9404247),
                "download_addr": addr("v28_watermark", 720, 720, 3971753),
                "bit_rate": [
                    br("normal_1080_0", 0, "v28_h264_1080p_5801956", 1920, 1080, 9404247, 5801956, 60),
                    br("normal_720_0", 0, "v28_h264_720p_3109908", 1280, 720, 5040773, 3109908, 60),
                    br("adapt_lowest_4_1", 1, "v28_bytevc1_4k_2396617", 3840, 2160, 3884618, 2396617, 60),
                    br("normal_540_0", 0, "v28_h264_540p_1271032", 1024, 576, 2065427, 1271032, 30),
                    br("vvc_1080", 1, "v28_bytevc2_1080p_1", 1920, 1080, 1, 1, 30),
                    br("dup_1080", 0, "v28_h264_1080p_5801956", 1920, 1080, 9404247, 5801956, 60)
                ]
            }
        }})
    }

    #[test]
    fn info_json() {
        let v = to_info(&sample(), "https://www.douyin.com/video/7693510493986868901").unwrap();
        assert_eq!(v["id"], "7693510493986868901");
        assert_eq!(v["title"], "熟悉的飞车BGM配俯卧撑，青春和力量撞个满怀。");
        assert!(v["description"].as_str().unwrap().contains("#虎扑俯卧撑"));
        assert_eq!(v["duration"], 12.967);
        assert_eq!(v["uploader"], "某位作者");
        assert_eq!(v["thumbnail"], "https://p3-pc-sign.douyinpic.com/origin.jpeg");
        assert_eq!((v["width"].as_i64(), v["height"].as_i64()), (Some(1920), Some(1080)));
        let f = v["formats"].as_array().unwrap();
        let ids: Vec<&str> = f.iter().map(|x| x["format_id"].as_str().unwrap()).collect();
        // bytevc2 不要、重复的不要、带水印的 download_addr 不要、码率比 1080p h264 低的 4K h265 不要
        assert_eq!(ids, ["normal_1080_0", "normal_720_0", "normal_540_0"]);
        assert!(f.iter().all(|x| x["vcodec"] == "h264"));
        assert_eq!(f[0]["acodec"], "aac");
        assert_eq!(f[0]["url"], "https://v5-hl-mly-ov.zjcdn.com/v28_h264_1080p_5801956/");
        assert_eq!(f[0]["filesize"], 9404247);
        assert_eq!(f[0]["tbr"], 5801.956);
        assert_eq!(f[0]["http_headers"]["Referer"], "https://www.douyin.com/");
        // Captae 自己的格式表、清晰度菜单照 yt-dlp 的结果算
        let info = info_from_json(&v);
        assert_eq!(info.title.as_deref(), Some("熟悉的飞车BGM配俯卧撑，青春和力量撞个满怀。"));
        let p = crate::probe::from_ytdlp(&v);
        assert_eq!(p.qualities.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(), ["1080p", "720p", "576p"]);
        assert_eq!(p.site.as_deref(), Some("Douyin"));
    }

    /// 一分钟以上的视频：每档还有一份只有画面的（`format: "dash"`，档名一样），声音单独给。2026-12-29 从 7715432269393147579 的详情里照着写的
    #[test]
    fn silent_dash() {
        let br = |gear: &str, format: &str, w: i64, h: i64, rate: i64| json!({"gear_name": gear, "is_h265": 0, "format": format, "bit_rate": rate,
            "play_addr": {"url_key": format!("k_{format}_{h}"), "width": w, "height": h, "data_size": rate * 10, "url_list": [format!("https://v3-dy-o.zjcdn.com/{format}/{h}/")]}});
        let mut d = sample();
        d["aweme_detail"]["video"]["bit_rate_audio"] = json!([{"audio_meta": {"bitrate": 49131, "size": 671370, "format": "dash", "media_type": "audio",
            "url_list": {"main_url": "https://v5-dy-o.zjcdn.com/a/", "backup_url": "https://v3-dy-o.zjcdn.com/a/", "fallback_url": "https://www.douyin.com/aweme/v1/play/?a=1"}}}]);
        let ids = |d: &Value| to_info(d, "https://www.douyin.com/video/1234567").unwrap()["formats"].as_array().unwrap().iter()
            .map(|f| format!("{} {} {}", f["format_id"].as_str().unwrap(), f["vcodec"].as_str().unwrap(), f["acodec"].as_str().unwrap())).collect::<Vec<_>>();
        // 同样清晰的有带声音的：只有画面的不要；单独的声音留着给「只要声音」用
        d["aweme_detail"]["video"]["bit_rate"] = json!([br("normal_1080_0", "dash", 1080, 1920, 1601), br("normal_1080_0", "mp4", 1080, 1920, 1658), br("low_720_0", "dash", 720, 1280, 1075)]);
        assert_eq!(ids(&d), ["normal_1080_0 h264 aac", "audio_0 none aac"]);
        // 「只要声音」的大小按单独的声音算，1080p 的大小不加上它
        let p = crate::probe::from_ytdlp(&to_info(&d, "https://www.douyin.com/video/1234567").unwrap());
        assert_eq!((p.audio, p.qualities[0].bytes), (Some(671370), Some(16580)));
        // 1080p 只有分开的那份：留着，配单独的声音（yt-dlp 合起来），720p 的分开那份照样不要
        d["aweme_detail"]["video"]["bit_rate"] = json!([br("normal_1080_0", "dash", 1080, 1920, 1601), br("low_720_0", "dash", 720, 1280, 1075), br("normal_720_0", "mp4", 720, 1280, 1224)]);
        assert_eq!(ids(&d), ["normal_1080_0_dash h264 none", "normal_720_0 h264 aac", "audio_0 none aac"]);
        let v = to_info(&d, "https://www.douyin.com/video/1234567").unwrap();
        assert_eq!(v["formats"][2]["url"], "https://v5-dy-o.zjcdn.com/a/");
        // 没给单独的声音：不拿没声音的去顶更清晰的
        let audio = d["aweme_detail"]["video"]["bit_rate_audio"].take();
        assert_eq!(ids(&d), ["normal_720_0 h264 aac"]);
        // 只有画面的 h264 没声音可配：不能把带声音的 h265 比下去
        let h265 = |mut f: Value| { f["is_h265"] = json!(1); f };
        d["aweme_detail"]["video"]["bit_rate"] = json!([br("normal_1080_0", "dash", 1080, 1920, 1601), h265(br("adapt_720_0", "mp4", 720, 1280, 700))]);
        assert_eq!(ids(&d), ["adapt_720_0 h265 aac"]);
        // 有声音可配、但反正不要的（带声音的一样清晰）：也不能把码率比带声音的 h264 高的 h265 比下去
        d["aweme_detail"]["video"]["bit_rate_audio"] = audio;
        d["aweme_detail"]["video"]["bit_rate"] = json!([h265(br("adapt_4", "mp4", 2160, 3840, 1000)), br("normal_1080_0", "dash", 1080, 1920, 1601), br("normal_1080_0", "mp4", 1080, 1920, 900)]);
        assert_eq!(ids(&d), ["adapt_4 h265 aac", "normal_1080_0 h264 aac", "audio_0 none aac"]);
        // 带声音的只有低码率的 h265 4K：照样不能把分开的 h264 1080p 比下去
        d["aweme_detail"]["video"]["bit_rate"] = json!([h265(br("adapt_lowest_4_1", "mp4", 2160, 3840, 1000)), br("normal_1080_0", "dash", 1080, 1920, 1601)]);
        assert_eq!(ids(&d), ["normal_1080_0_dash h264 none", "audio_0 none aac"]);
        // 分开的那份是低码率的 h265，去掉
        d["aweme_detail"]["video"]["bit_rate"] = json!([h265(br("adapt_lowest_4_1", "dash", 2160, 3840, 1000)), br("normal_1080_0", "mp4", 1080, 1920, 1658)]);
        assert_eq!(ids(&d), ["normal_1080_0 h264 aac", "audio_0 none aac"]);
        // 低码率的 h265 4K 反正不要，不能拿它当理由丢掉分开的 1080p
        d["aweme_detail"]["video"]["bit_rate"] = json!([h265(br("adapt_lowest_4_1", "mp4", 2160, 3840, 1000)), br("normal_1080_0", "dash", 1080, 1920, 1601), br("normal_720_0", "mp4", 720, 1280, 1724)]);
        assert_eq!(ids(&d), ["normal_1080_0_dash h264 none", "normal_720_0 h264 aac", "audio_0 none aac"]);
    }

    #[test]
    fn strong_h265_stays() {
        let f = |id: &str, codec: &str, tbr: f64| json!({"format_id": id, "vcodec": codec, "tbr": tbr});
        let ids = |v: Vec<Value>| v.iter().map(|x| x["format_id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        // 码率比 h264 高的 h265 4K 照留，低的不要
        assert_eq!(ids(drop_weak_h265(vec![f("4k", "h265", 9000.0), f("1080", "h264", 5800.0), f("1440", "h265", 1400.0)])), ["4k", "1080"]);
        // 没有 h264：h265 全留着
        assert_eq!(ids(drop_weak_h265(vec![f("4k", "h265", 2400.0), f("1080", "h265", 600.0)])), ["4k", "1080"]);
    }

    /// 图集：每张挑 JPEG 那一档、不要带水印的；实况的视频；图集链接认得出
    #[test]
    fn image_post_to_gallery() {
        let mut d = sample();
        d["aweme_detail"]["desc"] = json!("秋天的公园 #旅行");
        d["aweme_detail"]["author"] = json!({"nickname": "小明"});
        d["aweme_detail"]["images"] = json!([
            {"url_list": ["https://p3-sign.douyinpic.com/tos/a~tplv-dy-aweme-images:q75.webp?x=1", "https://p3-sign.douyinpic.com/tos/a~tplv-dy-aweme-images:q75.jpeg?x=1"],
             "download_url_list": ["https://p3/watermark.jpeg"]},
            {"url_list": ["https://p9-sign.douyinpic.com/tos/b.jpeg"], "video": {"play_addr": {"url_list": ["https://www.douyin.com/aweme/v1/play/?video_id=1", "https://v3-web.douyinvod.com/live.mp4"]}}},
            {"url_list": []}
        ]);
        let g = to_gallery(&d, "https://www.douyin.com/note/7442153377129139491").unwrap();
        assert_eq!(g.title, "秋天的公园");
        assert_eq!(g.author.as_deref(), Some("小明"));
        assert_eq!(g.items.len(), 2);
        assert!(g.items[0].url.contains("q75.jpeg"));
        assert_eq!(g.items[0].live, None);
        assert_eq!(g.items[1].live.as_deref(), Some("https://v3-web.douyinvod.com/live.mp4"));
        assert!(to_gallery(&sample(), "p").is_none());
        assert_eq!(note_id("https://www.douyin.com/note/7442153377129139491"), Some("7442153377129139491".into()));
        assert_eq!(note_id("https://www.iesdouyin.com/share/slides/7442153377129139491/?x=1"), Some("7442153377129139491".into()));
        assert_eq!(note_id("https://www.douyin.com/video/7442153377129139491"), None);
    }

    #[test]
    fn info_failures() {
        let gone = json!({"status_code": 0, "aweme_detail": null, "filter_detail": {"detail_msg": "作品已失效"}});
        let f = to_info(&gone, "https://www.douyin.com/video/1234567").unwrap_err();
        assert_eq!(f.code, ErrorCode::Unavailable);
        assert!(f.raw.contains("作品已失效"));
        let mut img = sample();
        img["aweme_detail"]["images"] = json!([{"url_list": ["https://p3/1.jpeg"]}]);
        assert_eq!(to_info(&img, "https://www.douyin.com/video/7693510493986868901").unwrap_err().reason.as_deref(), Some("image_post"));
        let mut none = sample();
        none["aweme_detail"]["video"] = json!({});
        assert_eq!(to_info(&none, "https://www.douyin.com/video/7693510493986868901").unwrap_err().code, ErrorCode::NoMedia);
    }
}
