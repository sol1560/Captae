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
    /// 拼成一条时每一段在成品里从第几秒开始。无损剪出来的每段比标的长一点（结尾多带几帧），几段加起来差得出半秒多，按 `ranges` 累加对不准
    pub starts: Vec<f64>,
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
    let mut ranges = ranges;
    let trim_opts = |r: &(f64, f64)| TrimOpts { start: r.0, end: r.1, mute: false, precise: !opts.lossless && has_video, scale_height: None, bitrate_kbps: None, replace_audio: None, seek_ahead: 0.0 };
    // 无损的视频：每段剪完核对起点是不是落在要的那个关键帧上（cut_on_key）
    let on_key = opts.lossless && has_video;
    let src_dur = info.duration;
    // 各段按长短分进度；拼接算最后的一成
    let share = if join { 0.9 } else { 1.0 };
    let before = |k: usize| ranges[..k].iter().map(|(a, b)| b - a).sum::<f64>();
    let dest = src.parent().map(Path::to_path_buf).unwrap_or_else(|| core.paths.movies.clone());

    // 每一段实际从哪开始（无损时核对出来的；一般就是 ranges 里的）
    let mut starts: Vec<f64> = vec![];
    // 同一个文件里上一段是 `-ss` 往后挪多少对上的（`cut`）：下一段先试它
    let mut hint = 0.0;
    if !join {
        // 各自导出（只有一段时也走这里）：直接剪到原文件旁边。剪好的先挂着，全部做完才留下
        let mut done: Vec<(PathBuf, Partial)> = vec![];
        for (k, r) in ranges.iter().enumerate() {
            on(Step { seg: k + 1, n, p: before(k) / secs * share });
            let (b, w) = (before(k), r.1 - r.0);
            let (p, from) = cut(&tools, src, &trim_opts(r), &dest, on_key.then_some(keys), src_dur, &mut hint, |x| on(Step { seg: k + 1, n, p: (b + w * x) / secs * share })).await?;
            starts.push(from);
            done.push((p.clone(), Partial::new(p)));
        }
        let mut files = vec![];
        for (p, guard) in done {
            guard.keep();
            files.push(p);
        }
        for (r, from) in ranges.iter_mut().zip(&starts) {
            r.0 = *from;
        }
        let secs = ranges.iter().map(|(a, b)| b - a).sum();
        return Ok(Exported { files, starts: vec![0.0; n], ranges, secs });
    }

    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("edl-{}", crate::util::stamp()));
    tokio::fs::create_dir_all(&work).await?;
    let _g = Scratch::new(&work);
    let mut parts = vec![];
    // 每一段在成品里从哪开始：concat 照前面几段文件的时长往后接
    let mut placed = vec![];
    let mut at = 0.0;
    for (k, r) in ranges.iter().enumerate() {
        on(Step { seg: k + 1, n, p: before(k) / secs * share });
        let (b, w) = (before(k), r.1 - r.0);
        // 一段一个子文件夹：两段的起止写成文件名一样时（差不到十分之一秒）不会互相顶掉
        let dir = work.join(format!("{k:04}"));
        tokio::fs::create_dir_all(&dir).await?;
        let (p, from) = cut(&tools, src, &trim_opts(r), &dir, on_key.then_some(keys), src_dur, &mut hint, |x| on(Step { seg: k + 1, n, p: (b + w * x) / secs * share })).await?;
        starts.push(from);
        placed.push(at);
        at += ffmpeg::probe(&tools, &p).await.ok().and_then(|x| x.duration).filter(|d| *d > 0.0).unwrap_or(r.1 - from);
        parts.push(p);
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
    for (r, from) in ranges.iter_mut().zip(&starts) {
        r.0 = *from;
    }
    let secs = ranges.iter().map(|(a, b)| b - a).sum();
    Ok(Exported { files: vec![out], ranges, starts: placed, secs })
}

