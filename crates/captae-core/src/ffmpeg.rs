//! ffmpeg / ffprobe 封装：格式转换、剪辑、字幕烧录、关键帧、缩略图。
//! 全部走子进程，`-progress pipe:1` 拿进度。

use crate::tools::{run_ok, Tool, Toolbox};
use crate::tr;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, BufReader};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Probe {
    pub kind: String,
    pub format: String,
    pub duration: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    /// 声音编码的规格，ffprobe 的写法（「LC」「HE-AAC」「HE-AACv2」），见 [`needs_plain_aac`]
    pub aprofile: Option<String>,
    pub size: u64,
    pub has_audio: bool,
    /// 帧率，如 25、29.97
    pub fps: Option<f64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    /// 视频流的 encoder 标签（ffmpeg 写的文件是「Lavc… h264_videotoolbox」这样）：拼接时编码器不一样的不直接接（参数集不同，后面几段会花）
    pub encoder: Option<String>,
}

/// ffprobe 的 "30000/1001" → 29.97
fn parse_rate(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    (a > 0.0 && b > 0.0).then(|| a / b)
}

pub async fn probe(tools: &Toolbox, p: &Path) -> Result<Probe> {
    let mut c = tools.command(Tool::Ffprobe)?;
    c.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(p);
    let out = run_ok(c).await.context(tr!("读取文件信息失败"))?;
    let v: Value = serde_json::from_slice(&out)?;
    Ok(parse_probe(&v, p))
}

pub fn parse_probe(v: &Value, p: &Path) -> Probe {
    let streams = v.get("streams").and_then(Value::as_array).cloned().unwrap_or_default();
    let video = streams.iter().find(|s| {
        s.get("codec_type").and_then(Value::as_str) == Some("video")
            && s.get("disposition").and_then(|d| d.get("attached_pic")).and_then(Value::as_i64) != Some(1)
    });
    let audio = streams.iter().find(|s| s.get("codec_type").and_then(Value::as_str) == Some("audio"));
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let by_ext = crate::detect::media_kind_of_ext(&ext);
    let fmt = v.get("format");
    let duration = fmt.and_then(|f| f.get("duration")).and_then(Value::as_str).and_then(|d| d.parse().ok());
    let kind = if by_ext == "image" {
        "image"
    } else if video.is_some() && duration.map(|d: f64| d > 0.5).unwrap_or(false) {
        "video"
    } else if audio.is_some() {
        "audio"
    } else if video.is_some() {
        "image"
    } else {
        by_ext
    };
    Probe {
        kind: kind.to_string(),
        format: ext.to_uppercase(),
        duration: if kind == "image" { None } else { duration },
        width: video.and_then(|s| s.get("width")).and_then(Value::as_u64).map(|x| x as u32),
        height: video.and_then(|s| s.get("height")).and_then(Value::as_u64).map(|x| x as u32),
        vcodec: video.and_then(|s| s.get("codec_name")).and_then(Value::as_str).map(str::to_string),
        acodec: audio.and_then(|s| s.get("codec_name")).and_then(Value::as_str).map(str::to_string),
        aprofile: audio.and_then(|s| s.get("profile")).and_then(Value::as_str).map(str::to_string),
        size: fmt.and_then(|f| f.get("size")).and_then(Value::as_str).and_then(|s| s.parse().ok()).unwrap_or(0),
        has_audio: audio.is_some(),
        fps: video.and_then(|s| s.get("avg_frame_rate").and_then(Value::as_str).and_then(parse_rate).or_else(|| s.get("r_frame_rate").and_then(Value::as_str).and_then(parse_rate))),
        sample_rate: audio.and_then(|s| s.get("sample_rate")).and_then(Value::as_str).and_then(|x| x.parse().ok()),
        channels: audio.and_then(|s| s.get("channels")).and_then(Value::as_u64).map(|x| x as u32),
        encoder: video.and_then(|s| s.get("tags")).and_then(|t| t.get("encoder")).and_then(Value::as_str).map(str::to_string),
    }
}

/// `-progress` 输出里的 `out_time_us=12345678` → 秒
pub fn parse_progress_time(l: &str) -> Option<f64> {
    let (k, v) = l.split_once('=')?;
    match k {
        "out_time_us" | "out_time_ms" => v.trim().parse::<f64>().ok().map(|x| x / 1e6),
        _ => None,
    }
}

