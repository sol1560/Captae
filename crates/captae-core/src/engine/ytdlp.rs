//! yt-dlp 路径。先 `-J` 读信息（界面上的「读取视频信息」），再用 `--load-info-json` 下载，
//! 避免重复解析页面；进度用 `--progress-template` 输出成一行一条的机器可读格式。

use super::{Chapter, Ctx, MediaInfo, Output, SpeedMeter};
use crate::errors::{self, ErrorCode, Failure};
use crate::login::Auth;
use crate::model::{AddRequest, Entry, PlaylistRef};
use crate::tr;
use crate::tools::{Tool, Toolbox};
use crate::util::{clock, mb, safe_name};
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

const TAG: &str = "CAPTAE|";

/// 读取信息最多等多久（YouTube 带 deno 平均 3 秒；慢的网站、长播放列表要久一些）
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(120);
/// 播放列表最多列多少条（频道、超长列表只列前面这些）
pub const MAX_ENTRIES: u32 = 500;
/// YouTube 的合辑没有尽头，越往后离原来的视频越远：只列前面这些
pub const MAX_MIX: u32 = 100;
/// YouTube 默认客户端读不到公开视频时换用的一组 player_client。
/// 2026-11-23 用 yt-dlp 2026.10.26 实测（换一组客户端的做法见 docs/DESIGN.md 第 4.1 节）
pub const YT_ALT_CLIENTS: &str = "tv_simply,web_embedded";

pub fn info_from_json(v: &Value) -> MediaInfo {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let mut subs: Vec<String> = v
        .get("subtitles")
        .and_then(Value::as_object)
        .map(|m| m.keys().filter(|k| *k != "live_chat").cloned().collect())
        .unwrap_or_default();
    subs.sort();
    MediaInfo {
        title: s("title"),
        description: s("description"),
        uploader: s("uploader").or_else(|| s("channel")),
        duration: v.get("duration").and_then(Value::as_f64),
        thumbnail: s("thumbnail"),
        webpage_url: s("webpage_url"),
        extractor: s("extractor_key").or_else(|| s("extractor")),
        width: v.get("width").and_then(Value::as_u64).map(|x| x as u32),
        height: v.get("height").and_then(Value::as_u64).map(|x| x as u32),
        ext: s("ext"),
        filesize: v.get("filesize").or_else(|| v.get("filesize_approx")).and_then(Value::as_u64),
        subtitles: subs,
        live_status: s("live_status"),
        id: s("id").filter(|i| !i.trim().is_empty()),
        date: upload_date(v),
        chapters: chapters(v),
    }
}

/// 上传日期，`2026-12-30`。有的网站只给时间戳（抖音、Threads）
fn upload_date(v: &Value) -> Option<String> {
    let day = |k: &str| {
        let s = v.get(k)?.as_str()?;
        (s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..]))
    };
    day("upload_date").or_else(|| day("release_date")).or_else(|| {
        let t = v.get("timestamp").or_else(|| v.get("release_timestamp"))?.as_f64()?;
        let d = time::OffsetDateTime::from_unix_timestamp(t as i64).ok()?;
        Some(format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()))
    })
}

/// 章节。太多的（自动生成的、有毛病的）只要前面这些
const MAX_CHAPTERS: usize = 500;

fn chapters(v: &Value) -> Vec<Chapter> {
    let list = v.get("chapters").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .take(MAX_CHAPTERS)
        .filter_map(|c| {
            let n = |k: &str| c.get(k).and_then(Value::as_f64).filter(|x| x.is_finite() && *x >= 0.0);
            let (start, end) = (n("start_time")?, n("end_time")?);
            let title = c.get("title").and_then(Value::as_str).unwrap_or("").trim().chars().take(200).collect();
            (end > start).then_some(Chapter { start, end, title })
        })
        .collect()
}

/// 下载时要知道的视频形状：竖屏（清晰度按短边，选格式要按宽度）、单张图片（不装进 MP4）
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shape {
    pub vertical: bool,
    pub image: bool,
}

impl Shape {
    pub fn of(info: Option<&MediaInfo>) -> Shape {
        let Some(m) = info else { return Shape::default() };
        Shape {
            vertical: matches!((m.width, m.height), (Some(w), Some(h)) if h > w),
            image: m.ext.as_deref().is_some_and(|e| crate::detect::media_kind_of_ext(e) == "image"),
        }
    }
}

/// 要 MP4 时给 yt-dlp 的排序（`-S`，从左到右依次比）：清晰度 → 容器 MP4 / M4A → 编码 H.264 → 声音 M4A，见 [`download_args`]
pub const MP4_SORT: &str = "res,ext:mp4:m4a,vcodec:h264,acodec:m4a";

/// 画质选项 → yt-dlp 格式选择器。清晰度按短边叫：竖屏视频的「1080p」是宽 1080，按宽度选
pub fn format_selector(req: &AddRequest, no_watermark: bool, vertical: bool) -> String {
    if let Some(id) = req.stream.as_deref().filter(|id| !req.audio_only && stream_id_ok(id)) {
        // 点名要的那一路。写成 [format_id="…"]：直接写编号的话，叫 mp4、best 的编号会被当成关键字；
        // 引号不能省：2026.10.26 的 yt-dlp 把不带引号的纯数字当数值比，YouTube 的编号永远对不上，悄悄退回按清晰度挑（12.12 没这个问题）。
        // 声音挑和容器配得上的（WebM 装不进 AAC）；这一路自己带声音时 yt-dlp 不再加。这一路没有了，按清晰度挑最接近的
        let v = format!("bv*[format_id=\"{id}\"]");
        let a = if req.format.as_deref().is_some_and(|f| f.eq_ignore_ascii_case("WebM")) { "webm" } else { "m4a" };
        let rest = format_selector(&AddRequest { quality: req.quality.clone(), ..Default::default() }, no_watermark, vertical);
        return format!("{v}+ba[ext={a}]/{v}+ba/{v}/{rest}");
    }
    let side = if vertical { "width" } else { "height" };
    let base = if req.audio_only && req.record_live {
        // 直播多半没有单独的声音，要连画面一起录下来再抽：录 720p 起最小的那档，不录 1080p 原画。
        // 不再往下降：抖音各档的声音一样，YouTube 480p 以下的声音差
        format!("ba/w[{side}>=720]/b")
    } else if req.audio_only && crate::sites::douyin::is_douyin(&req.url) {
        // 短视频没有单独的声音，只能从带画面的里抽：`normal_540_0`、`normal_720_0` 是 128k 的普通 AAC，
        // 最大的 1080p 反而只有五六十 k（DESIGN 4.8），下它又慢又难听
        "ba/b[format_id=normal_540_0]/b[format_id=normal_720_0]/b".to_string()
    } else if req.audio_only {
        "ba/b".to_string()
    } else {
        match req.quality.as_deref().and_then(|q| q.trim_end_matches('p').parse::<u32>().ok()) {
            Some(h) => format!("bv*[{side}<={h}]+ba/b[{side}<={h}]/bv*+ba/b"),
            None => "bv*+ba/b".to_string(),
        }
    };
    if no_watermark {
        // TikTok / 抖音提取器会给带水印的格式标 format_note=watermarked，优先选没有水印的那条
        let clean: Vec<String> = base.split('/').map(|s| format!("{s}[format_note!*=watermark]")).collect();
        format!("{}/{}", clean.join("/"), base)
    } else {
        base
    }
}

/// 能放进格式选择器的编号：字母、数字、点、下划线、横线
pub fn stream_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// 选好的清晰度（`1080p` → 1080）。没选、选「最高可用」、只要声音时 None
pub fn picked_side(req: &AddRequest) -> Option<u32> {
    req.quality.as_deref().filter(|_| !req.audio_only).and_then(|q| q.trim_end_matches('p').parse().ok())
}

/// 照 `req` 选的清晰度，这次该拿到的画面短边是多少（和 [`format_selector`] 选的是同一档）：不超过选的那档里最大的，都超过就是最大的那个。
/// `raw` 是 `-J` 的结果。一档都不知道多大时 None
pub fn wanted_side(req: &AddRequest, raw: &Value, no_watermark: bool) -> Option<u32> {
    let side = |f: &Value| {
        let n = |k: &str| f.get(k).and_then(Value::as_u64).map(|x| x as u32);
        n("height").map(|h| n("width").map_or(h, |w| w.min(h)))
    };
    let all: Vec<&Value> = raw.get("formats").and_then(Value::as_array).into_iter().flatten().filter(|f| f.get("vcodec").and_then(Value::as_str) != Some("none") && f.get("has_drm") != Some(&Value::Bool(true))).collect();
    let clean = |f: &&Value| !f.get("format_note").and_then(Value::as_str).is_some_and(|n| n.contains("watermark"));
    let pick = |v: Vec<u32>| v.iter().copied().filter(|x| picked_side(req).map_or(true, |q| *x <= q)).max().or_else(|| v.into_iter().max());
    no_watermark.then(|| pick(all.iter().copied().filter(clean).filter_map(side).collect())).flatten().or_else(|| pick(all.iter().copied().filter_map(side).collect())).or_else(|| side(raw))
}

/// 每个任务自己的中间文件目录（`<保存位置>/.captae-tmp/<任务的链接算出来的名字>`）：暂停后继续还是同一个目录，能接着下；
/// 失败、取消时能整个删掉，不会碰到别的任务的（FIXES 第 6 项：失败以后 .captae-tmp 里留下 dummy.unknown_video）
/// 点名要了某一路的（`stream`）另用一个目录：同一个视频的两路一起下时不抢同一份中间文件
pub fn temp_dir(out_dir: &Path, url: &str, item: Option<u32>, stream: Option<&str>) -> PathBuf {
    let mut u = url.to_string();
    if let Some(n) = item {
        u.push_str(&format!("#item={n}"));
    }
    if let Some(s) = stream {
        u.push_str(&format!("#stream={s}"));
    }
    let key = crate::util::url_key(&u);
    out_dir.join(".captae-tmp").join(&key[..12.min(key.len())])
}

/// 构建下载参数（不含 URL）。单独拆出来方便测试。`remux`：MP4 时要不要让 yt-dlp 自己转封装（转不了时改由 Captae 转码）
#[allow(clippy::too_many_arguments)]
pub fn download_args(req: &AddRequest, out_dir: &Path, tmp: &Path, ffmpeg: Option<&Path>, use_aria2: Option<(&Path, u32)>, no_watermark: bool, shape: Shape, remux: bool) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "--newline".into(),
        "--progress".into(),
        "--no-playlist".into(),
        "--no-mtime".into(),
        "-c".into(),
        "--progress-template".into(),
        format!("download:{TAG}P|%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(info.format_id)s"),
        "--print".into(),
        format!("after_move:{TAG}N|%(format_note)s"),
        "--print".into(),
        format!("after_move:{TAG}I|%(id)s"),
        "--print".into(),
        format!("after_move:{TAG}F|%(filepath)s"),
        "-P".into(),
        out_dir.display().to_string(),
        "-P".into(),
        format!("temp:{}", tmp.display()),
        "-o".into(),
        out_template(req.section.as_ref(), None),
        "-f".into(),
        format_selector(req, no_watermark, shape.vertical),
    ];
    if let Some(sec) = req.section.filter(|_| !shape.image) {
        // 只下一段：yt-dlp 交给 ffmpeg 从网址里截（不整个下完）。精确剪切时在剪切点补关键帧（要重新编码，慢）
        a.extend(["--download-sections".into(), sec.ytdlp()]);
        if sec.precise {
            a.push("--force-keyframes-at-cuts".into());
        }
    }
    if let Some(f) = ffmpeg {
        a.push("--ffmpeg-location".into());
        a.push(f.display().to_string());
    }
    let fmt = req.format.as_deref().unwrap_or("MP4").to_ascii_uppercase();
    if shape.image {
        // 单张图片（picsum、Truth Social 引用帖）：照原样存，不装进 MP4（FIXES 第 8 项）
    } else if req.audio_only {
        a.push("-x".into());
        let af = match fmt.as_str() {
            "MP3" => Some("mp3"),
            "AAC" | "M4A" => Some("m4a"),
            "FLAC" => Some("flac"),
            "WAV" => Some("wav"),
            _ => None,
        };
        if let Some(af) = af {
            a.extend(["--audio-format".into(), af.into(), "--audio-quality".into(), "0".into()]);
        }
    } else {
        match fmt.as_str() {
            // 先比清晰度，同一档里再挑 MP4 容器、H.264（issue #26）：原来 vcodec:h264 排在 res 前面，YouTube 的 H.264 最高 1080p，
            // 选了 4K 也下成 1080p。现在 4K 取的是 MP4 里的 AV1（YouTube 的 VP9 4K 只有 WebM），1080p 及以下照旧是 H.264。
            // 代价：Archive.org 那种只有 mp4 240p 和 ogv 304p 的会选 ogv，转不进 MP4，走 download_as 里「按原格式下完再转」那条兜底（FIXES 第 16 项）
            "MP4" if remux => a.extend(["-S".into(), MP4_SORT.into(), "--merge-output-format".into(), "mp4".into(), "--remux-video".into(), "mp4".into()]),
            "MP4" => a.extend(["-S".into(), MP4_SORT.into()]),
            // 声音也要写明 webm：只写 ext:webm 时声音照默认挑 AAC（m4a），WebM 装不进，合并失败（2026-12-30 用真的 YouTube 格式表试出来的）
            "WEBM" => a.extend(["-S".into(), "ext:webm:webm".into(), "--merge-output-format".into(), "webm".into()]),
            "MKV" => a.extend(["--merge-output-format".into(), "mkv".into()]),
            _ => {}
        }
    }
    if let Some(n) = req.playlist_item {
        // 多视频帖子里选中的那一个（信息过期、要重新解析时才用得上）
        a.extend(["--playlist-items".into(), n.to_string()]);
    }
    if let Some(n) = req.threads {
        // DASH / HLS 分段站点：同时下几段，跟着「下载加速」走
        a.extend(["-N".into(), (n / 2).clamp(1, 8).to_string()]);
    }
    // 录直播不加（0.5.0 发版前审查低-1）：直播流没有总长度，按块发 Range 服务器可能回 206 / 416，录到一半就停；aria2 那边录直播本来就关掉了
    let bilibili_chunked = req.section.is_none()
        && !shape.image
        && !req.record_live
        && is_bilibili_url(&req.url)
        && !req.raw_args.as_ref().is_some_and(|args| {
            args.iter().any(|arg| arg == "--http-chunk-size" || arg.starts_with("--http-chunk-size="))
        })
        && !req.headers.keys().any(|key| key.eq_ignore_ascii_case("Range"));
    if bilibili_chunked {
        // 部分 B 站 CDN 要求媒体请求带 Range（yt-dlp #17847），用 8 MiB 分块让第一请求也带上。
        a.extend(["--http-chunk-size".into(), "8388608".into()]);
    }
    // 只下一段时 yt-dlp 用 ffmpeg 下，不交给 aria2c
    if let Some((aria, n)) = use_aria2.filter(|_| req.section.is_none() || shape.image) {
        a.extend([
            "--downloader".into(),
            format!("{}", aria.display()),
            "--downloader".into(),
            "m3u8,dash:native".into(),
            "--downloader-args".into(),
            format!("aria2c:-x{n} -s{n} -k1M"),
        ]);
        if bilibili_chunked {
            // B 站拆开的音视频常是独立的 HTTPS 文件，dash:native 管不到；分块要用原生 HTTP 下载器。
            a.extend(["--downloader".into(), "http:native".into()]);
        }
    }
    for (k, v) in &req.headers {
        a.push("--add-headers".into());
        a.push(format!("{k}:{v}"));
    }
    if let Some(raw) = &req.raw_args {
        a.extend(raw.iter().cloned());
    }
    a
}

/// 下完会是什么扩展名（小写）；说不准的（只要声音又要保持原格式：抽出来是 opus 还是 m4a 要看下的是哪一路）回 None
pub fn final_ext(req: &AddRequest, info: Option<&MediaInfo>) -> Option<String> {
    let own = || info.and_then(|m| m.ext.as_deref()).map(str::to_ascii_lowercase);
    let fmt = req.format.as_deref().unwrap_or("MP4").to_ascii_uppercase();
    if Shape::of(info).image {
        return own();
    }
    match (req.audio_only, fmt.as_str()) {
        (true, "MP3" | "FLAC" | "WAV" | "M4A") => Some(fmt.to_ascii_lowercase()),
        (true, "AAC") => Some("m4a".into()),
        (true, _) => None,
        (false, "MP4" | "WEBM" | "MKV") => Some(fmt.to_ascii_lowercase()),
        (false, _) => own(),
    }
}

/// 文件名的主干是不是按这个标题起的：标题本身、「标题 [编号]」、再加「 (2)」。yt-dlp 会把文件名里不能用的字符换成全角的、
/// 按字节截短，所以只比字母和数字，标题很长时比前面那一段
pub fn named_after(stem: &str, title: &str) -> bool {
    static TAIL: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"^(.+?)(?: \[[^\[\]]+\])?(?: \(\d+\))?$").unwrap());
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let t = norm(title);
    let same = |s: &str| {
        let n = norm(s);
        n == t || (n.is_empty() && t.is_empty()) || (s.len() >= 120 && !n.is_empty() && t.starts_with(&n))
    };
    same(stem) || TAIL.captures(stem).is_some_and(|c| same(&c[1]))
}

/// 输出文件名。只下一段时在标题后面加上这一段的时间，和素材库剪辑的片段一样（「标题 1.23-4.56.mp4」）。
/// 没写结束时间时用视频的时长 `dur`（读取信息时拿到的），还不知道就只写开始
pub fn out_template(sec: Option<&crate::model::Section>, dur: Option<f64>) -> String {
    // 文件名里的 % 是 yt-dlp 模板的记号；trim_label 只有数字、点和逗号，不用转义
    format!("%(title).150B{}.%(ext)s", section_tail(sec, dur))
}

/// 只下一段时文件名最后加的时间：「 1.23-4.56」
fn section_tail(sec: Option<&crate::model::Section>, dur: Option<f64>) -> String {
    sec.map(|s| format!(" {}-{}", crate::ffmpeg::trim_label(s.start), s.end.or(dur).map(crate::ffmpeg::trim_label).unwrap_or_default())).unwrap_or_default()
}

// ------------------------------------------------------------------ 读取信息

/// 读取信息要的参数。
pub struct ProbeReq<'a> {
    pub url: &'a str,
    pub headers: &'a BTreeMap<String, String>,
    /// 多视频帖子里的第几个（`--playlist-items`）
    pub item: Option<u32>,
    /// 正在直播也照样读（从现在开始录）
    pub record_live: bool,
    /// 自动重试时写一句给人看的说明（任务日志）
    pub note: &'a (dyn Fn(String) + Send + Sync),
    /// 这次要带的登录状态（没有就是 None）
    pub auth: Option<&'a Auth>,
    /// 一开始就加上的参数（YouTube 下载时 403，换一组客户端重新读：`youtube:player_client=…`）
    pub extra: Vec<String>,
}