/// 剪一段，回（文件，实际从哪一秒起）。`keys` 给了（无损的视频）、而且起点正好是其中一个关键帧时，剪完核对起点落没落在它上面。
///
/// 为什么要核对：直接复制画面时，起点落在哪个关键帧是 ffmpeg 按 `-ss` 自己找的，各种封装找法不一样
///（2026-12-08 拿 ffmpeg 8.0.1 和随包的 9.0.2 量的，关键帧在 3.333333 秒、前后两个在 0 和 6.667 秒；记录在维护者本机 `work/1.0/rc/fix/ss/`）：
/// - MP4：`-ss` 不早于关键帧就对（所以 `trim` 里往上取到毫秒；原来写成 3.333，一半的关键帧会退到前一个）；
/// - MKV、FLV、从 MKV 转封装来的 MOV：还要再往后挪 0.05–0.2 秒才落在这个关键帧上，不挪就退到前一个（开头多出一整个关键帧间隔）；
/// - TS：往后挪到 0.13 秒以上反而跳到**后一个**关键帧（开头少一截）。
/// 没有一个偏移哪里都对，所以挨个试（先不挪，再 0.06、0.25 秒；`hint` 是同一个文件上一段对上的那个，先试它），
/// 拿成品的时长和「从这个关键帧起该有多长」比，对上就用它。都没对上时用起点最近、而且不晚于它的那一次（宁可多带一点，不丢内容），照实报从哪起的。
/// 第一个关键帧前面没有可退的，不核对；成品读不出多长（没有 ffprobe）时也不核对，照剪出来的用
#[allow(clippy::too_many_arguments)]
async fn cut(tools: &crate::tools::Toolbox, src: &Path, o: &TrimOpts, dir: &Path, keys: Option<&[f64]>, src_dur: Option<f64>, hint: &mut f64, mut on: impl FnMut(f64)) -> Result<(PathBuf, f64)> {
    let at = keys.and_then(|keys| keys.iter().position(|k| (k - o.start).abs() < 0.0005).filter(|i| *i > 0).map(|i| (keys, i)));
    let Some((keys, i)) = at else {
        return Ok((ffmpeg::trim(tools, src, o, Some(dir), vec![], on).await?, o.start));
    };
    let end = src_dur.filter(|d| *d > o.start).map_or(o.end, |d| o.end.min(d));
    let around: Vec<f64> = [Some(i - 1), Some(i), Some(i + 1)].into_iter().flatten().filter_map(|j| keys.get(j).copied()).collect();
    const AHEAD: [f64; 3] = [0.0, 0.06, 0.25];
    let mut order = vec![*hint];
    order.extend(AHEAD.into_iter().filter(|a| a != hint));
    // 没对上的几次里最好的：（偏移，实际的起点）
    let mut best: Option<(f64, f64)> = None;
    for (n, ahead) in order.into_iter().enumerate() {
        let opts = TrimOpts { seek_ahead: ahead, ..o.clone() };
        // 进度只报第一遍的（重剪是照搬包，很快；不让进度条来回跳）
        let p = if n == 0 { ffmpeg::trim(tools, src, &opts, Some(dir), vec![], &mut on).await? } else { ffmpeg::trim(tools, src, &opts, Some(dir), vec![], |_| {}).await? };
        // 核对的这一会儿被取消、出错：这一份不留
        let guard = Partial::new(&p);
        let Some(got) = ffmpeg::probe(tools, &p).await.ok().and_then(|x| x.duration) else {
            guard.keep();
            return Ok((p, o.start));
        };
        // 照搬包的成品比标的长一点（结尾多带两三帧、声音按帧的边界切：0.1–0.3 秒），不会短；差出一个关键帧间隔就是起点落在了别的关键帧上。
        // 关键帧很密（间隔不到半秒）时分不出来，就当对上了：那时差的也不到半秒
        let off = |from: f64| got - (end - from);
        if off(o.start) > -0.15 && off(o.start) < 0.5 {
            guard.keep();
            *hint = ahead;
            return Ok((p, o.start));
        }
        let from = around.iter().copied().min_by(|a, b| off(*a).abs().total_cmp(&off(*b).abs())).unwrap_or(o.start);
        tracing::debug!("无损剪 {:.3} 秒起的一段：-ss 往后挪 {ahead} 秒时实际从 {from:.3} 秒起（成品 {got:.3} 秒），换一个偏移再试", o.start);
        drop(guard);
        let better = match best {
            None => true,
            // 不晚于要的起点的优先；同一边的取近的
            Some((_, b)) => (from <= o.start, -(from - o.start).abs()) > (b <= o.start, -(b - o.start).abs()),
        };
        if better {
            best = Some((ahead, from));
        }
    }
    let (ahead, from) = best.unwrap_or((0.0, o.start));
    tracing::info!("无损剪 {:.3} 秒起的一段：试过的偏移都没落在这个关键帧上，实际从 {from:.3} 秒起", o.start);
    Ok((ffmpeg::trim(tools, src, &TrimOpts { seek_ahead: ahead, ..o.clone() }, Some(dir), vec![], |_| {}).await?, from))
}
