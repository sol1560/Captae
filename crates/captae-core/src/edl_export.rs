//! 按剪辑方案导出（1.0 第 2 阶段）：留下的每一段从原文件里剪出来，拼成一条或者各自一个文件。原文件不动。
//!
//! 两种切法 × 两种导出：
//! - **无损**：每段从起点前面最近的关键帧开始，`-c copy`，不重新编码（`ffmpeg::trim` 不开精确的那一档；起点先在这里换成关键帧的时间，
//!   这样实际从哪开始是定下来的，不看 ffmpeg 往前找到了哪）；
//! - **精确**：从标的那一帧开始，重新编码（`ffmpeg::trim` 精确的那一档，显卡加速和编不了时的回退都在 `ffmpeg::Job::run` 里）。
//! - **拼成一条**：各段先剪进 `<数据目录>/work/edl-…`（`tasks::Scratch`，做完、出错、取消都删），再接起来放到原文件旁边；
//! - **各自导出**：各段直接剪到原文件旁边。
//!
//! 取消、出错时不留东西：正在写的那个文件由 `ffmpeg::Job::run` 里的 `tasks::Partial` 删；这一次已经剪好的几段也挂着 `Partial`，
//! 全部做完才留下（各自导出到第 3 段时取消，前两段也删掉，不留下半套）。
//! 只留一段时就是现在的「剪辑」：直接调 `ffmpeg::trim`，文件名也一样。

use crate::edl::Segment;
use crate::ffmpeg::{self, Job, TrimOpts};
use crate::tasks::{Partial, Scratch};
use crate::{tr, Core};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// `task_export_edl` 的选项
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct ExportOpts {
    /// 无损（每段从最近的关键帧开始，不重新编码）；否则精确（重新编码）。只有声音的文件没有这个区别，一律直接复制
    pub lossless: bool,
    /// 拼成一条；否则每段各自一个文件
    pub join: bool,
    /// 只导出这一段（段的 id）
    pub only: Option<u32>,
}

impl Default for ExportOpts {
    fn default() -> Self {
        ExportOpts { lossless: true, join: true, only: None }
    }
}

/// 导出进行到哪：第几段（从 1 起）、共几段、整体进度 0..1。拼接那一步算在最后一段里
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub seg: usize,
    pub n: usize,
    pub p: f64,
}

/// 导出的结果
#[derive(Debug, Clone, Serialize)]
pub struct Exported {
    /// 写出来的文件：拼成一条时一个，各自导出时一段一个（照段的先后）
    pub files: Vec<PathBuf>,
    /// 每一段实际剪的范围（无损时起点是关键帧，可能比标的早一点）
    pub ranges: Vec<(f64, f64)>,
    /// 这些范围加起来多长（秒）
    pub secs: f64,
}

/// 每一段实际从哪剪到哪：无损的视频起点换成前面最近的关键帧
pub fn ranges(segs: &[Segment], lossless_video: bool, keys: &[f64]) -> Vec<(f64, f64)> {
    segs.iter().map(|s| (if lossless_video { crate::timeline::key_before(keys, s.start).min(s.start) } else { s.start }, s.end)).collect()
}