/// 读取信息的结果。
#[derive(Debug, Clone)]
pub enum Probed {
    /// 单个视频。`raw` 是 yt-dlp 的原始 JSON（下载时 `--load-info-json` 用）；
    /// `extra` 是读取时额外加过的参数（YouTube 换了客户端），下载时照用
    Video { info: MediaInfo, raw: Value, playlist: Option<PlaylistRef>, extra: Vec<String> },
    /// 播放列表、多视频帖子：等用户选条目。`id` 是列表本身的编号（Instagram 多图帖子是帖子的短编号，插件拿它比对是不是这条帖子）
    List { title: Option<String>, entries: Vec<Entry>, id: Option<String> },
    /// 图集（小红书图文笔记、抖音图集）：不走 yt-dlp，engine/gallery.rs 一张一张下
    Gallery(crate::engine::gallery::Gallery),
    /// 微信视频号的分享链接：借元宝解析出来的直链和解密种子（channels.rs），queue.rs 的 run_channels 下
    Channels(crate::channels::Video),
}

pub fn is_youtube(url: &str) -> bool {
    errors::site_name(url) == Some("YouTube")
}

/// YouTube 链接里的视频 id（watch?v=、youtu.be/、shorts/、live/、embed/）。
pub fn youtube_id(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let ok = |s: &str| (s.len() == 11 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| s.to_string());
    if host == "youtu.be" {
        return ok(u.path_segments()?.next()?);
    }
    if !(host == "youtube.com" || host.ends_with(".youtube.com") || host.ends_with("youtube-nocookie.com")) {
        return None;
    }
    if let Some((_, v)) = u.query_pairs().find(|(k, _)| k == "v") {
        return ok(&v);
    }
    let mut seg = u.path_segments()?;
    match seg.next()? {
        "shorts" | "live" | "embed" | "v" => ok(seg.next()?),
        _ => None,
    }
}

/// YouTube `watch?v=…&list=…`：这个视频属于哪个播放列表。
pub fn youtube_list_of(url: &str) -> Option<PlaylistRef> {
    let video = youtube_id(url)?;
    let u = url::Url::parse(url.trim()).ok()?;
    let id = list_param(&u)?;
    // 合辑的列表地址本来就当列表读（youtube_mix）；普通列表的地址带着 v= 时 yt-dlp 只读那一个视频，照样说它在哪个列表里
    if u.path().starts_with("/playlist") && is_mix(&id) {
        return None;
    }
    // 合辑的列表页打不开（YouTube 回「This playlist type is unviewable」），要从里面的一个视频打开：把视频编号也写进地址（youtube_mix 认它）
    let url = if is_mix(&id) { format!("https://www.youtube.com/playlist?list={id}&v={video}") } else { format!("https://www.youtube.com/playlist?list={id}") };
    Some(PlaylistRef { url, id, ..Default::default() })
}

fn list_param(u: &url::Url) -> Option<String> {
    let id = u.query_pairs().find(|(k, _)| k == "list").map(|(_, v)| v.to_string())?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then_some(id)
}

/// YouTube 的合辑（Mix）：按一个视频推荐出来的一串，没有尽头。编号以 RD 开头；RDCLAK 开头的是 YouTube Music 编的普通播放列表
fn is_mix(id: &str) -> bool {
    id.starts_with("RD") && !id.starts_with("RDCLAK")
}

/// 合辑的列表地址（`playlist?list=RD…`，后面多半带着 `&v=`）→ 能打开它的看视频页地址。不是合辑、不知道从哪个视频开始的返回 None
pub fn youtube_mix(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    if !is_youtube(url) || !u.path().starts_with("/playlist") {
        return None;
    }
    let id = list_param(&u).filter(|id| is_mix(id))?;
    // 没带视频编号时：最常见的那种编号就是 RD 加视频编号
    let video = youtube_id(url).or_else(|| id.strip_prefix("RD").filter(|v| v.len() == 11).map(str::to_string))?;
    Some(format!("https://www.youtube.com/watch?v={video}&list={id}"))
}

// B 站分 P 的几个函数在 sites/bilibili.rs，这里留着原来的名字
pub use crate::sites::bilibili::{pagelist_count, parts as bilibili_parts, set as bilibili_set, set_of as bilibili_set_of};
use crate::sites::bilibili::is_link as is_bilibili_url;

/// YouTube oEmbed：Some(true) 公开视频，Some(false) 不公开或不存在，None 没问到（网络问题）。
pub async fn youtube_public(http: &reqwest::Client, url: &str) -> Option<bool> {
    let id = youtube_id(url)?;
    let watch = format!("https://www.youtube.com/watch?v={id}");
    let api = url::Url::parse_with_params("https://www.youtube.com/oembed", &[("url", watch.as_str()), ("format", "json")]).ok()?;
    let r = http.get(api).timeout(Duration::from_secs(15)).send().await.ok()?;
    match r.status().as_u16() {
        200 => Some(true),
        400 | 401 | 403 | 404 => Some(false),
        _ => None,
    }
}

/// YouTube 按会话做实验时的几种报错（DIAGNOSIS 第 1 节）：公开视频也可能这样，换一组客户端常常就好了。
pub(crate) fn youtube_flaky(f: &Failure) -> bool {
    if f.code == ErrorCode::Tool {
        return false;
    }
    let r = f.raw.to_lowercase();
    ["this video is not available", "requested format is not available", "no video formats found", "page needs to be reloaded", "video unavailable"].iter().any(|k| r.contains(k))
}

async fn run_probe(tools: &Toolbox, url: &str, headers: &BTreeMap<String, String>, item: Option<u32>, extra: &[String], auth: Option<&Auth>) -> std::result::Result<Value, Failure> {
    // 登录状态：临时 cookies 文件只给这一次的 yt-dlp 用，这个函数返回（或者被取消）时 `_cookies` 被丢掉，文件就删了
    let (auth_args, _cookies) = match auth {
        Some(a) => a.ytdlp().map_err(|e| errors::from_anyhow(&e, url))?,
        None => (vec![], None),
    };
    let mut c = tools.command(Tool::YtDlp).map_err(|e| errors::from_anyhow(&e, url))?;
    c.arg("-J");
    // B 站：yt-dlp 列合集、收藏夹、UP 主的视频时只给视频编号，标题在它请求到的接口回复里、但没有交出来。让它把请求到的网页也存一份，自己从里面补
    let pages = crate::sites::bilibili::pages_dir(tools, url);
    if let Some(d) = &pages {
        c.arg("--write-pages").current_dir(d.path());
    }
    let mix = youtube_mix(url);
    // B 站多 P：yt-dlp 把分 P 当播放列表，加了 --no-playlist 就只给第 1 P（哪些链接要当列表读由站点模块说，sites/bilibili.rs）
    if mix.is_none() && !crate::sites::keeps_playlist(url) {
        c.arg("--no-playlist");
    }
    match item {
        Some(n) => {
            c.arg("--playlist-items").arg(n.to_string());
        }
        // 播放列表只列条目（标题、时长、缩略图），不逐个解析，快很多
        None => {
            c.args(["--flat-playlist", "--playlist-end"]).arg(if mix.is_some() { MAX_MIX } else { MAX_ENTRIES }.to_string());
        }
    }
    for (k, v) in headers {
        c.arg("--add-headers").arg(format!("{k}:{v}"));
    }
    // 地址前面的 `--`：以 - 开头的一律当地址，不会被当成 yt-dlp 的选项（`--exec` 能跑命令）
    c.args(auth_args).args(extra).arg("--").arg(mix.as_deref().unwrap_or(url));
    let r = crate::tools::run_full(c, PROBE_TIMEOUT).await?;
    // 报错进任务记录、错误原文、AI 助手之前，先把 cookie 的值抹掉
    let stderr = match auth {
        Some(a) => a.redact(&r.stderr),
        None => r.stderr,
    };
    if !r.ok {
        return Err(errors::classify(&stderr, url));
    }
    let mut v = serde_json::from_slice(&r.stdout).map_err(|e| Failure::new(ErrorCode::Tool, tr!("Captae Engine 返回的信息读不了"), format!("{}\n{stderr}", tr!("yt-dlp 返回的 JSON 无法解析：{error}", error = e))))?;
    if let Some(d) = &pages {
        crate::sites::bilibili::fill(&mut v, &crate::sites::bilibili::read_pages(d.path()));
    }
    Ok(v)
}

/// yt-dlp `-J` 的结果里，每个格式的 `cookies` 字段是这个格式适用的 cookies（明文，见 YoutubeDL._calc_headers）。
/// 结果要存成 info.json 给下载用，存之前去掉其中我们带进去的登录 cookie（按值，或按名字加域名认）；
/// 网站在读取过程中自己种下的留着（有的网站下载时要用）。下载时会重新带上临时 cookies 文件。
pub fn strip_auth_cookies(v: &mut Value, auth: &Auth) {
    if auth.cookies.is_empty() {
        return;
    }
    match v {
        Value::Object(m) => {
            if let Some(Value::String(s)) = m.get("cookies") {
                let kept = filter_cookie_field(s, auth);
                if kept.is_empty() {
                    m.remove("cookies");
                } else {
                    m.insert("cookies".into(), Value::String(kept));
                }
            }
            if let Some(Value::Object(h)) = m.get_mut("http_headers") {
                h.retain(|k, _| !k.eq_ignore_ascii_case("cookie"));
            }
            for (_, x) in m.iter_mut() {
                strip_auth_cookies(x, auth);
            }
        }
        Value::Array(a) => {
            for x in a {
                strip_auth_cookies(x, auth);
            }
        }
        _ => {}
    }
}

/// `"SESSDATA=v; Domain=.bilibili.com; Path=/; Secure; Expires=1; buvid3=x; Domain=.bilibili.com"` → 去掉登录状态里的那几个
fn filter_cookie_field(s: &str, auth: &Auth) -> String {
    const ATTRS: &[&str] = &["domain", "path", "expires", "max-age", "secure", "httponly", "version", "samesite", "comment"];
    let mut groups: Vec<Vec<&str>> = vec![];
    for tok in s.split(';').map(str::trim).filter(|t| !t.is_empty()) {
        let key = tok.split('=').next().unwrap_or("").trim().to_ascii_lowercase();
        match groups.last_mut() {
            Some(g) if ATTRS.contains(&key.as_str()) => g.push(tok),
            _ => groups.push(vec![tok]),
        }
    }
    groups
        .into_iter()
        .filter(|g| {
            let (name, val) = g[0].split_once('=').unwrap_or((g[0], ""));
            let val = val.trim().trim_matches('"');
            let dom = g.iter().find_map(|t| t.split_once('=').filter(|(k, _)| k.trim().eq_ignore_ascii_case("domain")).map(|(_, d)| d.trim().trim_start_matches('.')));
            !auth.cookies.iter().any(|c| (c.value.len() >= 6 && c.value == val) || (c.name == name.trim() && dom.is_some_and(|d| d.eq_ignore_ascii_case(c.bare_domain()))))
        })
        .map(|g| g.join("; "))
        .collect::<Vec<_>>()
        .join("; ")
}

// ------------------------------------------------------------------ 读取结果的缓存（手机端：读取不做两遍）
//
// 手机上输入卡先「读取信息」（probe.rs，界面上有流光），用户点下载以后队列的读取阶段又调一次 yt-dlp，YouTube 一次要 20 多秒。
// 所以手机上把 yt-dlp 读到的结果按「链接 + 条目 + 是否录直播 + 请求头」记 10 分钟（和 probe.rs 的缓存一样长），
// 加任务时同一条链接直接用（下载照旧 `--load-info-json` 这份 JSON，等于原来读第二遍的结果）。
// 带了登录状态（cookies）或额外参数（YouTube 换客户端重读）的不记、也不用：登录以后能看到的不一样，也不能把登录状态留在内存里。
// 桌面端（DesktopRunner）不开，行为和原来一样。

const PROBE_TTL: Duration = Duration::from_secs(600);

type ProbeCache = std::sync::Mutex<HashMap<String, (std::time::Instant, Probed)>>;
static PROBE_CACHE: std::sync::LazyLock<ProbeCache> = std::sync::LazyLock::new(Default::default);

/// 缓存的键；这次不该用缓存时 None
fn probe_cache_key(tools: &Toolbox, r: &ProbeReq<'_>) -> Option<String> {
    if tools.runner.kind() == "desktop" || r.auth.is_some_and(|a| !a.is_empty()) || !r.extra.is_empty() {
        return None;
    }
    let headers = serde_json::to_string(r.headers).unwrap_or_default();
    Some(format!("{}\n{:?}\n{}\n{headers}", crate::detect::canonical(r.url), r.item, r.record_live))
}

fn probe_cached(key: &str) -> Option<Probed> {
    let c = PROBE_CACHE.lock().unwrap();
    c.get(key).filter(|(t, _)| t.elapsed() < PROBE_TTL).map(|(_, v)| v.clone())
}

fn probe_remember(key: String, v: &Probed) {
    let mut c = PROBE_CACHE.lock().unwrap();
    c.retain(|_, (t, _)| t.elapsed() < PROBE_TTL);
    if c.len() > 100 {
        c.clear();
    }
    c.insert(key, (std::time::Instant::now(), v.clone()));
}

/// 读一个链接的信息：按站点解析的登记表依次问（`sites::probe`），最后一个是 yt-dlp（`-J`，[`probe_generic`]）。
/// 手机上 10 分钟内读过同一条链接（同样的条目、请求头，没带登录状态）直接用上次的结果，见上面
pub async fn probe_url(tools: &Toolbox, http: &reqwest::Client, r: &ProbeReq<'_>) -> std::result::Result<Probed, Failure> {
    // 内网地址的检查（要拦时才查，net.rs）：调用方多半已经查过，这里再查一次，以后新加的调用方不会漏。查在缓存前面
    crate::net::guard_url(tools, r.url).await.map_err(|e| crate::errors::from_anyhow(&e, r.url))?;
    let key = probe_cache_key(tools, r);
    if let Some(v) = key.as_deref().and_then(probe_cached) {
        tracing::info!("10 分钟内读过 {}，直接用上次读到的信息", r.url);
        return Ok(v);
    }
    let v = crate::sites::probe(tools, http, r).await?;
    if let Some(k) = key {
        probe_remember(k, &v);
    }
    Ok(v)
}

/// 登记表的最后一个：交给 yt-dlp 读。`start` 是理顺过的链接。
/// 超时、YouTube 换客户端重试、网络问题重试一次、播放列表列条目、直播判断，都在这里
pub async fn probe_generic(cx: &crate::sites::Cx<'_>, start: &str) -> std::result::Result<Probed, Failure> {
    let (tools, http, r) = (cx.tools, cx.http, cx.req);
    let start = start.to_string();
    let mut url = start.clone();
    let mut extra: Vec<String> = r.extra.clone();
    let mut tried_clients = extra.iter().any(|a| a.contains("player_client"));
    let (mut tried_again, mut followed, mut rolled_back) = (false, false, false);
    let mut channel: Option<String> = None;
    let mut public = None;
    loop {
        let res = run_probe(tools, &url, r.headers, r.item, &extra, r.auth).await;
        // 用的是自动更新的新版：出错时可能当场体检并退回上一个版本，退回了就用旧版再试一次。
        // 「yt-dlp 跟不上网站」以前算 unknown，体检照旧把它算作引擎出错（新版把某个提取器改坏了也是这样报）
        let outcome = res.as_ref().map(|_| ()).map_err(|f| if errors::is_engine_lag(f) { ErrorCode::Unknown } else { f.code });
        if crate::updater::note_result(tools, outcome).await && !rolled_back {
            rolled_back = true;
            (r.note)(tr!("yt-dlp 的新版出了问题，已经退回上一个版本，再试一次"));
            continue;
        }
        let mut f = match res {
            Ok(v) => match interpret(v, &url, r.item, r.record_live)? {
                Interp::Done(Probed::Video { mut info, mut raw, .. }) => {
                    // yt-dlp 没说出来的几样：试看片段、正在直播、不是媒体的直链、付费电影的预告片。
                    // 付费电影按这次实际读的地址比视频 id（跟过一层链接时，用户贴的地址里的 id 不算数）
                    if vet(http, &start, &url, &raw, r.record_live).await? {
                        // 要从现在开始录的直播：告诉 yt-dlp 这是直播（通用提取器找到的直播 HLS 它自己认不出来），
                        // 它才会交给 ffmpeg 一直录下去，收到「停止」（SIGINT）时当作正常结束、照常整理
                        mark_live(&mut raw);
                        info.live_status = Some("is_live".into());
                    }
                    // B 站：读网页时就看到了它属于哪个合集（bilibili::fill 放在这里），取出来，不留在信息文件里
                    let season = crate::sites::bilibili::take_season(&mut raw);
                    let playlist = match youtube_list_of(&start) {
                        Some(p) => Some(p),
                        None => crate::sites::playlist_of(http, &start).await.or(season),
                    };
                    return Ok(Probed::Video { info, raw, playlist, extra });
                }
                Interp::Done(g @ (Probed::Gallery(_) | Probed::Channels(_))) => return Ok(g),
                Interp::Done(Probed::List { title, mut entries, id }) => {
                    crate::sites::name_entries(http, &url, &mut entries).await;
                    let title = match &channel {
                        Some(c) => Some(tr!("{channel} · 频道里最新的视频", channel = c)),
                        None => title,
                    };
                    return Ok(Probed::List { title, entries, id });
                }
                // YouTube 频道主页：「条目」是 Videos / Live / Shorts 几个标签页，改读「视频」标签（FIXES 第 14 项）
                Interp::Tab { url: u, channel: c, label } if !followed => {
                    followed = true;
                    (r.note)(tr!("这是频道主页，列出「{tab}」标签里最新的视频（{url}）", tab = tab_name(label), url = u));
                    channel = Some(c);
                    url = u;
                    continue;
                }
                // 只有一条、而且是个链接（还没解析）：接着读那条
                Interp::Follow(u) if !followed => {
                    // 网页里写的地址：和用户贴的一样，只认 http / https，要拦内网时也查（2026-12-08 安全扫描 F3）
                    url = follow_target(&u)?;
                    crate::net::guard_url(tools, &url).await.map_err(|e| errors::from_anyhow(&e, &url))?;
                    followed = true;
                    continue;
                }
                Interp::Follow(u) | Interp::Tab { url: u, .. } => return Err(Failure::new(ErrorCode::NoMedia, tr!("这个网页里没有找到视频或音频"), format!("playlist entry is only a link: {u}"))),
            },
            Err(f) => f,
        };
        // Dailymotion 的报错按出口地区翻译了（印尼语「Konten pribadi」「Saluran offline」），看接口里的错误号
        if f.raw.contains("dailymotion said:") {
            if let Some(g) = dailymotion_failure(http, &url, &f).await {
                f = g;
            }
        }
        // YouTube：「不可用」一类先问 oEmbed 是不是公开视频，公开的换一组客户端再试一次
        if is_youtube(&start) && !tried_clients && youtube_flaky(&f) {
            tried_clients = true;
            public = youtube_public(http, &start).await;
            if public == Some(true) {
                (r.note)(tr!("YouTube 没给出视频（{reason}），视频是公开的，换一组客户端（{clients}）再试一次", reason = short(&f), clients = YT_ALT_CLIENTS));
                extra = alt_clients();
                continue;
            }
        }
        // 网络问题、说不清的，和「yt-dlp 跟不上网站」（以前算 unknown，照旧再试一次）
        if !tried_again && (f.code.transient() || errors::is_engine_lag(&f)) {
            tried_again = true;
            (r.note)(tr!("读取失败（{reason}），2 秒后自动重试", reason = short(&f)));
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        // 公开视频换了客户端还是读不到：YouTube 这次不给，过一会儿多半就好了
        if public == Some(true) && youtube_flaky(&f) {
            // 说法换了，原来的细分和短说法不再对得上
                f = Failure { code: ErrorCode::RateLimited, message: tr!("YouTube 这次没给出视频（视频是公开的），稍后自动重试"), reason: None, brief: None, ..f };
        }
        return Err(f);
    }
}

/// YouTube 换一组 player_client 的参数（读取时 A/B 实验、下载时 403 都用这一组）
pub fn alt_clients() -> Vec<String> {
    vec!["--extractor-args".into(), format!("youtube:player_client={YT_ALT_CLIENTS}")]
}

// ------------------------------------------------------------------ 读到以后再看一遍

/// 读到了单个视频，再看几样 yt-dlp 没说出来的（FIXES 第 6、7、10、13 项）。
/// `url` 是用户给的地址（理顺过的），`probed` 是这次交给 yt-dlp 读的地址（跟过一层链接时两个不一样）。
/// 返回这是不是要从现在开始录的直播（`record_live` 而且确实在直播）
async fn vet(http: &reqwest::Client, url: &str, probed: &str, v: &Value, record_live: bool) -> std::result::Result<bool, Failure> {
    if let Some(f) = youtube_paid(probed, v) {
        return Err(f);
    }
    if let Some(f) = preview(url, v) {
        return Err(f);
    }
    if v.get("direct").and_then(Value::as_bool) == Some(true) {
        if let Some(f) = direct_not_media(http, url, v).await {
            return Err(f);
        }
    }
    let live = match (record_live, v.get("live_status").and_then(Value::as_str) == Some("is_live")) {
        (true, true) => true,
        (true, false) => live_guess(http, v).await.is_some(),
        (false, _) => {
            if let Some(f) = live_guess(http, v).await {
                return Err(f);
            }
            false
        }
    };
    if live {
        return Ok(true);
    }
    if let Some(f) = vip_preview(http, url, v).await {
        return Err(f);
    }
    if let Some(f) = audius_gated(http, v).await {
        return Err(f);
    }
    Ok(false)
}

/// 标成正在直播（存进 info.json，下载时 `--load-info-json` 读的就是它）
pub fn mark_live(v: &mut Value) {
    if let Some(o) = v.as_object_mut() {
        o.insert("is_live".into(), Value::Bool(true));
        o.insert("live_status".into(), Value::String("is_live".into()));
        o.remove("duration");
        // yt-dlp 每处理一次正在直播的信息，就在标题后面加一次「 2026-11-24 06:11」（YoutubeDL.process_video_result）：
        // 读取（-J）时已经加过，下载（--load-info-json）时还会再加一次，文件名里就有两个日期。存盘前去掉读取时加的那个
        if let Some(t) = o.get("title").and_then(Value::as_str).map(strip_live_date) {
            o.insert("title".into(), Value::String(t));
        }
    }
}

/// 去掉标题末尾 yt-dlp 给直播加的日期（「 2026-11-24 06:11」）
pub fn strip_live_date(t: &str) -> String {
    static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r" \d{4}-\d{2}-\d{2} \d{2}:\d{2}$").unwrap());
    RE.replace(t, "").to_string()
}