/// 目标格式 → (扩展名, 编码参数)。
pub fn target(format: &str) -> Result<(&'static str, Vec<&'static str>)> {
    let f = format.to_ascii_lowercase().replace([' ', '_'], "");
    Ok(match f.as_str() {
        "mp4" | "h264" => ("mp4", vec!["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]),
        "webm" => ("webm", vec!["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-c:a", "libopus", "-b:a", "128k"]),
        "mov" => ("mov", vec!["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "256k"]),
        "mkv" => ("mkv", vec!["-c", "copy"]),
        "prores" | "prores422" => ("mov", vec!["-c:v", "prores_ks", "-profile:v", "2", "-vendor", "apl0", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"]),
        "proreshq" | "prores422hq" => ("mov", vec!["-c:v", "prores_ks", "-profile:v", "3", "-vendor", "apl0", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"]),
        "mp3" => ("mp3", vec!["-vn", "-c:a", "libmp3lame", "-q:a", "2"]),
        "aac" | "m4a" => ("m4a", vec!["-vn", "-c:a", "aac", "-b:a", "256k"]),
        "flac" => ("flac", vec!["-vn", "-c:a", "flac"]),
        "wav" => ("wav", vec!["-vn", "-c:a", "pcm_s16le"]),
        "png" => ("png", vec!["-frames:v", "1"]),
        "jpg" | "jpeg" => ("jpg", vec!["-frames:v", "1", "-q:v", "2"]),
        "webp" => ("webp", vec!["-frames:v", "1", "-c:v", "libwebp", "-quality", "90"]),
        "avif" => ("avif", vec!["-frames:v", "1", "-c:v", "libaom-av1", "-still-picture", "1", "-crf", "30"]),
        "gif" => ("gif", vec!["-vf", "fps=12,scale=480:-1:flags=lanczos"]),
        _ => bail!(tr!("不支持的目标格式：{format}", format = format)),
    })
}

/// 可以只换封装、不重新编码的情况（快很多，也不损失画质）。
fn can_remux(src: &Probe, format: &str) -> bool {
    let f = format.to_ascii_lowercase();
    let v = src.vcodec.as_deref().unwrap_or("");
    let a = src.acodec.as_deref().unwrap_or("aac");
    match f.as_str() {
        "mp4" | "mov" => matches!(v, "h264" | "hevc") && matches!(a, "aac" | "mp3" | "alac"),
        "mkv" => true,
        "webm" => matches!(v, "vp8" | "vp9" | "av1") && matches!(a, "opus" | "vorbis"),
        _ => false,
    }
}

/// 这台机器（或者这个容器）一共能用多少内存，字节。只在 Linux 上看：cgroup 的上限（v2 的 memory.max、v1 的 memory.limit_in_bytes）和整机内存里小的那个。
/// 别的系统、读不到时 None
fn memory_limit() -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let read = |p: &str| std::fs::read_to_string(p).ok();
    let cgroup = ["/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/memory/memory.limit_in_bytes"].iter().filter_map(|p| read(p)).filter_map(|s| s.trim().parse::<u64>().ok()).min();
    let total = read("/proc/meminfo").and_then(|s| meminfo_total(&s));
    match (cgroup, total) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// `/proc/meminfo` 里的 `MemTotal:  16384 kB` → 字节
fn meminfo_total(s: &str) -> Option<u64> {
    let l = s.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    l.split_whitespace().next()?.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// 内存多少时 ffmpeg 最多开几个线程。x264 和解码器按核数开线程，每个线程都要自己的帧缓冲：
/// 实测 18 个核、384 MB 的容器里烧录 720p 字幕，ffmpeg 被系统杀掉；限到 2 个核就没事（`docs/DESIGN.md` 第 17 节）。
/// 不到 512 MiB 开 1 个，不到 1 GiB 开 2 个，再大不管
fn cap_for(limit: u64) -> Option<u32> {
    const MIB: u64 = 1 << 20;
    match limit {
        l if l < 512 * MIB => Some(1),
        l if l < 1024 * MIB => Some(2),
        _ => None,
    }
}

/// 这台机器上给 ffmpeg 限几个线程（进程里只看一次）。None：不限
fn thread_cap() -> Option<u32> {
    static CAP: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| {
        let cap = memory_limit().and_then(cap_for);
        if let Some(n) = cap {
            tracing::info!("这台机器内存小，ffmpeg 最多开 {n} 个线程");
        }
        cap
    })
}

pub struct Job<'a> {
    pub tools: &'a Toolbox,
    pub duration: Option<f64>,
    /// 高级模式下 agent 传入的额外参数，插在输出文件前面
    pub extra: Vec<String>,
}

impl Job<'_> {
    /// 跑 ffmpeg，边跑边回调进度（0..1）。
    /// 参数里要用 libx264 重新编码、设置里开着「用显卡加速转换」时，先换成显卡的编码器（`video_encoder`）跑；
    /// 显卡编不了（驱动、分辨率超出它的上限、这块卡不认某个参数）时说一句「换成普通编码重来」，用原来的参数再跑一次，不报失败。
    /// 高级模式带了额外参数的不换（可能就是冲着 libx264 写的）
    pub async fn run(&self, pre: &[String], mid: &[String], out: &Path, mut on: impl FnMut(f64)) -> Result<()> {
        if self.tools.hw_encode && self.extra.is_empty() && uses_x264(mid) {
            if let Some(hw) = video_encoder(self.tools).await {
                if let Some((p2, m2)) = hw_args(&hw, pre, mid) {
                    match self.run_once(&p2, &m2, out, &mut on).await {
                        Ok(()) => {
                            if let Ok(ff) = self.tools.path(Tool::Ffmpeg) {
                                HW_FAILS.get_or_init(Default::default).lock().unwrap().remove(&ff);
                            }
                            return Ok(());
                        }
                        // Captae 正在退出（ffmpeg 是被结束的）、磁盘满、没有写入权限、源文件坏了：换编码器也没用，直接报
                        Err(e) if crate::tools::quitting() || not_encoder_fault(&e) => return Err(e),
                        Err(e) => {
                            tracing::warn!("显卡编码（{}）没成，换成 libx264 重来：{e:#}", hw.encoder());
                            hw_failed(self.tools);
                            crate::tasks::note(tr!("换成普通编码重来"));
                            on(0.0);
                        }
                    }
                }
            }
        }
        self.run_once(pre, mid, out, on).await
    }

    async fn run_once(&self, pre: &[String], mid: &[String], out: &Path, mut on: impl FnMut(f64)) -> Result<()> {
        let mut c = self.tools.command(Tool::Ffmpeg)?;
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1"]);
        // 内存小的机器（thread_cap）：解码、滤镜、编码都限线程。写在各自那一段的最前面，后面参数里（高级模式的额外参数）再写 -threads 的以后面的为准
        match thread_cap() {
            Some(n) => {
                let n = n.to_string();
                c.args(["-threads", &n, "-filter_threads", &n]).args(pre).args(["-threads", &n]).args(mid);
            }
            None => {
                c.args(pre).args(mid);
            }
        }
        c.args(&self.extra).arg(out);
        c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        // 启动不了：带上错误码 tool。errors::from_anyhow 先看错误码，不再靠「启动 ffmpeg 失败」这几个字归类（说法跟着界面语言）。
        // 说法照旧，原文 raw 和 tools::spawn_failure 的写法一样
        let child = crate::tools::spawn(&mut c).map_err(|e| crate::errors::Failure::new(crate::errors::ErrorCode::Tool, tr!("启动 ffmpeg 失败"), tr!("启动外部工具失败：{tool}: {error}", tool = "ffmpeg", error = e)))?;
        // 从这里起 out 是这次写的：出错、或者任务被取消（整个 future 被丢掉）时删掉，不留半成品（tasks::Partial）。
        // child 在它后面重新绑定一次：丢掉时先结束 ffmpeg（连同它可能起的子进程，tools::Proc），再删文件
        let partial = crate::tasks::Partial::new(out);
        let mut child = child;
        let mut err = child.stderr.take().unwrap();
        let et = tokio::spawn(async move {
            let mut s = String::new();
            use tokio::io::AsyncReadExt;
            let _ = err.read_to_string(&mut s).await;
            s
        });
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        while let Some(l) = lines.next_line().await? {
            if let (Some(t), Some(d)) = (parse_progress_time(&l), self.duration) {
                if d > 0.0 {
                    on((t / d).clamp(0.0, 1.0));
                }
            }
        }
        let st = child.wait().await?;
        let e = et.await.unwrap_or_default();
        if !st.success() {
            // partial 在这里被丢掉，没写完的文件跟着删。原始的报错留着（显卡失败时要看是不是编码器的问题）
            return Err(anyhow::Error::new(RunFail { msg: humanize(&e), raw: e }));
        }
        partial.keep();
        on(1.0);
        Ok(())
    }
}

/* ---------------- 显卡编码（2026-11-30，参考 sdown） ----------------
 * 重新编码成 H.264 的地方（转换、嵌字幕、精确剪、拼接、剪出这一句）都写的是 libx264，`Job::run` 统一换成显卡的编码器。
 * 画质按 libx264 的 crf 换算。实测（20 秒 1080p 真实视频，Apple Silicon，SSIM 对原片）：libx264 crf 20 7.2MB 0.994、2.7 秒；
 * VideoToolbox -q:v 65 9.4MB 0.987、1.1 秒，-q:v 70 12.9MB 0.991，-q:v 75 15.9MB 0.993（≈ libx264 crf 23 的画质、2.85 倍大）。
 * VideoToolbox 同样大小时画质比 libx264 差一截，所以取 65：快一倍多、文件大三成、画质看不出差（设置里写「文件稍大」）。
 * `-q:v` 只有 Apple 芯片上的 VideoToolbox 支持（Intel Mac 上报 qscale not available，
 * 试编码过不了，照用 libx264）。
 * 用到的地方：素材库的转换、嵌字幕、精确剪、拼接、剪出这一句，还有下载完转成 MP4（比如 YouTube 的 VP9）、只下一段的截取、预设里的转换；
 * 不在素材库任务里的（下载、预设）换回普通编码时只记日志。
 * nvenc、qsv、amf、vaapi 这台 Mac 上试不了，按各自常用的恒定画质参数写，第一次用之前 1 帧试编码（`video_encoder`），编不了的照样退回 libx264。
 */

/// 用哪种显卡编码器（H.264）
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hw {
    /// macOS：VideoToolbox（Apple 芯片；Intel Mac 不支持 -q:v，试编码过不了）
    VideoToolbox,
    /// Windows、Linux：NVIDIA
    Nvenc,
    /// Windows：Intel 核显（Quick Sync）
    Qsv,
    /// Windows：AMD
    Amf,
    /// Linux：VA-API（Intel、AMD），带设备路径（/dev/dri/renderD128）
    Vaapi(String),
}

impl Hw {
    pub fn encoder(&self) -> &'static str {
        match self {
            Hw::VideoToolbox => "h264_videotoolbox",
            Hw::Nvenc => "h264_nvenc",
            Hw::Qsv => "h264_qsv",
            Hw::Amf => "h264_amf",
            Hw::Vaapi(_) => "h264_vaapi",
        }
    }

    /// 换掉 `-c:v libx264 -preset … -crf N -pix_fmt yuv420p` 的那一段。crf：libx264 的画质；bitrate：参数里另给了 -b:v（剪辑的「码率」），这时不加恒定画质
    fn codec_args(&self, crf: u32, bitrate: bool) -> Vec<String> {
        let q = |x: u32| x.to_string();
        let mut v: Vec<String> = vec!["-c:v".into(), self.encoder().into()];
        match self {
            Hw::VideoToolbox => {
                if !bitrate {
                    // crf 16 → 75、18 → 70、20 → 65、28 → 45
                    let vq = (65.0 + (20.0 - crf as f64) * 2.5).clamp(1.0, 100.0) as u32;
                    v.extend(["-q:v".into(), q(vq)]);
                }
                v.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            Hw::Nvenc => {
                v.extend(["-preset".into(), "p5".into()]);
                if !bitrate {
                    v.extend(["-rc".into(), "vbr".into(), "-cq".into(), q(crf + 3), "-b:v".into(), "0".into()]);
                }
                v.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            Hw::Qsv => {
                v.extend(["-preset".into(), "medium".into()]);
                if !bitrate {
                    v.extend(["-global_quality".into(), q(crf + 3)]);
                }
                v.extend(["-pix_fmt".into(), "nv12".into()]);
            }
            Hw::Amf => {
                v.extend(["-quality".into(), "balanced".into()]);
                if !bitrate {
                    v.extend(["-rc".into(), "cqp".into(), "-qp_i".into(), q(crf + 1), "-qp_p".into(), q(crf + 3)]);
                }
                v.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            Hw::Vaapi(_) => {
                if !bitrate {
                    v.extend(["-rc_mode".into(), "CQP".into(), "-qp".into(), q(crf + 3)]);
                }
            }
        }
        v
    }

    /// 这个平台按顺序试哪几种（手机端没有）
    fn candidates() -> Vec<Hw> {
        if cfg!(target_os = "macos") {
            vec![Hw::VideoToolbox]
        } else if cfg!(windows) {
            vec![Hw::Nvenc, Hw::Qsv, Hw::Amf]
        } else if cfg!(target_os = "linux") {
            let mut v = vec![Hw::Nvenc];
            if let Some(d) = (128..136).map(|n| format!("/dev/dri/renderD{n}")).find(|d| Path::new(d).exists()) {
                v.push(Hw::Vaapi(d));
            }
            v
        } else {
            vec![]
        }
    }
}

fn uses_x264(mid: &[String]) -> bool {
    mid.windows(2).any(|w| w[0] == "-c:v" && w[1] == "libx264")
}

/// 把 libx264 的参数换成显卡的；换不了（VA-API 碰上 -filter_complex，要在滤镜图里接 hwupload，这里不做）时 None，照用 libx264
fn hw_args(hw: &Hw, pre: &[String], mid: &[String]) -> Option<(Vec<String>, Vec<String>)> {
    let at = mid.windows(2).position(|w| w[0] == "-c:v" && w[1] == "libx264")?;
    let crf: u32 = mid.windows(2).find(|w| w[0] == "-crf").and_then(|w| w[1].parse().ok()).unwrap_or(20);
    let bitrate = mid.iter().any(|x| x == "-b:v");
    let mut m: Vec<String> = vec![];
    let mut k = 0;
    while k < mid.len() {
        if k == at {
            m.extend(hw.codec_args(crf, bitrate));
            k += 2;
        } else if matches!(mid[k].as_str(), "-preset" | "-crf" | "-pix_fmt") && k + 1 < mid.len() {
            k += 2;
        } else {
            m.push(mid[k].clone());
            k += 1;
        }
    }
    let mut p = pre.to_vec();
    if let Hw::Vaapi(dev) = hw {
        if m.iter().any(|x| x == "-filter_complex") {
            return None;
        }
        // 画面先在内存里处理完（缩放、字幕），最后传给显卡
        match m.iter().position(|x| x == "-vf") {
            Some(i) if i + 1 < m.len() => m[i + 1] = format!("{},format=nv12,hwupload", m[i + 1]),
            _ => m.extend(["-vf".into(), "format=nv12,hwupload".into()]),
        }
        p.splice(0..0, ["-vaapi_device".to_string(), dev.clone()]);
    }
    Some((p, m))
}

/// 每个 ffmpeg（按路径）试出来的结果，这次打开 Captae 里记住
static HW_FOUND: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, Option<Hw>>>> = std::sync::OnceLock::new();
/// 正式编码时显卡失败了几次（按 ffmpeg 的路径）：连着失败 HW_GIVE_UP 次（比如 4K 以上超出它的上限），这次打开 Captae 就不再试
static HW_FAILS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, u32>>> = std::sync::OnceLock::new();
const HW_GIVE_UP: u32 = 2;
/// 同一时间只试一次（第一次用时同时开了几个转换，不各试一遍）
static HW_PROBING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 能用的显卡编码器。第一次用时跑一次 `ffmpeg -encoders`，列出来的再用几帧试编码确认真的能用
/// （ffmpeg 编译时带了 nvenc 不等于这台电脑有 NVIDIA 显卡），结果按 ffmpeg 的路径记住
pub async fn video_encoder(tools: &Toolbox) -> Option<Hw> {
    let ff = tools.path(Tool::Ffmpeg).ok()?;
    let cache = HW_FOUND.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap().get(&ff) {
        return v.clone();
    }
    let _one = HW_PROBING.lock().await;
    if let Some(v) = cache.lock().unwrap().get(&ff) {
        return v.clone();
    }
    let found = probe_hw(tools).await;
    tracing::info!("显卡编码：{}", found.as_ref().map(Hw::encoder).unwrap_or("没有能用的，用 libx264"));
    cache.lock().unwrap().insert(ff, found.clone());
    found
}

/// 正式编码时显卡失败了一次；连着失败到 HW_GIVE_UP 次就记成「没有能用的」
fn hw_failed(tools: &Toolbox) {
    let Ok(ff) = tools.path(Tool::Ffmpeg) else { return };
    let mut fails = HW_FAILS.get_or_init(Default::default).lock().unwrap();
    let n = fails.entry(ff.clone()).or_insert(0);
    *n += 1;
    if *n >= HW_GIVE_UP {
        tracing::warn!("显卡编码连着失败 {n} 次，这次打开 Captae 不再用显卡");
        HW_FOUND.get_or_init(Default::default).lock().unwrap().insert(ff, None);
    }
}

async fn probe_hw(tools: &Toolbox) -> Option<Hw> {
    let mut c = tools.command(Tool::Ffmpeg).ok()?;
    c.args(["-hide_banner", "-encoders"]);
    let list = String::from_utf8_lossy(&crate::tools::output(&mut c).await.ok()?.stdout).to_string();
    for hw in Hw::candidates() {
        if !list.split_whitespace().any(|w| w == hw.encoder()) {
            continue;
        }
        let pre: Vec<String> = ["-f", "lavfi", "-i", "color=c=black:s=320x240:r=25:d=0.2"].map(String::from).to_vec();
        let mid: Vec<String> = ["-frames:v", "3", "-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p", "-f", "null"].map(String::from).to_vec();
        let Some((p, m)) = hw_args(&hw, &pre, &mid) else { continue };
        let Ok(mut c) = tools.command(Tool::Ffmpeg) else { return None };
        c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]).args(&p).args(&m).arg("-");
        // 显卡驱动初始化偶尔会卡住：15 秒没好算不能用
        match tokio::time::timeout(std::time::Duration::from_secs(15), crate::tools::output(&mut c)).await {
            Ok(Ok(o)) if o.status.success() => return Some(hw),
            Ok(Ok(o)) => tracing::info!("{} 试编码没过：{}", hw.encoder(), String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("")),
            _ => tracing::info!("{} 试编码没跑起来或超时", hw.encoder()),
        }
    }
    None
}

/// ffmpeg 跑失败了：给人看的一句（humanize）和原始的 stderr
#[derive(Debug)]
struct RunFail {
    msg: String,
    raw: String,
}

impl std::fmt::Display for RunFail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for RunFail {}

/// 不是编码器的问题（换 libx264 也一样失败）：磁盘满、写不进去、找不到文件、源文件读不了
fn not_encoder_fault(e: &anyhow::Error) -> bool {
    let Some(f) = e.downcast_ref::<RunFail>() else { return false };
    let l = f.raw.to_ascii_lowercase();
    ["no space left", "permission denied", "read-only", "no such file", "invalid data found", "end of file"].iter().any(|k| l.contains(k))
}

fn humanize(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if l.contains("no space left") {
        tr!("磁盘空间不够了")
    } else if l.contains("permission denied") || l.contains("read-only") {
        tr!("要保存到的位置没有写入权限")
    } else if l.contains("unknown encoder") {
        tr!("当前的 ffmpeg 不包含这个编码器")
    } else {
        e.lines().last().map(str::to_string).unwrap_or_else(|| tr!("处理失败"))
    }
}

pub fn out_path(src: &Path, dir: Option<&Path>, suffix: &str, ext: &str) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "output".into());
    let dir = dir.map(Path::to_path_buf).unwrap_or_else(|| src.parent().unwrap_or(Path::new(".")).to_path_buf());
    crate::util::unique_path(dir.join(format!("{stem}{suffix}.{ext}")))
}

/// 转换时的「画质」：和原来一样 / 更清晰 / 更省空间。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    #[default]
    Same,
    High,
    Small,
}

impl Quality {
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("high") => Quality::High,
            Some("small") => Quality::Small,
            _ => Quality::Same,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConvertOpts {
    /// 输出高度（只缩小不放大）
    pub height: Option<u32>,
    pub quality: Quality,
}

impl ConvertOpts {
    fn is_default(&self) -> bool {
        self.height.is_none() && self.quality == Quality::Same
    }
}

fn set_arg(v: &mut Vec<String>, k: &str, val: &str) {
    match v.iter().position(|x| x == k) {
        Some(i) if i + 1 < v.len() => v[i + 1] = val.to_string(),
        _ => v.extend([k.to_string(), val.to_string()]),
    }
}

/// H.264 的 4:2:0 画面宽高都要是双数：有的视频是单数（853×480 这种），直接编码 ffmpeg 会报「width not divisible by 2」、一个字节都写不出来。
/// 重新编码成 H.264、宽或高又是单数时，裁掉最边上那一列（行）。缩放过的（`scale=-2:高`）宽度一定是双数，只看要的高度
pub(crate) fn even_size(args: &mut Vec<String>, info: &Probe) {
    const CROP: &str = "crop=trunc(iw/2)*2:trunc(ih/2)*2";
    let is_odd = |n: Option<u32>| n.is_some_and(|n| n % 2 == 1);
    let vf = args.iter().position(|a| a == "-vf").filter(|i| i + 1 < args.len());
    let odd = match vf.and_then(|i| args[i + 1].strip_prefix("scale=-2:")) {
        Some(h) => is_odd(h.parse().ok()),
        None => is_odd(info.width) || is_odd(info.height),
    };
    if !odd || !args.iter().any(|a| a == "libx264") {
        return;
    }
    match vf {
        Some(i) => args[i + 1] = format!("{},{CROP}", args[i + 1]),
        None => args.extend(["-vf".into(), CROP.into()]),
    }
}

/// 目标格式 + 画质 → (扩展名, 编码参数)。每种编码的「画质」旋钮不一样：
/// H.264 / VP9 调 crf，ProRes 换档位（LT / 422 / HQ），MP3 调 VBR 档，AAC 调码率，图片调质量。
/// FLAC / WAV / PNG 是无损的，画质选项不起作用。
pub fn target_with(format: &str, q: Quality) -> Result<(&'static str, Vec<String>)> {
    let f = format.to_ascii_lowercase().replace([' ', '_'], "");
    let (ext, args) = target(format)?;
    let mut v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    if q == Quality::Same {
        return Ok((ext, v));
    }
    let hi = q == Quality::High;
    match f.as_str() {
        "mp4" | "h264" | "mov" => set_arg(&mut v, "-crf", if hi { "16" } else { "28" }),
        "mkv" => {
            v = ["-c:v", "libx264", "-preset", "medium", "-crf", if hi { "16" } else { "28" }, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"].map(String::from).to_vec();
        }
        "webm" => set_arg(&mut v, "-crf", if hi { "24" } else { "40" }),
        "prores" | "prores422" => set_arg(&mut v, "-profile:v", if hi { "3" } else { "1" }),
        "proreshq" | "prores422hq" => set_arg(&mut v, "-profile:v", if hi { "3" } else { "2" }),
        "mp3" => set_arg(&mut v, "-q:a", if hi { "0" } else { "5" }),
        "aac" | "m4a" => set_arg(&mut v, "-b:a", if hi { "320k" } else { "128k" }),
        "jpg" | "jpeg" => set_arg(&mut v, "-q:v", if hi { "1" } else { "6" }),
        "webp" => set_arg(&mut v, "-quality", if hi { "96" } else { "70" }),
        "avif" => set_arg(&mut v, "-crf", if hi { "20" } else { "40" }),
        _ => {}
    }
    Ok((ext, v))
}

/// 转换产物的路径（和 `convert` 实际写出的一致）：扩展名没变时加「 (转换)」，重名时再加编号。
/// 后缀跟着界面语言（英文「 (converted)」）
pub fn convert_out_path(src: &Path, format: &str, out_dir: Option<&Path>) -> Result<PathBuf> {
    let (ext, _) = target(format)?;
    let same_ext = src.extension().map(|e| e.to_string_lossy().eq_ignore_ascii_case(ext)).unwrap_or(false);
    let suffix = if same_ext { format!(" {}", tr!("(转换)§转换出来的文件名后缀：「Sintel (转换).mp4」")) } else { String::new() };
    Ok(out_path(src, out_dir, &suffix, ext))
}

pub async fn convert(tools: &Toolbox, src: &Path, format: &str, out_dir: Option<&Path>, extra: Vec<String>, on: impl FnMut(f64)) -> Result<PathBuf> {
    convert_with(tools, src, format, out_dir, &ConvertOpts::default(), extra, on).await
}

pub async fn convert_with(tools: &Toolbox, src: &Path, format: &str, out_dir: Option<&Path>, o: &ConvertOpts, extra: Vec<String>, on: impl FnMut(f64)) -> Result<PathBuf> {
    let info = probe(tools, src).await?;
    let (ext, mut args) = target_with(format, o.quality)?;
    if can_remux(&info, format) && extra.is_empty() && o.is_default() {
        args = vec!["-c".into(), "copy".into()];
        if ext == "mp4" || ext == "mov" {
            // 声音是 HE-AAC v2 的：画面照搬，声音转成普通 AAC（以前下好的抖音 1080p 没声音，转一次 MP4 就好）
            if needs_plain_aac(&info) {
                args.extend(PLAIN_AAC.map(String::from));
            }
            args.extend(["-movflags".into(), "+faststart".into()]);
        }
    }
    let video_out = matches!(ext, "mp4" | "mov" | "mkv" | "webm");
    if let (Some(h), true) = (o.height, video_out) {
        if info.height.map(|x| x > h).unwrap_or(true) {
            args.extend(["-vf".into(), format!("scale=-2:{h}")]);
        }
    }
    even_size(&mut args, &info);
    // 只有声音、带着封面的（M4A、MP3）转成视频格式：不挡的话 ffmpeg 拿封面当画面编，编不出来
    if video_out && info.kind == "audio" {
        args.push("-vn".into());
    }
    let out = convert_out_path(src, format, out_dir)?;
    let pre = vec!["-i".to_string(), src.display().to_string()];
    Job { tools, duration: info.duration, extra }.run(&pre, &args, &out, on).await?;
    Ok(out)
}

/// MP4 原样装得下、主流播放器认的画面编码（照搬不重编）
fn mp4_copyable_video(v: &str) -> bool {
    matches!(v, "h264" | "hevc" | "av1" | "vp9" | "mpeg4")
}

/// 声音是 HE-AAC v2（抖音 1080p 多半是，720p 的是普通 AAC）：文件里有声音，但有的播放器、剪辑软件可能放不出来，
/// 要转成普通的 AAC（LC）
pub fn needs_plain_aac(info: &Probe) -> bool {
    info.acodec.as_deref() == Some("aac") && info.aprofile.as_deref() == Some("HE-AACv2")
}

/// 只把声音转成普通 AAC，画面照搬。单声道的核心加参数立体声解出来是双声道，192k 够用
const PLAIN_AAC: [&str; 4] = ["-c:a", "aac", "-b:a", "192k"];

/// 声音是 HE-AAC v2 的 MP4 / M4A / MOV / MKV：原地换成普通 AAC 的（画面、封面、内嵌的字幕照搬）。不用换的回 false。
/// 先写到旁边的临时文件，写成了才换上；没成时原来的文件还在
pub async fn plain_aac(tools: &Toolbox, path: &Path, on: impl FnMut(f64)) -> Result<bool> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !matches!(ext.as_str(), "mp4" | "m4a" | "mov" | "mkv") {
        return Ok(false);
    }
    let info = probe(tools, path).await?;
    if !needs_plain_aac(&info) {
        return Ok(false);
    }
    let tmp = crate::util::unique_path(path.with_extension(format!("aac.{ext}")));
    let pre = vec!["-i".to_string(), path.display().to_string()];
    let mut args: Vec<String> = ["-map", "0:v?", "-map", "0:a", "-map", "0:s?", "-c", "copy"].iter().chain(PLAIN_AAC.iter()).map(|s| s.to_string()).collect();
    if ext == "mkv" {
        // 字幕用的字体
        args.extend(["-map".into(), "0:t?".into()]);
    } else {
        if info.vcodec.as_deref() == Some("hevc") {
            args.extend(["-tag:v:0".into(), "hvc1".into()]);
        }
        args.extend(["-movflags".into(), "+faststart".into()]);
    }
    let r = match (Job { tools, duration: info.duration, extra: vec![] }).run(&pre, &args, &tmp, on).await {
        Ok(()) => tokio::fs::rename(&tmp, path).await.map_err(Into::into),
        Err(e) => Err(e),
    };
    if r.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    r.map(|()| true)
}

/// 下载完以后「装进 MP4」的参数（不含输入、输出）：画面 MP4 装得下就照搬，声音不是 AAC / MP3 / ALAC 的只把声音转成 AAC。
/// 画面装不下（Theora、VP8、FLV……）回 None，由调用方整个重新编码
fn into_mp4_args(info: &Probe) -> Option<Vec<String>> {
    let v = info.vcodec.as_deref()?;
    if !mp4_copyable_video(v) {
        return None;
    }
    let mut a: Vec<String> = ["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "copy"].map(String::from).to_vec();
    if v == "hevc" {
        // 苹果的播放器只认 hvc1 这个标签（ffmpeg 照搬时默认写 hev1，QuickTime 打不开）
        a.extend(["-tag:v".into(), "hvc1".into()]);
    }
    match info.acodec.as_deref() {
        Some("aac") if needs_plain_aac(info) => a.extend(PLAIN_AAC.map(String::from)),
        None | Some("aac" | "mp3" | "alac") => a.extend(["-c:a".into(), "copy".into()]),
        // Opus、Vorbis、FLAC 这些：MP4 里虽然也能放，QuickTime、不少电视和手机认不了。只转声音，几秒钟的事
        Some(_) => a.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]),
    }
    a.extend(["-movflags".into(), "+faststart".into()]);
    Some(a)
}

/// 下载完以后装进 MP4（下载引擎按原格式下完、或者直链下到的不是 MP4 时用，queue.rs 的「后处理：格式」）。
/// issue #18：原来一律走 [`convert`]，画面不是 H.264 就用 libx264 整个重新编码，十几分钟的视频要跑好几分钟、CPU 占满；
/// 现在画面编码 MP4 装得下的照搬、只转声音（见 [`into_mp4_args`]），照搬没成（个别文件的时间戳、参数集有毛病）或者画面装不下，才整个重新编码
pub async fn into_mp4(tools: &Toolbox, src: &Path, mut on: impl FnMut(f64)) -> Result<PathBuf> {
    let info = probe(tools, src).await?;
    if let Some(args) = into_mp4_args(&info) {
        let out = convert_out_path(src, "MP4", None)?;
        let pre = vec!["-i".to_string(), src.display().to_string()];
        match (Job { tools, duration: info.duration, extra: vec![] }).run(&pre, &args, &out, &mut on).await {
            Ok(()) => {
                tracing::info!("装进 MP4：画面 {} 照搬，声音 {}", info.vcodec.as_deref().unwrap_or("?"), info.acodec.as_deref().unwrap_or("无"));
                return Ok(out);
            }
            Err(e) if crate::tools::quitting() => return Err(e),
            Err(e) => {
                tracing::warn!("照搬进 MP4 没成，整个重新编码：{e:#}");
                on(0.0);
            }
        }
    } else {
        tracing::info!("装进 MP4：画面 {} MP4 装不下，重新编码", info.vcodec.as_deref().unwrap_or("?"));
    }
    convert(tools, src, "MP4", None, vec![], on).await
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct TrimOpts {
    pub start: f64,
    pub end: f64,
    pub mute: bool,
    /// 精确到帧（重新编码）；否则按关键帧切，速度快但起点可能提前一点
    pub precise: bool,
    pub scale_height: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub replace_audio: Option<PathBuf>,
    /// 只对「直接复制画面」的剪法有用：`-ss` 另外往后挪多少秒（文件名、时长照 `start` 算）。
    /// 按剪辑方案无损导出时用它把起点对到要的那个关键帧上（edl_export.rs 的 `cut_on_key`）；界面、AI 助手不给这一项
    #[serde(skip)]
    pub seek_ahead: f64,
}

/// 片段文件名里的时间：83.4 秒 → 「1.23,4」（文件名里不能有冒号）
pub(crate) fn trim_label(t: f64) -> String {
    let tenths = (t.max(0.0) * 10.0).round() as u64;
    let (s, f) = (tenths / 10, tenths % 10);
    let base = if s >= 3600 { format!("{}.{:02}.{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}.{:02}", s / 60, s % 60) };
    if f > 0 {
        format!("{base},{f}")
    } else {
        base
    }
}

pub async fn trim(tools: &Toolbox, src: &Path, o: &TrimOpts, out_dir: Option<&Path>, extra: Vec<String>, on: impl FnMut(f64)) -> Result<PathBuf> {
    if o.end <= o.start {
        bail!(tr!("结束时间要晚于开始时间"));
    }
    let info = probe(tools, src).await?;
    let has_video = info.width.is_some() && info.kind != "audio";
    let src_ext = src.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| "mp4".into());
    let replace = o.replace_audio.as_ref().filter(|_| has_video);
    if let Some(a) = replace {
        if !a.exists() {
            bail!(tr!("找不到要换上的声音文件：{path}", path = a.display()));
        }
    }
    let reencode_v = has_video && (o.precise || o.scale_height.is_some() || o.bitrate_kbps.is_some());
    // 重新编码成 H.264 + AAC、或换上 AAC 声音时，WebM 之类的封装装不下，改存 MP4
    let ext = if has_video && (reencode_v || replace.is_some()) && !matches!(src_ext.as_str(), "mp4" | "mov" | "m4v" | "mkv") { "mp4".to_string() } else { src_ext.clone() };
    let out = out_path(src, out_dir, &format!(" {}-{}", trim_label(o.start), trim_label(o.end)), &ext);
    // 直接复制画面时 ffmpeg 从「-ss 前面最近的关键帧」起。关键帧在 3.333333 秒、写成 3.333 就比它早了，会退到再前面一个关键帧
    //（开头多出一整个关键帧间隔）：往上取到毫秒。重新编码的照原样（那是从前一个关键帧解码、精确到帧的）
    let ss = if has_video && !reencode_v { ((o.start * 1000.0 - 1e-6).ceil() / 1000.0).max(0.0) + 0.0 + o.seek_ahead.max(0.0) } else { o.start };
    let mut pre = vec!["-ss".to_string(), format!("{ss:.3}"), "-to".into(), format!("{:.3}", o.end), "-i".into(), src.display().to_string()];
    if let Some(a) = replace {
        pre.extend(["-i".into(), a.display().to_string()]);
    }
    let mut mid: Vec<String> = vec![];
    if replace.is_some() {
        // 新声音从头开始；比画面短时补静音，比画面长时截掉。补静音补到正好这一段那么长、输出按这个时长截，
        // 不用「一直补静音 + -shortest」：那种写法在有的 ffmpeg 上偶尔收不了尾，占着一个核空转、SIGTERM 也不退
        // （2026-12-04 量的：Homebrew 的 8.0.1 上 1380 遍里 3 遍，附带的 9.0.2 上 2180 遍没碰到；这种写法两份各 2000 遍都是 0）
        let len = info.duration.filter(|d| *d > o.start).map_or(o.end, |d| o.end.min(d)) - o.start;
        mid.extend(["-map".into(), "0:v:0".into(), "-map".into(), "1:a:0".into(), "-af".into(), format!("apad=whole_dur={len:.3}"), "-t".into(), format!("{len:.3}")]);
    }
    if reencode_v {
        mid.extend(["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p"].map(String::from));
        if let Some(h) = o.scale_height {
            mid.extend(["-vf".into(), format!("scale=-2:{h}")]);
        }
        if let Some(b) = o.bitrate_kbps {
            mid.extend(["-b:v".into(), format!("{b}k")]);
        }
        even_size(&mut mid, &info);
    } else if has_video {
        mid.extend(["-c:v", "copy"].map(String::from));
    } else {
        // 只有声音的文件带着封面（下载完写进去的）：剪的时候照搬封面，ffmpeg 会报错、甚至卡住不退
        mid.push("-vn".into());
    }
    if o.mute && replace.is_none() {
        mid.push("-an".into());
    } else if replace.is_some() || reencode_v {
        mid.extend(["-c:a", "aac", "-b:a", "192k"].map(String::from));
    } else {
        // 只有声音的文件：音频帧很短，直接复制就足够准
        mid.extend(["-c:a", "copy"].map(String::from));
    }
    if !reencode_v {
        mid.extend(["-avoid_negative_ts", "make_zero"].map(String::from));
    }
    // 「-to」写在输入前面只管画面和声音，章节不跟着剪短：最后一章会超出片尾，MP4 里章节那一路比画面长，ffmpeg 4.4 还把它当成总时长
    if replace.is_none() && o.end > ss {
        mid.extend(["-t".into(), format!("{:.3}", o.end - ss)]);
    }
    if matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "m4a") {
        mid.extend(["-movflags", "+faststart"].map(String::from));
    }
    Job { tools, duration: Some(o.end - o.start), extra }.run(&pre, &mid, &out, on).await?;
    Ok(out)
}

/// 两段视频能不能不重新编码直接接起来：编码、分辨率、帧率、声音参数都一样。
fn concat_compatible(infos: &[Probe]) -> bool {
    infos.windows(2).all(|w| {
        let (a, b) = (&w[0], &w[1]);
        a.vcodec == b.vcodec
            && a.width == b.width
            && a.height == b.height
            && match (a.fps, b.fps) {
                (Some(x), Some(y)) => (x - y).abs() < 0.01,
                (None, None) => true,
                _ => false,
            }
            && a.has_audio == b.has_audio
            && a.acodec == b.acodec
            && a.sample_rate == b.sample_rate
            && a.channels == b.channels
            // 一段是显卡编的、一段是 libx264 编的（剪出几句时有一句退回了普通编码）：参数集不一样，直接接起来后面几段会花
            && a.encoder == b.encoder
    })
}

/// 拼接多段视频，按传入顺序。编码、分辨率、帧率都一致时用 concat demuxer 无损拼（`-c copy`）；
/// 不一致时以第一段为准：缩放并加黑边到同样大小、统一帧率，声音统一成 AAC，重新编码成 MP4。
/// 没有声音的片段补一段静音，保证声画对齐。
pub async fn concat(tools: &Toolbox, inputs: &[PathBuf], out_dir: Option<&Path>, on: impl FnMut(f64)) -> Result<PathBuf> {
    if inputs.len() < 2 {
        bail!(tr!("至少需要两段视频"));
    }
    let mut infos = vec![];
    for f in inputs {
        let i = probe(tools, f).await?;
        if i.kind != "video" || i.width.is_none() {
            bail!(tr!("「{name}」不是视频，只能拼接视频", name = f.file_name().unwrap_or_default().to_string_lossy()));
        }
        infos.push(i);
    }
    let first = &inputs[0];
    let total: f64 = infos.iter().filter_map(|i| i.duration).sum();
    let job = Job { tools, duration: Some(total), extra: vec![] };
    // 输出文件名的后缀跟着界面语言（英文「 (combined)」）
    let suffix = format!(" {}", tr!("(拼接)§拼接出来的文件名后缀：「Sintel (拼接).mp4」"));
    if concat_compatible(&infos) {
        let ext = first.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| "mp4".into());
        let out = out_path(first, out_dir, &suffix, &ext);
        let list = std::env::temp_dir().join(format!("captae-concat-{}.txt", crate::util::stamp()));
        let body: String = inputs.iter().map(|f| format!("file '{}'\n", f.display().to_string().replace('\'', "'\\''"))).collect();
        tokio::fs::write(&list, body).await?;
        // 只接画面、声音、字幕：文件里的封面接起来会变成一路普通的画面
        let mut mid: Vec<String> = ["-map", "0:v:0", "-map", "0:a?", "-map", "0:s?", "-c", "copy"].map(String::from).to_vec();
        if matches!(ext.as_str(), "mp4" | "mov" | "m4v") {
            mid.extend(["-movflags", "+faststart"].map(String::from));
        }
        let r = job.run(&["-f".into(), "concat".into(), "-safe".into(), "0".into(), "-i".into(), list.display().to_string()], &mid, &out, on).await;
        let _ = tokio::fs::remove_file(&list).await;
        r?;
        return Ok(out);
    }
    let out = out_path(first, out_dir, &suffix, "mp4");
    let w = infos[0].width.unwrap_or(1280) / 2 * 2;
    let h = infos[0].height.unwrap_or(720) / 2 * 2;
    let fps = infos[0].fps.filter(|f| *f > 1.0 && *f <= 120.0).unwrap_or(30.0);
    let any_audio = infos.iter().any(|i| i.has_audio);
    let mut pre = vec![];
    let mut filter = String::new();
    for (i, (f, info)) in inputs.iter().zip(&infos).enumerate() {
        pre.extend(["-i".to_string(), f.display().to_string()]);
        filter.push_str(&format!(
            "[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps:.3},format=yuv420p[v{i}];"
        ));
        if any_audio {
            if info.has_audio {
                filter.push_str(&format!("[{i}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[a{i}];"));
            } else {
                let d = info.duration.unwrap_or(0.1).max(0.05);
                filter.push_str(&format!("anullsrc=r=48000:cl=stereo,atrim=duration={d:.3},aformat=sample_fmts=fltp:channel_layouts=stereo[a{i}];"));
            }
        }
    }
    for i in 0..inputs.len() {
        filter.push_str(&format!("[v{i}]"));
        if any_audio {
            filter.push_str(&format!("[a{i}]"));
        }
    }
    filter.push_str(&format!("concat=n={}:v=1:a={}[v]{}", inputs.len(), any_audio as u8, if any_audio { "[a]" } else { "" }));
    let mut mid: Vec<String> = ["-filter_complex", &filter, "-map", "[v]"].iter().map(|s| s.to_string()).collect();
    if any_audio {
        mid.extend(["-map", "[a]", "-c:a", "aac", "-b:a", "192k"].map(String::from));
    }
    mid.extend(["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart"].map(String::from));
    job.run(&pre, &mid, &out, on).await?;
    Ok(out)
}

/// 这个 ffmpeg 有没有某个滤镜（比如 Homebrew 的 ffmpeg 不带 libass，就没有 `subtitles`）。
pub async fn has_filter(tools: &Toolbox, name: &str) -> bool {
    let Ok(mut c) = tools.command(Tool::Ffmpeg) else { return false };
    c.args(["-hide_banner", "-filters"]);
    match crate::tools::output(&mut c).await {
        Ok(o) => String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split_whitespace().nth(1) == Some(name)),
        Err(_) => false,
    }
}

