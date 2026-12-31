//! 下载前看一眼：标题、时长、封面、每种清晰度大概多大。
//! 浏览器插件的清晰度菜单、复制链接提示和弹出面板用它显示「1080p · 约 420 MB」。
//!
//! - 有提取器的网站（YouTube、B 站……）：`yt-dlp -J`，按格式表估算每个清晰度的大小
//! - M3U8：读主列表和最高清晰度的分段列表，按码率 × 时长估算
//! - 媒体直链：HEAD 拿大小
//!
//! 结果缓存 10 分钟：同一个视频，菜单、面板、复制提示会各问一次。
//!
//! 播放列表、多视频帖子：`choose: true` 加 `entries`（标题、时长、缩略图），qualities 是空的。
//! 失败时错误链里带着 `errors::Failure`（错误码、一句话、原文），插件宿主和命令行据此返回错误码。
//!
//! 插件可以带上浏览器里这个网站的 cookies（`probe_ext`）：YouTube 照样只在报要登录 / 要验证以后才带。

use crate::detect::{self, Kind};
use crate::errors::ErrorCode;
use crate::login::{Auth, Cookie, Jar};
use crate::model::{Entry, PlaylistRef};
use crate::tools::Toolbox;
use crate::tr;
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Quality {
    /// 1080p
    pub label: String,
    pub height: Option<u32>,
    /// 估算的字节数
    pub bytes: Option<u64>,
    /// M3U8 这一路的分段列表地址，插件选定清晰度后直接下这一路
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// M3U8 这一路的声音在单独的列表里（直接下 uri 会没有声音）
    #[serde(rename = "separateAudio", skip_serializing_if = "std::ops::Not::not")]
    pub separate_audio: bool,
}