/// Audius 付费解锁的曲目（页面写着 PAY TO UNLOCK）：yt-dlp 给的是完整时长，真去下才 403（FIXES 第 2 项 audius-9d89b6）。
/// 读一次接口：`access.stream` 是 false 就是没买
async fn audius_gated(http: &reqwest::Client, v: &Value) -> Option<Failure> {
    if v.get("extractor_key").and_then(Value::as_str) != Some("Audius") {
        return None;
    }
    let id = v.get("id").and_then(Value::as_str)?;
    let api = format!("https://api.audius.co/v1/tracks/{id}");
    let d: Value = http.get(&api).timeout(Duration::from_secs(15)).send().await.ok()?.json().await.ok()?;
    let d = d.get("data")?;
    let no_access = d.get("access").and_then(|a| a.get("stream")).and_then(Value::as_bool) == Some(false);
    let gated = d.get("is_stream_gated").and_then(Value::as_bool) == Some(true) && d.get("stream_conditions").is_some_and(|c| !c.is_null());
    let locked = no_access || gated;
    locked.then(|| Failure::new(ErrorCode::NeedLogin, tr!("这首歌要付费解锁，没买只能在网页上听预览；完整版要登录买过的 Audius 账号"), format!("{api}: is_stream_gated, access.stream=false")))
}

/// 格式自己带的请求头（yt-dlp 读到的 User-Agent、Referer……），Captae 自己去读格式地址时照用
fn headers_of(v: &Value) -> BTreeMap<String, String> {
    v.get("http_headers").and_then(Value::as_object).map(|m| m.iter().filter_map(|(k, x)| x.as_str().map(|x| (k.clone(), x.to_string()))).collect()).unwrap_or_default()
}

/// 「30 秒」「5 分钟」「2 分 27 秒」
fn human_len(secs: f64) -> String {
    let s = secs.round().max(1.0) as u64;
    match (s / 60, s % 60) {
        (0, x) => tr!("{n} 秒", n = x),
        (m, 0) => tr!("{n} 分钟", n = m),
        (m, x) => tr!("{m} 分 {s} 秒", m = m, s = x),
    }
}

/// 会员、付费内容没登录只拿到试看片段：算失败（need_login），不进素材库（用户定的做法，FIXES 第 7 项）
pub fn preview_failure(url: &str, secs: Option<f64>, audio: bool, raw: String) -> Failure {
    let site = errors::site_name(url);
    // 知不知道片段多长、是试听还是试看、认不认得网站：各是一整句，不拼片段（docs/I18N.md 2.3）
    let message = match (site.map(crate::i18n::dynamic), secs.map(human_len), audio) {
        (Some(site), Some(len), false) => tr!("这是会员内容，没登录只能下到 {len}的试看片段，完整版要登录开了会员的{site}账号", len = len, site = site),
        (Some(site), Some(len), true) => tr!("这是会员内容，没登录只能下到 {len}的试听片段，完整版要登录开了会员的{site}账号", len = len, site = site),
        (Some(site), None, false) => tr!("这是会员内容，没登录只能下到试看片段，完整版要登录开了会员的{site}账号", site = site),
        (Some(site), None, true) => tr!("这是会员内容，没登录只能下到试听片段，完整版要登录开了会员的{site}账号", site = site),
        (None, Some(len), false) => tr!("这是会员内容，没登录只能下到 {len}的试看片段，完整版要登录开了会员的账号", len = len),
        (None, Some(len), true) => tr!("这是会员内容，没登录只能下到 {len}的试听片段，完整版要登录开了会员的账号", len = len),
        (None, None, false) => tr!("这是会员内容，没登录只能下到试看片段，完整版要登录开了会员的账号"),
        (None, None, true) => tr!("这是会员内容，没登录只能下到试听片段，完整版要登录开了会员的账号"),
    };
    let mut f = Failure::new(ErrorCode::NeedLogin, message, raw);
    // 「登录芒果TV」按钮和这句话用同一个名字（存中文原文，界面显示时自己翻）
    f.site = site.map(str::to_string);
    f
}

/// YouTube 付费电影（购买、租借）：yt-dlp 读到的是它的预告片，视频 id 和链接里的不一样（youtube-f7f8d2：TrD-Woa_8Rk → XbR2BJZyaRo）。
/// 买了以后也是 Widevine 加密的，登录了也下不了，所以直接说 DRM（这一点和其他会员试看不同，见 FIXLOG）
fn youtube_paid(url: &str, v: &Value) -> Option<Failure> {
    let want = youtube_id(url)?;
    let got = v.get("id").and_then(Value::as_str)?;
    if got == want || v.get("extractor_key").and_then(Value::as_str) != Some("Youtube") {
        return None;
    }
    let message = match v.get("duration").and_then(Value::as_f64) {
        Some(d) => tr!("这是付费电影，没购买只能下到 {len}的预告片；完整版受版权保护（DRM），Captae 不能下载", len = human_len(d)),
        None => tr!("这是付费电影，没购买只能下到预告片；完整版受版权保护（DRM），Captae 不能下载"),
    };
    Some(Failure::new(ErrorCode::Drm, message, format!("youtube paid content: {want} → trailer {got}")))
}

/// 读取时就认得出来的试看、试听片段：
/// - 每个格式都标着 preview / sample（SoundCloud Go+ 的 `http_mp3_1_0_preview`、喜马拉雅的 `format_note: Sample`）
/// - 只有声音、大小和码率算出来的长度远短于时长（网易云 VIP 歌：320 秒，给的流 48 万字节、128 kbps，只有 30 秒）
fn preview(url: &str, v: &Value) -> Option<Failure> {
    let formats: Vec<&Value> = match v.get("formats").and_then(Value::as_array) {
        Some(a) if !a.is_empty() => a.iter().collect(),
        _ => vec![v],
    };
    let low = |f: &Value, k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let is_prev = |f: &Value| {
        let (id, note, u) = (low(f, "format_id"), low(f, "format_note"), low(f, "url"));
        id.contains("preview") || matches!(note.as_str(), "sample" | "preview" | "trial") || u.contains("/preview/") || u.contains("_preview")
    };
    let dur = v.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0);
    let audio = low(v, "vcodec") == "none" || formats.iter().all(|f| low(f, "vcodec") == "none");
    if formats.iter().all(|f| is_prev(f)) {
        return Some(preview_failure(url, dur, audio, format!("all formats are previews: {}", formats.iter().map(|f| low(f, "format_id")).collect::<Vec<_>>().join(","))));
    }
    if audio {
        let size = v.get("filesize").and_then(Value::as_f64).filter(|x| *x > 0.0)?;
        let rate = v.get("abr").or_else(|| v.get("tbr")).and_then(Value::as_f64).filter(|x| *x > 0.0)?;
        let d = dur?;
        let secs = size * 8.0 / (rate * 1000.0);
        if d >= 60.0 && secs < d * 0.5 && d - secs >= 20.0 {
            return Some(preview_failure(url, Some(secs), true, format!("stream is {secs:.0}s ({size} bytes at {rate} kbps), duration says {d}s")));
        }
    }
    None
}

/// 会员试看的网站，分片列表的总时长对不上节目时长就是试看（芒果 TV：标 80 分钟，分片一共 5 分钟）。只多读一个分片列表
async fn vip_preview(http: &reqwest::Client, url: &str, v: &Value) -> Option<Failure> {
    const VIP: &[&str] = &["mgtv.com", "iqiyi.com", "v.qq.com", "youku.com", "miguvideo.com", "tv.sohu.com", "le.com"];
    let host = url::Url::parse(url).ok()?.host_str()?.trim_start_matches("www.").to_ascii_lowercase();
    if !VIP.iter().any(|d| host == *d || host.ends_with(&format!(".{d}"))) {
        return None;
    }
    let d = v.get("duration").and_then(Value::as_f64).filter(|d| *d >= 60.0)?;
    if !v.get("protocol").and_then(Value::as_str).unwrap_or("").starts_with("m3u8") {
        return None;
    }
    let furl = v.get("url").and_then(Value::as_str)?;
    let m = super::hls::media_of(http, furl, &headers_of(v)).await.ok()?;
    let total = m.duration();
    (m.endlist && total > 0.0 && total < d * 0.6 && d - total >= 30.0).then(|| preview_failure(url, Some(total), false, format!("segments add up to {total:.0}s, duration says {d}s ({furl})")))
}

/// 文件开头几个字节是什么
#[derive(Debug, PartialEq)]
pub enum Magic {
    Media,
    /// 不是媒体：PDF、压缩包、网页、JSON、文本
    Not(&'static str),
    Unknown,
}

pub fn magic(b: &[u8]) -> Magic {
    let head = |p: &[u8]| b.starts_with(p);
    if (b.len() >= 8 && &b[4..8] == b"ftyp") || head(&[0x1a, 0x45, 0xdf, 0xa3]) || head(b"ID3") || head(b"OggS") || head(b"fLaC") || head(b"RIFF") || head(b"FLV") || head(b"#EXTM3U") {
        return Magic::Media;
    }
    if b.len() >= 2 && b[0] == 0xff && (b[1] & 0xe0) == 0xe0 {
        // MPEG 音频帧、ADTS
        return Magic::Media;
    }
    if head(&[0xff, 0xd8, 0xff]) || head(&[0x89, b'P', b'N', b'G']) || head(b"GIF8") || (b.len() >= 12 && &b[8..12] == b"WEBP") {
        return Magic::Media;
    }
    if head(b"%PDF") {
        return Magic::Not("PDF 文档");
    }
    if head(b"PK\x03\x04") || head(&[0x1f, 0x8b]) || head(b"7z\xbc\xaf") || head(b"Rar!") {
        return Magic::Not("压缩包");
    }
    let t = String::from_utf8_lossy(b).trim_start().to_ascii_lowercase();
    if t.starts_with("<!doctype") || t.starts_with("<html") || t.starts_with("<?xml") || t.starts_with("<head") {
        return Magic::Not("网页");
    }
    if t.starts_with('{') || t.starts_with('[') {
        return Magic::Not("一段数据（JSON）");
    }
    if !b.is_empty() && std::str::from_utf8(b).is_ok() && b.iter().all(|c| !matches!(c, 0..=8 | 14..=31)) {
        return Magic::Not("文本");
    }
    Magic::Unknown
}

/// `Magic::Not` 里的种类（中文原文，测试按它比较）→ 放进说法里的名字
fn kind_label(what: &str) -> String {
    match what {
        "PDF 文档" => tr!("PDF 文档"),
        "压缩包" => tr!("压缩包"),
        "网页" => tr!("网页§文件的种类，放在句中"),
        "一段数据（JSON）" => tr!("一段数据（JSON）"),
        "文本" => tr!("文本§文件的种类，放在句中"),
        x => x.to_string(),
    }
}

/// 通用提取器把不是网页的地址一律当成直链视频（`direct: true`，ext 多半是 unknown_video）：看一眼文件开头（FIXES 第 6 项）
async fn direct_not_media(http: &reqwest::Client, url: &str, v: &Value) -> Option<Failure> {
    let ext = v.get("ext").and_then(Value::as_str).unwrap_or("");
    if matches!(crate::detect::media_kind_of_ext(ext), "video" | "audio" | "image") {
        return None;
    }
    let target = v.get("url").and_then(Value::as_str).unwrap_or(url);
    let mut req = http.get(target).header("Range", "bytes=0-63").timeout(Duration::from_secs(15));
    for (k, x) in headers_of(v) {
        if !k.eq_ignore_ascii_case("accept-encoding") {
            req = req.header(k, x);
        }
    }
    let resp = req.send().await.ok()?;
    use futures_util::StreamExt;
    let mut s = resp.bytes_stream();
    let mut b = Vec::new();
    while let Ok(Some(Ok(c))) = tokio::time::timeout(Duration::from_secs(10), s.next()).await {
        b.extend_from_slice(&c);
        if b.len() >= 64 {
            break;
        }
    }
    b.truncate(64);
    let Magic::Not(what) = magic(&b) else { return None };
    let kind = kind_label(what);
    let raw = format!("generic direct link is not media ({kind}, ext={ext}): {target}");
    // 失效的短链接（b23.tv 不跳转，回一段「啥都木有」的 JSON）
    let short = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).is_some_and(|h| ["b23.tv", "v.douyin.com", "xhslink.com", "t.co", "bit.ly", "fb.watch", "vm.tiktok.com"].contains(&h.as_str()));
    Some(if short { Failure::new(ErrorCode::Unavailable, tr!("这个短链接已经失效了"), raw) } else { Failure::new(ErrorCode::NoMedia, tr!("这个链接是一个文件（{kind}），不是视频或音频", kind = kind), raw) })
}

/// 没有 live_status、也没有时长的直播（FIXES 第 10、13 项）：提取器名字带 Live（虎牙）、HLS 分段列表没有结尾（OK.ru、DW 官网直播页）、
/// 通用提取器的音频直链是电台流（Radio Paradise）
async fn live_guess(http: &reqwest::Client, v: &Value) -> Option<Failure> {
    if v.get("duration").and_then(Value::as_f64).is_some_and(|d| d > 0.0) {
        return None;
    }
    let live = |why: String| Some(Failure::new(ErrorCode::Live, tr!("这是正在进行的直播"), why));
    if v.get("is_live").and_then(Value::as_bool) == Some(true) {
        return live("is_live=true".into());
    }
    if live_extractor(v) {
        let ek = v.get("extractor_key").and_then(Value::as_str).unwrap_or("");
        return live(format!("no duration, extractor {ek}"));
    }
    let proto = v.get("protocol").and_then(Value::as_str).unwrap_or("");
    let furl = v.get("url").and_then(Value::as_str)?;
    if proto.starts_with("m3u8") {
        let m = super::hls::media_of(http, furl, &headers_of(v)).await.ok()?;
        return if m.endlist { None } else { live(format!("no duration, HLS playlist has no #EXT-X-ENDLIST ({furl})")) };
    }
    let audio = v.get("vcodec").and_then(Value::as_str) == Some("none") || v.get("video_ext").and_then(Value::as_str) == Some("none");
    if v.get("direct").and_then(Value::as_bool) == Some(true) && audio && proto.starts_with("http") {
        let h = super::aria2::head(http, furl, &headers_of(v), &crate::login::Jar::default()).await.ok()?;
        if h.is_stream() {
            return Some(errors::radio(format!("audio stream without length (icy={}): {furl}", h.icy)));
        }
    }
    None
}

/// 提取器本身是看直播的（虎牙的 HuyaLive / huya:live）。只认名字的一节是 live，「Olive」「Delivery」这种不算
fn live_extractor(v: &Value) -> bool {
    let key = v.get("extractor_key").and_then(Value::as_str).unwrap_or("");
    let name = v.get("extractor").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    key.ends_with("Live") || name.split([':', ' ', '_', '-']).any(|p| p == "live")
}