/// 字幕里有中日韩文字时烧字幕用的字体（issue #5）。不指定时 libass 用 Arial，中日韩的字要靠系统找补字字体：
/// macOS 上 CoreText 先给出系统私有目录里的 PingFangUI.ttc，libass 打不开（Error opening font），
/// 有的电脑接着找得到下载好的苹方，有的找不到，字就成了方框。所以直接指定一个系统自带、libass 打得开的字体。
/// 有韩文 → 韩文字体，有假名 → 日文字体，只有汉字（含中文标点、全角符号）→ 中文字体（冬青黑体、微软雅黑是 GB18030，繁体字也有）
pub fn cjk_font(text: &str) -> Option<&'static str> {
    cjk_font_for(text, std::env::consts::OS)
}

/// 西文字幕用的字体（字幕里西文那一行，subtitle.rs 的 styled_ass）：各平台都自带的无衬线字体
pub fn latin_font() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Helvetica",
        "windows" => "Arial",
        _ => "DejaVu Sans",
    }
}

/// 画面显示出来的宽高：手机拍的竖屏视频常常是横着存、带一个「转 90 度」的标记，ffmpeg 处理时先转正，
/// 字幕滤镜看到的是转正以后的画面，所以宽高要按转正以后的算（Probe 里是存的宽高）
pub async fn display_size(tools: &Toolbox, p: &Path) -> Option<(u32, u32)> {
    let mut c = tools.command(Tool::Ffprobe).ok()?;
    c.args(["-v", "error", "-select_streams", "v:0", "-print_format", "json", "-show_streams"]).arg(p);
    let v: Value = serde_json::from_slice(&run_ok(c).await.ok()?).ok()?;
    display_size_of(v.get("streams")?.as_array()?.first()?)
}