/// 能下的一路画面（「选清晰度和格式」里的一行）。同一档清晰度常有几路：H.264、VP9、AV1 各一份，大小能差一倍
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Stream {
    /// yt-dlp 的格式编号，下载时原样给回来（`AddRequest::stream`）
    pub id: String,
    /// 1080p、1080p60
    pub label: String,
    pub height: u32,
    /// 存成什么：MP4 / WebM（VP8、VP9 装 WebM，其余装 MP4）
    pub fmt: String,
    /// H.264 / H.265 / VP9 / AV1；网站没说时是空的
    #[serde(skip_serializing_if = "String::is_empty")]
    pub codec: String,
    /// 整个文件的码率（画面加声音），kbps
    pub kbps: Option<u32>,
    /// 估算的字节数（画面加声音）
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hdr: bool,
    /// YouTube 的「1080p Premium」（同样是 1080p，码率高一些）
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub premium: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ProbeInfo {
    /// page / hls / file
    pub kind: String,
    /// 网站上这个视频的编号（yt-dlp 的 `id`，X 是媒体编号、YouTube 是视频编号）。
    /// 插件拿它和网页上取到的编号比，确认要下的就是这条帖子里的这个视频（对不上就不下）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub site: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 从高到低
    pub qualities: Vec<Quality>,
    /// 每一路画面，清晰度从高到低，同一档里 MP4 在前。只有交给 yt-dlp 的网页有
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub streams: Vec<Stream>,
    /// 「只要声音」大概多大
    pub audio: Option<u64>,
    /// 直链文件的大小
    pub size: Option<u64>,
    /// 播放列表、多视频帖子：要用户选条目
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub choose: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
    /// YouTube `watch?v=…&list=…`：这个视频属于哪个播放列表
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist: Option<PlaylistRef>,
    /// 直播（`record_live` 时才会读到）
    #[serde(rename = "isLive", skip_serializing_if = "std::ops::Not::not")]
    pub is_live: bool,
    /// 网站上能下载的字幕（人工字幕全列，自动字幕只列原始语言，见 `subtitle::tracks_from_info`）。插件菜单的「字幕」那一节用
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subs: Vec<crate::subtitle::Track>,
    /// 视频的语言（yt-dlp 的 `language`），插件排字幕顺序用（原语言的字幕排在前面）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

type Cache = Mutex<HashMap<String, (Instant, ProbeInfo)>>;
static CACHE: once_cell::sync::Lazy<Cache> = once_cell::sync::Lazy::new(Default::default);
const TTL: Duration = Duration::from_secs(600);

fn cached(url: &str) -> Option<ProbeInfo> {
    let c = CACHE.lock().unwrap();
    c.get(url).filter(|(t, _)| t.elapsed() < TTL).map(|(_, v)| v.clone())
}

fn remember(url: &str, v: &ProbeInfo) {
    let mut c = CACHE.lock().unwrap();
    c.retain(|_, (t, _)| t.elapsed() < TTL);
    if c.len() > 200 {
        c.clear();
    }
    c.insert(url.to_string(), (Instant::now(), v.clone()));
}

pub async fn probe(tools: &Toolbox, http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>) -> Result<ProbeInfo> {
    probe_with(tools, http, url, headers, &Auth::default()).await
}

/// 插件带着浏览器里的 cookies 来问（`cookies` 是 chrome.cookies.getAll 的结果，`user_agent` 是浏览器的）。
/// YouTube：先不带，报要登录 / 要验证再带上读一次（和下载时的规矩一样）。临时 cookies 文件放 `dir`，用完就删
pub async fn probe_ext(tools: &Toolbox, http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, cookies: Vec<Cookie>, user_agent: Option<String>, dir: PathBuf) -> Result<ProbeInfo> {
    if cookies.is_empty() {
        return probe(tools, http, url, headers).await;
    }
    let auth = crate::login::extension_auth(cookies, user_agent, tools, dir).await;
    if !crate::login::is_youtube(url) {
        return probe_with(tools, http, url, headers, &auth).await;
    }
    match probe(tools, http, url, headers).await {
        Err(e) if crate::errors::failure_in(&e).is_some_and(|f| matches!(f.code, ErrorCode::NeedLogin | ErrorCode::NeedVerify)) => probe_with(tools, http, url, headers, &auth).await,
        r => r,
    }
}

pub(crate) async fn probe_with(tools: &Toolbox, http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, auth: &Auth) -> Result<ProbeInfo> {
    // 跳转包装、B 站语言前缀、Dropbox 分享页、Commons 文件页先理顺（detect::canonical）
    let url = &crate::detect::canonical(url);
    // 内网地址：要拦时（`tools.block_internal`，调用方按模式和来源填）先查，查在缓存前面——
    // 桌面端自己读过的内网地址，插件再来问也不拿缓存里的回它。`http` 由调用方给带检查的那一个（Core::http_for）
    crate::net::guard_url(tools, url).await?;
    // 带了 cookies 的结果另外缓存（登录以后能看到的清晰度可能更多）
    let key = if auth.is_empty() { url.to_string() } else { format!("{url}#login") };
    if let Some(v) = cached(&key) {
        return Ok(v);
    }
    let d = detect::detect(url).ok_or_else(|| anyhow!(tr!("链接不完整")))?;
    let jar = auth.jar();
    let v = match d.kind {
        Kind::Hls => hls(http, url, headers, &jar).await?,
        Kind::File => match file(http, url, headers, &jar).await? {
            Some(v) => v,
            // 地址以 .mp4/.jpg 结尾、打开却是网页（Dropbox 分享页、Commons 文件页）：交给下载引擎读（FIXES 第 9 项）
            None => page(tools, http, url, headers, auth).await?,
        },
        Kind::Page => page(tools, http, url, headers, auth).await?,
    };
    remember(&key, &v);
    Ok(v)
}

async fn page(tools: &Toolbox, http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, auth: &Auth) -> Result<ProbeInfo> {
    // 读取本身最多 2 分钟，还可能自动重试，这里多留一点
    tokio::time::timeout(Duration::from_secs(300), ytdlp(tools, http, url, headers, auth))
        .await
        .map_err(|_| anyhow::Error::new(crate::errors::Failure::new(crate::errors::ErrorCode::Network, tr!("读取视频信息太久了，网络可能不稳定"), format!("probe timed out: {url}"))))?
}

async fn ytdlp(tools: &Toolbox, http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, auth: &Auth) -> Result<ProbeInfo> {
    use crate::engine::ytdlp::{probe_url, ProbeReq, Probed};
    let note = |s: String| tracing::info!("读取 {url}：{s}");
    let r = ProbeReq { url, headers, item: None, record_live: false, note: &note, auth: (!auth.is_empty()).then_some(auth), extra: vec![] };
    Ok(match probe_url(tools, http, &r).await? {
        Probed::Video { raw, playlist, .. } => ProbeInfo { playlist, ..from_ytdlp(&raw) },
        Probed::List { title, entries, id } => ProbeInfo { kind: "page".into(), id, title, thumbnail: entries.iter().find_map(|e| e.thumb.clone()), choose: true, entries, ..Default::default() },
        // 图集：没有清晰度可选，桌面端直接下（插件在网页里自己下图，不走这里）
        Probed::Channels(v) => ProbeInfo {
            kind: "page".into(),
            title: Some(v.title.clone()),
            thumbnail: v.cover.clone(),
            site: Some(crate::i18n::dynamic("微信视频号")),
            width: v.width,
            height: v.height,
            duration: v.duration,
            ..Default::default()
        },
        Probed::Gallery(g) => ProbeInfo { kind: "gallery".into(), title: Some(g.title.clone()), thumbnail: g.items.first().map(|i| i.url.clone()), site: Some(crate::i18n::dynamic(&g.site)), ..Default::default() },
    })
}

/// yt-dlp `-J` 的结果 → 各清晰度大小。单独拆出来方便测试。
pub fn from_ytdlp(v: &Value) -> ProbeInfo {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let dur = v.get("duration").and_then(Value::as_f64);
    let formats = v.get("formats").and_then(Value::as_array).cloned().unwrap_or_default();
    let size_of = |f: &Value| -> Option<u64> {
        f.get("filesize").and_then(Value::as_u64).or_else(|| f.get("filesize_approx").and_then(Value::as_u64)).or_else(|| {
            let tbr = f.get("tbr").and_then(Value::as_f64)?;
            Some((tbr * 1000.0 / 8.0 * dur?) as u64)
        })
    };
    let codec = |f: &Value, k: &str| f.get(k).and_then(Value::as_str).map(|c| c != "none");
    // 只有声音的格式里挑最好的一路
    let audio = formats
        .iter()
        .filter(|f| codec(f, "vcodec") == Some(false) && codec(f, "acodec") != Some(false))
        .max_by(|a, b| {
            let r = |f: &Value| f.get("abr").or_else(|| f.get("tbr")).and_then(Value::as_f64).unwrap_or(0.0);
            r(a).partial_cmp(&r(b)).unwrap_or(std::cmp::Ordering::Equal)
        });
    let audio_bytes = audio.and_then(size_of);
    // 每个清晰度取码率最高的视频格式；没有声音的加上声音那一路。
    // 清晰度按短边叫：竖屏的 1080×1920 是 1080p，不是 1920p（插件发现：B 站竖屏列成「1920p、854p、640p」）
    let mut best: BTreeMap<u32, (f64, Option<u64>)> = BTreeMap::new();
    for f in &formats {
        if codec(f, "vcodec") == Some(false) {
            continue;
        }
        let Some(h) = short_edge(f).filter(|h| *h >= 144) else { continue };
        let tbr = f.get("tbr").and_then(Value::as_f64).unwrap_or(0.0);
        let mut bytes = size_of(f);
        if codec(f, "acodec") == Some(false) {
            bytes = bytes.map(|b| b + audio_bytes.unwrap_or(0));
        }
        let e = best.entry(h).or_insert((-1.0, None));
        if tbr > e.0 || (e.1.is_none() && bytes.is_some()) {
            *e = (tbr, bytes);
        }
    }
    // 这几档都存成 MP4（ytdlp::MP4_SORT：同一档里先要 MP4 容器、H.264），大小按那时会拿到的那一路写，和 streams 里的对得上；
    // 原来写码率最高的那一路，YouTube 4K 写着 1.5 GB（VP9 的），下到的是 700 MB 的 AV1
    let streams = streams_of(&formats, dur);
    let mp4 = |h: u32| streams.iter().find(|s| s.height == h && s.fmt == "MP4").and_then(|s| s.bytes);
    let mut qualities: Vec<Quality> = best.into_iter().rev().map(|(h, (_, bytes))| Quality { label: format!("{h}p"), height: Some(h), bytes: mp4(h).or(bytes), ..Default::default() }).collect();
    if qualities.is_empty() {
        // 没有格式表（直链网页之类）：至少给出整体大小
        if let Some(h) = short_edge(v) {
            qualities.push(Quality { label: format!("{h}p"), height: Some(h), bytes: size_of(v), ..Default::default() });
        }
    }
    ProbeInfo {
        kind: "page".into(),
        id: s("id"),
        title: s("title"),
        duration: dur,
        thumbnail: s("thumbnail"),
        site: s("extractor_key").or_else(|| s("extractor")),
        width: v.get("width").and_then(Value::as_u64).map(|x| x as u32),
        height: qualities.first().and_then(|q| q.height).or_else(|| short_edge(v)),
        qualities,
        streams,
        audio: audio_bytes,
        size: None,
        is_live: v.get("live_status").and_then(Value::as_str) == Some("is_live"),
        subs: crate::subtitle::tracks_from_info(v),
        lang: s("language"),
        ..Default::default()
    }
}

/// 编码的叫法和要装进什么容器。`vcodec` 是 yt-dlp 给的（`avc1.640028`、`vp09.00.40.08`、`av01.0.08M.08`……）
fn codec_name(vcodec: &str) -> (&'static str, &'static str) {
    let c = vcodec.to_ascii_lowercase();
    let is = |p: &[&str]| p.iter().any(|x| c.starts_with(x));
    if is(&["avc", "h264"]) {
        ("H.264", "MP4")
    } else if is(&["hev", "hvc", "h265", "bytevc1"]) {
        ("H.265", "MP4")
    } else if is(&["av01", "av1"]) {
        ("AV1", "MP4")
    } else if is(&["vp9", "vp09"]) {
        ("VP9", "WebM")
    } else if is(&["vp8", "vp08"]) {
        ("VP8", "WebM")
    } else {
        ("", "MP4")
    }
}

/// 格式表 → 能选的每一路。同样的清晰度、编码只留一路：能整个下的（https）比分片列表（m3u8）优先，再比码率
fn streams_of(formats: &[Value], dur: Option<f64>) -> Vec<Stream> {
    let s = |f: &Value, k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let n = |f: &Value, k: &str| f.get(k).and_then(Value::as_f64).filter(|x| *x > 0.0);
    let bytes_of = |f: &Value| n(f, "filesize").or_else(|| n(f, "filesize_approx")).or_else(|| Some(n(f, "tbr")? * 125.0 * dur?));
    let rate_of = |f: &Value| n(f, "tbr").or_else(|| Some(bytes_of(f)? / 125.0 / dur.filter(|d| *d > 0.0)?));
    let ok = |f: &&Value| f.get("has_drm") != Some(&Value::Bool(true));
    let marked = |f: &Value| s(f, "format_note").contains("watermark");
    let video: Vec<&Value> = formats.iter().filter(ok).filter(|f| s(f, "vcodec") != "none").collect();
    let clean = video.iter().any(|f| !marked(f));
    // 配上的那一路声音：和下载时一样，先找装得进这个容器的（engine::ytdlp::format_selector）
    let sound = |fmt: &str| {
        let ext = if fmt == "WebM" { "webm" } else { "m4a" };
        let all: Vec<&Value> = formats.iter().filter(ok).filter(|f| s(f, "vcodec") == "none" && s(f, "acodec") != "none").collect();
        let best = |v: Vec<&Value>| v.into_iter().max_by(|a, b| rate_of(a).unwrap_or(0.0).total_cmp(&rate_of(b).unwrap_or(0.0))).map(|f| (rate_of(f), bytes_of(f)));
        best(all.iter().copied().filter(|f| s(f, "ext") == ext).collect()).or_else(|| best(all))
    };
    let (mp4, webm) = (sound("MP4"), sound("WebM"));
    let no_webm_sound = mp4.is_some() && !formats.iter().filter(ok).any(|f| s(f, "vcodec") == "none" && s(f, "acodec") != "none" && s(f, "ext") == "webm");
    let mut best: HashMap<(u32, u32, &str, &str, bool, bool), ((bool, f64), Stream)> = HashMap::new();
    for f in video {
        let id = s(f, "format_id");
        let Some(h) = short_edge(f).filter(|h| *h >= 144 && crate::engine::ytdlp::stream_id_ok(&id) && !(clean && marked(f))) else { continue };
        let (codec, mut fmt) = codec_name(&s(f, "vcodec"));
        // WebM 装不下 AAC：VP9 只配得上 AAC 的（自己带的，或者没有 WebM 的声音可配）存成 MP4，不然合不成文件
        let aac = |f: &Value| s(f, "acodec").starts_with("mp4a") || s(f, "acodec").starts_with("aac");
        if codec == "VP9" && (aac(f) || (s(f, "acodec") == "none" && no_webm_sound)) {
            fmt = "MP4";
        }
        let fps = n(f, "fps").unwrap_or(0.0).round() as u32;
        let hdr = !matches!(s(f, "dynamic_range").as_str(), "" | "SDR");
        let premium = s(f, "format_note").contains("Premium");
        let add = if s(f, "acodec") == "none" { if fmt == "WebM" { webm } else { mp4 } } else { None };
        let (ar, ab) = add.unwrap_or_default();
        let rate = rate_of(f);
        let rank = (!s(f, "protocol").contains("m3u8"), rate.unwrap_or(0.0));
        let st = Stream {
            id,
            label: if fps > 30 { format!("{h}p{fps}") } else { format!("{h}p") },
            height: h,
            fmt: fmt.into(),
            codec: codec.into(),
            kbps: rate.map(|r| (r + ar.unwrap_or(0.0)).round() as u32),
            bytes: bytes_of(f).map(|b| (b + ab.unwrap_or(0.0)) as u64),
            hdr,
            premium,
        };
        let e = best.entry((h, if fps > 30 { fps } else { 0 }, codec, fmt, hdr, premium)).or_insert_with(|| (rank, st.clone()));
        if rank > e.0 {
            *e = (rank, st);
        }
    }
    let mut v: Vec<Stream> = best.into_values().map(|x| x.1).collect();
    // 兼容性好的在前：H.264、H.265、AV1、VP9
    let order = |s: &Stream| ["H.264", "H.265", "AV1", "", "VP9", "VP8"].iter().position(|c| *c == s.codec).unwrap_or(9);
    v.sort_by(|a, b| b.height.cmp(&a.height).then(a.hdr.cmp(&b.hdr)).then(order(a).cmp(&order(b))).then(b.kbps.cmp(&a.kbps)).then(a.id.cmp(&b.id)));
    v
}

/// 格式的清晰度数字：宽高都有时取短边，只有高度时用高度
pub fn short_edge(f: &Value) -> Option<u32> {
    let n = |k: &str| f.get(k).and_then(Value::as_u64).map(|x| x as u32).filter(|x| *x > 0);
    match (n("width"), n("height")) {
        (Some(w), Some(h)) => Some(w.min(h)),
        (_, h) => h,
    }
}

async fn hls(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, jar: &Jar) -> Result<ProbeInfo> {
    let p = crate::engine::hls::probe(http, url, headers, jar).await?;
    let qualities = p
        .variants
        .iter()
        .map(|v| Quality {
            label: v.p.clone(),
            height: v.p.trim_end_matches('p').parse().ok(),
            bytes: (v.mb > 0.0).then(|| (v.mb * 1e6) as u64),
            uri: Some(v.uri.clone()),
            separate_audio: v.audio.is_some(),
        })
        .collect::<Vec<_>>();
    // 只要声音：粗估 128 kbps
    let audio = p.info.duration.map(|d| (d * 128_000.0 / 8.0) as u64);
    Ok(ProbeInfo { kind: "hls".into(), duration: p.info.duration, height: p.info.height, qualities, audio, ..Default::default() })
}

/// 直链：HEAD 拿大小。打开是网页时返回 None（交给下载引擎）；电台流按直播报错（FIXES 第 13 项）
async fn file(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, jar: &Jar) -> Result<Option<ProbeInfo>> {
    let h = crate::engine::aria2::head(http, url, headers, jar).await?;
    if h.is_html() {
        return Ok(None);
    }
    if h.content_type.as_deref().is_some_and(|c| c.to_ascii_lowercase().contains("mpegurl")) {
        // 地址没有 .m3u8 后缀，但其实是 M3U8
        return hls(http, url, headers, jar).await.map(Some);
    }
    if h.is_stream() {
        return Err(anyhow::Error::new(crate::errors::radio(format!("audio stream without length (icy={}): {url}", h.icy))));
    }
    // HEAD 的回应没有正文，reqwest 的 content_length() 给不出大小，直接读头
    let size = match h.size {
        Some(s) => Some(s),
        None => {
            let mut r = http.head(url);
            for (k, v) in headers {
                r = r.header(k, v);
            }
            r = jar.apply(r, url, headers);
            r.send().await.ok().and_then(|r| r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|s| s.parse().ok())).filter(|n: &u64| *n > 0)
        }
    };
    Ok(Some(ProbeInfo { kind: "file".into(), title: Some(h.filename), size, ..Default::default() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ytdlp_sizes() {
        let v = json!({
            "title": "Sintel", "duration": 100.0, "thumbnail": "https://i/x.jpg", "extractor_key": "Youtube",
            "formats": [
                {"format_id": "140", "vcodec": "none", "acodec": "mp4a", "abr": 128.0, "filesize": 1_600_000},
                {"format_id": "139", "vcodec": "none", "acodec": "mp4a", "abr": 48.0, "filesize": 600_000},
                {"format_id": "137", "vcodec": "avc1", "acodec": "none", "height": 1080, "tbr": 4000.0, "filesize": 50_000_000},
                {"format_id": "248", "vcodec": "vp9", "acodec": "none", "height": 1080, "tbr": 2500.0, "filesize": 31_000_000},
                {"format_id": "22", "vcodec": "avc1", "acodec": "mp4a", "height": 720, "tbr": 2000.0},
                {"format_id": "sb0", "vcodec": "none", "acodec": "none", "format_note": "storyboard"},
                {"format_id": "18", "vcodec": "avc1", "acodec": "mp4a", "height": 360, "tbr": 600.0, "filesize_approx": 7_500_000}
            ]
        });
        let p = from_ytdlp(&v);
        assert_eq!(p.title.as_deref(), Some("Sintel"));
        assert_eq!(p.height, Some(1080));
        let labels: Vec<_> = p.qualities.iter().map(|q| (q.label.as_str(), q.bytes)).collect();
        // 1080p：最高码率的那一路 + 最好的声音；720p 没有大小就按码率 × 时长
        assert_eq!(labels, vec![("1080p", Some(51_600_000)), ("720p", Some(25_000_000)), ("360p", Some(7_500_000))]);
        assert_eq!(p.audio, Some(1_600_000));
        // 没有 id、字幕、语言的结果不带这几个字段
        let j = serde_json::to_value(&p).unwrap();
        assert!(p.id.is_none() && j.get("id").is_none() && j.get("subs").is_none() && j.get("lang").is_none());
    }

    /// 每一路都列出来：编码、容器、码率、大小。格式表是 2026-12-30 从 YouTube 的 aqz-KE-bpKQ 读到的（只留了几档）
    #[test]
    fn youtube_streams() {
        let v = json!({"duration": 635.0, "formats": [
            {"format_id": "sb0", "ext": "mhtml", "vcodec": "none", "acodec": "none", "width": 320, "height": 180, "protocol": "mhtml"},
            {"format_id": "234", "ext": "mp4", "vcodec": "none", "protocol": "m3u8_native"},
            {"format_id": "139", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.5", "tbr": 48.792, "filesize": 3_871_021, "protocol": "https"},
            {"format_id": "140", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "tbr": 129.481, "filesize": 10_271_496, "protocol": "https"},
            {"format_id": "251", "ext": "webm", "vcodec": "none", "acodec": "opus", "tbr": 128.668, "filesize": 10_206_682, "protocol": "https"},
            {"format_id": "135", "ext": "mp4", "vcodec": "avc1.4D401F", "acodec": "none", "width": 854, "height": 480, "fps": 30, "tbr": 405.673, "filesize": 32_178_329, "dynamic_range": "SDR", "protocol": "https"},
            {"format_id": "312", "ext": "mp4", "vcodec": "avc1.64002A", "acodec": "none", "width": 1920, "height": 1080, "fps": 60.0, "tbr": 7206.106, "dynamic_range": "SDR", "protocol": "m3u8_native"},
            {"format_id": "299", "ext": "mp4", "vcodec": "avc1.64002A", "acodec": "none", "width": 1920, "height": 1080, "fps": 60, "tbr": 3557.822, "filesize": 282_209_171, "dynamic_range": "SDR", "protocol": "https"},
            {"format_id": "617", "ext": "mp4", "vcodec": "vp09.00.41.08", "acodec": "none", "width": 1920, "height": 1080, "fps": 60.0, "tbr": 5511.18, "dynamic_range": "SDR", "protocol": "m3u8_native"},
            {"format_id": "303", "ext": "webm", "vcodec": "vp9", "acodec": "none", "width": 1920, "height": 1080, "fps": 60, "tbr": 3289.564, "filesize": 260_930_709, "dynamic_range": "SDR", "protocol": "https"},
            {"format_id": "399", "ext": "mp4", "vcodec": "av01.0.09M.08", "acodec": "none", "width": 1920, "height": 1080, "fps": 60, "tbr": 1713.382, "filesize": 135_906_768, "dynamic_range": "SDR", "protocol": "https"},
            {"format_id": "315", "ext": "webm", "vcodec": "vp9", "acodec": "none", "width": 3840, "height": 2160, "fps": 60, "tbr": 18517.889, "filesize": 1_468_852_876, "dynamic_range": "SDR", "protocol": "https"},
            {"format_id": "401", "ext": "mp4", "vcodec": "av01.0.13M.08", "acodec": "none", "width": 3840, "height": 2160, "fps": 60, "tbr": 8844.395, "filesize": 701_544_095, "dynamic_range": "SDR", "protocol": "https"}]});
        let p = from_ytdlp(&v);
        // 上面几档存成 MP4，大小是 MP4 里会拿到的那一路（4K 是 AV1 的 712 MB，不是 VP9 的 1.5 GB）
        assert_eq!(p.qualities.iter().map(|q| q.bytes.unwrap()).collect::<Vec<_>>(), [711_815_591, 292_480_667, 42_449_825]);
        let got: Vec<_> = p.streams.iter().map(|s| (s.id.as_str(), s.label.as_str(), s.fmt.as_str(), s.codec.as_str(), s.kbps.unwrap(), s.bytes.unwrap())).collect();
        assert_eq!(
            got,
            [
                ("401", "2160p60", "MP4", "AV1", 8974, 711_815_591),
                ("315", "2160p60", "WebM", "VP9", 18647, 1_479_059_558),
                ("299", "1080p60", "MP4", "H.264", 3687, 292_480_667),
                ("399", "1080p60", "MP4", "AV1", 1843, 146_178_264),
                ("303", "1080p60", "WebM", "VP9", 3418, 271_137_391),
                ("135", "480p", "MP4", "H.264", 535, 42_449_825),
            ]
        );
    }

    /// 别的网站：自己带声音的不再加声音；带水印的、加密的、编号写不进选择器的不列；没给编码、大小的照样列；HDR 单独一行
    #[test]
    fn other_streams() {
        let v = json!({"duration": 100.0, "formats": [
            {"format_id": "a", "ext": "m4a", "vcodec": "none", "acodec": "aac", "tbr": 100.0},
            {"format_id": "http-720", "ext": "mp4", "vcodec": "h264", "acodec": "aac", "height": 720, "tbr": 2000.0},
            {"format_id": "raw", "ext": "mp4", "height": 480},
            {"format_id": "wm", "ext": "mp4", "vcodec": "h264", "acodec": "aac", "height": 1080, "format_note": "watermarked"},
            {"format_id": "drm", "ext": "mp4", "vcodec": "h264", "acodec": "aac", "height": 1080, "has_drm": true},
            {"format_id": "a+b", "ext": "mp4", "vcodec": "h264", "acodec": "aac", "height": 1080},
            {"format_id": "337", "ext": "webm", "vcodec": "vp09.02.51.10", "acodec": "none", "height": 720, "tbr": 3000.0, "dynamic_range": "HDR10"}]});
        let s = from_ytdlp(&v).streams;
        assert_eq!(s.iter().map(|x| (x.id.as_str(), x.kbps, x.bytes, x.hdr)).collect::<Vec<_>>(), [("http-720", Some(2000), Some(25_000_000), false), ("337", Some(3100), Some(38_750_000), true), ("raw", None, None, false)]);
        // 编码不知道时不带这个字段
        assert!(serde_json::to_value(&s[2]).unwrap().get("codec").is_none());
        // 只有 AAC 可配的 VP9 存成 MP4（WebM 装不下 AAC）；有 WebM 的声音就还是 WebM
        assert_eq!((s[1].fmt.as_str(), s[1].codec.as_str()), ("MP4", "VP9"));
        let mut v = v;
        v["formats"].as_array_mut().unwrap().push(json!({"format_id": "o", "ext": "webm", "vcodec": "none", "acodec": "opus", "tbr": 90.0}));
        assert_eq!(from_ytdlp(&v).streams[1].fmt, "WebM");
        // 50 帧和 60 帧是两行；30 帧以下的算一行，留码率高的
        let f = |id: &str, fps: f64, tbr: f64| json!({"format_id": id, "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a", "height": 720, "fps": fps, "tbr": tbr});
        let v = json!({"duration": 100.0, "formats": [f("a", 24.0, 900.0), f("b", 30.0, 1000.0), f("c", 50.0, 1500.0), f("d", 59.94, 1400.0)]});
        assert_eq!(from_ytdlp(&v).streams.iter().map(|x| (x.id.as_str(), x.label.as_str())).collect::<Vec<_>>(), [("c", "720p50"), ("d", "720p60"), ("b", "720p")]);
    }

    /// 插件比对用的编号：X 的帖子 yt-dlp 回的 `id` 是媒体编号（和网页上封面地址 amplify_video_thumb/<编号>/ 里的一样，2026-11-28 实测）
    #[test]
    fn ytdlp_id() {
        let v = json!({"id": "2126337185918201857", "display_id": "2126359984024027269", "title": "x", "duration": 5.0,
            "formats": [{"vcodec": "avc1", "acodec": "mp4a", "height": 720, "tbr": 900.0}]});
        let p = from_ytdlp(&v);
        assert_eq!(p.id.as_deref(), Some("2126337185918201857"));
        assert_eq!(serde_json::to_value(&p).unwrap()["id"], "2126337185918201857");
    }

    /// 插件菜单的「字幕」：读清晰度时顺便带回字幕列表和视频语言（YouTube 自动字幕只列原始语言那一条）
    #[test]
    fn ytdlp_subs() {
        let v = json!({"id": "x", "language": "en", "duration": 5.0, "formats": [{"vcodec": "avc1", "acodec": "mp4a", "height": 720, "tbr": 900.0}],
            "subtitles": {"zh-Hans": [{"ext": "vtt", "name": "Chinese (Simplified)"}], "live_chat": [{"ext": "json"}]},
            "automatic_captions": {"en-orig": [{"ext": "vtt", "name": "English (Original)"}], "en": [{"ext": "vtt"}], "de-en": [{"ext": "vtt"}], "fr": [], "ja": [], "ko": [], "es": [], "it": []}});
        let p = from_ytdlp(&v);
        assert_eq!(p.lang.as_deref(), Some("en"));
        let j = serde_json::to_value(&p).unwrap();
        assert_eq!(j["subs"], json!([{"code": "zh-Hans", "name": "Chinese (Simplified)", "auto": false}, {"code": "en-orig", "name": "English", "auto": true}]));
    }

    /// 竖屏的清晰度按短边叫（插件发现：B 站竖屏列成「1920p、854p、640p」）。bilibili-d0e5fb 是 864×1920
    #[test]
    fn vertical_labels() {
        let v = json!({"title": "竖屏", "duration": 100.0, "width": 864, "height": 1920, "formats": [
            {"format_id": "100026", "vcodec": "av01", "acodec": "none", "width": 864, "height": 1920, "tbr": 1000.0},
            {"format_id": "100024", "vcodec": "av01", "acodec": "none", "width": 480, "height": 854, "tbr": 500.0},
            {"format_id": "100023", "vcodec": "av01", "acodec": "none", "width": 360, "height": 640, "tbr": 300.0},
            {"format_id": "30280", "vcodec": "none", "acodec": "mp4a", "abr": 128.0, "filesize": 1_600_000}]});
        let p = from_ytdlp(&v);
        assert_eq!(p.qualities.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(), ["864p", "480p", "360p"]);
        assert_eq!(p.height, Some(864));
        // 横屏照旧按高度
        let h = json!({"duration": 10.0, "formats": [{"vcodec": "avc1", "width": 1920, "height": 1080, "tbr": 4000.0}, {"vcodec": "avc1", "width": 1920, "height": 800, "tbr": 3000.0}]});
        assert_eq!(from_ytdlp(&h).qualities.iter().map(|q| q.label.as_str()).collect::<Vec<_>>(), ["1080p", "800p"]);
        assert_eq!(short_edge(&json!({"height": 720})), Some(720));
    }

    #[test]
    fn cache_roundtrip() {
        let v = ProbeInfo { kind: "file".into(), size: Some(3), ..Default::default() };
        remember("https://cache.test/a.mp4", &v);
        assert_eq!(cached("https://cache.test/a.mp4").unwrap().size, Some(3));
        assert!(cached("https://cache.test/b.mp4").is_none());
    }
}
