//! 每日大赛（mrds66）：原生解析文章页里的 DPlayer 配置，生成 yt-dlp 信息 JSON 交给下载管线。
//!
//! 每日大赛页面不直接暴露 mp4，而是把带时效签名的 h264 / h265 两路 HLS（m3u8）地址放在
//! `div.dplayer` 的 `data-config` 属性里，且域名会高频轮换。本模块：
//! 1. 仅对 6 位数字 ID 的 `/archives/<id>` 与 `/video/<id>` 路径尝试回源抓取（追加纳秒级 `t` 参数绕开 CDN 过期缓存）；
//! 2. 用页面指纹确认是否为每日大赛页面，不是则返回 `None`，无损交给后续 yt-dlp 提取器；
//! 3. 解析单视频或一页多视频，构造标准 `Probed::Video` / `Probed::List`，后续清晰度选择、下载、转封装、入库全部复用现有管线。

use crate::engine::ytdlp::{info_from_json, Probed};
use crate::errors::{self, ErrorCode, Failure};
use crate::model::Entry;
use crate::tr;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

const PAGE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_PLAYERS: usize = 64;
const MAX_TITLE_CHARS: usize = 400;
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const TITLE_SUFFIXES: &[&str] = &[
    " - 每日大赛",
    " – 每日大赛",
    " — 每日大赛",
    " | 每日大赛",
    "｜每日大赛",
    "|每日大赛",
];

static DIV_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<div\b([^>]*)>").unwrap());
static META_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<meta\b([^>]*)>").unwrap());
static TITLE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());
static LD_JSON_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<script\b[^>]*type\s*=\s*["']application/ld\+json(?:;[^"']*)?["'][^>]*>(.*?)</script>"#).unwrap()
});
static ATTR_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)([a-zA-Z0-9_:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))"#).unwrap()
});
static SAFE_ID_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_-]{1,64}$").unwrap());
static ISO_DUR_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)^P(?:(?P<days>\d{1,9})D)?(?:T(?:(?P<hours>\d{1,9})H)?(?:(?P<minutes>\d{1,9})M)?(?:(?P<seconds>\d{1,9}(?:\.\d{1,3})?)S)?)?$").unwrap()
});
static NUM_ENTITY_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#(?:x([0-9a-fA-F]{1,6})|([0-9]{1,7}));").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct VideoItem {
    pub video_id: String,
    pub title: String,
    pub h264_url: Option<String>,
    pub h265_url: Option<String>,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub timestamp: Option<i64>,
    pub description: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageData {
    pub title: String,
    pub entries: Vec<VideoItem>,
    pub player_count: usize,
}

/// 窄匹配每日大赛文章页路径：`/(archives|video)/<6位数字>`（支持镜像域名与末尾斜杠）
pub fn page_id(url: &str) -> Option<String> {
    let parsed = Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    let segs: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    match segs.as_slice() {
        ["archives" | "video", id] if id.len() == 6 && id.bytes().all(|b| b.is_ascii_digit()) => Some((*id).to_string()),
        _ => None,
    }
}

/// 这个链接在 info JSON 过期重读时可能需要走每日大赛原生解析
pub fn handles(url: &str) -> bool {
    page_id(url).is_some()
}

/// 给页面链接追加或替换纳秒级 `t` 参数强制回源，保留原 query 与 `#fragment`
pub fn cache_bust(url: &str) -> String {
    let Ok(mut parsed) = Url::parse(url) else {
        return url.to_string();
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_else(|_| "0".into());
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "t")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in pairs {
            qp.append_pair(&k, &v);
        }
        qp.append_pair("t", &stamp);
    }
    parsed.to_string()
}

/// 用页面内嵌播放器特征二次确认是否为每日大赛页面
pub fn is_target_page(html: &str) -> bool {
    html.contains("data-config")
        && html.contains("dplayer")
        && (html.contains("data-video_id") || html.contains("data-media_id"))
}

