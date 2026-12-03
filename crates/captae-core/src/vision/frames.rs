//! 抽帧：一条视频看哪几帧。
//!
//! 规则（`work/1.0/spikes/s2/RESULT.md` 第 4、9 节，照 S2 的 `scripts/extract_frames.py` 写的，命中率是在这套规则抽出来的帧上量的）：
//! - 每秒 4 帧、缩到 160 宽扫一遍，变化分数 ≥ 0.25 算换镜头（和 `ffmpeg::scan` 同一个思路；那个函数「发给 AI」在用，这里另写一份，不动它）。
//! - **每个镜头一帧**：换镜头以后 0.5 秒（避开转场）和镜头中点之间取靠前的；镜头不超过 30 秒、这两个时间又差了 1 秒以上时取中点（更有代表性）。
//! - **镜头超过 30 秒的每 30 秒补一帧**：只按镜头抽，屏幕录制、讲课、长镜头会漏，前 5 命中率从 93% 掉到 80%（S2 第 9 节）。
//! - 太黑太白的画面（黑场、闪白）换成同一个镜头里离得最近的正常画面，整个镜头都不正常就不要。
//! - **每条素材最多 [`MAX_FRAMES`] 帧**，多了按时间均匀挑。
//! - 图片素材一张图就是一帧。

use crate::tools::{Tool, Toolbox};
use anyhow::{anyhow, Result};
use std::path::Path;

/// 变化分数到这个数算一次换镜头（和 `ffmpeg.rs` 的 CUT 一样）
pub const CUT: f64 = 0.25;
/// 换镜头以后等这么久再截：避开转场、淡入淡出的半透明画面
pub const SETTLE: f64 = 0.5;
/// 镜头超过这么多秒，每隔这么多秒补一帧
pub const LONG: f64 = 30.0;
/// 挨得比这近的两次换镜头（闪、转场中间的几帧）并成一次
const MERGE: f64 = 0.75;
/// 比这短的镜头不要
const MIN_SHOT: f64 = 0.5;
/// 补的帧离镜头结尾不到这么多秒就不补了（下一个镜头马上就有自己的一帧）
const TAIL: f64 = 5.0;

/// 每条素材最多留多少帧。480 = 4 小时 × 每 30 秒一帧：4 小时以内的视频，不管它切了多少个镜头，
/// 均匀挑完以后至少还有 S2 量过命中率的那个密度（每 30 秒一帧）；再长的才会比它稀。
/// 成本上：一帧 772 字节的向量 + 一张 360p 的小图（约 20 KB），480 帧是 0.37 MB 向量、约 10 MB 小图；
/// 算向量 28 毫秒一帧，480 帧 13 秒（抽帧另算）。一部两小时、一千多个镜头的电影不设上限会有一两千帧，一条素材就占掉十万帧预算的 2%
pub const MAX_FRAMES: usize = 480;

/// 抽出来的小图多高（S2 的测试集就是 360p 的帧；它同时是搜索结果里显示的小图）
pub const THUMB_HEIGHT: u32 = 360;

/// 扫出来的一帧：时间、和上一帧比的变化分数、平均亮度
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub scene: f64,
    pub luma: f64,
}

/// 计划要抽的一帧
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    /// 第几秒
    pub t: f64,
    /// `shot` 每个镜头的那一帧 / `extra` 长镜头里补的
    pub kind: &'static str,
}

/// 太黑或太白的不要
fn usable(s: &Sample) -> bool {
    s.luma > 16.0 && s.luma < 240.0
}

/// 每秒 4 帧、缩到 160 宽扫一遍整条视频，记下每帧的变化分数和亮度。要解码整段视频：一小时的视频十几秒到一分钟
pub async fn scan(tools: &Toolbox, src: &Path) -> Result<Vec<Sample>> {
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
    let v = parse_scan(&String::from_utf8_lossy(&out.stdout));
    if v.is_empty() && !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("{}", err.lines().last().unwrap_or("ffmpeg").trim().to_string()));
    }
    Ok(v)
}