/// 把 `segs` 这几段（照给的先后）从 `src` 里导出来。`keys` 是关键帧表（无损时用，空的就交给 ffmpeg 自己往前找）
pub async fn export(core: &Core, src: &Path, segs: &[Segment], opts: &ExportOpts, keys: &[f64], mut on: impl FnMut(Step)) -> Result<Exported> {
    if segs.is_empty() {
        bail!(tr!("还没有标出要留的片段"));
    }
    let tools = core.toolbox();
    let info = ffmpeg::probe(&tools, src).await?;
    let has_video = info.width.is_some() && info.kind != "audio";
    let ranges = ranges(segs, opts.lossless && has_video, keys);
    let secs: f64 = ranges.iter().map(|(a, b)| b - a).sum();
    let n = ranges.len();
    let join = opts.join && n > 1;
    let trim_opts = |r: &(f64, f64)| TrimOpts { start: r.0, end: r.1, mute: false, precise: !opts.lossless && has_video, scale_height: None, bitrate_kbps: None, replace_audio: None };
    // 各段按长短分进度；拼接算最后的一成
    let share = if join { 0.9 } else { 1.0 };
    let before = |k: usize| ranges[..k].iter().map(|(a, b)| b - a).sum::<f64>();
    let dest = src.parent().map(Path::to_path_buf).unwrap_or_else(|| core.paths.movies.clone());

    if !join {
        // 各自导出（只有一段时也走这里）：直接剪到原文件旁边。剪好的先挂着，全部做完才留下
        let mut done: Vec<(PathBuf, Partial)> = vec![];
        for (k, r) in ranges.iter().enumerate() {
            on(Step { seg: k + 1, n, p: before(k) / secs * share });
            let (b, w) = (before(k), r.1 - r.0);
            let p = ffmpeg::trim(&tools, src, &trim_opts(r), Some(&dest), vec![], |x| on(Step { seg: k + 1, n, p: (b + w * x) / secs * share })).await?;
            done.push((p.clone(), Partial::new(p)));
        }
        let mut files = vec![];
        for (p, guard) in done {
            guard.keep();
            files.push(p);
        }
        return Ok(Exported { files, ranges, secs });
    }

    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("edl-{}", crate::util::now_ms()));
    tokio::fs::create_dir_all(&work).await?;
    let _g = Scratch::new(&work);
    let mut parts = vec![];
    for (k, r) in ranges.iter().enumerate() {
        on(Step { seg: k + 1, n, p: before(k) / secs * share });
        let (b, w) = (before(k), r.1 - r.0);
        // 一段一个子文件夹：两段的起止写成文件名一样时（差不到十分之一秒）不会互相顶掉
        let dir = work.join(format!("{k:04}"));
        tokio::fs::create_dir_all(&dir).await?;
        parts.push(ffmpeg::trim(&tools, src, &trim_opts(r), Some(&dir), vec![], |x| on(Step { seg: k + 1, n, p: (b + w * x) / secs * share })).await?);
    }
    let ext = parts[0].extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| "mp4".into());
    // 精确剪时有的段是显卡编的、有的退回了普通编码：参数集不一样，直接接起来后面几段会花，交给 ffmpeg::concat（它会发现不一样、重新编码）
    let mixed = if !opts.lossless && has_video {
        let mut enc = vec![];
        for p in &parts {
            enc.push(ffmpeg::probe(&tools, p).await?.encoder);
        }
        enc.windows(2).any(|w| w[0] != w[1])
    } else {
        false
    };
    let suffix = format!(" {}", tr!("(剪辑)§按剪辑方案导出、几段拼成一条的文件名后缀：「Sintel (剪辑).mp4」"));
    let out = if mixed {
        let got = ffmpeg::concat(&tools, &parts, Some(&dest), |x| on(Step { seg: n, n, p: share + (1.0 - share) * x })).await?;
        // concat 是按第一段的文件名起名的（「片子 0.01,3-0.03 (拼接).mp4」，看着像只有第一段）：换成这次导出该叫的名字
        let ext = got.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| "mp4".into());
        let want = ffmpeg::out_path(src, Some(&dest), &suffix, &ext);
        match tokio::fs::rename(&got, &want).await {
            Ok(()) => want,
            Err(_) => got,
        }
    } else {
        let out = ffmpeg::out_path(src, Some(&dest), &suffix, &ext);
        let list = work.join("list.txt");
        let body: String = parts.iter().map(|f| format!("file '{}'\n", f.display().to_string().replace('\'', "'\\''"))).collect();
        tokio::fs::write(&list, body).await?;
        let mut mid: Vec<String> = ["-map", "0", "-c", "copy"].map(String::from).to_vec();
        if matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "m4a") {
            mid.extend(["-movflags", "+faststart"].map(String::from));
        }
        let pre: Vec<String> = ["-f", "concat", "-safe", "0", "-i"].iter().map(|s| s.to_string()).chain([list.display().to_string()]).collect();
        Job { tools: &tools, duration: Some(secs), extra: vec![] }.run(&pre, &mid, &out, |x| on(Step { seg: n, n, p: share + (1.0 - share) * x })).await?;
        out
    };
    Ok(Exported { files: vec![out], ranges, secs })
}