/// Dailymotion 只把接口的 error.title 放进报错（还按出口地区翻译了），读一次接口拿错误号。
/// 要带上 `embedder`（视频页地址）和 `locale=en`：不带时接口一律回 DM016「不能在这个网站上看」，和 yt-dlp 看到的不一样
/// （2026-11-24 实测 x8qckyq：不带是 DM016，带上是 DM020 私密；x8ge5un 是 DM003 频道没开播）
async fn dailymotion_failure(http: &reqwest::Client, url: &str, f: &Failure) -> Option<Failure> {
    let u = url::Url::parse(url).ok()?;
    let xid = u.path_segments()?.skip_while(|s| *s != "video").nth(1)?.split('_').next()?.to_string();
    let api = format!("https://www.dailymotion.com/player/metadata/video/{xid}");
    let page = format!("https://www.dailymotion.com/video/{xid}");
    let v: Value = http.get(&api).query(&[("embedder", page.as_str()), ("locale", "en")]).timeout(Duration::from_secs(15)).send().await.ok()?.json().await.ok()?;
    let e = v.get("error")?;
    let code = e.get("code").and_then(Value::as_str)?;
    let title = e.get("title").and_then(Value::as_str).unwrap_or("");
    let detail = e.get("raw_message").and_then(Value::as_str).unwrap_or("");
    let g = dailymotion_said(code, title, detail, url)?;
    let mut n = Failure::new(g.code, g.message, format!("{}\n{api}: {code} {title} {detail}", f.raw));
    n.reason = g.reason;
    n.brief = g.brief;
    Some(n)
}

/// Dailymotion 接口的错误号 → 错误码和说法。没见过的号按英文的 title / raw_message 归类，归不了就 None（照用 yt-dlp 的报错）
pub fn dailymotion_code(code: &str, title: &str, detail: &str, url: &str) -> Option<(ErrorCode, String)> {
    dailymotion_said(code, title, detail, url).map(|f| (f.code, f.message))
}

/// 同 `dailymotion_code`，另外带上细分（reason）和去掉插件提示的短说法（brief）。raw 是空的，用的地方补上
fn dailymotion_said(code: &str, title: &str, detail: &str, url: &str) -> Option<Failure> {
    let says = |c: ErrorCode, m: String| Failure::new(c, m, "");
    Some(match code {
        "DM003" => says(ErrorCode::LiveUpcoming, tr!("直播还没开始")),
        "DM007" => says(ErrorCode::Geo, tr!("这个视频在你所在的地区看不了")),
        "DM010" | "DM020" => says(ErrorCode::NeedLogin, tr!("这是私密视频，要登录有权限的账号才能看")),
        "DM008" | "DM009" => says(ErrorCode::NeedLogin, tr!("这个视频有年龄限制，要登录{site}才能看", site = "Dailymotion")),
        "DM001" | "DM002" | "DM005" => says(ErrorCode::Unavailable, tr!("视频已被删除或不存在")),
        "DM004" => says(ErrorCode::Unavailable, tr!("这个视频因为版权原因下架了")),
        // 作者只让在 Dailymotion 自己的网站上播（「has limited its access to Dailymotion」）
        "DM016" => says(ErrorCode::Unsupported, tr!("作者设置了这个视频只能在 Dailymotion 网站上看，可以用浏览器插件在网页里下")).with_brief(tr!("作者设置了这个视频只能在 Dailymotion 网站上看")),
        _ => {
            let g = errors::classify(&format!("ERROR: [dailymotion] x: dailymotion said: {title} {detail}"), url);
            if g.code == ErrorCode::Unknown {
                return None;
            }
            g
        }
    })
}

/// B 站多 P 的条目（`--flat-playlist` 只有 `?p=N` 的地址）：读一次分 P 列表补上每一 P 的名字和时长
/// 没有标题的条目叫什么（「第 3 个」）。`sites::bilibili::name_parts` 拿它认出「这一条没有标题」
pub(crate) fn default_entry_title(n: u32) -> String {
    tr!("第 {n} 个", n = n)
}

/// 频道标签页的名字（`Interp::Tab` 里是中文原文，测试按它比较）→ 给人看的
fn tab_name(label: &str) -> String {
    match label {
        "视频" => tr!("视频§YouTube 频道的标签页"),
        "直播" => tr!("直播§YouTube 频道的标签页"),
        x => x.to_string(),
    }
}

fn short(f: &Failure) -> String {
    f.raw.lines().rev().find(|l| l.contains("ERROR")).map(|l| l.trim_start_matches("ERROR:").trim().chars().take(120).collect()).unwrap_or_else(|| f.message.clone())
}

enum Interp {
    Done(Probed),
    Follow(String),
    /// YouTube 频道主页：改读这个标签页（`/@xxx/videos`）。`label` 是标签页给人看的名字（视频 / Shorts / 直播）
    Tab { url: String, channel: String, label: &'static str },
}

/// YouTube 频道主页 `--flat-playlist` 的「条目」是 Videos / Live / Shorts 几个标签页（每个本身又是列表）：
/// 返回要读的标签页地址、频道名和标签页的名字。有「Videos」就读它；只有 Shorts 或直播的频道读那一个。
/// t.co → bit.ly → 频道页这种，按 yt-dlp 最后落到的 webpage_url 算
fn channel_videos_tab(v: &Value, url: &str) -> Option<(String, String, &'static str)> {
    let base = v.get("webpage_url").and_then(Value::as_str).unwrap_or(url);
    if !is_youtube(base) {
        return None;
    }
    let entries = v.get("entries")?.as_array()?;
    let tab = |e: &Value| {
        e.get("_type").and_then(Value::as_str) == Some("playlist")
            || e.get("url").and_then(Value::as_str).is_some_and(|u| ["/videos", "/shorts", "/streams", "/live", "/podcasts", "/releases"].iter().any(|t| u.trim_end_matches('/').ends_with(t)))
    };
    if entries.is_empty() || !entries.iter().all(tab) {
        return None;
    }
    let u = url::Url::parse(base).ok()?;
    let segs: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
    let root = match segs.first() {
        Some(s) if s.starts_with('@') => segs[..1].join("/"),
        Some(&("channel" | "c" | "user")) if segs.len() >= 2 => segs[..2].join("/"),
        _ => return None,
    };
    let name = v.get("channel").or_else(|| v.get("uploader")).or_else(|| v.get("title")).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| tr!("这个频道"));
    // 标签页的标题是「频道名 - Videos」，没解析的条目地址以 /videos 结尾
    let has = |suffix: &str, path: &str| {
        entries.iter().any(|e| e.get("title").and_then(Value::as_str).is_some_and(|t| t.ends_with(suffix)) || e.get("url").and_then(Value::as_str).is_some_and(|u| u.trim_end_matches('/').ends_with(path)))
    };
    let (path, label) = if has(" - Videos", "/videos") {
        ("videos", "视频")
    } else if has(" - Shorts", "/shorts") {
        ("shorts", "Shorts")
    } else if has(" - Live", "/streams") {
        ("streams", "直播")
    } else {
        ("videos", "视频")
    };
    Some((format!("https://www.youtube.com/{root}/{path}"), name, label))
}

/// 列表里唯一那条的地址：完整的 http / https 地址才接着读
fn follow_target(u: &str) -> std::result::Result<String, Failure> {
    match url::Url::parse(u.trim()) {
        Ok(x) if matches!(x.scheme(), "http" | "https") => Ok(x.to_string()),
        _ => Err(Failure::new(ErrorCode::NoMedia, tr!("这个网页里没有找到视频或音频"), format!("playlist entry is not a web address: {u}"))),
    }
}

fn is_flat(e: &Value) -> bool {
    matches!(e.get("_type").and_then(Value::as_str), Some("url") | Some("url_transparent"))
}

/// yt-dlp `-J` 的结果 → 单个视频 / 播放列表。
fn interpret(v: Value, url: &str, item: Option<u32>, record_live: bool) -> std::result::Result<Interp, Failure> {
    let ty = v.get("_type").and_then(Value::as_str).unwrap_or("video");
    if ty != "playlist" && ty != "multi_video" {
        return single(v, url, record_live).map(Interp::Done);
    }
    if item.is_none() {
        if let Some((tab, channel, label)) = channel_videos_tab(&v, url) {
            return Ok(Interp::Tab { url: tab, channel, label });
        }
    }
    let entries: Vec<Value> = v.get("entries").and_then(Value::as_array).map(|a| a.iter().filter(|e| e.is_object()).cloned().collect()).unwrap_or_default();
    if item.is_some() || entries.len() == 1 {
        let Some(e) = entries.into_iter().next() else {
            return Err(Failure::new(ErrorCode::NoMedia, tr!("这个网页里没有找到视频或音频"), "playlist has no entries"));
        };
        if is_flat(&e) {
            let u = e.get("url").and_then(Value::as_str).unwrap_or("").to_string();
            return Ok(Interp::Follow(u));
        }
        return single(e, url, record_live).map(Interp::Done);
    }
    if entries.is_empty() {
        if errors::is_image_post(url) {
            return Err(errors::image_post(format!("playlist has no entries ({url})")));
        }
        return Err(Failure::new(ErrorCode::NoMedia, tr!("这个列表里没有视频"), "playlist has no entries"));
    }
    let title = v.get("title").and_then(Value::as_str).map(str::to_string);
    let id = v.get("id").and_then(Value::as_str).map(str::to_string);
    Ok(Interp::Done(Probed::List { title, entries: entries_from(&entries, url), id }))
}

/// 列表条目 → 界面上的条目。还没解析的（`_type: url`）直接下它自己的地址；
/// 已经解析好的（多视频帖子）和帖子是同一个地址，按序号下载。
pub fn entries_from(list: &[Value], parent: &str) -> Vec<Entry> {
    list.iter()
        .enumerate()
        .map(|(i, e)| {
            let s = |k: &str| e.get(k).and_then(Value::as_str).map(str::to_string).filter(|x| !x.is_empty());
            let n = e.get("playlist_index").and_then(Value::as_u64).map(|x| x as u32).unwrap_or(i as u32 + 1);
            let flat = is_flat(e);
            let own = if flat { s("url").filter(|u| follow_target(u).is_ok()) } else { None };
            let thumb = s("thumbnail").or_else(|| e.get("thumbnails").and_then(Value::as_array).and_then(|a| a.iter().rev().find_map(|t| t.get("url").and_then(Value::as_str).map(str::to_string))));
            Entry {
                id: s("id").unwrap_or_else(|| n.to_string()),
                title: s("title").unwrap_or_else(|| default_entry_title(n)),
                dur: e.get("duration").and_then(Value::as_f64),
                thumb,
                url: own.clone().or_else(|| s("webpage_url")).unwrap_or_else(|| parent.to_string()),
                n,
                item: if own.is_some() { None } else { Some(n) },
            }
        })
        .collect()
}

/// 单个视频：直播、还没开始的直播、没有格式，这里拦下来。
fn single(v: Value, url: &str, record_live: bool) -> std::result::Result<Probed, Failure> {
    match v.get("live_status").and_then(Value::as_str) {
        Some("is_live") if !record_live => {
            return Err(Failure::new(ErrorCode::Live, tr!("这是正在进行的直播"), "live_status=is_live"));
        }
        Some("is_upcoming") => {
            let at = v.get("release_timestamp").and_then(Value::as_i64).map(|t| t * 1000);
            let mut f = Failure::new(ErrorCode::LiveUpcoming, at.map(errors::live_at_text).unwrap_or_else(|| tr!("直播还没开始")), "live_status=is_upcoming");
            f.starts_at = at;
            return Err(f);
        }
        _ => {}
    }
    let has_formats = v.get("formats").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) || v.get("url").and_then(Value::as_str).is_some();
    if !has_formats {
        return Err(Failure::new(ErrorCode::NoMedia, tr!("这个网页里没有找到视频或音频"), format!("no formats ({url})")));
    }
    Ok(Probed::Video { info: info_from_json(&v), raw: v, playlist: None, extra: vec![] })
}

#[derive(Debug, PartialEq)]
pub enum Line {
    Progress { status: String, got: f64, total: Option<f64>, fmt: String },
    File(PathBuf),
    /// 实际选中的格式说明（抖音 / TikTok 带水印的会标 watermarked）
    Note(String),
    /// 视频在网站上的编号（保存位置里有同名的文件时加在文件名后面）
    Id(String),
    Other(String),
}

pub fn parse_line(l: &str) -> Line {
    if let Some(rest) = l.strip_prefix(TAG) {
        if let Some(p) = rest.strip_prefix("F|") {
            return Line::File(PathBuf::from(p.trim()));
        }
        if let Some(p) = rest.strip_prefix("N|") {
            return Line::Note(p.trim().to_string());
        }
        if let Some(p) = rest.strip_prefix("I|") {
            return Line::Id(p.trim().to_string());
        }
        if let Some(p) = rest.strip_prefix("P|") {
            let f: Vec<&str> = p.split('|').collect();
            let num = |s: &str| s.trim().parse::<f64>().ok();
            if f.len() >= 5 {
                return Line::Progress {
                    status: f[0].to_string(),
                    got: num(f[1]).unwrap_or(0.0),
                    total: num(f[2]).or_else(|| num(f[3])),
                    fmt: f.get(4).unwrap_or(&"").to_string(),
                };
            }
        }
    }
    Line::Other(l.to_string())
}

/// yt-dlp 把成品放在哪：任务自己的中间目录里的这个文件夹，做好了再由 Captae 挪进保存位置（[`place`]）。
/// 不让它直接往保存位置写：它看到那里有同名的旧文件就不下了、拿旧文件当成品；要转格式时还会把旧文件删掉
///（先存 M4A、再存 MP3，前面那个 M4A 就没了。2026-12-22 用真的 yt-dlp 试出来的；2026-12-08 安全扫描 F15 说的是同一类）
fn done_dir(tmp: &Path) -> PathBuf {
    tmp.join("done")
}

/// `dir` 下面的所有文件（相对路径）
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let (mut out, mut stack) = (vec![], vec![dir.to_path_buf()]);
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(p);
            } else if let Ok(r) = p.strip_prefix(dir) {
                out.push(r.to_path_buf());
            }
        }
    }
    out
}

/// yt-dlp 分开下的画面、声音叫「<标题>.f<格式编号>.<扩展名>」：返回标题那一段。字幕（「标题.fr.vtt」）、没下完的（.part）不算
fn part_stem(name: &str) -> Option<&str> {
    let (rest, ext) = name.rsplit_once('.')?;
    let (stem, id) = rest.rsplit_once(".f")?;
    (!stem.is_empty() && !id.is_empty() && matches!(crate::detect::media_kind_of_ext(&ext.to_ascii_lowercase()), "video" | "audio")).then_some(stem)
}

/// `dir` 里没合并的画面和声音，按标题归在一起（一个标题至少两个文件）
fn parts_in(dir: &Path) -> HashMap<String, Vec<PathBuf>> {
    let mut by: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(stem) = part_stem(&name).filter(|_| e.path().is_file()) {
            by.entry(stem.to_string()).or_default().push(e.path());
        }
    }
    by.retain(|_, v| v.len() > 1);
    by.values_mut().for_each(|v| v.sort());
    by
}

/// 上次没合并成、留在 `done` 里的画面和声音放回中间目录：重试时 yt-dlp 认出已经下好了，不用再下一遍；
/// 留在 `done` 里的话，这次合好以后它们会跟着成品一起挪进保存位置
fn take_back_parts(tmp: &Path) {
    let done = done_dir(tmp);
    // 高级参数的文件名模板可以带子文件夹（「%(uploader)s/%(title)s」），中间目录里是同样的一层
    let dirs: std::collections::BTreeSet<PathBuf> = files_under(&done).iter().filter_map(|f| f.parent().map(|d| done.join(d))).collect();
    for p in dirs.iter().flat_map(|d| parts_in(d).into_values().flatten()) {
        let Ok(to) = p.strip_prefix(&done).map(|r| tmp.join(r)) else { continue };
        if let Some(d) = to.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = if to.exists() { std::fs::remove_file(&p) } else { std::fs::rename(&p, &to) };
    }
}

/// yt-dlp 觉得 ffmpeg 用不了时，只警告一句「won't be merged」，画面和声音各留一个文件，退出码照样是 0，给出的路径是没做出来的那个
///（2026-12-29 用户在 Windows 上碰到，报的是「系统找不到指定的文件」）。这里把它们合成 `file`：有能用的 ffmpeg 就用它，
/// 不行就由 Captae 自己合（只能做 MP4）。都不行时说清楚是 ffmpeg 的问题，两个文件留着，修好以后重试不用重下
/// `own`：设置里打开了自己装（`ownMux`），先自己合，合不了再用 ffmpeg
async fn join_parts(ctx: &Ctx, file: &Path, tmp: &Path, ffmpeg: Option<&Path>, why: &str, own: bool) -> Result<()> {
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let Some(parts) = file.parent().and_then(|d| parts_in(d).remove(&stem)) else { return Ok(()) };
    ctx.h.update(|j| {
        j.phase = crate::model::Phase::Merge;
        j.merge = 0.0;
        j.speed = 0.0;
    });
    let mut why = why.trim().to_string();
    let mut joined = false;
    if own && is_mp4(file) {
        ctx.h.update(|j| j.log(tr!("下载完成，由 Captae 自己装成 MP4")));
        match join_own(ctx, &parts, file, tmp).await {
            // 有拿不准的地方（remux::Remuxed::doubt）就让 ffmpeg 来；没有 ffmpeg 时照样用
            Ok((ok, doubt)) => {
                joined = ok && (doubt.is_none() || ffmpeg.is_none());
                if let Some(d) = doubt {
                    why = format!("{why}\n{d}");
                }
            }
            Err(e) => {
                tracing::info!("自己合不了，交给 ffmpeg：{e:#}");
                why = format!("{why}\n{e:#}");
            }
        }
        if !joined && ffmpeg.is_some() {
            ctx.h.update(|j| j.warn(tr!("这个视频 Captae 自己装不了，改用 FFmpeg")));
        }
    }
    if let Some(ff) = ffmpeg.filter(|_| !joined) {
        ctx.h.update(|j| j.log(tr!("下载完成，正在生成文件")));
        let mut c = ctx.tools.ffmpeg_at(ff);
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"]);
        for p in &parts {
            c.arg("-i").arg(p);
        }
        for i in 0..parts.len() {
            c.arg("-map").arg(i.to_string());
        }
        c.args(["-dn", "-ignore_unknown", "-c", "copy"]);
        if is_mp4(file) {
            c.args(["-movflags", "+faststart"]);
        }
        c.arg(file);
        let partial = crate::tasks::Partial::new(file);
        match crate::tools::run_full(c, Duration::from_secs(3600)).await {
            Ok(r) if r.ok => {
                partial.keep();
                joined = true;
            }
            Ok(r) => why = format!("{why}\n{}", r.stderr.trim()),
            Err(f) => why = format!("{why}\n{}", f.raw),
        }
    }
    if !joined && !own && is_mp4(file) {
        ctx.h.update(|j| j.warn(tr!("ffmpeg 用不了，画面和声音改由 Captae 自己合并")));
        match join_own(ctx, &parts, file, tmp).await {
            Ok((ok, _)) => joined = ok,
            Err(e) => why = format!("{why}\n{e:#}"),
        }
    }
    if !joined {
        let _ = tokio::fs::remove_file(file).await;
        return Err(Failure::new(ErrorCode::Tool, tr!("ffmpeg 用不了，画面和声音没能合在一起。它可能被杀毒软件拦住或者删掉了"), why.trim().to_string()).into());
    }
    for p in parts {
        let _ = tokio::fs::remove_file(p).await;
    }
    Ok(())
}