/// 每日大赛原生探测：
/// - URL 不匹配或页面不是每日大赛时返回 `None`，交给后续 yt-dlp 管线处理；
/// - 确认是每日大赛后解析单视频（`Probed::Video`）或多视频列表（`Probed::List`）。
pub async fn probe(
    http: &reqwest::Client,
    url: &str,
    item: Option<u32>,
    note: &(dyn Fn(String) + Send + Sync),
) -> Option<Result<Probed, Failure>> {
    let pid = page_id(url)?;
    let fetch_url = cache_bust(url);
    let resp = tokio::time::timeout(
        PAGE_TIMEOUT,
        http.get(&fetch_url)
            .header(reqwest::header::USER_AGENT, BROWSER_UA)
            .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
            .header(reqwest::header::ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8")
            .send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let html = tokio::time::timeout(PAGE_TIMEOUT, resp.text()).await.ok()?.ok()?;
    if !is_target_page(&html) {
        return None;
    }

    tracing::info!("每日大赛 {pid}：原生解析页面");
    (note)(tr!("正在解析每日大赛页面"));

    let page = match parse_page(&html, &pid) {
        Ok(p) => p,
        Err(msg) => return Some(Err(errors::by_code(ErrorCode::NoMedia, url, format!("mrds66: {msg}: {url}")))),
    };

    if page.entries.len() > 1 && item.is_none() {
        let entries: Vec<Entry> = page
            .entries
            .iter()
            .enumerate()
            .map(|(idx, v)| Entry {
                id: v.video_id.clone(),
                title: v.title.clone(),
                dur: v.duration,
                thumb: v.thumbnail.clone(),
                url: url.to_string(),
                n: (idx + 1) as u32,
                item: Some((idx + 1) as u32),
            })
            .collect();
        return Some(Ok(Probed::List {
            title: (!page.title.is_empty()).then_some(page.title),
            entries,
            id: Some(pid),
        }));
    }

    let chosen_idx = item.map(|n| n.saturating_sub(1) as usize).unwrap_or(0);
    let Some(entry) = page.entries.get(chosen_idx) else {
        return Some(Err(errors::by_code(
            ErrorCode::Unavailable,
            url,
            format!("mrds66: item {} out of range ({}): {url}", chosen_idx + 1, page.entries.len()),
        )));
    };

    let raw = match to_info(entry, url) {
        Ok(v) => v,
        Err(f) => return Some(Err(f)),
    };
    let info = info_from_json(&raw);
    Some(Ok(Probed::Video { info, raw, playlist: None, extra: vec![] }))
}

/// 将单条每日大赛视频转换为 yt-dlp 信息 JSON（供 `--load-info-json` 下载）
pub fn to_info(entry: &VideoItem, page_url: &str) -> Result<Value, Failure> {
    let headers = json!({
        "Referer": page_url,
        "User-Agent": BROWSER_UA,
    });
    let mut formats = Vec::new();
    if let Some(u) = &entry.h264_url {
        formats.push(json!({
            "format_id": "h264",
            "url": u,
            "ext": "mp4",
            "protocol": "m3u8_native",
            "vcodec": "avc1",
            "acodec": "mp4a",
            "preference": 0,
            "format_note": "H.264",
            "http_headers": headers,
        }));
    }
    if let Some(u) = &entry.h265_url {
        formats.push(json!({
            "format_id": "h265",
            "url": u,
            "ext": "mp4",
            "protocol": "m3u8_native",
            "vcodec": "hev1",
            "acodec": "mp4a",
            "preference": -1,
            "format_note": "HEVC",
            "http_headers": headers,
        }));
    }
    if formats.is_empty() {
        return Err(errors::by_code(ErrorCode::NoMedia, page_url, format!("mrds66: 未找到可用的视频流地址: {page_url}")));
    }

    let domain = Url::parse(page_url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "mrds66.com".into());
    let mut info = Map::new();
    info.insert("_type".into(), json!("video"));
    info.insert("id".into(), json!(entry.video_id));
    info.insert("title".into(), json!(entry.title));
    info.insert("webpage_url".into(), json!(page_url));
    info.insert("original_url".into(), json!(page_url));
    info.insert("webpage_url_domain".into(), json!(domain));
    info.insert("extractor".into(), json!("Mrds66"));
    info.insert("extractor_key".into(), json!("Mrds66"));
    info.insert("ext".into(), json!("mp4"));
    info.insert("epoch".into(), json!(crate::util::now_ms() / 1000));
    if let Some(d) = &entry.description {
        info.insert("description".into(), json!(d));
    }
    if let Some(t) = &entry.thumbnail {
        info.insert("thumbnail".into(), json!(t));
    }
    if let Some(d) = entry.duration {
        info.insert("duration".into(), json!(d));
    }
    if let Some(ts) = entry.timestamp {
        info.insert("timestamp".into(), json!(ts));
    }
    if !entry.tags.is_empty() {
        info.insert("tags".into(), json!(entry.tags));
    }
    info.insert("formats".into(), Value::Array(formats));
    Ok(Value::Object(info))
}

/// 解析每日大赛文章页 HTML，提取标题、元数据及全部 DPlayer 播放器条目
pub fn parse_page(html: &str, pid: &str) -> Result<PageData, String> {
    let mut players = Vec::new();
    for cap in DIV_TAG_RE.captures_iter(html) {
        let attrs = parse_attrs(&cap[1]);
        let is_dplayer = attrs
            .get("class")
            .map(|c| c.split_whitespace().any(|cls| cls.eq_ignore_ascii_case("dplayer")))
            .unwrap_or(false);
        if is_dplayer {
            players.push(attrs);
            if players.len() > MAX_PLAYERS {
                return Err(format!("播放器数量超过上限（{MAX_PLAYERS}）"));
            }
        }
    }
    if players.is_empty() {
        return Err("页面中没有找到视频播放器（data-config）".into());
    }

    let mut meta = std::collections::HashMap::new();
    for cap in META_TAG_RE.captures_iter(html) {
        let attrs = parse_attrs(&cap[1]);
        let key = attrs.get("property").or_else(|| attrs.get("name"));
        if let (Some(k), Some(c)) = (key, attrs.get("content")) {
            if !k.is_empty() && !c.is_empty() {
                meta.entry(k.clone()).or_insert_with(|| c.clone());
            }
        }
    }

    let raw_doc_title = TITLE_RE
        .captures(html)
        .map(|c| decode_entities(&c[1]).trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| meta.get("og:title").cloned())
        .unwrap_or_default();
    let page_title = clean_document_title(&raw_doc_title);

    let video_objects = extract_video_objects(html);
    let total = players.len();
    let mut entries = Vec::new();
    let mut first_err: Option<String> = None;

    for (idx, player) in players.iter().enumerate() {
        let index = idx + 1;
        let raw_cfg = player.get("data-config").map(String::as_str).unwrap_or("");
        let cfg = match serde_json::from_str::<Value>(raw_cfg) {
            Ok(v) if v.is_object() => v,
            Ok(_) => {
                first_err.get_or_insert_with(|| format!("播放器 {index}: data-config 不是 JSON 对象"));
                continue;
            }
            Err(e) => {
                first_err.get_or_insert_with(|| format!("播放器 {index}: JSON 解析失败: {e}"));
                continue;
            }
        };

        let vo = metadata_for_player(player, &video_objects, total);
        let video_id = player
            .get("data-video_id")
            .filter(|id| SAFE_ID_RE.is_match(id))
            .cloned()
            .unwrap_or_else(|| format!("{pid}-{index}"));

        let title = vo
            .and_then(|v| v.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| player.get("data-video_title").map(|s| s.trim()).filter(|s| !s.is_empty()))
            .map(|s| truncate_chars(s, MAX_TITLE_CHARS))
            .unwrap_or_else(|| {
                if total == 1 {
                    if page_title.is_empty() { format!("每日大赛视频 {index}") } else { page_title.clone() }
                } else {
                    let base = if page_title.is_empty() { "每日大赛视频" } else { &page_title };
                    format!("{base} ({index})")
                }
            });

        let h264_url = media_url(&cfg, "video");
        let h265_url = media_url(&cfg, "video_h265");
        let thumbnail = vo
            .and_then(|v| first_public_url(v.get("thumbnailUrl")))
            .or_else(|| meta.get("og:image").filter(|u| is_public_http_url(u)).cloned());
        let duration = vo.and_then(|v| v.get("duration")).and_then(Value::as_str).and_then(iso_duration_seconds);
        let timestamp = vo.and_then(|v| v.get("uploadDate")).and_then(Value::as_str).and_then(iso_datetime_timestamp);
        let description = meta
            .get("og:description")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .or_else(|| vo.and_then(|v| v.get("description")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
            .map(str::to_string);
        let tags: Vec<String> = player
            .get("data-video_tag_name")
            .map(|raw| {
                raw.split([',', '，'])
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        entries.push(VideoItem {
            video_id,
            title,
            h264_url,
            h265_url,
            thumbnail,
            duration,
            timestamp,
            description,
            tags,
        });
    }

    if entries.is_empty() {
        let detail = first_err.map(|e| format!(": {e}")).unwrap_or_default();
        return Err(format!("所有视频配置都无法解析{detail}"));
    }

    Ok(PageData { title: page_title, entries, player_count: total })
}

fn parse_attrs(raw: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for cap in ATTR_RE.captures_iter(raw) {
        let key = cap[1].to_ascii_lowercase();
        let val = cap.get(2).or_else(|| cap.get(3)).or_else(|| cap.get(4)).map(|m| m.as_str()).unwrap_or("");
        // 与 HTML 解析器规范一致：同名属性保留第一次出现的值
        map.entry(key).or_insert_with(|| decode_entities(val));
    }
    map
}

fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let decoded_num = NUM_ENTITY_RE.replace_all(input, |caps: &regex::Captures| {
        let code = if let Some(hex) = caps.get(1) {
            u32::from_str_radix(hex.as_str(), 16).ok()
        } else if let Some(dec) = caps.get(2) {
            dec.as_str().parse::<u32>().ok()
        } else {
            None
        };
        code.and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_else(|| caps[0].to_string())
    });
    decoded_num
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn clean_document_title(raw: &str) -> String {
    let mut s = raw.trim();
    for suffix in TITLE_SUFFIXES {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped;
            break;
        }
    }
    let trimmed = s.trim_end_matches(|c: char| matches!(c, '-' | '–' | '—' | '|' | '｜' | ' ' | '\t')).trim();
    truncate_chars(trimmed, MAX_TITLE_CHARS)
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn extract_video_objects(html: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for cap in LD_JSON_RE.captures_iter(html) {
        let Ok(root) = serde_json::from_str::<Value>(cap[1].trim()) else { continue };
        collect_video_objects(&root, &mut out, 0);
    }
    out
}

fn collect_video_objects(node: &Value, out: &mut Vec<Value>, depth: usize) {
    if depth > 16 || out.len() >= 64 {
        return;
    }
    match node {
        Value::Object(map) => {
            let is_vo = match map.get("@type") {
                Some(Value::String(t)) => t.rsplit('/').next().is_some_and(|x| x.eq_ignore_ascii_case("VideoObject")),
                Some(Value::Array(arr)) => arr.iter().any(|v| {
                    v.as_str().and_then(|t| t.rsplit('/').next()).is_some_and(|x| x.eq_ignore_ascii_case("VideoObject"))
                }),
                _ => false,
            };
            if is_vo {
                out.push(node.clone());
            }
            for (k, v) in map {
                if k != "@context" {
                    collect_video_objects(v, out, depth + 1);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_video_objects(item, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn metadata_for_player<'a>(
    player: &std::collections::HashMap<String, String>,
    video_objects: &'a [Value],
    total: usize,
) -> Option<&'a Value> {
    if total != 1 || video_objects.is_empty() {
        return None;
    }
    let title = player.get("data-video_title").map(|s| s.trim()).unwrap_or("");
    if !title.is_empty() {
        if let Some(found) = video_objects.iter().find(|v| v.get("name").and_then(Value::as_str).map(str::trim) == Some(title)) {
            return Some(found);
        }
    }
    video_objects.first()
}

fn media_url(config: &Value, key: &str) -> Option<String> {
    let u = config.get(key)?.get("url")?.as_str()?;
    is_public_http_url(u).then(|| u.to_string())
}

fn first_public_url(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if is_public_http_url(s) => Some(s.clone()),
        Value::Array(arr) => arr.iter().find_map(|v| v.as_str().filter(|s| is_public_http_url(s)).map(str::to_string)),
        _ => None,
    }
}

fn is_public_http_url(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 2048 || raw.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
        return false;
    }
    let Ok(parsed) = Url::parse(raw) else { return false };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else { return false };
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost" || host_lower.ends_with(".local") {
        return false;
    }
    let trimmed = host_lower.trim_matches(|c| c == '[' || c == ']');
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return is_public_ip(ip);
    }
    true
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, ..] = v4.octets();
    !(v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || (a == 100 && (64..=127).contains(&b)))
}

fn is_public_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    let seg0 = v6.segments()[0];
    !(v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (seg0 & 0xfe00) == 0xfc00 // unique local fc00::/7
        || (seg0 & 0xffc0) == 0xfe80) // link-local fe80::/10
}

fn iso_duration_seconds(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.len() > 64 {
        return None;
    }
    let caps = ISO_DUR_RE.captures(trimmed)?;
    let has_any = caps.name("days").is_some()
        || caps.name("hours").is_some()
        || caps.name("minutes").is_some()
        || caps.name("seconds").is_some();
    if !has_any {
        return None;
    }
    let days: f64 = caps.name("days").and_then(|m| m.as_str().parse().ok()).unwrap_or(0.0);
    let hours: f64 = caps.name("hours").and_then(|m| m.as_str().parse().ok()).unwrap_or(0.0);
    let minutes: f64 = caps.name("minutes").and_then(|m| m.as_str().parse().ok()).unwrap_or(0.0);
    let seconds: f64 = caps.name("seconds").and_then(|m| m.as_str().parse().ok()).unwrap_or(0.0);
    let total = days * 86400.0 + hours * 3600.0 + minutes * 60.0 + seconds;
    (0.0..=86400.0 * 365.0 * 10.0).contains(&total).then(|| total.floor())
}

fn iso_datetime_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.len() > 64 {
        return None;
    }
    let dt = time::OffsetDateTime::parse(trimmed, &time::format_description::well_known::Rfc3339).ok()?;
    let ts = dt.unix_timestamp();
    (0..=4_102_444_800).contains(&ts).then_some(ts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_six_digit_article_or_video_paths() {
        assert_eq!(page_id("https://www.mrds66.com/archives/200543/").as_deref(), Some("200543"));
        assert_eq!(page_id("https://bean.crkgmdsbd.cc/archives/193439/?a=1#top").as_deref(), Some("193439"));
        assert_eq!(page_id("https://m.mrds66.com/video/162111").as_deref(), Some("162111"));

        assert_eq!(page_id("https://www.douyin.com/video/7300000000000000000"), None);
        assert_eq!(page_id("https://www.bilibili.com/video/BV1xx411c7mD"), None);
        assert_eq!(page_id("https://example.com/archives/1234"), None);
        assert_eq!(page_id("https://example.com/video/1234567"), None);
        assert_eq!(page_id("https://example.com/category/200543"), None);
    }

    #[test]
    fn cache_bust_keeps_query_and_fragment() {
        let out = cache_bust("https://www.mrds66.com/archives/200543/?a=1&t=old#comments");
        let parsed = Url::parse(&out).unwrap();
        assert_eq!(parsed.fragment(), Some("comments"));
        let pairs: Vec<(String, String)> = parsed.query_pairs().into_owned().collect();
        assert!(pairs.iter().any(|(k, v)| k == "a" && v == "1"));
        let ts: Vec<&String> = pairs.iter().filter(|(k, _)| k == "t").map(|(_, v)| v).collect();
        assert_eq!(ts.len(), 1);
        assert_ne!(ts[0], "old");
    }

    #[test]
    fn parses_single_video_and_builds_info_json() {
        let html = r#"<html><head>
            <title>测试视频 - 每日大赛</title>
            <meta property="og:description" content="OG 描述">
            <meta property="og:image" content="https://img.example/og.jpg">
            <script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"VideoObject","name":"JSON-LD 标题","duration":"PT11M38S","uploadDate":"2026-11-06T00:30:00+07:00","thumbnailUrl":["https://img.example/cover.jpg"]}]}</script>
        </head><body>
            <div class="dplayer" data-video_id="200543001" data-video_title="播放器标题" data-video_tag_name="标签A，标签B"
                 data-config='{"video":{"url":"https://hls.example/a.m3u8?auth_key=1"},"video_h265":{"url":"https://hls.example/b.m3u8?auth_key=2"}}'></div>
        </body></html>"#;

        assert!(is_target_page(html));
        let page = parse_page(html, "200543").unwrap();
        assert_eq!(page.title, "测试视频");
        assert_eq!(page.entries.len(), 1);
        let e = &page.entries[0];
        assert_eq!(e.video_id, "200543001");
        assert_eq!(e.title, "JSON-LD 标题");
        assert_eq!(e.duration, Some(698.0));
        assert_eq!(e.thumbnail.as_deref(), Some("https://img.example/cover.jpg"));
        assert_eq!(e.tags, vec!["标签A", "标签B"]);

        let info = to_info(e, "https://www.mrds66.com/archives/200543/").unwrap();
        assert_eq!(info["extractor_key"], "Mrds66");
        let fmts = info["formats"].as_array().unwrap();
        assert_eq!(fmts.len(), 2);
        assert_eq!(fmts[0]["format_id"], "h264");
        assert_eq!(fmts[0]["preference"], 0);
        assert_eq!(fmts[1]["format_id"], "h265");
        assert_eq!(fmts[1]["preference"], -1);
    }

    #[test]
    fn parses_multiple_players_and_rejects_private_urls() {
        let html = r#"<html><head><title>多视频页 - 每日大赛</title></head><body>
            <div class="dplayer" data-video_id="101" data-video_title="第一段" data-config='{"video":{"url":"https://hls.example/1.m3u8"}}'></div>
            <div class="dplayer" data-video_id="../../evil" data-video_title="第二段" data-config='{"video":{"url":"http://127.0.0.1:8080/x.m3u8"},"video_h265":{"url":"https://hls.example/2.m3u8"}}'></div>
        </body></html>"#;

        let page = parse_page(html, "200543").unwrap();
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[0].title, "第一段");
        assert_eq!(page.entries[1].video_id, "200543-2");
        assert_eq!(page.entries[1].h264_url, None);
        assert_eq!(page.entries[1].h265_url.as_deref(), Some("https://hls.example/2.m3u8"));
    }

    #[tokio::test]
    async fn probe_handles_single_multi_and_non_target_pages() {
        use axum::{routing::get, Router};

        let single_html = r#"<html><head><title>单视频 - 每日大赛</title></head><body>
            <div class="dplayer" data-video_id="900001" data-video_title="测试单条"
                 data-config='{"video":{"url":"https://hls.example/single.m3u8"}}'></div>
        </body></html>"#;
        let multi_html = r#"<html><head><title>多视频 - 每日大赛</title></head><body>
            <div class="dplayer" data-video_id="900011" data-video_title="第一条"
                 data-config='{"video":{"url":"https://hls.example/p1.m3u8"}}'></div>
            <div class="dplayer" data-video_id="900012" data-video_title="第二条"
                 data-config='{"video":{"url":"https://hls.example/p2.m3u8"}}'></div>
        </body></html>"#;
        let other_html = "<html><head><title>其他网站</title></head><body><p>hello</p></body></html>";

        let app = Router::new()
            .route("/archives/200543/", get(move || async move { single_html }))
            .route("/archives/200544/", get(move || async move { multi_html }))
            .route("/archives/200545/", get(move || async move { other_html }));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let http = reqwest::Client::new();
        let noop = |_: String| {};

        // 1. 单视频 → Probed::Video
        let u1 = format!("http://{addr}/archives/200543/");
        let r1 = probe(&http, &u1, None, &noop).await.unwrap().unwrap();
        match r1 {
            Probed::Video { info, raw, .. } => {
                assert_eq!(info.extractor.as_deref(), Some("Mrds66"));
                assert_eq!(info.title.as_deref(), Some("测试单条"));
                assert_eq!(raw["formats"][0]["url"], "https://hls.example/single.m3u8");
            }
            other => panic!("expected Video, got {other:?}"),
        }

        // 2. 多视频（未指定 item）→ Probed::List
        let u2 = format!("http://{addr}/archives/200544/");
        let r2 = probe(&http, &u2, None, &noop).await.unwrap().unwrap();
        match r2 {
            Probed::List { entries, .. } => {
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0].title, "第一条");
                assert_eq!(entries[1].item, Some(2));
            }
            other => panic!("expected List, got {other:?}"),
        }

        // 3. 多视频（指定 item=2）→ Probed::Video 精准返回第二条
        let r3 = probe(&http, &u2, Some(2), &noop).await.unwrap().unwrap();
        match r3 {
            Probed::Video { info, raw, .. } => {
                assert_eq!(info.title.as_deref(), Some("第二条"));
                assert_eq!(raw["formats"][0]["url"], "https://hls.example/p2.m3u8");
            }
            other => panic!("expected Video item 2, got {other:?}"),
        }

        // 4. 非每日大赛页面 → None（交回后续 yt-dlp 管线）
        let u3 = format!("http://{addr}/archives/200545/");
        assert!(probe(&http, &u3, None, &noop).await.is_none());

        srv.abort();
    }
}
