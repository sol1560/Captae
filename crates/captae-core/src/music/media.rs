//! 准备加进「音乐」的文件：只要音频（.m4a）或音乐视频（.m4v），封面图，认歌用的几段 WAV。都用附带的 ffmpeg。

use crate::ffmpeg::{self, Job};
use crate::tools::{run_ok, Tool, Toolbox};
use crate::tr;
use anyhow::{bail, Context, Result};
use std::path::Path;

/// AAC 编码器：macOS 上附带的 ffmpeg 有苹果的 `aac_at`（比 ffmpeg 自带的 `aac` 好），别的地方用 `aac`
async fn aac(tools: &Toolbox) -> &'static str {
    if cfg!(target_os = "macos") && has_encoder(tools, "aac_at").await {
        "aac_at"
    } else {
        "aac"
    }
}

pub async fn has_encoder(tools: &Toolbox, name: &str) -> bool {
    let Ok(mut c) = tools.command(Tool::Ffmpeg) else { return false };
    c.args(["-hide_banner", "-encoders"]);
    let Ok(out) = run_ok(c).await else { return false };
    String::from_utf8_lossy(&out).lines().any(|l| l.split_whitespace().nth(1) == Some(name))
}

fn arg(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// 只要音频：原来是 AAC 就直接换封装（不重新编码），别的编成 AAC 256k。`trim` 是剪掉前后多出来的部分以后留下的 `[开始, 结束)`（秒）
pub async fn audio(tools: &Toolbox, src: &Path, out: &Path, trim: Option<(f64, f64)>, on: impl FnMut(f64)) -> Result<()> {
    let p = ffmpeg::probe(tools, src).await?;
    if !p.has_audio {
        bail!(tr!("这个文件没有声音"));
    }
    let mut pre = vec![];
    let mut dur = p.duration;
    if let Some((a, b)) = trim {
        pre = arg(&["-ss", &format!("{a:.3}"), "-to", &format!("{b:.3}")]);
        dur = Some(b - a);
    }
    pre.extend(["-i".to_string(), src.display().to_string()]);
    let copy = p.acodec.as_deref() == Some("aac");
    let mut mid = arg(&["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"]);
    if copy {
        mid.extend(arg(&["-c:a", "copy"]));
    } else {
        mid.extend(arg(&["-c:a", aac(tools).await, "-b:a", "256k"]));
    }
    mid.extend(arg(&["-movflags", "+faststart", "-f", "ipod"]));
    let job = Job { tools, duration: dur, extra: vec![] };
    job.run(&pre, &mid, out, on).await.context(tr!("准备音频失败"))
}

/// 音乐视频：画面是 H.264 / HEVC、声音是 AAC 就只换封装成 .m4v，否则转成 H.264 + AAC（会用显卡编码，见 `ffmpeg::Job`）
pub async fn video(tools: &Toolbox, src: &Path, out: &Path, on: impl FnMut(f64)) -> Result<()> {
    let p = ffmpeg::probe(tools, src).await?;
    if p.kind != "video" {
        bail!(tr!("这个文件没有画面，只能加成音频"));
    }
    let vc = p.vcodec.as_deref().unwrap_or("");
    let ac = p.acodec.as_deref();
    let mut mid = arg(&["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"]);
    if matches!(vc, "h264" | "hevc") && matches!(ac, Some("aac") | None) {
        mid.extend(arg(&["-c", "copy"]));
        if vc == "hevc" {
            // Apple 只认 hvc1 这个标记的 HEVC
            mid.extend(arg(&["-tag:v", "hvc1"]));
        }
    } else {
        mid.extend(arg(&["-c:v", "libx264", "-crf", "20", "-preset", "medium", "-pix_fmt", "yuv420p", "-c:a", aac(tools).await, "-b:a", "256k"]));
    }
    mid.extend(arg(&["-movflags", "+faststart", "-f", "mp4"]));
    let job = Job { tools, duration: p.duration, extra: vec![] };
    let pre = ["-i".to_string(), src.display().to_string()];
    job.run(&pre, &mid, out, on).await.context(tr!("准备音乐视频失败"))
}

/// 封面：裁成正方形（取中间），边长最多 1400，存成 JPEG
pub async fn cover(tools: &Toolbox, src: &Path, out: &Path) -> Result<()> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"])
        .arg(src)
        .args(["-frames:v", "1", "-vf", "crop='min(iw,ih)':'min(iw,ih)',scale='min(1400,iw)':-2", "-q:v", "2", "-f", "image2", "-c:v", "mjpeg"])
        .arg(out);
    run_ok(c).await.context(tr!("封面做不出来"))?;
    Ok(())
}