/// 画面和声音由 Captae 自己合成 `file`（engine/remux.rs）。返回两样是不是都合进去了、有没有拿不准的地方
async fn join_own(ctx: &Ctx, parts: &[PathBuf], file: &Path, tmp: &Path) -> Result<(bool, Option<&'static str>)> {
    let h = ctx.h.clone();
    let on = move |p: f64| {
        h.update(|j| j.merge = p * 100.0);
    };
    let r = super::remux::join_async(parts.to_vec(), file.to_path_buf(), tmp.join("remux"), on).await?;
    Ok((r.video && r.audio, r.doubt))
}

/// 名字叫 .mp4、里面是 MPEG-TS 的 `file` 换成真正的 MP4。自己装不了时用 ffmpeg，都不行就报错，不留一个放不了的文件
async fn ts_to_mp4(ctx: &Ctx, file: &Path, tmp: &Path, ffmpeg: Option<&Path>) -> Result<()> {
    ctx.h.update(|j| {
        j.phase = crate::model::Phase::Merge;
        j.merge = 0.0;
        j.speed = 0.0;
        j.log(tr!("下载完成，由 Captae 自己装成 MP4"));
    });
    let out = tmp.join("remuxed.mp4");
    let h = ctx.h.clone();
    let on = move |p: f64| {
        h.update(|j| j.merge = p * 100.0);
    };
    let r = super::remux::remux_async(file.to_path_buf(), None, out.clone(), tmp.join("remux"), on).await;
    if !r.as_ref().is_ok_and(|r| r.doubt.is_none() || ffmpeg.is_none()) {
        let Some(ff) = ffmpeg else {
            return Err(Failure::new(ErrorCode::Tool, tr!("ffmpeg 用不了，画面和声音没能合在一起。它可能被杀毒软件拦住或者删掉了"), format!("{r:?}")).into());
        };
        tracing::info!("自己装不了，交给 ffmpeg：{r:?}");
        ctx.h.update(|j| j.warn(tr!("这个视频 Captae 自己装不了，改用 FFmpeg")));
        let mut c = ctx.tools.ffmpeg_at(ff);
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(file).args(["-map", "0", "-dn", "-ignore_unknown", "-c", "copy", "-movflags", "+faststart"]).arg(&out);
        let partial = crate::tasks::Partial::new(&out);
        let r = crate::tools::run_full(c, Duration::from_secs(3600)).await?;
        if !r.ok {
            return Err(errors::classify_ffmpeg(&r.stderr, &ctx.h.snapshot().url).into());
        }
        partial.keep();
    }
    tokio::fs::rename(&out, file).await?;
    Ok(())
}

/// 这一次画面和声音由不由 Captae 自己装（设置 `ownMux`，测试中）。只管整个下成 MP4 的：只下一段、录直播、只要声音、
/// 高级参数自己写了怎么处理的，都还要 ffmpeg
fn own_mux(ctx: &Ctx, mp4: bool, j: &crate::Job) -> bool {
    ctx.settings.own_mux && mp4 && !j.live && j.req.section.is_none() && j.req.raw_args.as_ref().is_none_or(|a| a.is_empty())
}

/// yt-dlp 说没有 ffmpeg 就做不下去
fn wants_ffmpeg(raw: &str) -> bool {
    let raw = raw.to_ascii_lowercase();
    raw.contains("ffmpeg") || raw.contains("ffprobe") || raw.contains("conversion failed")
}

fn is_mp4(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

/// 把 `done` 里做好的文件挪进保存位置，返回成品的新路径。名字只有标题，有人占着时在后面带上视频编号（「标题 [编号].mp4」：
/// Instagram 的标题都是「Video by 某某」，同一个人的第二条就会碰上），还占着再加 (2)。绝不动原来就在那儿的文件。
/// 高级参数让 yt-dlp 另外写的（字幕、封面图）也一起挪，名字的前半段跟着成品走。
/// `name`：设置里自定义了文件名时的相对路径，不带扩展名（naming.rs）；没有就用 yt-dlp 起的（标题）。
/// `file` 不在 `done` 里（高级参数自己指定了位置）：原样返回
async fn place(done: &Path, out_dir: &Path, file: &Path, id: Option<&str>, name: Option<&Path>) -> Result<PathBuf> {
    // 取名字和改名中间不让别的任务插进来（两条同名的几乎同时做好）
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let rel = file.strip_prefix(done).map(Path::to_path_buf).ok().or_else(|| {
        let (f, d) = (std::fs::canonicalize(file).ok()?, std::fs::canonicalize(done).ok()?);
        f.strip_prefix(d).map(Path::to_path_buf).ok()
    });
    let stem_of = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut all = files_under(done);
    let mut main = None;
    let (mut old_stem, mut new_stem) = (String::new(), String::new());
    if let Some(rel) = &rel {
        old_stem = stem_of(rel);
        let ext = rel.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        // 名字里的点不是扩展名，不能用 with_extension
        let own = name.map(|n| (n.with_file_name(""), n.file_name().unwrap_or_default().to_string_lossy().to_string()));
        let (want, stem) = match &own {
            Some((dir, stem)) => (out_dir.join(dir).join(crate::util::fit_name(stem, &ext)), stem.clone()),
            None => (out_dir.join(rel), old_stem.clone()),
        };
        let id = id.map(str::trim).filter(|i| !i.is_empty() && *i != "NA").map(crate::util::safe_name);
        let to = match id {
            // 自定义的名字里已经有编号了：不再加一遍
            Some(id) if !(own.is_some() && stem.contains(&id)) && crate::util::taken(&want) => want.with_file_name(crate::util::fit_name(&stem, &format!(" [{id}]{ext}"))),
            _ => want,
        };
        let to = crate::util::unique_path(to);
        new_stem = stem_of(&to);
        put(&done.join(rel), &to).await?;
        all.retain(|p| p != rel);
        main = Some(to);
    }
    for r in all {
        let name = r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let name = match name.strip_prefix(&old_stem) {
            Some(tail) if !old_stem.is_empty() => format!("{new_stem}{tail}"),
            _ => name,
        };
        // 字幕、封面图和成品放在一起
        let beside = main.as_deref().and_then(Path::parent).filter(|_| rel.as_deref().and_then(Path::parent) == r.parent());
        let to = beside.map(|d| d.join(&name)).unwrap_or_else(|| out_dir.join(&r).with_file_name(&name));
        put(&done.join(&r), &crate::util::unique_path(to)).await?;
    }
    Ok(main.unwrap_or_else(|| file.to_path_buf()))
}

/// 改名（同一个磁盘上，不抄内容）。Windows 上杀毒软件正在看刚写好的文件时改不了名，等一会儿再试
pub(crate) async fn put(from: &Path, to: &Path) -> Result<()> {
    if let Some(d) = to.parent() {
        tokio::fs::create_dir_all(d).await?;
    }
    let mut tries = 0;
    loop {
        match tokio::fs::rename(from, to).await {
            Ok(()) => return Ok(()),
            Err(e) if tries >= 10 => return Err(anyhow::Error::from(e).context(format!("{} → {}", from.display(), to.display()))),
            Err(_) => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// 设置里自定义了文件名、或者标题太长要留住分集名（`naming::needed`）：照模板算出这个文件的相对路径，不带扩展名。
/// 用不着的、高级参数里自己写了文件名的：None
async fn own_name(ctx: &Ctx, file: &Path) -> Option<PathBuf> {
    let tpl = &ctx.settings.name_template;
    let snap = ctx.h.snapshot();
    let by_hand = snap.req.raw_args.iter().flatten().any(|a| a.starts_with("--output") || a.starts_with("-o") || a.starts_with("--paths") || a.starts_with("-P"));
    if by_hand {
        return None;
    }
    let mut f = crate::naming::Fields::of(snap.meta.as_ref(), snap.meta.as_ref().and_then(|m| m.title.as_deref()).unwrap_or(&snap.title), &snap.url);
    if !crate::naming::needed(tpl, &f) {
        return None;
    }
    if crate::naming::wants_quality(tpl) {
        // 读取时说的是最高那档，选了 720p 的要看实际下到多大
        f.quality = crate::ffmpeg::probe(&ctx.tools, file).await.map(|p| crate::naming::quality(p.width, p.height)).unwrap_or_default();
    }
    Some(crate::naming::render(tpl, &f, &section_tail(snap.section.as_ref(), snap.meta.as_ref().and_then(|m| m.duration))))
}

pub async fn download(ctx: &Ctx, url: &str, info_json: Option<&Path>, out_dir: &Path, no_watermark: bool) -> Result<Output> {
    // 交给 yt-dlp 之前查一次内网地址（要拦时才查）。它自己跟的跳转、网页里写的地址由过滤代理查（net/gate.rs）
    crate::net::guard_url(&ctx.tools, url).await?;
    let snap = ctx.h.snapshot();
    let shape = Shape::of(snap.meta.as_ref());
    // 中间文件在保存位置下面，不在合集的文件夹里（queue.rs 记在任务上）：没下成时不留下空文件夹，路径也短一截
    let tmp = snap.tmp.clone().unwrap_or_else(|| temp_dir(out_dir, url, snap.req.playlist_item, snap.req.stream.as_deref()));
    // 点名要的那一路这次没读到（网站换了一组格式、YouTube 换了客户端）：说一声，下最接近的
    if let (Some(id), Some(p)) = (snap.req.stream.as_deref().filter(|_| !snap.req.audio_only), info_json) {
        let raw = tokio::fs::read(p).await.ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        if raw.as_ref().and_then(|v| v["formats"].as_array()).is_some_and(|fs| !fs.iter().any(|f| f["format_id"].as_str() == Some(id))) {
            ctx.h.update(|j| j.warn(tr!("选的那一档现在没有了，改下最接近的")));
        }
    }
    let mp4 = !snap.req.audio_only && !shape.image && snap.req.format.as_deref().unwrap_or("MP4").eq_ignore_ascii_case("MP4");
    // 设置里打开了「由 Captae 自己装成 MP4」（测试中）：这一次不让 yt-dlp 碰 ffmpeg，画面和声音各下各的，下完自己合
    let own = own_mux(ctx, mp4, &snap);
    let mut r = run_download(ctx, url, info_json, out_dir, &tmp, no_watermark, shape, true, own).await;
    // 有的步骤只有 ffmpeg 会：照原来的办法再来一次，下好的留在中间目录里，不重下
    if own && r.as_ref().is_err_and(|e| errors::failure_in(e).is_some_and(|f| wants_ffmpeg(&f.raw))) {
        ctx.h.update(|j| j.warn(tr!("这个视频 Captae 自己装不了，改用 FFmpeg")));
        r = run_download(ctx, url, info_json, out_dir, &tmp, no_watermark, shape, true, false).await;
    }
    let (mut out, id) = match r {
        // 只有 MP4 装不下的格式（Theora 这类）：yt-dlp 转封装失败。按原格式下，再由 Captae 用 ffmpeg 转成 MP4（FIXES 第 16 项）。
        // 录直播不重下（直播回不去了），录到的部分在 run_download 里已经整理过
        Err(e) if mp4 && !snap.live && errors::failure_in(&e).is_some_and(|f| f.raw.to_ascii_lowercase().contains("conversion failed")) => {
            ctx.h.update(|j| j.warn(tr!("这个视频的格式装不进 MP4，先按原格式下完，再转成 MP4")));
            let (mut o, id) = run_download(ctx, url, info_json, out_dir, &tmp, no_watermark, shape, false, false).await?;
            o.format_done = false;
            (o, id)
        }
        r => r?,
    };
    // 抖音 1080p 的声音是 HE-AAC v2，有的播放器、剪辑软件可能放不出来：放进保存位置之前换成普通 AAC。选了「保持原格式」的不动；
    // 换不成照样留原来的文件，不算下载失败
    if !out.reused && !snap.live && !snap.req.format.as_deref().is_some_and(|f| f == "保持原格式") {
        plain_audio(ctx, &out.path).await?;
    }
    let name = own_name(ctx, &out.path).await;
    out.path = place(&done_dir(&tmp), out_dir, &out.path, id.as_deref(), name.as_deref()).await?;
    let _ = tokio::fs::remove_dir_all(&tmp).await;
    if let Some(d) = tmp.parent() {
        let _ = tokio::fs::remove_dir(d).await;
    }
    Ok(out)
}

/// 声音是 HE-AAC v2 的换成普通 AAC（[`crate::ffmpeg::plain_aac`]），进度写在 `merge` 里。只有 Captae 正在退出时才报错
async fn plain_audio(ctx: &Ctx, path: &Path) -> Result<()> {
    let h = ctx.h.clone();
    let mut said = false;
    let on = move |p: f64| {
        h.update(|j| {
            if !said {
                j.phase = crate::model::Phase::Post;
                j.speed = 0.0;
                j.log(tr!("声音是 HE-AAC v2，有的播放器可能放不出来，正在转成普通 AAC（画面不动）"));
            }
            j.merge = p * 100.0;
        });
        said = true;
    };
    match crate::ffmpeg::plain_aac(&ctx.tools, path, on).await {
        Ok(_) => Ok(()),
        Err(e) if crate::tools::quitting() => Err(e),
        Err(e) => {
            tracing::warn!("声音没转成普通 AAC，留着原来的：{e:#}");
            Ok(())
        }
    }
}

/// 存成 info.json 给下载用之前理一下。Giphy 的媒体地址看到浏览器式的 `Accept: text/html` 就回网页
/// （下到的 .mp4 其实是 6 万字节的 HTML，FIXES 第 8 项），改成 `*/*`（浏览器的 <video> 就是这样请求的）
pub fn prepare_info(v: &mut Value) {
    fn fix(f: &mut Value) {
        let giphy = f.get("url").and_then(Value::as_str).and_then(|u| url::Url::parse(u).ok()).and_then(|u| u.host_str().map(|h| h == "giphy.com" || h.ends_with(".giphy.com"))).unwrap_or(false);
        if giphy {
            if let Some(Value::Object(h)) = f.get_mut("http_headers") {
                h.insert("Accept".into(), Value::String("*/*".into()));
                h.remove("Sec-Fetch-Mode");
            }
        }
    }
    fix(v);
    for k in ["formats", "requested_formats"] {
        if let Some(Value::Array(fs)) = v.get_mut(k) {
            for f in fs {
                fix(f);
            }
        }
    }
}

/// 跑一次 yt-dlp。返回成品（还在 [`done_dir`] 里）和视频编号
#[allow(clippy::too_many_arguments)]
async fn run_download(ctx: &Ctx, url: &str, info_json: Option<&Path>, out_dir: &Path, tmp: &Path, no_watermark: bool, shape: Shape, remux: bool, own: bool) -> Result<(Output, Option<String>)> {
    let snap = ctx.h.snapshot();
    let live = snap.live;
    let mut req = snap.req;
    // 平时该用的 ffmpeg 运行不了（设置里的路径失效了、被杀毒软件拦了）时换一份能用的。一份都没有时照旧把原来那份告诉 yt-dlp：
    // 只有一个文件的视频用不着合并，照样能下
    let (working, broken) = ctx.tools.working_ffmpeg().await;
    if let (Some(p), Some(why)) = (&working, &broken) {
        let (path, reason) = (p.display().to_string(), why.clone());
        ctx.h.update(|j| j.warn(tr!("平时用的 ffmpeg 运行不了（{reason}），这次改用 {path}", reason = reason, path = path)));
    }
    let mut ffmpeg = working.clone().or_else(|| ctx.tools.path(Tool::Ffmpeg).ok());
    if own {
        // 指一个没有的位置：yt-dlp 找不到 ffmpeg 时只警告一句，画面和声音各留一个文件（和 ffmpeg 坏了时一样，见 join_parts）
        ffmpeg = Some(tmp.join("no-ffmpeg"));
    }
    take_back_parts(tmp);
    // 录直播不交给 aria2c（它录不了直播；`m3u8:native` 也会被 yt-dlp 改交给 ffmpeg，这里干脆不加）
    let aria = if ctx.settings.ytdlp_use_aria2 && !live { ctx.tools.path(Tool::Aria2).ok() } else { None };
    req.threads = req.threads.or(Some(ctx.settings.threads));
    let mut args = download_args(&req, &done_dir(tmp), tmp, ffmpeg.as_deref(), aria.as_deref().map(|p| (p, ctx.settings.threads)), no_watermark, shape, remux);
    // 只下一段、没写结束时间：文件名里的结束时间用读取信息时拿到的时长
    if let (Some(sec), Some(i)) = (req.section.filter(|s| s.end.is_none()), args.iter().position(|x| x == "-o")) {
        args[i + 1] = out_template(Some(&sec), snap.meta.as_ref().and_then(|m| m.duration));
    }
    // 读取信息时 YouTube 换过客户端：信息过期重新解析时也用那一组
    args.extend(snap.probe_args.iter().cloned());
    // 登录状态：临时 cookies 文件只给这一次的 yt-dlp 用，yt-dlp 退出后 `_cookies` 被丢掉时删掉（取消时也一样）
    let (auth_args, _cookies) = ctx.auth.ytdlp()?;
    let mut c = ctx.tools.command(Tool::YtDlp)?;
    c.args(&args).args(auth_args);
    match info_json {
        Some(p) => c.arg("--load-info-json").arg(p),
        None => c.arg("--").arg(url),
    };
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    // 暂停、取消时整个 future 被丢掉：yt-dlp 和它启动的 ffmpeg、aria2c 一起结束（tools::Proc）
    let mut child = crate::tools::spawn(&mut c).map_err(|e| crate::tools::spawn_failure("yt-dlp", &e))?;
    let pid = child.id();
    // 录直播：录到的东西在这个任务的中间目录里（Captae 中途退出时，下次打开从这里整理）；yt-dlp 交给 ffmpeg 录时不报进度，看文件大小
    let mut watch = None;
    if live {
        ctx.note_raw(tmp);
        watch = Some(super::watch_size(ctx.h.clone(), tmp.to_path_buf()));
    }
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut buf = String::new();
        let mut r = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = r.next_line().await {
            buf.push_str(&l);
            buf.push('\n');
        }
        buf
    });

    // 视频和音频分开下时会有两轮进度，按 format_id 累加
    let mut per_fmt: HashMap<String, (f64, f64)> = HashMap::new();
    let mut meter = SpeedMeter::default();
    let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let mut file: Option<PathBuf> = None;
    let mut id: Option<String> = None;
    let mut merging_logged = false;
    // 一行进度都没有：yt-dlp 看到已经有同名的成品，直接跳过（它这时什么都不打印，只给出路径），见下面 reused
    let mut saw_progress = false;
    let started = std::time::SystemTime::now();
    let mut lines = BufReader::new(stdout).lines();
    // 录直播点了「停止并保存」：给 yt-dlp 发 SIGINT（Windows 是往它的控制台发 Ctrl-C，见 tools::interrupt），让它自己收尾，最多等到这个时刻
    let mut stop_by: Option<tokio::time::Instant> = None;
    loop {
        let next = match stop_by {
            Some(t) => match tokio::time::timeout_at(t, lines.next_line()).await {
                Ok(l) => l?,
                Err(_) => {
                    // 没按时收尾：结束整棵进程树，录到的部分下面由 Captae 自己整理
                    ctx.h.update(|j| j.warn(tr!("yt-dlp 没有按时收尾，直接结束它，录到的部分由 Captae 整理")));
                    if let Some(p) = pid {
                        crate::tools::kill_tree(p);
                    }
                    None
                }
            },
            None if live => tokio::select! {
                l = lines.next_line() => l?,
                _ = ctx.finish.cancelled() => {
                    ctx.note_stopping();
                    watch = None;
                    // 请求送不到（Windows 上没有 captae 帮忙发 Ctrl-C 时）：不用等，马上结束进程树，录到的部分由 Captae 整理
                    let sent = pid.is_some_and(crate::tools::interrupt);
                    stop_by = Some(tokio::time::Instant::now() + if sent { STOP_WAIT } else { Duration::ZERO });
                    continue;
                }
            },
            None => lines.next_line().await?,
        };
        let Some(l) = next else { break };
        match parse_line(&l) {
            Line::Progress { status, got, total, fmt } => {
                saw_progress = true;
                let e = per_fmt.entry(fmt).or_insert((0.0, 0.0));
                e.0 = got;
                if let Some(t) = total {
                    e.1 = t;
                }
                if status == "finished" {
                    e.1 = e.1.max(got);
                }
                let got_all: f64 = per_fmt.values().map(|v| v.0).sum();
                let total_all: f64 = per_fmt.values().map(|v| v.1.max(v.0)).sum();
                let sp = meter.push(got_all);
                if last_emit.elapsed().as_millis() >= 250 || status == "finished" {
                    last_emit = std::time::Instant::now();
                    ctx.h.update(|j| {
                        j.got = mb(got_all);
                        // 预估总大小只增不减，避免进度条倒退。录直播没有总大小
                        if !live {
                            j.size = j.size.max(mb(total_all)).max(j.got);
                        }
                        j.speed = mb(sp);
                    });
                }
            }
            Line::File(p) => file = Some(p),
            Line::Id(i) => id = Some(i),
            Line::Note(n) => {
                if no_watermark && n.to_ascii_lowercase().contains("watermark") {
                    ctx.h.update(|j| j.warn(tr!("这个视频没有无水印的版本，下载的是带水印的")));
                }
            }
            Line::Other(o) => {
                if (o.contains("[Merger]") || o.contains("[VideoRemuxer]") || o.contains("[ExtractAudio]")) && !merging_logged {
                    merging_logged = true;
                    ctx.h.update(|j| {
                        j.speed = 0.0;
                        j.log(tr!("下载完成，正在生成文件"));
                    });
                }
            }
        }
    }
    drop(watch);
    let status = match stop_by {
        // 收尾时 yt-dlp 已经关了输出，进程最多再等一会儿
        Some(_) => match tokio::time::timeout(Duration::from_secs(15), child.wait()).await {
            Ok(s) => Some(s?),
            Err(_) => {
                if let Some(p) = pid {
                    crate::tools::kill_tree(p);
                }
                None
            }
        },
        None => Some(child.wait().await?),
    };
    let stderr = ctx.auth.redact(&err_task.await.unwrap_or_default());
    let ok = status.is_some_and(|s| s.success());
    if live {
        // 收尾成功（停止并保存、直播自己结束）：yt-dlp 已经整理好、放到了保存位置（给出了路径就是放好了）。
        // 它录直播写的是 MPEG-TS；画面和声音分两路（交给 ffmpeg 合在一起）时不会再转成 MP4（YoutubeDL 的 fixup 遇到 requested_formats 就跳过），
        // 文件叫 .mp4、里面却是 TS，QuickTime 放不了（2026-11-24 录 YouTube 直播 144p 实测）：这种就原样整理成真正的 MP4
        if let Some(p) = file.filter(|p| p.exists()) {
            let p = match crate::ffmpeg::container(&ctx.tools, &p).await {
                Some(c) if c.contains("mpegts") => {
                    ctx.h.update(|j| j.log(tr!("录到的是 MPEG-TS，整理成 MP4")));
                    super::aria2::tidy_stream(&ctx.tools, &p).await?
                }
                _ => p,
            };
            return Ok((Output { path: p, format_done: true, reused: false }, id));
        }
        // 没收好尾（被直接结束、网络断了）：中间目录里写了一半的那个就是录到的部分
        let why = (!ok && stop_by.is_none()).then(|| errors::classify(&stderr, url));
        return leftover(ctx, tmp, out_dir, why).await.map(|o| (o, None));
    }
    if !ok {
        return Err(errors::classify(&stderr, url).into());
    }
    let path = file.ok_or_else(|| anyhow!(tr!("yt-dlp 没有返回文件路径")))?;
    if !path.exists() {
        join_parts(ctx, &path, tmp, working.as_deref(), &format!("{}\n{stderr}", broken.unwrap_or_default()), own).await?;
    } else if own && super::remux::is_ts(&path) {
        // 只有一路的 M3U8：yt-dlp 把分片直接接在一起，叫 .mp4、里面是 MPEG-TS，平时靠 ffmpeg 改过来
        ts_to_mp4(ctx, &path, tmp, working.as_deref()).await?;
    }
    // 成品在这个任务自己的中间目录里，都是它写的。只有高级参数另外指定了位置时，才会碰上原来就在那儿的同名文件
    //（yt-dlp 不重下，直接给出它）：用了 --no-mtime，这次写出来的修改时间一定在开始之后，早于开始的就是原来就在的，不能当自己的删
    let reused = !path.starts_with(done_dir(tmp)) && !saw_progress && std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t < started);
    Ok((Output { path, format_done: true, reused }, id))
}

/// 任务记录里写一句「直接用了已有的文件」。原来什么都没写，零点几秒就「完成」，看着像出错（0.5.0 发版前 Devin Windows BL2）
pub fn note_reused(h: &crate::queue::JobHandle) {
    h.update(|j| j.log(tr!("保存位置里已经有这个文件（之前下过），没有重新下载，直接用它")));
}

/// 点了「停止并保存」以后，最多等 yt-dlp 自己收尾多久（ffmpeg 写完文件，再把 MPEG-TS 原样转成 MP4；长的录像要多等一会儿）
const STOP_WAIT: Duration = Duration::from_secs(120);

/// 录直播没有正常收尾：把中间目录里录到的部分整理成能播放的文件，放进保存位置。`why` 是录制中断的原因（自己点的停止时没有）。
/// 什么都没录到时报原来的错
async fn leftover(ctx: &Ctx, tmp: &Path, out_dir: &Path, why: Option<Failure>) -> Result<Output> {
    let raw = super::largest_file(tmp).filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 4096));
    let Some(raw) = raw else {
        return Err(why.map(anyhow::Error::new).unwrap_or_else(|| anyhow!(tr!("还没有录到内容"))));
    };
    if let Some(f) = &why {
        let msg = f.message.clone();
        ctx.h.update(|j| j.warn(tr!("录制中断了（{reason}），录到的部分照样保存", reason = msg)));
        ctx.note_stopping();
    }
    ctx.h.update(|j| j.log(tr!("正在把录到的部分整理成能播放的文件")));
    let snap = ctx.h.snapshot();
    let stem = if snap.untitled { raw.file_name().map(|n| n.to_string_lossy().split('.').next().unwrap_or("").to_string()).unwrap_or_default() } else { snap.title.clone() };
    let path = crate::ffmpeg::tidy_recording(&ctx.tools, &raw, None, out_dir, &stem).await?;
    let _ = tokio::fs::remove_dir_all(tmp).await;
    Ok(Output { path, format_done: true, reused: false })
}

