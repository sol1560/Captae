//! 手机的系统播放器能不能放一条素材（1.0 第 4 阶段）。手机端不带 libmpv，用的是系统播放器（iOS 的 AVPlayer），
//! 它认的封装和编码比桌面端少得多。电脑上的素材边下边播之前先问这里：
//!
//! - **直接能放**（`direct`）：MP4 / MOV 里的 H.264、HEVC 加 AAC 这类，按素材编号带 Range 取原文件就行；
//! - **换个封装就能放**（`remux`）：编码系统播放器认、封装不认（MKV / TS / FLV 里的 H.264 加 AAC，或者 MP4 里标成 hev1 的 HEVC）。
//!   电脑上不重新编码、照搬成一份 MP4 放在缓存里（[`prepare`]），手机按同样的办法带 Range 取这一份（[`stream_file`]）；
//! - **放不了**（`no`）：编码就不认（VP9、AV1、10 位的 H.264、Opus……）。手机上说清楚，给「存到手机」这类别的去处。
//!
//! 看的是 ffprobe 读出来的封装和编码，不看扩展名（`.mp4` 里装着 VP9、`.mkv` 里装着 H.264 都常见）。
//!
//! 「换个封装」比较过三种给法，选的是先换好一份缓存：
//! - HLS 分片：AVPlayer 的自定义读取（按指纹钉证书、带令牌，只能走 `AVAssetResourceLoader`）不能给 HLS 的媒体分片，
//!   要在手机里再起一个本机代理才行；
//! - 边读边写的分段 MP4：写完之前不知道总长、不能拖到后面；
//! - 先换好一份：照搬不编码，一个 2 GB 的文件几秒钟，换好以后就是一个普通的 MP4，拖进度条、断点都和直接能放的一样。
//!   代价是占一份同样大的磁盘（[`KEEP_DAYS`] 天没人再放就删）和开播前等这几秒。
//!
//! 缓存在缩略图目录的 `play/<素材>-<修改时间>.mp4`，文件换了缓存自然作废。

use super::asset_path;
use crate::ffmpeg::Job;
use crate::tools::Tool;
use crate::{tr, Core};
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// 换好封装的那一份多少天没人再放就删
pub const KEEP_DAYS: u64 = 7;

/// `playable` 的结果。`play` 是按 iOS 的系统播放器判断的；封装和编码原样带着，别的播放器（Android 的 Media3 认得更多）可以自己判断
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Playable {
    /// direct / remux / no
    pub play: &'static str,
    /// 放不了、要换封装的原因：`video`（画面的编码）、`audio`（声音的编码）、`container`（封装）、`image`（不是能放的东西）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    /// ffprobe 的 format_name（`mov,mp4,m4a,3gp,3g2,mj2`、`matroska,webm`……）
    pub container: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    /// 画面的编码在封装里的标记（hvc1 / hev1 / avc1……）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pix_fmt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
    /// 原文件多大（字节）
    pub bytes: u64,
}

/// 系统播放器认的画面编码：H.264（8 位 4:2:0）、HEVC
fn video_ok(codec: &str, pix: Option<&str>) -> bool {
    match codec {
        "h264" => pix.is_none_or(|p| matches!(p, "yuv420p" | "yuvj420p" | "nv12")),
        "hevc" => pix.is_none_or(|p| matches!(p, "yuv420p" | "yuvj420p" | "yuv420p10le" | "nv12" | "p010le")),
        _ => false,
    }
}

/// 系统播放器在 MP4 里认的声音编码
fn audio_ok(codec: &str) -> bool {
    matches!(codec, "aac" | "mp3" | "ac3" | "eac3" | "alac")
}