#[cfg(test)]
pub(crate) fn display_size_of_for_test(s: &Value) -> Option<(u32, u32)> {
    display_size_of(s)
}

fn display_size_of(s: &Value) -> Option<(u32, u32)> {
    let w = s.get("width")?.as_u64()? as u32;
    let h = s.get("height")?.as_u64()? as u32;
    let side = s.get("side_data_list").and_then(Value::as_array).and_then(|l| l.iter().find_map(|d| d.get("rotation").and_then(Value::as_f64)));
    let tag = s.get("tags").and_then(|t| t.get("rotate")).and_then(Value::as_str).and_then(|r| r.parse::<f64>().ok());
    let rot = side.or(tag).unwrap_or(0.0).abs().round() as i64 % 180;
    Some(if rot == 90 { (h, w) } else { (w, h) })
}

/// 字幕里的中日韩文字是哪一种：fontconfig 的语言代码 zh-cn / ja / ko。
/// 按数量判断（0.5.0 发版前审查，2026-12-02）：韩文比汉字和假名加起来还多才算韩文；假名至少有汉字的五分之一才算日文；
/// 其余有汉字、假名、韩文或中日韩标点的都按中文。原来出现一个假名或韩文字就整份换字体，中文里夹一个「の」、一句韩文，
/// 选到的日文、韩文字体缺简体字，又回到 libass 自己补字，有的 Mac 上就是方框（issue #5）。
/// 「・」「ー」和半角的「･」「ｰ」中文里也常用（译名的间隔号、网络用语），只算标点，不算假名。
fn cjk_lang(text: &str) -> Option<&'static str> {
    let (mut han, mut kana, mut hangul, mut punct) = (0usize, 0usize, 0usize, false);
    for c in text.chars() {
        // 双语字幕的 ASS 里花括号、反斜杠换成了全角的（subtitle.rs 的 ass_text），不算中文
        if matches!(c, '｛' | '｝' | '＼') {
            continue;
        }
        match c as u32 {
            0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7AF | 0xD7B0..=0xD7FF => hangul += 1,
            // 排在假名那一行前面：这几个在假名的范围里，但中文里也用
            0x30A0 | 0x30FB | 0x30FC | 0xFF65 | 0xFF70 => punct = true,
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => kana += 1,
            0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3134F => han += 1,
            0x3000..=0x303F | 0xFF01..=0xFF64 => punct = true,
            _ => {}
        }
    }
    if hangul > 0 && hangul >= han + kana {
        Some("ko")
    } else if kana > 0 && kana * 5 >= han {
        Some("ja")
    } else if han + kana + hangul > 0 || punct {
        Some("zh-cn")
    } else {
        None
    }
}