/// 用于标题：没读到时用 host 兜住。
pub fn title_or(info: &MediaInfo, fallback: &str) -> String {
    info.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| fallback.to_string())
}

pub fn fmt_label(req: &AddRequest, info: &MediaInfo) -> String {
    if req.audio_only {
        // 界面按「 · 」拆这一串，分隔符留在外面
        return format!("{} · {}", req.format.clone().unwrap_or_else(|| "MP3".into()), tr!("高音质"));
    }
    let f = req.format.clone().filter(|f| f != "保持原格式").unwrap_or_else(|| info.ext.clone().unwrap_or_default().to_uppercase());
    match info.height {
        Some(h) => format!("{f} · {h}p"),
        None => f,
    }
}

pub fn dur_label(info: &MediaInfo) -> String {
    info.duration.map(clock).unwrap_or_default()
}

pub fn default_name(info: &MediaInfo) -> String {
    safe_name(info.title.as_deref().unwrap_or("video"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_progress() {
        let l = "CAPTAE|P|downloading|1048576|10485760|NA|137";
        assert_eq!(parse_line(l), Line::Progress { status: "downloading".into(), got: 1048576.0, total: Some(10485760.0), fmt: "137".into() });
        let l = "CAPTAE|P|downloading|100|NA|2000.5|251";
        assert!(matches!(parse_line(l), Line::Progress { total: Some(t), .. } if t == 2000.5));
        assert_eq!(parse_line("CAPTAE|F|/a/b.mp4"), Line::File("/a/b.mp4".into()));
        assert!(matches!(parse_line("[download] foo"), Line::Other(_)));
    }
    #[test]
    fn selectors() {
        let mut r = AddRequest::default();
        assert_eq!(format_selector(&r, false, false), "bv*+ba/b");
        r.quality = Some("1080p".into());
        assert_eq!(format_selector(&r, false, false), "bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b");
        // 竖屏的「1080p」是宽 1080（清晰度按短边叫）
        assert_eq!(format_selector(&r, false, true), "bv*[width<=1080]+ba/b[width<=1080]/bv*+ba/b");
        r.audio_only = true;
        assert_eq!(format_selector(&r, false, false), "ba/b");
        r.record_live = true;
        assert_eq!(format_selector(&r, false, true), "ba/w[width>=720]/b");
        r.record_live = false;
        assert_eq!(format_selector(&r, true, false), "ba[format_note!*=watermark]/b[format_note!*=watermark]/ba/b");
        // 抖音只要声音：没有单独的声音时不拿最大的 1080p
        for u in ["https://www.douyin.com/user/self?modal_id=7693510493986868901", "https://v.douyin.com/abc/"] {
            r.url = u.into();
            assert_eq!(format_selector(&r, false, false), "ba/b[format_id=normal_540_0]/b[format_id=normal_720_0]/b");
        }
    }
    /// 网页里写的「只有一条」的地址：长得像选项的、不是网址的都不接着读（2026-12-08 安全扫描 F3）
    #[test]
    fn follow_only_web_addresses() {
        assert_eq!(follow_target(" https://example.com/a ").unwrap(), "https://example.com/a");
        for u in ["--exec=touch /tmp/x", "-U", "file:///etc/passwd", "ytsearch:abc", "javascript:alert(1)", "", "httpx"] {
            assert_eq!(follow_target(u).unwrap_err().code, ErrorCode::NoMedia, "{u}");
        }
        // 列表里的条目同一条规矩：不是网址的按帖子里的第几条下
        let list = [serde_json::json!({"_type": "url", "url": "http--exec=x", "id": "1"}), serde_json::json!({"_type": "url", "url": "https://example.com/b", "id": "2"})];
        let e = entries_from(&list, "https://example.com/list");
        assert_eq!((e[0].url.as_str(), e[0].item, e[1].url.as_str(), e[1].item), ("https://example.com/list", Some(1), "https://example.com/b", None));
    }
    #[test]
    fn youtube_links() {
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=mC73amqYFpQ&t=3s").as_deref(), Some("mC73amqYFpQ"));
        assert_eq!(youtube_id("https://youtu.be/eXOYqJ6XdqA?si=x").as_deref(), Some("eXOYqJ6XdqA"));
        assert_eq!(youtube_id("https://m.youtube.com/shorts/3xEXpOE92VE").as_deref(), Some("3xEXpOE92VE"));
        assert_eq!(youtube_id("https://www.youtube.com/@someone"), None);
        assert_eq!(youtube_id("https://vimeo.com/1084537"), None);
        let p = youtube_list_of("https://www.youtube.com/watch?v=M7XYiGAYKJ4&list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG&index=2").unwrap();
        assert_eq!(p.url, "https://www.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG");
        assert!(youtube_list_of("https://www.youtube.com/watch?v=M7XYiGAYKJ4").is_none());
        assert!(youtube_list_of("https://www.youtube.com/playlist?list=PLabc").is_none());
        // 列表地址里带着视频编号：读的是那个视频，列表照样认得出来；合辑的这种地址直接当列表读
        assert_eq!(youtube_list_of("https://www.youtube.com/playlist?list=PLabc&v=M7XYiGAYKJ4").unwrap().url, "https://www.youtube.com/playlist?list=PLabc");
        assert!(youtube_list_of("https://www.youtube.com/playlist?list=RDM7XYiGAYKJ4&v=M7XYiGAYKJ4").is_none());
    }

    #[test]
    fn playlists() {
        use serde_json::json;
        // 多视频帖子：条目已经解析好（有 formats），和帖子同一个地址 → 按序号下载
        let tweet = json!({"_type": "playlist", "id": "2108384911245869197", "title": "Higgsfield - post",
            "entries": [
                {"id": "1", "title": "Higgsfield - post #1", "duration": 12.5, "thumbnail": "https://pbs.twimg.com/a.jpg", "webpage_url": "https://twitter.com/higgsfield/status/2108384911245869197", "formats": [{"url": "https://video.twimg.com/a.mp4"}]},
                {"id": "2", "title": "Higgsfield - post #2", "duration": 8.0, "webpage_url": "https://twitter.com/higgsfield/status/2108384911245869197", "formats": [{"url": "https://video.twimg.com/b.mp4"}]}
            ]});
        let u = "https://x.com/higgsfield/status/2108384911245869197";
        let Ok(Interp::Done(Probed::List { title, entries, .. })) = interpret(tweet.clone(), u, None, false) else { panic!() };
        assert_eq!(title.as_deref(), Some("Higgsfield - post"));
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[1].n, entries[1].item, entries[1].dur), (2, Some(2), Some(8.0)));
        assert_eq!(entries[0].thumb.as_deref(), Some("https://pbs.twimg.com/a.jpg"));
        // 选了第 2 个：--playlist-items 2 的结果只剩一条
        let one = json!({"_type": "playlist", "entries": [tweet["entries"][1].clone()]});
        let Ok(Interp::Done(Probed::Video { info, .. })) = interpret(one, u, Some(2), false) else { panic!() };
        assert_eq!(info.title.as_deref(), Some("Higgsfield - post #2"));
        // YouTube 播放列表（--flat-playlist）：条目只是链接 → 各自下载自己的地址
        let yt = json!({"_type": "playlist", "title": "Mix", "entries": [
            {"_type": "url", "ie_key": "Youtube", "id": "mC73amqYFpQ", "url": "https://www.youtube.com/watch?v=mC73amqYFpQ", "title": "A", "duration": 61.0, "thumbnails": [{"url": "https://i.ytimg.com/vi/mC73amqYFpQ/hq.jpg"}]},
            {"_type": "url", "ie_key": "Youtube", "id": "eXOYqJ6XdqA", "url": "https://www.youtube.com/watch?v=eXOYqJ6XdqA", "title": "B"}
        ]});
        let Ok(Interp::Done(Probed::List { entries, .. })) = interpret(yt, "https://www.youtube.com/playlist?list=PLx", None, false) else { panic!() };
        assert_eq!((entries[0].url.as_str(), entries[0].item), ("https://www.youtube.com/watch?v=mC73amqYFpQ", None));
        assert_eq!(entries[0].thumb.as_deref(), Some("https://i.ytimg.com/vi/mC73amqYFpQ/hq.jpg"));
        // 只有一条、还是个链接：接着读那条
        let single_link = json!({"_type": "playlist", "entries": [{"_type": "url", "url": "https://www.youtube.com/watch?v=mC73amqYFpQ"}]});
        assert!(matches!(interpret(single_link, "https://x", None, false), Ok(Interp::Follow(u)) if u.ends_with("mC73amqYFpQ")));
        // 空列表
        assert_eq!(interpret(json!({"_type": "playlist", "entries": []}), "https://x", None, false).err().unwrap().code, ErrorCode::NoMedia);
    }

    #[test]
    fn live_checks() {
        use serde_json::json;
        let live = json!({"id": "x", "title": "Live", "live_status": "is_live", "formats": [{"url": "https://a/b.m3u8"}]});
        assert_eq!(single(live.clone(), "https://www.youtube.com/watch?v=x", false).err().unwrap().code, ErrorCode::Live);
        assert!(single(live, "https://www.youtube.com/watch?v=x", true).is_ok());
        let soon = json!({"id": "x", "live_status": "is_upcoming", "release_timestamp": 4_102_444_800i64});
        let f = single(soon, "https://www.youtube.com/watch?v=x", false).err().unwrap();
        assert_eq!((f.code, f.starts_at), (ErrorCode::LiveUpcoming, Some(4_102_444_800_000)));
        assert!(f.to_json()["startsAt"].is_i64());
        assert_eq!(single(json!({"id": "x", "formats": []}), "https://a", false).err().unwrap().code, ErrorCode::NoMedia);
    }

    /// FIXES 第 10 项：没有时长时，靠提取器名字认直播（huya-61010b 是 HuyaLive / huya:live）
    #[test]
    fn live_extractor_names() {
        use serde_json::json;
        assert!(live_extractor(&json!({"extractor_key": "HuyaLive", "extractor": "huya:live"})));
        assert!(live_extractor(&json!({"extractor_key": "X", "extractor": "afreecatv:live"})));
        // 名字里碰巧有 live 这几个字母的不算
        assert!(!live_extractor(&json!({"extractor_key": "OliveTV", "extractor": "olivetv"})));
        assert!(!live_extractor(&json!({"extractor_key": "VideoDelivery", "extractor": "videodelivery"})));
        assert!(!live_extractor(&json!({"extractor_key": "Odnoklassniki", "extractor": "Odnoklassniki"})));
    }

    /// FIXES 第 2、4 项：Dailymotion 接口的错误号（2026-11-24 带 embedder 和 locale=en 读到的原文）
    #[test]
    fn dailymotion_codes() {
        let u = "https://www.dailymotion.com/video/x8qckyq";
        // dailymotion-c34624：yt-dlp 说「Konten pribadi」，接口是 DM020 私密
        let (c, m) = dailymotion_code("DM020", "Private content.", "We're sorry, but we cannot display this content because it has been labelled private by its author.", u).unwrap();
        assert_eq!((c, m.as_str()), (ErrorCode::NeedLogin, "这是私密视频，要登录有权限的账号才能看"));
        // dailymotion-e539f8：频道没开播
        assert_eq!(dailymotion_code("DM003", "Channel offline.", "Follow jovempannews to receive updates about upcoming live streams.", u).unwrap().0, ErrorCode::LiveUpcoming);
        // 不带 embedder 时的 DM016：作者只让在 Dailymotion 网站上播
        assert_eq!(dailymotion_code("DM016", "Content not Available", "The video you requested cannot be displayed on this website. trans7officialstream has limited its access to Dailymotion.", u).unwrap().0, ErrorCode::Unsupported);
        // 没见过的号：按英文原文归类，归不了就不改
        assert_eq!(dailymotion_code("DM099", "This video is not available from your location", "", u).unwrap().0, ErrorCode::Geo);
        assert!(dailymotion_code("DM098", "Something odd", "", u).is_none());
    }

    #[test]
    fn flaky_youtube_errors() {
        let f = errors::classify("ERROR: [youtube] mC73amqYFpQ: This video is not available", "https://www.youtube.com/watch?v=mC73amqYFpQ");
        assert!(youtube_flaky(&f));
        let f = errors::classify("ERROR: [youtube] 3xEXpOE92VE: Requested format is not available. Use --list-formats for a list of available formats", "https://www.youtube.com/watch?v=3xEXpOE92VE");
        assert!(youtube_flaky(&f));
        let f = errors::classify("ERROR: [youtube] mC73amqYFpQ: The page needs to be reloaded.", "https://www.youtube.com/watch?v=mC73amqYFpQ");
        assert!(youtube_flaky(&f) && f.code.transient());
        let f = errors::classify("ERROR: [youtube] x: Private video. Sign in if you've been granted access to this video", "https://www.youtube.com/watch?v=x");
        assert!(!youtube_flaky(&f));
    }

    #[test]
    fn info_json_without_login_cookies() {
        use crate::login::{Auth, Cookie};
        use serde_json::json;
        let ck = |n: &str, v: &str, d: &str| Cookie { name: n.into(), value: v.into(), domain: d.into(), path: "/".into(), secure: true, http_only: true, host_only: false, expires: None };
        let auth = Auth { cookies: vec![ck("SESSDATA", "sess-secret-1", ".bilibili.com"), ck("cf_clearance", "cf-secret-22", ".example.com")], ..Default::default() };
        let mut v = json!({
            "id": "1", "url": "https://example.com/v.mp4",
            "cookies": "cf_clearance=cf-secret-22; Domain=.example.com; Path=/; Secure; Expires=1795450609; seen=1; Domain=example.com; Path=/",
            "http_headers": {"User-Agent": "x", "Cookie": "SESSDATA=sess-secret-1"},
            "formats": [{"url": "https://api.bilibili.com/a", "cookies": "SESSDATA=\"sess-secret-1\"; Domain=.bilibili.com; Path=/; Secure; buvid3=keep-me; Domain=.bilibili.com; Path=/"},
                        {"url": "https://cdn.example.com/b", "cookies": "SESSDATA=other-value-9; Domain=.bilibili.com; Path=/"}]
        });
        strip_auth_cookies(&mut v, &auth);
        let text = v.to_string();
        assert!(!text.contains("sess-secret-1") && !text.contains("cf-secret-22"), "{text}");
        // 网站自己种下的留着
        assert_eq!(v["cookies"], "seen=1; Domain=example.com; Path=/");
        assert_eq!(v["formats"][0]["cookies"], "buvid3=keep-me; Domain=.bilibili.com; Path=/");
        // 名字和域名都对上的（值被网站换过）也去掉；整个字段空了就删掉
        assert!(v["formats"][1].get("cookies").is_none());
        assert!(v["http_headers"].get("Cookie").is_none());
        // 没有带登录状态时原样不动
        let mut w = json!({"cookies": "a=b; Domain=x.com"});
        strip_auth_cookies(&mut w, &Auth::default());
        assert_eq!(w["cookies"], "a=b; Domain=x.com");
    }

    /// 带登录状态读取：临时 cookies 文件在 yt-dlp 运行时是 600、有内容；结束就删；报错原文里没有 cookie 的值。
    /// 先试 GNU 的 `stat -c`（Linux），不行再用 BSD 的 `stat -f`（macOS）：反过来的话 GNU stat 的 -f 是看文件系统，不报错，退不过去。
    /// 只在 unix 上跑：看的是文件权限 600（Windows 上临时文件在用户自己的数据目录里，没有这一项）
    #[cfg(unix)]
    #[tokio::test]
    async fn probe_with_login_cleans_up() {
        use crate::login::{Auth, Cookie};
        let dir = tempfile::tempdir().unwrap();
        let seen = dir.path().join("seen.txt");
        // 假的 yt-dlp：记下 --cookies 文件的权限、内容和位置，再报一个带着 cookie 值的错
        let fake = dir.path().join("yt-dlp");
        let script = format!(
            "#!/bin/sh\nf=''; prev=''\nfor a in \"$@\"; do if [ \"$prev\" = \"--cookies\" ]; then f=\"$a\"; fi; prev=\"$a\"; done\n\
             echo \"path=$f\" > '{0}'\necho \"mode=$(stat -c %a \"$f\" 2>/dev/null || stat -f %Lp \"$f\")\" >> '{0}'\ncat \"$f\" >> '{0}'\necho \"args=$*\" >> '{0}'\n\
             echo 'ERROR: [BiliBili] 1: HTTP Error 403: Forbidden (sent SESSDATA=sess-secret-1)' >&2\nexit 1\n",
            seen.display()
        );
        crate::tools::testkit::write_script(&fake, &script);
        let s = crate::config::Settings { ytdlp_path: fake.display().to_string(), proxy_mode: "none".into(), ..Default::default() };
        let tools = Toolbox::from_settings(&s, None, None);
        let ck = Cookie { name: "SESSDATA".into(), value: "sess-secret-1".into(), domain: ".bilibili.com".into(), path: "/".into(), secure: true, http_only: true, host_only: false, expires: None };
        let auth_dir = dir.path().join("work/auth");
        let auth = Auth { cookies: vec![ck], user_agent: Some(crate::login::safari_ua_for("27.2")), impersonate: Some("safari:macos".into()), browser: None, from: "测试".into(), dir: auth_dir.clone() };
        let headers = BTreeMap::new();
        let note = |_: String| {};
        let pr = ProbeReq { url: "https://www.bilibili.com/video/BV121yjzQEWf", headers: &headers, item: None, record_live: false, note: &note, auth: Some(&auth), extra: vec![] };
        let f = probe_url(&tools, &reqwest::Client::new(), &pr).await.unwrap_err();
        assert!(!f.raw.contains("sess-secret-1") && !f.message.contains("sess-secret-1"), "{f:?}");
        assert!(f.raw.contains("SESSDATA=***"), "{}", f.raw);
        let seen = std::fs::read_to_string(&seen).unwrap();
        assert!(seen.contains("mode=600"), "{seen}");
        assert!(seen.contains(".bilibili.com\tTRUE\t/\tTRUE\t0\tSESSDATA\tsess-secret-1"), "{seen}");
        assert!(seen.contains("--user-agent Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.2 Safari/605.1.15 --impersonate safari:macos"), "{seen}");
        let used = seen.lines().find_map(|l| l.strip_prefix("path=")).unwrap();
        assert!(used.starts_with(&auth_dir.display().to_string()));
        assert!(!Path::new(used).exists(), "yt-dlp 结束就删");
        assert_eq!(std::fs::read_dir(&auth_dir).unwrap().count(), 0);
    }

    /// 第三阶段 FIXES 第 7 项：读取时就认出试看、试听片段（字段取自 2026-11-24 用附带的 yt-dlp 读到的原始 JSON）
    #[test]
    fn previews() {
        use serde_json::json;
        // soundcloud-846f28：SoundCloud Go+ 曲目，每个格式都是 preview
        let sc = json!({"id": "2439118695", "extractor_key": "Soundcloud", "duration": 30.0, "vcodec": "none", "acodec": "mp3", "format_id": "http_mp3_1_0_preview",
            "formats": [{"format_id": "hls_mp3_1_0_preview", "vcodec": "none", "url": "https://cf-hls-media.sndcdn.com/playlist/0/30/C4rmdfHXMaI5.128.mp3/playlist.m3u8"},
                        {"format_id": "http_mp3_1_0_preview", "vcodec": "none", "url": "https://cf-preview-media.sndcdn.com/preview/0/30/C4rmdfHXMaI5.128.mp3"}]});
        let f = preview("https://soundcloud.com/tomorrowxtogether/angel-bite", &sc).unwrap();
        assert_eq!((f.code, f.code.action()), (ErrorCode::NeedLogin, "login"));
        assert_eq!(f.message, "这是会员内容，没登录只能下到 30 秒的试听片段，完整版要登录开了会员的 SoundCloud 账号");
        // ximalaya-b5dfef：喜马拉雅付费有声书，format_note: Sample
        let xm = json!({"id": "573096483", "duration": 180, "vcodec": "none", "format_id": "vip", "format_note": "Sample",
            "formats": [{"format_id": "vip", "format_note": "Sample", "vcodec": "none", "url": "http://audiofreepay.ali.xmcdn.com/download/1.0.0/storages/99c9-audiopay/62/D9/GKwRINsHCwReAFDeOwGpFfg7-aacv2-48K_preview_1138282.m4a"}]});
        assert_eq!(preview("https://www.ximalaya.com/sound/573096483", &xm).unwrap().message, "这是会员内容，没登录只能下到 3 分钟的试听片段，完整版要登录开了会员的喜马拉雅账号");
        // 163-bca24d：网易云 VIP 歌，元数据 320 秒，给的流只有 481115 字节、128 kbps（30 秒）
        let ne = json!({"id": "287398", "duration": 320, "vcodec": "none", "acodec": "mp3", "abr": 128, "tbr": 128, "filesize": 481115, "format_id": "standard",
            "formats": [{"format_id": "standard", "vcodec": "none", "acodec": "mp3", "abr": 128, "filesize": 481115, "url": "http://m802.music.126.net/x.mp3"}]});
        assert_eq!(preview("https://music.163.com/#/song?id=287398", &ne).unwrap().message, "这是会员内容，没登录只能下到 30 秒的试听片段，完整版要登录开了会员的网易云音乐账号");
        // 普通的歌、普通的视频不算
        let ok = json!({"duration": 320, "vcodec": "none", "abr": 128, "filesize": 5_120_000, "formats": [{"format_id": "standard", "vcodec": "none", "url": "https://a/x.mp3"}]});
        assert!(preview("https://music.163.com/#/song?id=1", &ok).is_none());
        let yt = json!({"duration": 212, "vcodec": "avc1", "formats": [{"format_id": "18", "url": "https://rr3---sn.googlevideo.com/videoplayback"}, {"format_id": "140", "vcodec": "none", "url": "https://rr3---sn.googlevideo.com/videoplayback"}]});
        assert!(preview("https://www.youtube.com/watch?v=dQw4w9WgXcQ", &yt).is_none());
        // youtube-f7f8d2：付费电影，yt-dlp 读到的是预告片（id 不一样）
        let movie = json!({"id": "XbR2BJZyaRo", "extractor_key": "Youtube", "duration": 147, "title": "KUNG FU PANDA 4", "channel": "YouTube Movies"});
        let f = youtube_paid("https://www.youtube.com/watch?v=TrD-Woa_8Rk", &movie).unwrap();
        assert_eq!((f.code, f.message.as_str()), (ErrorCode::Drm, "这是付费电影，没购买只能下到 2 分 27 秒的预告片；完整版受版权保护（DRM），Captae 不能下载"));
        assert!(youtube_paid("https://www.youtube.com/watch?v=XbR2BJZyaRo", &movie).is_none());
        // 播放列表嵌入地址 /embed/videoseries：路径里的「videoseries」正好 11 个字符，像一个视频 id。
        // 读到的是跟过去的那一条，按实际读的地址比，不会误报付费电影
        assert!(youtube_paid("https://www.youtube.com/watch?v=XbR2BJZyaRo", &movie).is_none() && youtube_id("https://www.youtube.com/embed/videoseries?list=PLx").as_deref() == Some("videoseries"));
        assert_eq!(human_len(4849.0), "80 分 49 秒");
        assert_eq!(human_len(300.0), "5 分钟");
    }

    /// FIXES 第 6 项：通用提取器当成直链的文件，看开头几个字节
    #[test]
    fn file_magic() {
        assert_eq!(magic(b"%PDF-1.7\n%\xe2\xe3"), Magic::Not("PDF 文档"));
        assert_eq!(magic(b"PK\x03\x04\x14\x00\x00\x00"), Magic::Not("压缩包"));
        assert_eq!(magic("{\"code\":-404,\"message\":\"啥都木有\"}".as_bytes()), Magic::Not("一段数据（JSON）"));
        assert_eq!(magic(b"<!DOCTYPE html><html>"), Magic::Not("网页"));
        assert_eq!(magic(b"5f32a366  yt-dlp\n0123abcd  yt-dlp.exe\n"), Magic::Not("文本"));
        assert_eq!(magic(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00"), Magic::Media);
        assert_eq!(magic(&[0x1a, 0x45, 0xdf, 0xa3, 0x01]), Magic::Media);
        assert_eq!(magic(b"ID3\x04\x00"), Magic::Media);
        assert_eq!(magic(&[0xff, 0xfb, 0x90, 0x64]), Magic::Media);
        assert_eq!(magic(&[0xff, 0xd8, 0xff, 0xe0]), Magic::Media);
        assert_eq!(magic(&[0x00, 0x01, 0x02, 0x9f, 0x80]), Magic::Unknown);
    }

    /// FIXES 第 14 项：YouTube 频道主页的「条目」是标签页（youtube-a237de 的原始 JSON 里是三个嵌套的 playlist）
    #[test]
    fn channel_tabs() {
        use serde_json::json;
        let ch = json!({"_type": "playlist", "id": "UCBR8-60-B28hp2BmDPdntcQ", "title": "YouTube", "channel": "YouTube", "webpage_url": "https://www.youtube.com/@YouTube",
            "entries": [{"_type": "playlist", "id": "UCBR8-60-B28hp2BmDPdntcQ", "title": "YouTube - Videos"},
                        {"_type": "playlist", "id": "UCBR8-60-B28hp2BmDPdntcQ", "title": "YouTube - Live"},
                        {"_type": "playlist", "id": "UCBR8-60-B28hp2BmDPdntcQ", "title": "YouTube - Shorts"}]});
        let Ok(Interp::Tab { url, channel, label }) = interpret(ch.clone(), "https://www.youtube.com/@YouTube", None, false) else { panic!() };
        assert_eq!(label, "视频");
        assert_eq!((url.as_str(), channel.as_str()), ("https://www.youtube.com/@YouTube/videos", "YouTube"));
        // x-86abcd：t.co → bit.ly → 频道页，按 yt-dlp 最后落到的地址
        assert!(matches!(interpret(ch, "https://t.co/CjqYlRu1cK", None, false), Ok(Interp::Tab { url, .. }) if url == "https://www.youtube.com/@YouTube/videos"));
        let c2 = json!({"_type": "playlist", "webpage_url": "https://www.youtube.com/channel/UCabc/featured", "entries": [{"_type": "url", "url": "https://www.youtube.com/channel/UCabc/videos"}, {"_type": "url", "url": "https://www.youtube.com/channel/UCabc/shorts"}]});
        assert!(matches!(interpret(c2, "https://www.youtube.com/channel/UCabc", None, false), Ok(Interp::Tab { url, .. }) if url == "https://www.youtube.com/channel/UCabc/videos"));
        // 只有 Shorts 的频道：读 Shorts 标签，不去读不存在的「视频」标签
        let shorts = json!({"_type": "playlist", "channel": "S", "webpage_url": "https://www.youtube.com/@onlyshorts", "entries": [{"_type": "playlist", "title": "S - Shorts"}, {"_type": "playlist", "title": "S - Live"}]});
        assert!(matches!(interpret(shorts, "https://www.youtube.com/@onlyshorts", None, false), Ok(Interp::Tab { url, label: "Shorts", .. }) if url == "https://www.youtube.com/@onlyshorts/shorts"));
        // 普通播放列表不受影响
        let pl = json!({"_type": "playlist", "webpage_url": "https://www.youtube.com/playlist?list=PLx", "entries": [{"_type": "url", "url": "https://www.youtube.com/watch?v=mC73amqYFpQ"}, {"_type": "url", "url": "https://www.youtube.com/watch?v=eXOYqJ6XdqA"}]});
        assert!(matches!(interpret(pl, "https://www.youtube.com/playlist?list=PLx", None, false), Ok(Interp::Done(Probed::List { .. }))));
    }

    /// FIXES 第 18 项：B 站多 P（bilibili-d0e5fb，--yes-playlist --flat-playlist 的条目是 ?p=1、?p=2）
    /// 集成和收尾第 4 项：写了 `?p=` 的 B 站链接，分 P 列表里有几 P（接口回来的 JSON）；只有 1 P 的不算分 P 视频
    #[test]
    fn bilibili_part_count() {
        let v = serde_json::json!({"code": 0, "message": "0", "data": [{"cid": 1, "page": 1, "part": "a", "duration": 60}, {"cid": 2, "page": 2, "part": "b", "duration": 70}, {"cid": 3, "page": 3, "part": "c", "duration": 80}]});
        assert_eq!(pagelist_count(&v), Some(3));
        assert_eq!(pagelist_count(&serde_json::json!({"code": -404, "message": "啥都木有"})), None);
        assert_eq!(pagelist_count(&serde_json::json!({"code": 0, "data": []})), None);
        let r = bilibili_set_of("https://www.bilibili.com/video/BV1LpD3YsETa?p=3").unwrap();
        assert_eq!((r.index, r.count), (Some(3), None));
        // 标成直播：下载时 yt-dlp 读到 is_live，交给 ffmpeg 一直录
        let mut v = serde_json::json!({"id": "x", "duration": 0.0, "url": "https://a/live.m3u8", "title": "christmas lofi radio 🎄 cozy ambience 2026-11-24 06:11"});
        mark_live(&mut v);
        assert_eq!((v["is_live"].as_bool(), v["live_status"].as_str(), v.get("duration")), (Some(true), Some("is_live"), None));
        // 读取时 yt-dlp 已经给标题加过日期，下载时还会再加：存盘前去掉读取时加的那个
        assert_eq!(v["title"].as_str(), Some("christmas lofi radio 🎄 cozy ambience"));
        assert_eq!(strip_live_date("2026 年终直播"), "2026 年终直播");
    }

    #[test]
    fn bilibili_multi_part() {
        use serde_json::json;
        assert!(bilibili_parts("https://www.bilibili.com/video/BV1LpD3YsETa/"));
        assert!(!bilibili_parts("https://www.bilibili.com/video/BV1LpD3YsETa/?p=2"));
        assert!(!bilibili_parts("https://www.bilibili.com/bangumi/play/ep123"));
        let r = bilibili_set_of("https://www.bilibili.com/video/BV1LpD3YsETa/?p=2&spm_id_from=333").unwrap();
        assert_eq!((r.id.as_str(), r.url.as_str()), ("BV1LpD3YsETa", "https://www.bilibili.com/video/BV1LpD3YsETa/?spm_id_from=333"));
        assert!(bilibili_set_of("https://www.bilibili.com/video/BV1LpD3YsETa/").is_none());
        let v = json!({"_type": "playlist", "id": "BV1LpD3YsETa", "title": "【教学】b站视频 手机怎么分集分p ?", "entries": [
            {"_type": "url", "ie_key": "BiliBili", "url": "https://www.bilibili.com/video/BV1LpD3YsETa?p=1"},
            {"_type": "url", "ie_key": "BiliBili", "url": "https://www.bilibili.com/video/BV1LpD3YsETa?p=2"}]});
        let Ok(Interp::Done(Probed::List { entries, .. })) = interpret(v, "https://www.bilibili.com/video/BV1LpD3YsETa/", None, false) else { panic!() };
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[1].url.as_str(), entries[1].item), ("https://www.bilibili.com/video/BV1LpD3YsETa?p=2", None));
    }

    /// FIXES 第 8、16 项和竖屏：下载参数
    #[test]
    fn args_shape() {
        let r = AddRequest { format: Some("MP4".into()), quality: Some("1080p".into()), ..Default::default() };
        let tmp = temp_dir(Path::new("/o"), "https://archive.org/details/Popeye_forPresident", None, None);
        assert!(tmp.starts_with("/o/.captae-tmp/") && tmp != Path::new("/o/.captae-tmp"));
        assert_eq!(tmp, temp_dir(Path::new("/o"), "https://archive.org/details/Popeye_forPresident", None, None), "暂停后继续还是同一个目录");
        assert!(done_dir(&tmp).starts_with(&tmp), "成品先放在中间目录里，取消时一起删");
        let a = download_args(&r, Path::new("/o"), &tmp, None, None, false, Shape::default(), true);
        let at = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
        // 先比清晰度（issue #26：4K 不能因为没有 H.264 退成 1080p），同一档里再按容器、编码排
        assert_eq!(at("-S").as_deref(), Some("res,ext:mp4:m4a,vcodec:h264,acodec:m4a"));
        assert!(at("-S").unwrap().starts_with("res,"));
        assert_eq!(at("--remux-video").as_deref(), Some("mp4"));
        assert_eq!(at("-P").as_deref(), Some("/o"));
        assert!(a.contains(&format!("temp:{}", tmp.display())));
        // 转封装失败以后重下：不让 yt-dlp 转，交给 Captae
        let a = download_args(&r, Path::new("/o"), &tmp, None, None, false, Shape::default(), false);
        assert!(!a.contains(&"--remux-video".to_string()) && !a.contains(&"--merge-output-format".to_string()));
        // 单张图片：不装进 MP4
        let a = download_args(&r, Path::new("/o"), &tmp, None, None, false, Shape { vertical: false, image: true }, true);
        assert!(!a.contains(&"-S".to_string()) && !a.contains(&"--remux-video".to_string()));
        // 竖屏：按宽度选
        let a = download_args(&r, Path::new("/o"), &tmp, None, None, false, Shape { vertical: true, image: false }, true);
        assert!(a.iter().any(|x| x.contains("[width<=1080]")));
        let info = MediaInfo { width: Some(864), height: Some(1920), ext: Some("mp4".into()), ..Default::default() };
        assert!(Shape::of(Some(&info)).vertical);
        let pic = MediaInfo { ext: Some("jpg".into()), ..Default::default() };
        assert!(Shape::of(Some(&pic)).image && !Shape::of(None).image);
    }

    fn bilibili_test_args(req: &AddRequest, shape: Shape, aria: Option<(&Path, u32)>) -> Vec<String> {
        download_args(req, Path::new("/o"), Path::new("/o/.captae-tmp/x"), None, aria, false, shape, true)
    }

    #[test]
    fn args_bilibili_chunk_size() {
        for url in ["https://www.bilibili.com/video/BV1LpD3YsETa?p=2", "https://BILIBILI.COM/video/BV1LpD3YsETa", "https://B23.TV/abc"] {
            let r = AddRequest { url: url.into(), ..Default::default() };
            let a = bilibili_test_args(&r, Shape::default(), None);
            assert!(a.windows(2).any(|w| w == ["--http-chunk-size", "8388608"]), "{url}");
        }
    }

    #[test]
    fn args_other_sites_have_no_chunk_size() {
        for url in ["https://www.youtube.com/watch?v=mC73amqYFpQ", "https://x.com/bilibili.com", "https://notbilibili.com/video/BV1LpD3YsETa", "https://bilibili.com.example.org/", "invalid url"] {
            let r = AddRequest { url: url.into(), ..Default::default() };
            let a = bilibili_test_args(&r, Shape::default(), Some((Path::new("/bin/aria2c"), 8)));
            assert!(!a.iter().any(|v| v == "--http-chunk-size" || v == "http:native"), "{url}");
        }
    }

    #[test]
    fn args_bilibili_respect_chunk_size_and_range_overrides() {
        let mut r = AddRequest { url: "https://b23.tv/abc".into(), ..Default::default() };
        for raw in [vec!["--http-chunk-size".into(), "2M".into()], vec!["--http-chunk-size=2M".into()]] {
            r.raw_args = Some(raw.clone());
            let a = bilibili_test_args(&r, Shape::default(), None);
            assert!(a.ends_with(&raw));
            assert!(!a.iter().any(|v| v == "8388608"));
        }
        r.raw_args = None;
        r.headers.insert("rAnGe".into(), "bytes=0-".into());
        let a = bilibili_test_args(&r, Shape::default(), None);
        assert!(a.windows(2).any(|w| w == ["--add-headers", "rAnGe:bytes=0-"]));
        assert!(!a.iter().any(|v| v == "--http-chunk-size"));
    }

    #[test]
    fn args_bilibili_skip_chunk_size_for_sections_and_images() {
        let mut r = AddRequest { url: "https://b23.tv/abc".into(), ..Default::default() };
        let a = bilibili_test_args(&r, Shape { image: true, ..Shape::default() }, None);
        assert!(!a.iter().any(|v| v == "--http-chunk-size"));
        r.section = crate::model::Section::parse("0-10", false);
        assert!(r.section.is_some());
        let a = bilibili_test_args(&r, Shape::default(), None);
        assert!(!a.iter().any(|v| v == "--http-chunk-size"));
        // 录直播也不加
        let live = AddRequest { url: "https://live.bilibili.com/21452505".into(), record_live: true, ..Default::default() };
        let a = bilibili_test_args(&live, Shape::default(), None);
        assert!(!a.iter().any(|v| v == "--http-chunk-size" || v == "http:native"));
    }

    #[test]
    fn args_bilibili_chunk_size_uses_native_http_with_aria2_enabled() {
        let r = AddRequest { url: "https://b23.tv/abc".into(), ..Default::default() };
        let a = bilibili_test_args(&r, Shape::default(), Some((Path::new("/bin/aria2c"), 8)));
        assert!(a.windows(2).any(|w| w == ["--downloader", "http:native"]));
        assert!(a.windows(2).any(|w| w == ["--downloader", "m3u8,dash:native"]));
    }

    /// giphy-1d28e6：媒体地址看到 Accept: text/html 就回网页
    #[test]
    fn giphy_accept() {
        use serde_json::json;
        let mut v = json!({"url": "https://media0.giphy.com/media/v1.x/TkpA7ELrXTnueydAqv/giphy1080p.mp4?cc=en", "http_headers": {"Accept": "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8", "Sec-Fetch-Mode": "navigate", "Referer": "https://giphy.com/clips/x"},
            "formats": [{"url": "https://media0.giphy.com/media/v1.x/a/giphy.mp4", "http_headers": {"Accept": "text/html", "Sec-Fetch-Mode": "navigate"}}]});
        prepare_info(&mut v);
        assert_eq!(v["http_headers"]["Accept"], "*/*");
        assert!(v["http_headers"].get("Sec-Fetch-Mode").is_none() && v["http_headers"]["Referer"] == "https://giphy.com/clips/x");
        assert_eq!(v["formats"][0]["http_headers"]["Accept"], "*/*");
        let mut yt = json!({"url": "https://rr3---sn.googlevideo.com/videoplayback", "http_headers": {"Accept": "text/html"}});
        prepare_info(&mut yt);
        assert_eq!(yt["http_headers"]["Accept"], "text/html", "别的网站不动");
    }

    /// issue #4：只下一段
    #[test]
    fn args_section() {
        use crate::model::Section;
        let aria = Path::new("/bin/aria2c");
        let sec = Section { start: 83.0, end: Some(296.0), precise: false };
        let r = AddRequest { section: Some(sec), ..Default::default() };
        let a = download_args(&r, Path::new("/o"), Path::new("/o/.captae-tmp/x"), None, Some((aria, 8)), false, Shape::default(), true);
        let at = |a: &[String], k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
        assert_eq!(at(&a, "--download-sections").as_deref(), Some("*83-296"));
        assert_eq!(at(&a, "-o").as_deref(), Some("%(title).150B 1.23-4.56.%(ext)s"));
        assert!(!a.contains(&"--force-keyframes-at-cuts".to_string()));
        assert!(!a.contains(&"--downloader".to_string()), "只下一段时不交给 aria2c");
        // 精确剪切
        let r = AddRequest { section: Some(Section { precise: true, ..sec }), ..Default::default() };
        let a = download_args(&r, Path::new("/o"), Path::new("/o/.captae-tmp/x"), None, None, false, Shape::default(), true);
        assert!(a.contains(&"--force-keyframes-at-cuts".to_string()));
        // 单张图片：没有时间段，照常下
        let a = download_args(&r, Path::new("/o"), Path::new("/o/.captae-tmp/x"), None, Some((aria, 8)), false, Shape { vertical: false, image: true }, true);
        assert!(!a.contains(&"--download-sections".to_string()) && a.contains(&"--downloader".to_string()));
        // 不写结束：文件名用视频的时长，还不知道时只写开始
        let open = Section { start: 90.0, end: None, precise: false };
        assert_eq!(out_template(Some(&open), Some(3723.0)), "%(title).150B 1.30-1.02.03.%(ext)s");
        assert_eq!(out_template(Some(&open), None), "%(title).150B 1.30-.%(ext)s");
        assert_eq!(out_template(None, Some(10.0)), "%(title).150B.%(ext)s");
    }

    #[test]
    fn args_audio() {
        let r = AddRequest { audio_only: true, format: Some("MP3".into()), ..Default::default() };
        let a = download_args(&r, Path::new("/o"), Path::new("/o/.captae-tmp/x"), None, None, false, Shape::default(), true);
        assert!(a.windows(2).any(|w| w[0] == "--audio-format" && w[1] == "mp3"));
        assert!(a.contains(&"-x".to_string()));
    }

    /// 安全扫描 F15：成品从中间目录挪进保存位置，绝不动那里原来就有的文件；另外写的字幕、封面跟着改名
    #[tokio::test]
    async fn finished_files_never_replace_others() {
        let d = tempfile::tempdir().unwrap();
        let (out, done) = (d.path().join("out"), d.path().join("out/.captae-tmp/abc/done"));
        let make = |names: &[&str]| {
            for n in names {
                let p = done.join(n);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, b"new").unwrap();
            }
        };
        let read = |n: &str| std::fs::read_to_string(out.join(n)).unwrap_or_default();
        // 没人占着：就叫标题
        make(&["T.mp4", "T.zh.srt"]);
        assert_eq!(place(&done, &out, &done.join("T.mp4"), Some("id1"), None).await.unwrap(), out.join("T.mp4"));
        assert_eq!(read("T.zh.srt"), "new");
        std::fs::write(out.join("T.mp4"), b"mine").unwrap();
        std::fs::write(out.join("T.zh.srt"), b"mine").unwrap();
        // 占着：带上编号；编号的也占着：再加 (2)。没有编号、编号里有不能用的字符也行
        make(&["T.mp4", "T.zh.srt", "cover.jpg"]);
        assert_eq!(place(&done, &out, &done.join("T.mp4"), Some("id1"), None).await.unwrap(), out.join("T [id1].mp4"));
        assert_eq!((read("T [id1].zh.srt").as_str(), read("cover.jpg").as_str()), ("new", "new"));
        for (id, want) in [(Some("id1"), "T [id1] (2).mp4"), (Some("NA"), "T (2).mp4"), (None, "T (3).mp4"), (Some("a/../b"), "T [a_.._b].mp4")] {
            make(&["T.mp4"]);
            assert_eq!(place(&done, &out, &done.join("T.mp4"), id, None).await.unwrap(), out.join(want));
        }
        assert_eq!((read("T.mp4").as_str(), read("T.zh.srt").as_str()), ("mine", "mine"), "原来的没动");
        assert!(files_under(&done).is_empty());
        // 高级参数自己指定了子文件夹：照样；指定了别的位置：不动
        make(&["up/T.mp4"]);
        assert_eq!(place(&done, &out, &done.join("up/T.mp4"), None, None).await.unwrap(), out.join("up/T.mp4"));
        assert_eq!(place(&done, &out, Path::new("/elsewhere/T.mp4"), None, None).await.unwrap(), Path::new("/elsewhere/T.mp4"));
    }

    /// 没合并的画面和声音按名字认；上次剩在 done 里的放回中间目录，重试时不用重下，也不会跟着成品挪进保存位置
    #[test]
    fn unmerged_parts() {
        assert_eq!(part_stem("电机.f137.mp4"), Some("电机"));
        assert_eq!(part_stem("a.b.f140-drc.m4a"), Some("a.b"));
        for n in ["T.mp4", "T.fr.vtt", "T.f137.mp4.part", ".f137.mp4", "T.f.mp4"] {
            assert_eq!(part_stem(n), None, "{n}");
        }
        let d = tempfile::tempdir().unwrap();
        let (tmp, done) = (d.path(), done_dir(d.path()));
        std::fs::create_dir_all(&done).unwrap();
        for n in ["T.f137.mp4", "T.f140.m4a", "My.final.mp4", "T.fr.vtt"] {
            std::fs::write(done.join(n), n).unwrap();
        }
        std::fs::write(tmp.join("T.f140.m4a"), "newer").unwrap();
        take_back_parts(tmp);
        let mut left = files_under(&done);
        left.sort();
        assert_eq!(left, [PathBuf::from("My.final.mp4"), PathBuf::from("T.fr.vtt")], "只有一个的不算没合并的");
        assert_eq!(std::fs::read_to_string(tmp.join("T.f137.mp4")).unwrap(), "T.f137.mp4");
        assert_eq!(std::fs::read_to_string(tmp.join("T.f140.m4a")).unwrap(), "newer", "中间目录里已经有的不盖掉");
        // 文件名模板带子文件夹：放回中间目录里同样的位置
        std::fs::create_dir_all(done.join("甲/乙")).unwrap();
        for n in ["甲/乙/S.f137.mp4", "甲/乙/S.f140.m4a"] {
            std::fs::write(done.join(n), n).unwrap();
        }
        take_back_parts(tmp);
        assert!(["甲/乙/S.f137.mp4", "甲/乙/S.f140.m4a"].iter().all(|n| tmp.join(n).is_file() && !done.join(n).exists()));
    }

    #[test]
    fn picked_stream() {
        let r = |fmt: &str, id: &str| AddRequest { quality: Some("1080p".into()), format: Some(fmt.into()), stream: Some(id.into()), ..Default::default() };
        let rest = "bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b";
        assert_eq!(format_selector(&r("WebM", "248"), false, false), format!(r#"bv*[format_id="248"]+ba[ext=webm]/bv*[format_id="248"]+ba/bv*[format_id="248"]/{rest}"#));
        assert_eq!(format_selector(&r("MP4", "399"), false, false), format!(r#"bv*[format_id="399"]+ba[ext=m4a]/bv*[format_id="399"]+ba/bv*[format_id="399"]/{rest}"#));
        // 编号里有别的字符的不往选择器里拼；只要声音时不看它
        assert_eq!(format_selector(&r("MP4", "1]/b[x"), false, false), rest);
        assert_eq!(format_selector(&AddRequest { audio_only: true, ..r("MP3", "248") }, false, false), "ba/b");
        assert!(stream_id_ok("140-drc") && stream_id_ok("hls-1080_a.b") && !stream_id_ok("") && !stream_id_ok("a+b") && !stream_id_ok(&"1".repeat(65)));
        // 同一个视频的两路各用各的中间目录；没点名的和以前一样
        let t = |s: Option<&str>| temp_dir(Path::new("/o"), "https://a.example/v", None, s);
        assert!(t(Some("248")) != t(Some("399")) && t(Some("248")) != t(None));
        assert_eq!(t(None), Path::new("/o/.captae-tmp").join(&crate::util::url_key("https://a.example/v")[..12]));
    }

    #[test]
    fn wanted_side_matches_the_selector() {
        let raw = serde_json::json!({"width": 1080, "height": 1920, "formats": [
            {"vcodec": "none", "acodec": "aac"}, {"vcodec": "h264", "width": 480, "height": 854}, {"vcodec": "h264", "width": 720, "height": 1280, "format_note": "watermarked"},
            {"vcodec": "h264", "width": 1080, "height": 1920}, {"vcodec": "h264", "width": 2160, "height": 3840, "has_drm": true}]});
        let r = |q: Option<&str>| AddRequest { url: "https://a.example/v".into(), quality: q.map(str::to_string), ..Default::default() };
        let w = |q: Option<&str>, clean: bool| wanted_side(&r(q), &raw, clean);
        assert_eq!((w(None, false), w(Some("最高可用"), false), w(Some("1080p"), false), w(Some("720p"), false)), (Some(1080), Some(1080), Some(1080), Some(720)));
        assert_eq!((w(Some("720p"), true), w(Some("360p"), false)), (Some(480), Some(1080)), "没有水印的里面挑；都超过选的就是最大的");
        assert_eq!(wanted_side(&r(None), &serde_json::json!({"formats": [{"format_id": "0"}]}), false), None);
        assert_eq!(wanted_side(&r(None), &serde_json::json!({"width": 640, "height": 360}), false), Some(360));
    }

    #[test]
    fn reuse_goes_by_name_and_format() {
        assert!(named_after("Video by someone", "Video by someone"));
        assert!(named_after("Video by someone [abc_1]", "Video by someone") && named_after("Video by someone [abc] (2)", "Video by someone"));
        // yt-dlp 换掉了不能用的字符
        assert!(named_after("为什么？ ⧸ 答案：1080p", "为什么? / 答案: 1080p"));
        assert!(named_after("MV [Official]", "MV [Official]") && !named_after("MV", "MV [Official]"));
        assert!(!named_after("Video by someone 480p", "Video by someone") && !named_after("Other", "Video by someone"));
        let long = "很长的标题".repeat(40);
        assert!(named_after(&long[..150], &long));
        let r = |fmt: Option<&str>, audio_only: bool| AddRequest { url: "https://a.example/v".into(), format: fmt.map(str::to_string), audio_only, ..Default::default() };
        let m = MediaInfo { ext: Some("WEBM".into()), ..Default::default() };
        assert_eq!(final_ext(&r(None, false), Some(&m)).as_deref(), Some("mp4"));
        assert_eq!(final_ext(&r(Some("保持原格式"), false), Some(&m)).as_deref(), Some("webm"));
        assert_eq!(final_ext(&r(Some("MP3"), true), Some(&m)).as_deref(), Some("mp3"));
        assert_eq!(final_ext(&r(Some("AAC"), true), Some(&m)).as_deref(), Some("m4a"));
        assert_eq!(final_ext(&r(Some("保持原格式"), true), Some(&m)), None);
    }
}