/// 按封装和编码判断：`(play, reason)`
pub fn judge(container: &str, video: Option<&str>, video_tag: Option<&str>, pix: Option<&str>, audio: Option<&str>) -> (&'static str, Option<&'static str>) {
    let has = |name: &str| container.split(',').any(|c| c.trim() == name);
    let mp4 = has("mp4") || has("mov") || has("m4a");
    match (video, audio) {
        (None, None) => ("no", Some("image")),
        // 只有声音：系统播放器另外认 MP3、WAV、FLAC、AAC 这几种不带封装的
        (None, Some(a)) => {
            let plain = (has("mp3") && a == "mp3") || (has("wav") && a.starts_with("pcm_")) || (has("flac") && a == "flac") || (has("aac") && a == "aac");
            if plain || (mp4 && audio_ok(a)) {
                ("direct", None)
            } else if audio_ok(a) {
                ("remux", Some("container"))
            } else {
                ("no", Some("audio"))
            }
        }
        (Some(v), a) => {
            if !video_ok(v, pix) {
                return ("no", Some("video"));
            }
            if a.is_some_and(|a| !audio_ok(a)) {
                return ("no", Some("audio"));
            }
            if !mp4 {
                return ("remux", Some("container"));
            }
            // MP4 里的 HEVC 标成 hev1 的系统播放器不放，要标成 hvc1：照搬一份、改标记
            if v == "hevc" && video_tag.is_some_and(|t| t != "hvc1") {
                return ("remux", Some("video"));
            }
            ("direct", None)
        }
    }
}

/// ffprobe 的 JSON → 封装和编码
fn read_probe(v: &Value, bytes: u64) -> Playable {
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let of = |kind: &str| streams.iter().find(|s| s["codec_type"] == kind && s["disposition"]["attached_pic"].as_i64() != Some(1)).cloned();
    let (video, audio) = (of("video"), of("audio"));
    let s = |x: &Option<Value>, k: &str| x.as_ref().and_then(|x| x[k].as_str()).filter(|t| !t.is_empty()).map(str::to_string);
    let container = v["format"]["format_name"].as_str().unwrap_or_default().to_string();
    // 封面图那样只有一帧的「视频流」已经在上面跳过了；一张图片的「视频」没有时长，不算能放的
    let still = matches!(container.as_str(), "image2" | "png_pipe" | "jpeg_pipe" | "webp_pipe" | "gif");
    let (vc, vt, pf, ac) = (s(&video, "codec_name").filter(|_| !still), s(&video, "codec_tag_string"), s(&video, "pix_fmt"), s(&audio, "codec_name"));
    let (play, reason) = judge(&container, vc.as_deref(), vt.as_deref(), pf.as_deref(), ac.as_deref());
    Playable { play, reason, container, video: vc, video_tag: vt, pix_fmt: pf, audio: ac, bytes }
}

/// 文件的修改时间（秒）。对象存储下（自己部署的服务器）本地那一份传上去以后就删了：用库里记着的修改时间。
/// 取回临时盘时修改时间会放回原来的，所以本地有没有这一份，算出来的是同一个数（换封装的缓存按它起名）
fn stamp_of(core: &Core, p: &Path) -> u64 {
    match std::fs::metadata(p) {
        Ok(m) => m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0),
        Err(_) => core.stored(p).map(|s| (s.mtime.max(0) / 1000) as u64).unwrap_or(0),
    }
}

/// 最近判断过的（按文件和它的修改时间）：播放、拖进度条时不用每次再读一遍文件头
static JUDGED: Mutex<Option<HashMap<(PathBuf, u64), Playable>>> = Mutex::new(None);

/// 手机的系统播放器能不能放这条素材
pub async fn playable(core: &Core, id: i64) -> Result<Playable> {
    let (_, p) = asset_path(core, id)?;
    let key = (p.clone(), stamp_of(core, &p));
    if let Some(hit) = JUDGED.lock().unwrap().as_ref().and_then(|m| m.get(&key).cloned()) {
        return Ok(hit);
    }
    // 文件在对象存储里、本地没有：让 ffprobe 直接读那边（它只读文件头那几段），不为了看一眼编码把整个文件取回来。
    // 这个地址是服务器自己配的对象存储（常常就在内网），不是别人给的链接：不过内网地址那一道检查
    let remote = core.tool_url(&p).filter(|_| !p.is_file());
    let tools = if remote.is_some() { core.toolbox_for(false) } else { core.toolbox() };
    let mut c = tools.command(Tool::Ffprobe)?;
    c.args(["-v", "error", "-print_format", "json", "-show_entries", "format=format_name:stream=codec_type,codec_name,codec_tag_string,pix_fmt:stream_disposition=attached_pic"]);
    match remote {
        Some(url) => c.arg(url),
        None => c.arg(&p),
    };
    let out = crate::tools::run_ok(c).await.map_err(|_| anyhow!(tr!("读取文件信息失败")))?;
    let bytes = core.file_len(&p).unwrap_or(0);
    let r = read_probe(&serde_json::from_slice(&out)?, bytes);
    let mut g = JUDGED.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    if m.len() > 256 {
        m.clear();
    }
    m.insert(key, r.clone());
    Ok(r)
}