/// 认歌用的一段：从 `at` 秒开始 `len` 秒，44.1kHz 单声道 float32 的 WAV（S1 验证过的格式）
pub async fn segment(tools: &Toolbox, src: &Path, at: f64, len: f64, out: &Path) -> Result<()> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-ss", &format!("{at:.3}"), "-t", &format!("{len:.3}"), "-i"])
        .arg(src)
        .args(["-vn", "-ac", "1", "-ar", "44100", "-c:a", "pcm_f32le", "-f", "wav"])
        .arg(out);
    run_ok(c).await?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 用 ffmpeg 现做测试用的文件；本机没有 ffmpeg 就跳过
    pub(crate) fn make(args: &[&str], out: &Path) -> bool {
        std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args)
            .arg(out)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    #[tokio::test]
    async fn audio_video_cover() {
        let tools = Toolbox::default();
        let d = tempfile::tempdir().unwrap();
        let (aac_src, opus_src, vid, vp9) = (d.path().join("a.m4a"), d.path().join("b.webm"), d.path().join("v.mp4"), d.path().join("v9.webm"));
        if !make(&["-f", "lavfi", "-i", "sine=f=440:d=20", "-c:a", "aac", "-metadata", "title=junk"], &aac_src) {
            return eprintln!("skip: 没有 ffmpeg");
        }
        assert!(make(&["-f", "lavfi", "-i", "sine=f=440:d=5", "-c:a", "libopus"], &opus_src) || make(&["-f", "lavfi", "-i", "sine=f=440:d=5", "-c:a", "libvorbis"], &opus_src));
        assert!(make(&["-f", "lavfi", "-i", "testsrc=d=3:size=320x240:r=25", "-f", "lavfi", "-i", "sine=d=3", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"], &vid));

        // AAC：直接换封装，剪掉前后
        let o1 = d.path().join("o1.m4a");
        audio(&tools, &aac_src, &o1, Some((3.0, 13.0)), |_| {}).await.unwrap();
        let p = ffmpeg::probe(&tools, &o1).await.unwrap();
        assert_eq!(p.acodec.as_deref(), Some("aac"));
        assert!((p.duration.unwrap() - 10.0).abs() < 0.2, "{:?}", p.duration);
        let tags = String::from_utf8(std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format_tags", "-of", "compact"]).arg(&o1).output().unwrap().stdout).unwrap();
        assert!(!tags.contains("junk"), "原来的标签不带过来：{tags}");
        // Opus：重新编码成 AAC
        let o2 = d.path().join("o2.m4a");
        audio(&tools, &opus_src, &o2, None, |_| {}).await.unwrap();
        assert_eq!(ffmpeg::probe(&tools, &o2).await.unwrap().acodec.as_deref(), Some("aac"));
        // 音乐视频：H.264 + AAC 直接换封装
        let o3 = d.path().join("o3.m4v");
        video(&tools, &vid, &o3, |_| {}).await.unwrap();
        let p3 = ffmpeg::probe(&tools, &o3).await.unwrap();
        assert_eq!((p3.vcodec.as_deref(), p3.acodec.as_deref()), (Some("h264"), Some("aac")));
        // VP9：转成 H.264
        if make(&["-f", "lavfi", "-i", "testsrc=d=2:size=320x240:r=25", "-f", "lavfi", "-i", "sine=d=2", "-c:v", "libvpx-vp9", "-c:a", "libopus", "-shortest"], &vp9) {
            let o4 = d.path().join("o4.m4v");
            video(&tools, &vp9, &o4, |_| {}).await.unwrap();
            assert_eq!(ffmpeg::probe(&tools, &o4).await.unwrap().vcodec.as_deref(), Some("h264"));
        }
        // 只有声音的不能加成音乐视频
        assert!(video(&tools, &aac_src, &d.path().join("x.m4v"), |_| {}).await.is_err());
        // 封面：裁成正方形
        let png = d.path().join("c.png");
        assert!(make(&["-f", "lavfi", "-i", "testsrc=size=640x360", "-frames:v", "1"], &png));
        let jpg = d.path().join("c.jpg");
        cover(&tools, &png, &jpg).await.unwrap();
        let pc = ffmpeg::probe(&tools, &jpg).await.unwrap();
        assert_eq!((pc.width, pc.height), (Some(360), Some(360)));
        // 认歌的一段
        let w = d.path().join("seg-0.wav");
        segment(&tools, &aac_src, 5.0, 12.0, &w).await.unwrap();
        let pw = ffmpeg::probe(&tools, &w).await.unwrap();
        assert_eq!((pw.sample_rate, pw.channels), (Some(44100), Some(1)));
    }
}