fn cjk_font_for(text: &str, os: &str) -> Option<&'static str> {
    // (macOS, Windows, Linux)
    let (mac, win, linux) = match cjk_lang(text)? {
        "ko" => ("Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans CJK KR"),
        "ja" => ("Hiragino Sans", "Yu Gothic", "Noto Sans CJK JP"),
        _ => ("Hiragino Sans GB", "Microsoft YaHei", "Noto Sans CJK SC"),
    };
    Some(match os {
        "macos" => mac,
        "windows" => win,
        _ => linux,
    })
}

/// Linux：系统里有没有这种文字（fontconfig 语言代码）的字体。没装中日韩字体时烧出来一定是方框（指定字体也一样，fontconfig 退回 DejaVu；
/// 2026-11-30 Devin 的 Ubuntu 22.04 实测），所以先问一下 `fc-list :lang=…`。fc-list 不在、跑不起来时当成有（不拦）
#[cfg(target_os = "linux")]
async fn has_font_for(lang: &str) -> bool {
    let mut c = tokio::process::Command::new("fc-list");
    c.arg(format!(":lang={lang}")).arg("family").kill_on_drop(true);
    match crate::tools::run_full(c, std::time::Duration::from_secs(15)).await {
        Ok(r) if r.ok => !String::from_utf8_lossy(&r.stdout).trim().is_empty(),
        _ => true,
    }
}

/// 字幕烧录（硬字幕）。只接受带时间轴的字幕（SRT / VTT / ASS）。
pub async fn burn_subtitles(tools: &Toolbox, video: &Path, subs: &Path, on: impl FnMut(f64)) -> Result<PathBuf> {
    let sext = subs.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !matches!(sext.as_str(), "srt" | "vtt" | "ass" | "ssa") {
        bail!(tr!("TXT 字幕没有时间轴，没法嵌进画面，换成 SRT 或 VTT"));
    }
    if !has_filter(tools, "subtitles").await {
        bail!(tr!("当前的 ffmpeg 不支持把字幕嵌进画面（缺少 libass），换一个完整版的 ffmpeg 后再试"));
    }
    let info = probe(tools, video).await?;
    let out = out_path(video, None, &format!(" {}", tr!("(字幕)§烧录了字幕的视频的文件名后缀：「Sintel (字幕).mp4」")), "mp4");
    // subtitles 滤镜的参数要转义，文件名里有引号、冒号时很容易出错：先复制到一个名字干净的临时文件
    let tmp = std::env::temp_dir().join(format!("captae-burn-{}.{sext}", crate::util::stamp()));
    tokio::fs::copy(subs, &tmp).await.context(tr!("读取字幕文件失败"))?;
    let esc = tmp.display().to_string().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'");
    // 有中日韩文字时直接指定字体（issue #5）。ASS 有自己的样式（双语字幕的 ASS 里已经按文字选好了字体），不动
    let text = String::from_utf8_lossy(&tokio::fs::read(&tmp).await.unwrap_or_default()).to_string();
    let font = if matches!(sext.as_str(), "srt" | "vtt") { cjk_font(&text) } else { None };
    // Linux 上没装这种文字的字体：烧出来是满屏方框，先说清楚，不烧
    #[cfg(target_os = "linux")]
    if let Some(lang) = cjk_lang(&text) {
        if !has_font_for(lang).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            bail!(tr!("这台电脑上没有中日韩文字的字体，烧进画面会是方框。先装上 Noto CJK 字体（Ubuntu、Debian：sudo apt install fonts-noto-cjk），再试"));
        }
    }
    let vf = match font {
        Some(f) => format!("subtitles='{esc}':force_style='FontName={f}'"),
        None => format!("subtitles='{esc}'"),
    };
    let mut mid: Vec<String> = ["-vf", &vf, "-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].iter().map(|s| s.to_string()).collect();
    even_size(&mut mid, &info);
    let r = Job { tools, duration: info.duration, extra: vec![] }.run(&["-i".into(), video.display().to_string()], &mid, &out, on).await;
    let _ = tokio::fs::remove_file(&tmp).await;
    r?;
    Ok(out)
}

/// 剪辑面板的胶片条：均匀取 `n` 帧小图，存在 `dir` 里（已经有的不重复取）。
pub async fn strip_frames(tools: &Toolbox, src: &Path, duration: f64, dir: &Path, n: usize) -> Result<Vec<PathBuf>> {
    tokio::fs::create_dir_all(dir).await?;
    let n = n.clamp(1, 30);
    let jobs = (0..n).map(|k| {
        let p = dir.join(format!("{k:02}.jpg"));
        let t = duration * (k as f64 + 0.5) / n as f64;
        async move {
            if p.exists() {
                return Some(p);
            }
            let mut c = tools.command(Tool::Ffmpeg).ok()?;
            c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-ss", &format!("{t:.2}"), "-i"]).arg(src).args(["-frames:v", "1", "-vf", "scale=-2:120", "-q:v", "5"]).arg(&p);
            run_ok(c).await.ok()?;
            p.exists().then_some(p)
        }
    });
    let v: Vec<PathBuf> = futures_util::future::join_all(jobs).await.into_iter().flatten().collect();
    if v.is_empty() {
        bail!(tr!("没能从视频里取出画面"));
    }
    Ok(v)
}

/// 声音波形：把音频解成 4kHz 单声道，按 `n` 段取峰值，归一化到 0..1。
pub async fn peaks(tools: &Toolbox, src: &Path, n: usize) -> Result<Vec<f32>> {
    let n = n.clamp(8, 1000);
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"]).arg(src).args(["-vn", "-ac", "1", "-ar", "4000", "-f", "s16le", "-"]);
    let raw = run_ok(c).await.context(tr!("读取声音失败"))?;
    Ok(bucket_peaks(&raw, n))
}

fn bucket_peaks(raw: &[u8], n: usize) -> Vec<f32> {
    let samples: Vec<i16> = raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    if samples.is_empty() {
        return vec![0.0; n];
    }
    let mut v: Vec<f32> = (0..n)
        .map(|k| {
            let a = samples.len() * k / n;
            let b = (samples.len() * (k + 1) / n).max(a + 1).min(samples.len());
            samples[a..b].iter().map(|x| (*x as i32).unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0
        })
        .collect();
    let max = v.iter().cloned().fold(0.0f32, f32::max);
    if max > 0.0 {
        v.iter_mut().for_each(|x| *x = (*x / max).clamp(0.0, 1.0));
    }
    v
}

/// 缩略图：视频取 10% 处一帧，图片直接缩小。
pub async fn thumbnail(tools: &Toolbox, src: &Path, kind: &str, duration: Option<f64>, out: &Path) -> Result<()> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"]);
    if kind == "video" {
        let t = duration.map(|d| (d * 0.1).min(30.0)).unwrap_or(1.0);
        c.args(["-ss", &format!("{t:.2}")]);
    }
    c.arg("-i").arg(src).args(["-frames:v", "1", "-vf", "scale=960:-2", "-q:v", "4"]).arg(out);
    run_ok(c).await?;
    Ok(())
}

/// 「发给 AI」最多截几张。Claude 网页版一条消息最多 20 个文件，再多粘贴不进去。
pub const MAX_FRAMES: usize = 20;

/// 没指定张数时截几张：大约每 20 秒一张，最少 6 张、最多 12 张。
/// 粘贴给 AI 时图片张数有上限：Claude 网页版 20 个；ChatGPT 官方没写，网上的说法从 9、10 到 20 都有。12 张是两边的折中，
/// 要更多时 AI 助手可以传 max_frames（最多 MAX_FRAMES）。
pub fn auto_frames(duration: Option<f64>) -> usize {
    match duration {
        Some(d) if d > 0.0 => ((d / 20.0).round() as usize).clamp(6, 12),
        _ => 8,
    }
}

/// 扫画面时的一帧：时间、和上一帧比的变化分数（0–1，ffmpeg 的 scene）、平均亮度（0–255）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    t: f64,
    scene: f64,
    luma: f64,
}

/// 变化分数到这个数算一次换镜头
const CUT: f64 = 0.25;
/// 换镜头以后等这么久再截：避开转场、淡入淡出的半透明画面和动态模糊
const SETTLE: f64 = 0.5;

/// 太黑或太白（黑场、闪白、淡入淡出的头尾）的画面不要
fn usable(s: &Sample) -> bool {
    s.luma > 16.0 && s.luma < 240.0
}

/// 每秒 4 帧、缩到 160 宽扫一遍，记下每帧的变化分数和亮度。解码整段视频，长视频要十几秒
async fn scan(tools: &Toolbox, src: &Path) -> Result<Vec<Sample>> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"]).arg(src).args([
        "-an",
        "-sn",
        "-dn",
        "-vf",
        "fps=4,scale=160:-2,format=yuv420p,select='gte(scene,0)',signalstats,metadata=print:file=-",
        "-f",
        "null",
        "-",
    ]);
    // 经过 tools::output：取消、退出时连同子进程一起结束
    let out = crate::tools::output(&mut c).await?;
    Ok(parse_scan(&String::from_utf8_lossy(&out.stdout)))
}

/// metadata=print 的输出：每帧一行 `frame:… pts_time:…`，下面跟着 `lavfi.scene_score=…`、`lavfi.signalstats.YAVG=…`
fn parse_scan(out: &str) -> Vec<Sample> {
    let mut v: Vec<Sample> = vec![];
    for l in out.lines() {
        if let Some(t) = l.split("pts_time:").nth(1).and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse().ok()) {
            v.push(Sample { t, scene: 0.0, luma: 128.0 });
        } else if let Some(cur) = v.last_mut() {
            if let Some(x) = l.strip_prefix("lavfi.scene_score=").and_then(|s| s.trim().parse().ok()) {
                cur.scene = x;
            } else if let Some(x) = l.strip_prefix("lavfi.signalstats.YAVG=").and_then(|s| s.trim().parse().ok()) {
                cur.luma = x;
            }
        }
    }
    v
}