/// metadata=print 的输出：每帧一行 `frame:… pts_time:…`，下面跟着 `lavfi.scene_score=…`、`lavfi.signalstats.YAVG=…`
pub fn parse_scan(out: &str) -> Vec<Sample> {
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

/// 按规则定要抽哪几帧（还没套上限）。结果按时间排
pub fn plan(samples: &[Sample]) -> Vec<Shot> {
    let Some(last) = samples.last() else { return vec![] };
    let end = last.t + 0.25;
    // 镜头的分界：开头、每一次换镜头、结尾。挨得太近的并成一次
    let mut cuts = vec![0.0];
    for s in &samples[1..] {
        if s.scene >= CUT && s.t - cuts[cuts.len() - 1] >= MERGE {
            cuts.push(s.t);
        }
    }
    cuts.push(end);
    let mut out = vec![];
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b - a < MIN_SHOT {
            continue;
        }
        let mid = (a + b) / 2.0;
        // 开头那个镜头没有转场要避，取第 1 秒（片头常常从黑场淡入）
        let early = if a > 0.0 { (a + SETTLE).min(mid) } else { mid.min(1.0) };
        let first = if mid - early > 1.0 && b - a <= LONG { mid } else { early };
        let mut times = vec![(first, "shot")];
        let mut t = a + LONG;
        while t < b - TAIL {
            times.push((t, "extra"));
            t += LONG;
        }
        let seg: Vec<&Sample> = samples.iter().filter(|s| s.t >= a && s.t < b).collect();
        for (mut t, kind) in times {
            // 太黑太白的换成这个镜头里最近的正常画面
            let near = seg.iter().min_by(|x, y| (x.t - t).abs().total_cmp(&(y.t - t).abs()));
            if near.is_some_and(|n| !usable(n)) {
                match seg.iter().filter(|s| usable(s)).min_by(|x, y| (x.t - t).abs().total_cmp(&(y.t - t).abs())) {
                    Some(g) => t = g.t,
                    None => continue,
                }
            }
            out.push(Shot { t: (t * 100.0).round() / 100.0, kind });
        }
    }
    out.sort_by(|x, y| x.t.total_cmp(&y.t));
    out.dedup_by(|x, y| (x.t - y.t).abs() < 0.05);
    out
}

/// 套上限：超过 `max` 帧时按时间均匀挑 `max` 帧（头尾都留）
pub fn cap(mut shots: Vec<Shot>, max: usize) -> Vec<Shot> {
    if max == 0 {
        return vec![];
    }
    if shots.len() <= max {
        return shots;
    }
    if max == 1 {
        shots.truncate(1);
        return shots;
    }
    let n = shots.len();
    (0..max).map(|i| shots[(i * (n - 1) + (max - 1) / 2) / (max - 1)]).collect()
}

/// 扫不出东西（很短、没有视频流的时间戳）时的退路：知道时长就每 30 秒一帧，从第 1 秒（或中点）开始
pub fn fallback(duration: Option<f64>) -> Vec<Shot> {
    let d = duration.filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0);
    let mut out = vec![Shot { t: (d / 2.0).min(1.0), kind: "shot" }];
    let mut t = LONG;
    while t < d - TAIL {
        out.push(Shot { t, kind: "extra" });
        t += LONG;
    }
    out
}

/// 在第 `t` 秒截一帧存成 JPEG：360p 高、不改比例（`-ss` 放在 `-i` 前面，按关键帧定位再解码到那一帧，不用从头解）
pub async fn grab(tools: &Toolbox, src: &Path, t: f64, out: &Path) -> Result<()> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-ss", &format!("{t:.3}"), "-i"]).arg(src).args(["-an", "-sn", "-dn", "-frames:v", "1", "-vf", &format!("scale=-2:{THUMB_HEIGHT}"), "-q:v", "3"]).arg(out);
    run(c, out).await
}

/// 图片素材：转成一张 JPEG（最长边不超过 720，不放大；动图取第一帧）。webp、heic、avif 这些都先经过 ffmpeg，后面只用解 JPEG
pub async fn still(tools: &Toolbox, src: &Path, out: &Path) -> Result<()> {
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"]).arg(src).args(["-an", "-sn", "-dn", "-frames:v", "1", "-vf", "scale=w='min(720,iw)':h='min(720,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2", "-q:v", "3"]).arg(out);
    run(c, out).await
}