/* ---------------- 换个封装的那一份 ---------------- */

/// `prepare` 的结果
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Prepared {
    /// ready（换好了，可以取）/ running（正在换）
    pub state: &'static str,
    /// 0..100
    pub pct: f64,
    /// 换好的那一份多大（字节），换好了才有
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

#[derive(Default)]
struct Prep {
    pct: f64,
    err: Option<String>,
}

/// 正在换的（按缓存文件）
static RUNNING: Mutex<Option<HashMap<PathBuf, Arc<Mutex<Prep>>>>> = Mutex::new(None);

fn cache_of(core: &Core, id: i64, src: &Path) -> PathBuf {
    core.paths.thumbs.join("play").join(format!("{id}-{}.mp4", stamp_of(core, src)))
}

/// 太久没人放的删掉
fn sweep(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let old = std::time::Duration::from_secs(KEEP_DAYS * 86_400);
    for e in rd.flatten() {
        if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > old) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// 准备换好封装的那一份：已经有了回 ready；没有就在后台开始换、回 running 和进度，过一会儿再问。
/// 只对 [`playable`] 说要换封装的素材；上一次换失败了的，这一次把原因报出来（再问一次会重新开始）
pub async fn prepare(core: &Core, id: i64) -> Result<Prepared> {
    let (a, src) = asset_path(core, id)?;
    let info = playable(core, id).await?;
    if info.play != "remux" {
        bail!(if info.play == "direct" { tr!("这条素材直接就能放，不用换封装") } else { tr!("这条素材的编码手机放不了，换封装也不行") });
    }
    let out = cache_of(core, id, &src);
    if out.is_file() {
        // 记一下刚有人放过（按修改时间清旧的）
        if let Ok(f) = std::fs::File::options().write(true).open(&out) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        return Ok(Prepared { state: "ready", pct: 100.0, bytes: std::fs::metadata(&out).ok().map(|m| m.len()) });
    }
    let state = {
        let mut g = RUNNING.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        if let Some(st) = m.get(&out).cloned() {
            let (pct, err) = {
                let s = st.lock().unwrap();
                (s.pct, s.err.clone())
            };
            if let Some(e) = err {
                m.remove(&out);
                bail!(e);
            }
            return Ok(Prepared { state: "running", pct, bytes: None });
        }
        let st = Arc::new(Mutex::new(Prep::default()));
        m.insert(out.clone(), st.clone());
        st
    };
    if let Some(d) = out.parent() {
        if let Err(e) = tokio::fs::create_dir_all(d).await {
            // 登记要撤掉：不然这条素材之后每次问都回「正在换」、进度 0，重开才好
            if let Some(m) = RUNNING.lock().unwrap().as_mut() {
                m.remove(&out);
            }
            return Err(e.into());
        }
        sweep(d);
    }
    let (core, hevc, duration) = (core.clone(), info.video.as_deref() == Some("hevc"), a.duration);
    tokio::spawn(async move {
        let tools = core.toolbox();
        // 对象存储下先把原文件取回临时盘，换完才放手（本地卷什么都不做）。取不回来就照下面「没换成」的路走
        let held = core.hold(&src).await;
        if let Err(e) = &held {
            tracing::warn!("换封装给手机放：素材 {id} 的文件没取回来：{e:#}");
        }
        // 先写到旁边、写完再改名：换到一半 Captae 退出时不会留下半份被当成换好的
        let tmp = out.with_extension("part.mp4");
        let pre: Vec<String> = vec!["-i".into(), src.display().to_string()];
        // 只带第一条画面和第一条声音；字幕、数据、封面图不带（MP4 里放不了 MKV 的字幕格式）
        let mut mid: Vec<String> = ["-map", "0:v:0?", "-map", "0:a:0?", "-c", "copy", "-sn", "-dn"].map(String::from).to_vec();
        if hevc {
            mid.extend(["-tag:v", "hvc1"].map(String::from));
        }
        mid.extend(["-movflags", "+faststart", "-f", "mp4"].map(String::from));
        let t0 = std::time::Instant::now();
        let st2 = state.clone();
        let r = Job { tools: &tools, duration, extra: vec![] }.run(&pre, &mid, &tmp, |x| st2.lock().unwrap().pct = (x * 100.0).clamp(0.0, 99.0)).await;
        let r = match r {
            Ok(()) => tokio::fs::rename(&tmp, &out).await.map_err(anyhow::Error::from),
            Err(e) => Err(e),
        };
        match r {
            Ok(()) => {
                tracing::info!("换封装给手机放：素材 {id}，用了 {} 毫秒", t0.elapsed().as_millis());
                if let Some(m) = RUNNING.lock().unwrap().as_mut() {
                    m.remove(&out);
                }
            }
            Err(e) => {
                tracing::warn!("换封装给手机放失败：素材 {id}：{e:#}");
                let _ = tokio::fs::remove_file(&tmp).await;
                // 留着这个状态，下一次问的时候把原因报出去
                state.lock().unwrap().err = Some(tr!("这条素材没能换成手机能放的封装"));
            }
        }
        drop(held);
    });
    Ok(Prepared { state: "running", pct: 0.0, bytes: None })
}

/// 换好封装的那一份在哪；还没换好就报错（先调 [`prepare`]）
pub fn stream_file(core: &Core, id: i64) -> Result<PathBuf> {
    let (_, src) = asset_path(core, id)?;
    let out = cache_of(core, id, &src);
    if !out.is_file() {
        bail!(tr!("换封装的那一份还没准备好"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judge_by_container_and_codecs() {
        let mp4 = "mov,mp4,m4a,3gp,3g2,mj2";
        let mkv = "matroska,webm";
        assert_eq!(judge(mp4, Some("h264"), Some("avc1"), Some("yuv420p"), Some("aac")), ("direct", None));
        assert_eq!(judge(mp4, Some("hevc"), Some("hvc1"), Some("yuv420p10le"), Some("aac")), ("direct", None));
        assert_eq!(judge(mp4, Some("h264"), Some("avc1"), Some("yuv420p"), None), ("direct", None), "没有声音的也能放");
        // 编码认、封装不认：换封装
        assert_eq!(judge(mkv, Some("h264"), Some("[0][0][0][0]"), Some("yuv420p"), Some("aac")), ("remux", Some("container")));
        assert_eq!(judge("mpegts", Some("h264"), None, Some("yuv420p"), Some("aac")), ("remux", Some("container")));
        assert_eq!(judge("flv", Some("h264"), None, Some("yuv420p"), Some("mp3")), ("remux", Some("container")));
        assert_eq!(judge(mp4, Some("hevc"), Some("hev1"), Some("yuv420p"), Some("aac")), ("remux", Some("video")), "hev1 要改成 hvc1");
        // 编码不认：放不了，不看扩展名
        assert_eq!(judge(mp4, Some("vp9"), Some("vp09"), Some("yuv420p"), Some("aac")), ("no", Some("video")));
        assert_eq!(judge(mkv, Some("av1"), None, Some("yuv420p"), Some("opus")), ("no", Some("video")));
        assert_eq!(judge(mp4, Some("h264"), Some("avc1"), Some("yuv420p10le"), Some("aac")), ("no", Some("video")), "10 位的 H.264");
        assert_eq!(judge(mkv, Some("h264"), None, Some("yuv420p"), Some("opus")), ("no", Some("audio")));
        assert_eq!(judge(mkv, Some("h264"), None, Some("yuv420p"), Some("flac")), ("no", Some("audio")));
        // 只有声音
        assert_eq!(judge("mp3", None, None, None, Some("mp3")), ("direct", None));
        assert_eq!(judge(mp4, None, None, None, Some("aac")), ("direct", None));
        assert_eq!(judge("flac", None, None, None, Some("flac")), ("direct", None));
        assert_eq!(judge("wav", None, None, None, Some("pcm_s16le")), ("direct", None));
        assert_eq!(judge(mkv, None, None, None, Some("aac")), ("remux", Some("container")));
        assert_eq!(judge("ogg", None, None, None, Some("opus")), ("no", Some("audio")));
        assert_eq!(judge("image2", None, None, None, None), ("no", Some("image")));
    }

    #[test]
    fn reads_ffprobe_json() {
        let v = serde_json::json!({
            "format": {"format_name": "matroska,webm"},
            "streams": [
                {"codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
                {"codec_type": "video", "codec_name": "h264", "codec_tag_string": "[0][0][0][0]", "pix_fmt": "yuv420p", "disposition": {"attached_pic": 0}},
                {"codec_type": "audio", "codec_name": "aac", "disposition": {"attached_pic": 0}},
                {"codec_type": "subtitle", "codec_name": "ass"}
            ]
        });
        let p = read_probe(&v, 9);
        assert_eq!((p.play, p.reason, p.video.as_deref(), p.audio.as_deref(), p.bytes), ("remux", Some("container"), Some("h264"), Some("aac"), 9), "封面图不算画面");
        let img = read_probe(&serde_json::json!({"format": {"format_name": "png_pipe"}, "streams": [{"codec_type": "video", "codec_name": "png"}]}), 1);
        assert_eq!((img.play, img.reason), ("no", Some("image")));
    }

    fn have_ffmpeg() -> bool {
        let ok = |bin: &str| std::process::Command::new(bin).arg("-version").output().is_ok_and(|o| o.status.success());
        let both = ok("ffmpeg") && ok("ffprobe");
        if !both {
            eprintln!("没有 ffmpeg / ffprobe，跳过");
        }
        both
    }

    /// 用真的 ffmpeg：MKV 里的 H.264 加 AAC 判成要换封装，换出来是一份 MP4，时长对、原文件没动；MP4 的判成直接能放
    #[tokio::test]
    async fn remux_mkv_into_cached_mp4() {
        if !have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::Paths::portable(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
        let core = Core::open(crate::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        std::fs::create_dir_all(&core.paths.movies).unwrap();
        let make = |name: &str| {
            let to = core.paths.movies.join(name);
            let st = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6"])
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "25", "-c:a", "aac", "-shortest"])
                .arg(&to)
                .status()
                .unwrap();
            assert!(st.success());
            to
        };
        let (mkv, mp4) = (make("片子.mkv"), make("片子.mp4"));
        let a = core.import_file(&mkv, None, None).await.unwrap();
        let b = core.import_file(&mp4, None, None).await.unwrap();
        let p = playable(&core, a).await.unwrap();
        assert_eq!((p.play, p.reason, p.video.as_deref(), p.audio.as_deref()), ("remux", Some("container"), Some("h264"), Some("aac")), "{p:?}");
        assert_eq!(playable(&core, b).await.unwrap().play, "direct");
        assert!(prepare(&core, b).await.is_err(), "直接能放的不用换");
        assert!(stream_file(&core, a).is_err(), "还没换好");
        let t0 = std::time::Instant::now();
        let done = loop {
            let r = prepare(&core, a).await.unwrap();
            if r.state == "ready" {
                break r;
            }
            assert!(t0.elapsed() < std::time::Duration::from_secs(30), "30 秒还没换好");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        };
        let out = stream_file(&core, a).unwrap();
        assert_eq!(done.bytes, Some(std::fs::metadata(&out).unwrap().len()));
        assert!(out.starts_with(&core.paths.thumbs) && out.extension().is_some_and(|e| e == "mp4"));
        let info = crate::ffmpeg::probe(&core.toolbox(), &out).await.unwrap();
        assert!((info.duration.unwrap() - 6.0).abs() < 0.3, "{info:?}");
        assert_eq!((info.vcodec.as_deref(), info.acodec.as_deref()), (Some("h264"), Some("aac")));
        assert!(mkv.is_file(), "原文件不动");
        // 换好的那一份里没有留下临时文件
        assert!(std::fs::read_dir(out.parent().unwrap()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("part")));
    }
}