/// 挑 `n` 个时间点：整段按时长平均分成 n 段，每段截一张，保证从头到尾都照顾到（原来只取最前面的几次换镜头，长视频后半段一张都没有）。
/// 段里有换镜头的，取变化最大的那一次、等画面稳定（SETTLE）以后截，这一张最能代表这一段的新内容；
/// 没有换镜头的（一个人一直在讲），取这一段中间。截到的画面太黑太白时，换成这一段里离得最近的正常画面。
fn pick_times(samples: &[Sample], n: usize, duration: f64) -> Vec<f64> {
    let dur = if duration > 0.0 { duration } else { samples.last().map(|s| s.t + 0.25).unwrap_or(0.0) };
    if n == 0 || dur <= 0.0 {
        return vec![];
    }
    let mut out = vec![];
    for i in 0..n {
        let (a, b) = (dur * i as f64 / n as f64, dur * (i + 1) as f64 / n as f64);
        let seg: Vec<&Sample> = samples.iter().filter(|s| s.t >= a && s.t < b).collect();
        let cut = seg.iter().filter(|s| s.scene >= CUT).max_by(|x, y| x.scene.total_cmp(&y.scene));
        let mut t = match cut {
            Some(c) => {
                // 别跨过下一次换镜头，也别超出这一段
                let next = samples.iter().find(|s| s.t > c.t && s.scene >= CUT).map(|s| s.t).unwrap_or(f64::MAX);
                (c.t + SETTLE).min(next - 0.1).min(b - 0.05).max(c.t)
            }
            None => (a + b) / 2.0,
        };
        let near = |t: f64| seg.iter().min_by(|x, y| (x.t - t).abs().total_cmp(&(y.t - t).abs())).copied();
        if let Some(s) = near(t).filter(|s| !usable(s)) {
            if let Some(g) = seg.iter().filter(|x| usable(x)).min_by(|x, y| (x.t - s.t).abs().total_cmp(&(y.t - s.t).abs())) {
                t = g.t;
            }
        }
        out.push(t.clamp(0.0, (dur - 0.05).max(0.0)));
    }
    out
}

/// 关键画面：从头到尾平均分段，每段截一张最能代表它的画面（见 pick_times），一共 `max` 张。
/// 长边最多 1280（不放大小视频），JPEG。扫不了画面（读不了、没有画面）时按时长平均截，仍然截不到就返回空的。
pub async fn keyframes(tools: &Toolbox, src: &Path, dir: &Path, max: usize, duration: Option<f64>) -> Result<Vec<(f64, PathBuf)>> {
    tokio::fs::create_dir_all(dir).await?;
    let samples = match scan(tools, src).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("keyframes: scan failed: {e}");
            vec![]
        }
    };
    if samples.is_empty() && !duration.is_some_and(|d| d > 0.0) {
        return Ok(vec![]);
    }
    let times = pick_times(&samples, max, duration.unwrap_or(0.0));
    let mut frames = vec![];
    for (i, t) in times.into_iter().enumerate() {
        let p = dir.join(format!("frame-{:02}.jpg", i + 1));
        let mut c = tools.command(Tool::Ffmpeg)?;
        // -ss 放在 -i 前面：先跳到附近的关键帧再精确解到 t，长视频也快
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"]).arg(src).args([
            "-frames:v",
            "1",
            "-vf",
            "scale='if(gte(iw,ih),min(1280,iw),-2)':'if(gte(iw,ih),-2,min(1280,ih))'",
            "-q:v",
            "3",
        ]);
        c.arg(&p);
        if run_ok(c).await.is_ok() && p.exists() {
            frames.push((t, p));
        }
    }
    Ok(frames)
}

/// 给语音识别用：16kHz 单声道 WAV。
/// 文件的容器（ffprobe 的 format_name：mpegts、mov,mp4,m4a,3gp,3g2,mj2、matroska,webm……）。读不了是 None
pub async fn container(tools: &Toolbox, p: &Path) -> Option<String> {
    let mut c = tools.command(Tool::Ffprobe).ok()?;
    c.args(["-v", "error", "-show_entries", "format=format_name", "-of", "default=nw=1:nk=1"]).arg(p);
    let out = run_ok(c).await.ok()?;
    Some(String::from_utf8_lossy(&out).trim().to_string()).filter(|s| !s.is_empty())
}

/// 录直播停下来以后，把录到的原始数据原样复制（`-c copy`，不重新编码）成一个能正常播放、能拖动的文件，放进 `dir`：
/// yt-dlp 交给 ffmpeg 录的 MPEG-TS、Captae 自己的 M3U8 引擎接起来的分段、电台流（没有文件头的 MP3 / AAC），
/// 以及被直接结束、没写完的文件（最后一点残缺的数据丢掉）。`audio` 是单独录的另一路声音（M3U8 声音单独一路时）。
/// 扩展名按内容定：有画面 .mp4，MP3 .mp3，AAC .m4a，其他声音 .mka；装不进 MP4 的少见编码改成 .mkv。
pub async fn tidy_recording(tools: &Toolbox, raw: &Path, audio: Option<&Path>, dir: &Path, stem: &str) -> Result<PathBuf> {
    // 没有 ffmpeg（手机上）：M3U8 引擎录的 TS / fMP4 用 Rust 封装（engine/remux.rs）
    if !tools.has(Tool::Ffmpeg) {
        return crate::engine::remux::tidy_recording(raw, audio, dir, stem).await;
    }
    let p = probe(tools, raw).await.context(tr!("录到的部分读不了"))?;
    let video = p.vcodec.is_some() && p.width.unwrap_or(0) > 0;
    let acodec = match audio {
        Some(a) => probe(tools, a).await.ok().and_then(|x| x.acodec),
        None => p.acodec.clone(),
    };
    if !video && acodec.is_none() {
        bail!(tr!("录到的部分里没有画面也没有声音"));
    }
    let aac = acodec.as_deref() == Some("aac");
    let ext = if video {
        "mp4"
    } else {
        match acodec.as_deref() {
            Some("mp3") => "mp3",
            Some("aac") => "m4a",
            _ => "mka",
        }
    };
    tokio::fs::create_dir_all(dir).await?;
    let stem = crate::util::safe_name(stem);
    let stem = if stem.trim().is_empty() { tr!("录制§录直播得到的文件没有标题时的文件名") } else { stem };
    // 先按内容试一次（AAC 进 MP4 要转一下声音的封装），不行去掉转换再试，再不行装进 Matroska（什么编码都装得下）
    let mut tries: Vec<(&str, bool)> = vec![(ext, aac && matches!(ext, "mp4" | "m4a"))];
    if aac && matches!(ext, "mp4" | "m4a") {
        tries.push((ext, false));
    }
    tries.push((if video { "mkv" } else { "mka" }, false));
    let mut last = String::new();
    for (ext, bsf) in tries {
        let out = crate::util::unique_path(dir.join(format!("{stem}.{ext}")));
        let guard = crate::tasks::Partial::new(&out);
        let mut c = tools.command(Tool::Ffmpeg)?;
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-fflags", "+genpts+discardcorrupt", "-i"]).arg(raw);
        match audio {
            Some(a) => {
                c.arg("-i").arg(a).args(["-map", "0:v:0?", "-map", "1:a:0"]);
            }
            None if video => {
                c.args(["-map", "0:v:0", "-map", "0:a:0?"]);
            }
            None => {
                c.args(["-map", "0:a:0"]);
            }
        }
        c.args(["-c", "copy"]);
        if bsf {
            c.args(["-bsf:a", "aac_adtstoasc"]);
        }
        if matches!(ext, "mp4" | "m4a") {
            c.args(["-movflags", "+faststart"]);
        }
        c.arg(&out);
        let r = crate::tools::run_full(c, std::time::Duration::from_secs(3600)).await?;
        if r.ok && probe(tools, &out).await.is_ok_and(|q| q.duration.unwrap_or(0.0) > 0.0) {
            guard.keep();
            return Ok(out);
        }
        last = r.stderr.lines().rev().take(3).collect::<Vec<_>>().join(" / ");
    }
    bail!(tr!("录到的部分整理不成能播放的文件：{error}", error = last))
}