async fn run(mut c: tokio::process::Command, out: &Path) -> Result<()> {
    if let Some(d) = out.parent() {
        tokio::fs::create_dir_all(d).await?;
    }
    let r = crate::tools::output(&mut c).await?;
    if !r.status.success() || !tokio::fs::metadata(out).await.is_ok_and(|m| m.len() > 0) {
        let _ = tokio::fs::remove_file(out).await;
        let err = String::from_utf8_lossy(&r.stderr);
        return Err(anyhow!("{}", err.lines().last().unwrap_or("ffmpeg 没有截出画面").trim().to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每秒 4 帧的样本：`cuts` 是换镜头的时间，`dark` 是太黑的时间段
    fn samples(dur: f64, cuts: &[f64], dark: &[(f64, f64)]) -> Vec<Sample> {
        let n = (dur * 4.0) as usize;
        (0..n)
            .map(|i| {
                let t = i as f64 * 0.25;
                let cut = cuts.iter().any(|c| (c - t).abs() < 0.01);
                let d = dark.iter().any(|(a, b)| t >= *a && t < *b);
                Sample { t, scene: if cut { 0.6 } else { 0.01 }, luma: if d { 4.0 } else { 120.0 } }
            })
            .collect()
    }

    fn kinds(p: &[Shot]) -> (usize, usize) {
        (p.iter().filter(|s| s.kind == "shot").count(), p.iter().filter(|s| s.kind == "extra").count())
    }

    #[test]
    fn one_frame_per_shot() {
        // 20 秒，在 5、12 秒换镜头：三个镜头，各一帧，没有补的
        let p = plan(&samples(20.0, &[5.0, 12.0], &[]));
        assert_eq!(kinds(&p), (3, 0));
        // 第一个镜头 0–5：取第 1 秒和中点里靠前的，但中点比它晚 1 秒以上、镜头又不长 → 取中点 2.5
        assert_eq!(p[0].t, 2.5);
        // 5–12：换镜头后 0.5 秒是 5.5，中点 8.5，差 1 秒以上 → 中点
        assert_eq!(p[1].t, 8.5);
        // 12–20：中点 16
        assert_eq!(p[2].t, 16.0);
    }

    #[test]
    fn short_shots_take_the_settled_frame() {
        // 10–11.5 是个 1.5 秒的短镜头：换镜头后 0.5 秒（10.5）和中点（10.75）差不到 1 秒 → 取 10.5
        let p = plan(&samples(20.0, &[10.0, 11.5], &[]));
        assert_eq!(kinds(&p), (3, 0));
        assert_eq!(p[1].t, 10.5);
    }

    #[test]
    fn long_shots_get_an_extra_frame_every_30_seconds() {
        // 一个 100 秒的长镜头（屏幕录制、讲课）：镜头那一帧在第 1 秒，另外在 30、60、90 秒各补一帧
        let p = plan(&samples(100.0, &[], &[]));
        assert_eq!(kinds(&p), (1, 3));
        assert_eq!(p.iter().map(|s| s.t).collect::<Vec<_>>(), vec![1.0, 30.0, 60.0, 90.0]);
        // 离结尾不到 5 秒的那一帧不补：63 秒的镜头只补 30 一帧（60 离结尾 3 秒）
        let p = plan(&samples(63.0, &[], &[]));
        assert_eq!(p.iter().map(|s| s.t).collect::<Vec<_>>(), vec![1.0, 30.0]);
        // 长镜头前面有一个短镜头：补的帧从长镜头的起点算
        let p = plan(&samples(80.0, &[10.0], &[]));
        assert_eq!(p.iter().map(|s| (s.t, s.kind)).collect::<Vec<_>>(), vec![(5.0, "shot"), (10.5, "shot"), (40.0, "extra"), (70.0, "extra")]);
    }

    #[test]
    fn flashes_merge_and_dark_frames_are_replaced() {
        // 5.0、5.25、5.5 连着三帧都算换镜头（闪）：并成一次
        let p = plan(&samples(12.0, &[5.0, 5.25, 5.5], &[]));
        assert_eq!(kinds(&p), (2, 0));
        // 开头 2 秒是黑场：第一个镜头本该取第 1 秒，换成最近的正常画面（第 2 秒）
        let p = plan(&samples(3.0, &[], &[(0.0, 2.0)]));
        assert_eq!(p.iter().map(|s| s.t).collect::<Vec<_>>(), vec![2.0]);
        // 整个镜头都是黑的：不要
        let p = plan(&samples(10.0, &[4.0], &[(4.0, 10.0)]));
        assert_eq!(kinds(&p), (1, 0));
        assert!(plan(&[]).is_empty());
    }

    #[test]
    fn cap_picks_evenly_over_time() {
        let all: Vec<Shot> = (0..1000).map(|i| Shot { t: i as f64, kind: "shot" }).collect();
        let c = cap(all.clone(), MAX_FRAMES);
        assert_eq!(c.len(), 480);
        assert_eq!((c[0].t, c[479].t), (0.0, 999.0));
        // 均匀：相邻两帧隔 2 或 3 秒，没有重复的
        assert!(c.windows(2).all(|w| { let d = w[1].t - w[0].t; (2.0..=3.0).contains(&d) }));
        assert_eq!(cap(all[..10].to_vec(), 480).len(), 10);
        assert_eq!(cap(all.clone(), 1).len(), 1);
        assert!(cap(all, 0).is_empty());
    }

    #[test]
    fn fallback_when_the_scan_gives_nothing() {
        assert_eq!(fallback(None), vec![Shot { t: 0.0, kind: "shot" }]);
        assert_eq!(fallback(Some(0.8)).iter().map(|s| s.t).collect::<Vec<_>>(), vec![0.4]);
        assert_eq!(fallback(Some(70.0)).iter().map(|s| s.t).collect::<Vec<_>>(), vec![1.0, 30.0, 60.0]);
    }

    #[test]
    fn parses_ffmpeg_metadata_output() {
        let out = "frame:0    pts:0       pts_time:0\nlavfi.scene_score=0.000000\nlavfi.signalstats.YAVG=31.5\nframe:1    pts:1       pts_time:0.25\nlavfi.scene_score=0.412000\nlavfi.signalstats.YAVG=120\n";
        assert_eq!(parse_scan(out), vec![Sample { t: 0.0, scene: 0.0, luma: 31.5 }, Sample { t: 0.25, scene: 0.412, luma: 120.0 }]);
    }
}