pub async fn to_wav16k(tools: &Toolbox, src: &Path, out: &Path) -> Result<()> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(src).args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"]).arg(out);
    run_ok(c).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// 内存小时给 ffmpeg 限线程：按内存上限分档，整机内存从 /proc/meminfo 读得出来
    #[test]
    fn thread_cap_follows_the_memory_limit() {
        use super::{cap_for, meminfo_total};
        const MIB: u64 = 1 << 20;
        assert_eq!(cap_for(256 * MIB), Some(1));
        assert_eq!(cap_for(384 * MIB), Some(1));
        assert_eq!(cap_for(512 * MIB), Some(2));
        assert_eq!(cap_for(1023 * MIB), Some(2));
        assert_eq!(cap_for(1024 * MIB), None);
        assert_eq!(cap_for(u64::MAX), None, "cgroup 没设上限时读到的是 max（解析不了）或者一个极大的数");
        assert_eq!(meminfo_total("MemTotal:        8029736 kB\nMemFree:          123456 kB\n"), Some(8029736 * 1024));
        assert_eq!(meminfo_total("MemFree: 1 kB\n"), None);
    }

    /// Linux：有中文字体就烧得出来；没有就先说清楚（不烧出满屏方框）。Docker 的 Ubuntu 22.04 里装 fonts-noto-cjk 前后各跑一次
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn burn_cjk_needs_a_font_on_linux() {
        let tools = Toolbox::default();
        if !has_filter(&tools, "subtitles").await {
            return eprintln!("skip: ffmpeg 不带 libass");
        }
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("v.mp4");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=1:size=320x180", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return eprintln!("skip: 做不出测试视频");
        }
        let srt = dir.path().join("zh.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\n这是中文字幕\n\n").unwrap();
        let r = burn_subtitles(&tools, &video, &srt, |_| {}).await;
        if has_font_for("zh-cn").await {
            assert!(r.is_ok(), "{r:?}");
            eprintln!("有中文字体：烧好了");
        } else {
            assert!(r.as_ref().unwrap_err().to_string().contains("fonts-noto-cjk"), "{r:?}");
            eprintln!("没有中文字体：先说清楚了");
        }
    }

    fn sv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    /// issue #18：下载完装进 MP4，画面装得下就照搬，只在声音不是 AAC / MP3 / ALAC 时转声音；画面装不下才回 None（整个重新编码）
    #[test]
    fn into_mp4_copies_what_fits() {
        let p = |v: Option<&str>, a: Option<&str>| Probe { vcodec: v.map(str::to_string), acodec: a.map(str::to_string), ..Default::default() };
        let a = into_mp4_args(&p(Some("vp9"), Some("opus"))).unwrap();
        assert!(a.windows(2).any(|w| w == ["-c:v", "copy"]) && a.windows(2).any(|w| w == ["-c:a", "aac"]), "{a:?}");
        let a = into_mp4_args(&p(Some("av1"), Some("aac"))).unwrap();
        assert!(a.windows(2).any(|w| w == ["-c:a", "copy"]) && !a.iter().any(|x| x == "libx264"), "{a:?}");
        let a = into_mp4_args(&p(Some("hevc"), None)).unwrap();
        assert!(a.windows(2).any(|w| w == ["-tag:v", "hvc1"]), "{a:?}");
        assert!(into_mp4_args(&p(Some("theora"), Some("vorbis"))).is_none());
        assert!(into_mp4_args(&p(Some("vp8"), Some("vorbis"))).is_none());
        assert!(into_mp4_args(&p(None, Some("opus"))).is_none());
    }

    /// HE-AAC v2 的声音（抖音 1080p）：装进 MP4 时不照搬；普通 AAC、HE-AAC 照旧照搬
    #[test]
    fn he_aac_v2_is_not_copied() {
        let p = |prof: &str| Probe { vcodec: Some("h264".into()), acodec: Some("aac".into()), aprofile: Some(prof.into()), ..Default::default() };
        let a = into_mp4_args(&p("HE-AACv2")).unwrap();
        assert!(a.windows(2).any(|w| w == ["-c:v", "copy"]) && a.windows(2).any(|w| w == ["-c:a", "aac"]) && !a.windows(2).any(|w| w == ["-c:a", "copy"]), "{a:?}");
        for prof in ["LC", "HE-AAC"] {
            assert!(into_mp4_args(&p(prof)).unwrap().windows(2).any(|w| w == ["-c:a", "copy"]), "{prof}");
        }
    }

    /// 真文件：HE-AAC v2 的 MP4 原地换成普通 AAC，画面不动、临时文件不留；普通 AAC 的不碰；「转为 MP4」也一样只换声音。
    /// ffmpeg 自带的编码器写不出 HE-AAC v2，声音用仓库里的一秒正弦波（testdata/he-aac-v2.m4a，fdk-aac 编的）
    #[tokio::test]
    async fn plain_aac_real_file() {
        if crate::tools::which("ffmpeg").is_none() {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let dir = tempfile::tempdir().unwrap();
        let tools = Toolbox::default();
        let src = dir.path().join("v.mp4");
        let srt = dir.path().join("s.srt");
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:00,900\nhi\n").unwrap();
        let make = |audio: &[&str], out: &Path| {
            let ok = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=d=1:size=320x180:rate=25", "-i"])
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/he-aac-v2.m4a"))
                .arg("-i")
                .arg(&srt)
                .args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "mpeg4", "-c:s", "mov_text", "-c:a"])
                .args(audio)
                .arg(out)
                .status()
                .unwrap();
            assert!(ok.success());
        };
        // 普通 AAC：不碰
        make(&["aac"], &src);
        assert!(!plain_aac(&tools, &src, |_| {}).await.unwrap());
        make(&["copy"], &src);
        let before = probe(&tools, &src).await.unwrap();
        assert!(needs_plain_aac(&before), "{before:?}");
        let again = dir.path().join("w.mp4");
        std::fs::copy(&src, &again).unwrap();

        // 旁边正好有叫这个临时名字的文件：不碰它
        let other = dir.path().join("v.aac.mp4");
        std::fs::write(&other, "x").unwrap();
        assert!(plain_aac(&tools, &src, |_| {}).await.unwrap());
        assert_eq!(std::fs::read(&other).unwrap(), b"x");
        let after = probe(&tools, &src).await.unwrap();
        assert_eq!((after.vcodec.as_deref(), after.acodec.as_deref(), after.aprofile.as_deref()), (Some("mpeg4"), Some("aac"), Some("LC")), "{after:?}");
        // 内嵌的字幕还在
        let left = std::process::Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&src).args(["-map", "0:s:0", "-f", "srt", "-"]).output().unwrap();
        assert!(String::from_utf8_lossy(&left.stdout).contains("hi"), "{left:?}");
        assert!((after.duration.unwrap() - before.duration.unwrap()).abs() < 0.2, "{after:?}");
        // 存成 MKV 的也换（下载时选了 MKV）
        let mkv = dir.path().join("k.mkv");
        assert!(std::process::Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&again).args(["-map", "0:v", "-map", "0:a", "-c", "copy"]).arg(&mkv).status().unwrap().success());
        assert!(needs_plain_aac(&probe(&tools, &mkv).await.unwrap()));
        assert!(plain_aac(&tools, &mkv, |_| {}).await.unwrap());
        assert_eq!(probe(&tools, &mkv).await.unwrap().aprofile.as_deref(), Some("LC"));
        let mut names: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["k.mkv", "s.srt", "v.aac.mp4", "v.mp4", "w.mp4"]);

        let out = into_mp4(&tools, &again, |_| {}).await.unwrap();
        assert_eq!(probe(&tools, &out).await.unwrap().aprofile.as_deref(), Some("LC"));
    }

    /// issue #18：真的 VP9 + Opus 的 WebM 装进 MP4：画面照搬（还是 VP9、没有重新编码），声音成了 AAC
    #[tokio::test]
    async fn into_mp4_real_webm() {
        if crate::tools::which("ffmpeg").is_none() {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("v.webm");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=d=2:size=320x180:rate=25", "-f", "lavfi", "-i", "sine=d=2"])
            .args(["-c:v", "libvpx-vp9", "-deadline", "realtime", "-c:a", "libopus", "-shortest"])
            .arg(&src)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return eprintln!("skip: ffmpeg 不带 libvpx / libopus");
        }
        let tools = Toolbox::default();
        let out = into_mp4(&tools, &src, |_| {}).await.unwrap();
        assert_eq!(out.extension().unwrap(), "mp4");
        let p = probe(&tools, &out).await.unwrap();
        assert_eq!((p.vcodec.as_deref(), p.acodec.as_deref()), (Some("vp9"), Some("aac")), "{p:?}");
        assert!(p.duration.unwrap_or(0.0) > 1.5, "{p:?}");
    }

    /// 显卡编码的参数：换掉 libx264 那一段，别的照旧；画质按 crf 换算；另给了码率时不加恒定画质；VA-API 接在滤镜后面、碰上滤镜图不换
    #[test]
    fn hw_args_swap() {
        let (_, mp4) = target_with("MP4", Quality::Same).unwrap();
        let (p, m) = hw_args(&Hw::VideoToolbox, &sv(&["-i", "a.mov"]), &mp4).unwrap();
        assert_eq!(p, sv(&["-i", "a.mov"]));
        assert_eq!(m, sv(&["-c:v", "h264_videotoolbox", "-q:v", "65", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]));
        let (_, hi) = target_with("MP4", Quality::High).unwrap();
        assert!(hw_args(&Hw::VideoToolbox, &[], &hi).unwrap().1.windows(2).any(|w| w == ["-q:v", "75"]));
        assert!(hw_args(&Hw::Nvenc, &[], &hi).unwrap().1.windows(2).any(|w| w == ["-cq", "19"]));
        // 剪辑给了码率
        let trim = sv(&["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p", "-b:v", "2000k", "-c:a", "aac"]);
        let (_, m) = hw_args(&Hw::VideoToolbox, &[], &trim).unwrap();
        assert!(!m.iter().any(|x| x == "-q:v") && m.windows(2).any(|w| w == ["-b:v", "2000k"]), "{m:?}");
        let (_, m) = hw_args(&Hw::Nvenc, &[], &trim).unwrap();
        assert!(!m.iter().any(|x| x == "-cq") && m.iter().filter(|x| *x == "-b:v").count() == 1, "{m:?}");
        // VA-API：设备放在最前面，滤镜后面接 hwupload，不要 -pix_fmt
        let burn = sv(&["-vf", "subtitles='a.srt'", "-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        let va = Hw::Vaapi("/dev/dri/renderD128".into());
        let (p, m) = hw_args(&va, &sv(&["-i", "v.mp4"]), &burn).unwrap();
        assert_eq!(p, sv(&["-vaapi_device", "/dev/dri/renderD128", "-i", "v.mp4"]));
        assert_eq!(m, sv(&["-vf", "subtitles='a.srt',format=nv12,hwupload", "-c:v", "h264_vaapi", "-rc_mode", "CQP", "-qp", "23", "-c:a", "aac"]));
        let (_, m) = hw_args(&va, &[], &mp4).unwrap();
        assert!(m.windows(2).any(|w| w == ["-vf", "format=nv12,hwupload"]), "{m:?}");
        assert!(hw_args(&va, &[], &sv(&["-filter_complex", "[0:v]scale=2:2[v]", "-map", "[v]", "-c:v", "libx264", "-crf", "20"])).is_none());
        // 不用 libx264 的（WebM、ProRes、只换封装）不换
        assert!(hw_args(&Hw::VideoToolbox, &[], &target_with("WebM", Quality::Same).unwrap().1).is_none());
        assert!(!uses_x264(&sv(&["-c", "copy"])));
    }

    /// 不是编码器的问题（磁盘满、写不进去、源文件坏了）不换编码器重来；别的（驱动、参数不认）才换
    #[test]
    fn which_failures_fall_back() {
        let f = |raw: &str| anyhow::Error::new(RunFail { msg: "x".into(), raw: raw.into() });
        assert!(not_encoder_fault(&f("av_interleaved_write_frame(): No space left on device")));
        assert!(not_encoder_fault(&f("/a/b.mp4: Permission denied")));
        assert!(not_encoder_fault(&f("v.mov: Invalid data found when processing input")));
        assert!(!not_encoder_fault(&f("[h264_nvenc] No capable devices found")));
        assert!(!not_encoder_fault(&f("Error while opening encoder - maybe incorrect parameters")));
        assert!(!not_encoder_fault(&anyhow::anyhow!("别的错")));
    }

    /// 显卡编不了：换回 libx264 再跑一次，照样做出来。用一个必然失败的「显卡」（不存在的 VA-API 设备）顶替试出来的结果
    #[tokio::test]
    async fn hw_failure_falls_back_to_x264() {
        let Some(ff) = crate::tools::which("ffmpeg") else { return eprintln!("skip: 没有 ffmpeg") };
        let dir = tempfile::tempdir().unwrap();
        // 单独一个路径：试出来的结果按 ffmpeg 的路径记，不影响别的测试
        let link = dir.path().join("ffmpeg");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&ff, &link).unwrap();
        #[cfg(windows)]
        std::fs::copy(&ff, &link).unwrap();
        let tools = Toolbox { overrides: vec![("ffmpeg".into(), link.clone()), ("ffprobe".into(), crate::tools::which("ffprobe").unwrap_or_default())], hw_encode: true, ..Default::default() };
        HW_FOUND.get_or_init(Default::default).lock().unwrap().insert(tools.path(Tool::Ffmpeg).unwrap(), Some(Hw::Vaapi("/nonexistent/renderD128".into())));
        let src = dir.path().join("a.mov");
        let ok = std::process::Command::new(&ff)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=1:size=320x180", "-c:v", "mjpeg"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return eprintln!("skip: 做不出测试视频");
        }
        let mut last = 0.0;
        let out = convert(&tools, &src, "MP4", None, vec![], |p| last = p).await.unwrap();
        let p = probe(&tools, &out).await.unwrap();
        assert_eq!(p.vcodec.as_deref(), Some("h264"));
        assert_eq!(last, 1.0);
    }

    /// 本机真的显卡编码一次（macOS 上是 VideoToolbox；别的平台、没有显卡时 video_encoder 是 None，跳过）
    #[tokio::test]
    async fn hw_encode_for_real() {
        if crate::tools::which("ffmpeg").is_none() {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let tools = Toolbox { hw_encode: true, ..Default::default() };
        let Some(hw) = video_encoder(&tools).await else { return eprintln!("skip: 这台电脑没有能用的显卡编码器") };
        eprintln!("显卡编码器：{}", hw.encoder());
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.mov");
        assert!(std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=2:size=1280x720", "-c:v", "mjpeg"])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let out = convert(&tools, &src, "MP4", None, vec![], |_| {}).await.unwrap();
        assert_eq!(probe(&tools, &out).await.unwrap().vcodec.as_deref(), Some("h264"));
    }

    #[test]
    fn cjk_font_by_script() {
        // 只有拉丁字母：不指定，照旧
        assert_eq!(cjk_font_for("Hello, YouTube!", "macos"), None);
        assert_eq!(cjk_font_for("Ça va — très bien", "windows"), None);
        // 中文（简体、繁体、中文标点）
        assert_eq!(cjk_font_for("这是一段中文字幕 YouTube 测试", "macos"), Some("Hiragino Sans GB"));
        assert_eq!(cjk_font_for("這是繁體中文", "windows"), Some("Microsoft YaHei"));
        assert_eq!(cjk_font_for("“。”", "linux"), Some("Noto Sans CJK SC"));
        // 日文：有假名就按日文（汉字混在里面也是）
        assert_eq!(cjk_font_for("今日はいい天気ですね", "macos"), Some("Hiragino Sans"));
        assert_eq!(cjk_font_for("カタカナ", "windows"), Some("Yu Gothic"));
        // 韩文
        assert_eq!(cjk_font_for("안녕하세요", "macos"), Some("Apple SD Gothic Neo"));
        assert_eq!(cjk_font_for("한국어 字幕", "linux"), Some("Noto Sans CJK KR"));
        // 中文里夹着「・」「ー」、半角「･」「ｰ」：还是中文（日文字体缺简体字，issue #5 的方框会回来）
        assert_eq!(cjk_font_for("列奥纳多・迪卡普里奥主演的电影", "macos"), Some("Hiragino Sans GB"));
        assert_eq!(cjk_font_for("这个真的太好看了ーー", "windows"), Some("Microsoft YaHei"));
        assert_eq!(cjk_font_for("半角的･和ｰ也一样", "macos"), Some("Hiragino Sans GB"));
        assert_eq!(cjk_font_for("・ー", "linux"), Some("Noto Sans CJK SC"));
        // 中文里偶尔一个假名、一句韩文：按中文
        assert_eq!(cjk_font_for("我最喜欢的日本の动画和音乐都在这里了", "macos"), Some("Hiragino Sans GB"));
        assert_eq!(cjk_font_for("他说了一句 감사합니다 然后就离开了这个地方", "macos"), Some("Hiragino Sans GB"));
        // 日文里汉字多、假名少的一句：假名有汉字的五分之一以上，还是日文
        assert_eq!(cjk_font_for("東京都知事選挙の結果が発表された", "macos"), Some("Hiragino Sans"));
        // 韩文里夹着汉字：韩文多就是韩文
        assert_eq!(cjk_font_for("대한민국 大韓民國 만세", "windows"), Some("Malgun Gothic"));
    }

    use super::*;
    fn smp(t: f64, scene: f64, luma: f64) -> Sample {
        Sample { t, scene, luma }
    }
    #[test]
    fn scan_output() {
        let out = "frame:0    pts:0       pts_time:0\nlavfi.scene_score=0.000000\nlavfi.signalstats.YAVG=125.305\nframe:1    pts:1       pts_time:0.25\nlavfi.scene_score=0.812\nlavfi.signalstats.YAVG=3.5\n";
        assert_eq!(parse_scan(out), vec![smp(0.0, 0.0, 125.305), smp(0.25, 0.812, 3.5)]);
    }
    #[test]
    fn frame_count() {
        assert_eq!(auto_frames(Some(70.0)), 6);
        assert_eq!(auto_frames(Some(200.0)), 10);
        assert_eq!(auto_frames(Some(3600.0)), 12);
        assert_eq!(auto_frames(None), 8);
    }
    #[test]
    fn picks_cover_whole_video_and_follow_cuts() {
        // 40 秒，每 0.25 秒一帧；5 秒、35 秒各换一次镜头；10–12 秒是黑场
        let s: Vec<Sample> = (0..160)
            .map(|i| {
                let t = i as f64 * 0.25;
                let scene = if t == 5.0 { 0.6 } else if t == 35.0 { 0.9 } else { 0.01 };
                let luma = if (10.0..12.0).contains(&t) { 2.0 } else { 120.0 };
                smp(t, scene, luma)
            })
            .collect();
        let t = pick_times(&s, 4, 40.0);
        assert_eq!(t.len(), 4);
        // 第一段（0–10）有换镜头：换完等 0.5 秒
        assert_eq!(t[0], 5.5);
        // 第二段（10–20）没有换镜头，中间 15 秒
        assert_eq!(t[1], 15.0);
        assert_eq!(t[2], 25.0);
        assert_eq!(t[3], 35.5);
        // 每段都有一张，从头到尾都照顾到（原来只取最前面的换镜头）
        assert!(t.windows(2).all(|w| w[0] < w[1]));
    }
    #[test]
    fn picks_skip_black() {
        // 中间那一段正中间是黑场：换成这一段里最近的正常画面
        let s: Vec<Sample> = (0..120).map(|i| { let t = i as f64 * 0.25; smp(t, 0.0, if (14.0..16.5).contains(&t) { 3.0 } else { 100.0 }) }).collect();
        let t = pick_times(&s, 3, 30.0);
        assert_eq!(t[1], 13.75);
        // 扫不到画面时按时长平均分
        assert_eq!(pick_times(&[], 2, 10.0), vec![2.5, 7.5]);
    }
    #[test]
    fn progress() {
        assert_eq!(parse_progress_time("out_time_us=1500000"), Some(1.5));
        assert_eq!(parse_progress_time("frame=10"), None);
    }
    #[test]
    fn targets() {
        assert_eq!(target("ProRes 422").unwrap().0, "mov");
        assert_eq!(target("MP3").unwrap().0, "mp3");
        assert!(target("xyz").is_err());
    }
    #[test]
    fn probe_parse() {
        let v: Value = serde_json::json!({
            "streams":[{"codec_type":"video","codec_name":"h264","width":1920,"height":818},{"codec_type":"audio","codec_name":"aac"}],
            "format":{"duration":"888.0","size":"612000000"}
        });
        let p = parse_probe(&v, Path::new("/a/Sintel.mp4"));
        assert_eq!((p.kind.as_str(), p.width, p.height, p.format.as_str()), ("video", Some(1920), Some(818), "MP4"));
        assert!(can_remux(&p, "MOV"));
        assert!(!can_remux(&p, "WebM"));
    }
    #[test]
    fn rates() {
        assert!((parse_rate("30000/1001").unwrap() - 29.97).abs() < 0.01);
        assert_eq!(parse_rate("25/1"), Some(25.0));
        assert_eq!(parse_rate("0/0"), None);
        let v: Value = serde_json::json!({"streams":[{"codec_type":"video","codec_name":"h264","width":640,"height":360,"avg_frame_rate":"25/1"},{"codec_type":"audio","codec_name":"aac","sample_rate":"44100","channels":2}],"format":{"duration":"6.0"}});
        let p = parse_probe(&v, Path::new("/a/x.mp4"));
        assert_eq!((p.fps, p.sample_rate, p.channels), (Some(25.0), Some(44100), Some(2)));
    }
    #[test]
    fn quality_per_codec() {
        let arg = |f: &str, q: Quality, k: &str| {
            let (_, v) = target_with(f, q).unwrap();
            v.iter().position(|x| x == k).map(|i| v[i + 1].clone())
        };
        assert_eq!(arg("MP4", Quality::High, "-crf").as_deref(), Some("16"));
        assert_eq!(arg("MP4", Quality::Same, "-crf").as_deref(), Some("20"));
        // ProRes 没有 crf，换档位
        assert_eq!(arg("ProRes 422", Quality::Small, "-crf"), None);
        assert_eq!(arg("ProRes 422", Quality::Small, "-profile:v").as_deref(), Some("1"));
        assert_eq!(arg("ProRes 422", Quality::High, "-profile:v").as_deref(), Some("3"));
        assert_eq!(arg("WebM", Quality::Small, "-crf").as_deref(), Some("40"));
        assert_eq!(arg("MP3", Quality::High, "-q:a").as_deref(), Some("0"));
        assert_eq!(arg("AAC", Quality::Small, "-b:a").as_deref(), Some("128k"));
        assert_eq!(arg("FLAC", Quality::Small, "-crf"), None);
        assert_eq!(arg("MKV", Quality::High, "-c:v").as_deref(), Some("libx264"));
    }
    #[test]
    fn convert_naming() {
        let p = convert_out_path(Path::new("/nonexistent/a/Sintel.mp4"), "MP4", None).unwrap();
        assert_eq!(p, Path::new("/nonexistent/a/Sintel (转换).mp4"));
        let p = convert_out_path(Path::new("/nonexistent/a/Sintel.mp4"), "ProRes 422", None).unwrap();
        assert_eq!(p, Path::new("/nonexistent/a/Sintel.mov"));
    }
    #[test]
    fn concat_check() {
        let v = |w: u32, fps: f64, a: bool| Probe { kind: "video".into(), vcodec: Some("h264".into()), width: Some(w), height: Some(360), fps: Some(fps), has_audio: a, acodec: a.then(|| "aac".into()), sample_rate: a.then_some(44100), channels: a.then_some(2), ..Default::default() };
        assert!(concat_compatible(&[v(640, 25.0, true), v(640, 25.0, true)]));
        assert!(!concat_compatible(&[v(640, 25.0, true), v(320, 25.0, true)]));
        assert!(!concat_compatible(&[v(640, 25.0, true), v(640, 30.0, true)]));
        assert!(!concat_compatible(&[v(640, 25.0, true), v(640, 25.0, false)]));
    }
    /// 宽高是单数的视频（853×480）：精确剪、转成 MOV 都要编得出来，画面裁成双数
    #[tokio::test]
    async fn odd_size_reencodes() {
        let d = std::env::temp_dir().join(format!("captae-odd-{}", crate::util::stamp()));
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("odd.mkv");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=161x91:rate=10:duration=2", "-c:v", "ffv1", "-pix_fmt", "yuv444p"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        if !made {
            eprintln!("没有 ffmpeg，跳过");
            return;
        }
        let tools = Toolbox::default();
        let cut = trim(&tools, &src, &TrimOpts { start: 0.5, end: 1.5, precise: true, ..Default::default() }, None, vec![], |_| {}).await.unwrap();
        let mov = convert(&tools, &src, "MOV", None, vec![], |_| {}).await.unwrap();
        let small = convert_with(&tools, &src, "MOV", None, &ConvertOpts { height: Some(45), ..Default::default() }, vec![], |_| {}).await.unwrap();
        assert_eq!(probe(&tools, &small).await.unwrap().height, Some(44), "要的高度是单数");
        for f in [cut, mov] {
            let i = probe(&tools, &f).await.unwrap();
            assert_eq!((i.width, i.height), (Some(160), Some(90)), "{}", f.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trim_labels() {
        assert_eq!(trim_label(0.0), "0.00");
        assert_eq!(trim_label(2.8), "0.02,8");
        assert_eq!(trim_label(83.4), "1.23,4");
        assert_eq!(trim_label(3723.0), "1.02.03");
    }
    /// 第三阶段 FIXES 第 15 项（主线程补充）：素材库里取消一个正在跑的转换（Tauri 的 task_cancel → cancel_task），
    /// ffmpeg 和它起的子进程都不能留下，没写完的文件也删掉（tasks::Partial）
    #[tokio::test]
    async fn cancel_conversion_leaves_no_ffmpeg() {
        use crate::tools::testkit;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let pidf = dir.path().join("ffmpeg.pid");
        // 假的 ffprobe：一个 10 秒的 H.264 视频；假的 ffmpeg：往输出文件写一点，再起一个子进程一直等
        let json = r#"{"streams":[{"codec_type":"video","codec_name":"h264","width":640,"height":360}],"format":{"duration":"10.0","size":"1000"}}"#;
        testkit::fake(&bin, "ffprobe", &format!("echo '{json}'"), &format!("Write-Output '{json}'"));
        let ff = testkit::fake(
            &bin,
            "ffmpeg",
            &format!("for a; do last=\"$a\"; done\necho partial > \"$last\"\n{}", testkit::sh_wait_child(&pidf)),
            &format!("[IO.File]::WriteAllText($args[-1], 'partial')\n{}", testkit::ps_wait_child(&pidf)),
        );
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = crate::Core::open(crate::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ffmpegPath": ff.display().to_string()})).unwrap();
        let src = dir.path().join("in.mov");
        std::fs::write(&src, b"x").unwrap();
        let out = convert_out_path(&src, "MP4", None).unwrap();
        let id = core.new_task_id();
        let (c2, tools, src2) = (core.clone(), core.toolbox(), src.clone());
        let run = tokio::spawn(async move {
            c2.run_task_as(id, "convert", "in.mov → MP4".into(), None, |_rep| async move {
                let p = convert(&tools, &src2, "MP4", None, vec![], |_| {}).await?;
                Ok(serde_json::json!({"path": p}))
            })
            .await
        });
        let pids = testkit::read_pids(&pidf).await;
        assert!(out.exists(), "转换开始写输出了");
        assert!(core.cancel_task(id));
        let r = tokio::time::timeout(std::time::Duration::from_secs(5), run).await.expect("取消要马上生效").unwrap();
        assert!(r.is_err());
        for pid in pids {
            assert!(testkit::gone(pid).await, "取消以后进程 {pid} 还在");
        }
        assert!(!out.exists(), "没写完的文件要删掉");
    }

    #[test]
    fn wave_peaks() {
        let raw: Vec<u8> = [0i16, 100, -200, 50, 16000, -8000, 0, 0].iter().flat_map(|x| x.to_le_bytes()).collect();
        let p = bucket_peaks(&raw, 4);
        assert_eq!(p.len(), 4);
        assert_eq!(p[2], 1.0);
        assert!((p[1] - 200.0 / 16000.0).abs() < 1e-4);
        assert_eq!(p[3], 0.0);
        assert_eq!(bucket_peaks(&[], 3), vec![0.0; 3]);
    }
}
