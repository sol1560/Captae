//! 时间轴要的数据（1.0 第 2 阶段）：关键帧的位置、某一段时间范围里的小图、整条声音的峰值。
//! 这里只管「怎么算、怎么取」，不碰素材库和缓存目录；按需生成、缓存、并发上限、取消在 `ops::edit` 里。
//!
//! 1.0 之前剪辑面板的胶片条是整段一次 10 帧（`ffmpeg::strip_frames`）、波形整段一次（`ffmpeg::peaks`），时间轴放大以后不够用：
//! - 小图按「相邻两张隔多少秒」分级（[`TIERS`]），每一级的小图落在固定的格子上，左右挪、同一级里放大缩小都用得上已经取过的；
//! - 波形先把整条声音算成每秒 [`PEAK_RATE`] 个峰值存下来（一小时 18 万个字节），要哪一段、要多少根都从它里面取，不再解码。

use crate::tools::{Tool, Toolbox};
use crate::tr;
use anyhow::{anyhow, bail, Result};
use std::path::Path;

/* ---------------- 关键帧 ---------------- */

/// 读出视频流里所有关键帧的时间（秒，从文件开头算，升序）。只读包头、不解码：
/// 一小时的片子几秒（要把文件从头到尾读一遍，快慢看磁盘），实测的数在 `docs/DESIGN.md` 6.2。
/// 时间减掉了文件自己的起始时间（有的文件不是从 0 开始）：ffmpeg 的 `-ss`、播放器的位置都是从文件开头算的
pub async fn probe_keyframes(tools: &Toolbox, src: &Path) -> Result<Vec<f64>> {
    let mut c = tools.command(Tool::Ffprobe)?;
    c.args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time,flags:format=start_time", "-of", "csv"]).arg(src);
    let out = crate::tools::run_ok(c).await.map_err(|e| anyhow!(tr!("读取关键帧失败：{err}", err = e)))?;
    Ok(parse_keyframes(&String::from_utf8_lossy(&out)))
}

/// ffprobe `-of csv` 的输出：`packet,<pts_time>,<flags>` 一行一个包（flags 里有 K 的是关键帧），最后一行 `format,<start_time>`
pub fn parse_keyframes(out: &str) -> Vec<f64> {
    let mut keys = vec![];
    let mut origin = 0.0;
    for l in out.lines() {
        let mut f = l.trim().split(',');
        match f.next() {
            Some("packet") => {
                let (t, flags) = (f.next().unwrap_or(""), f.next().unwrap_or(""));
                if flags.contains('K') {
                    if let Ok(t) = t.parse::<f64>() {
                        keys.push(t);
                    }
                }
            }
            Some("format") => origin = f.next().and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite()).unwrap_or(0.0),
            _ => {}
        }
    }
    let mut keys: Vec<f64> = keys.into_iter().map(|t| ((t - origin).max(0.0) * 1e6).round() / 1e6).collect();
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    keys
}

/// `t` 前面最近的关键帧（含正好落在上面的）；没有关键帧表、或者 `t` 比第一个还早，就是 `t` 自己
pub fn key_before(keys: &[f64], t: f64) -> f64 {
    let i = keys.partition_point(|k| *k <= t + 0.001);
    if i == 0 {
        t
    } else {
        keys[i - 1]
    }
}

/* ---------------- 小图 ---------------- */

/// 分级：相邻两张小图隔多少秒
pub const TIERS: [f64; 13] = [0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0];
/// 一次最多要多少张
pub const MAX_FRAMES_AT: usize = 40;
/// 隔得不小于这么多秒的级直接拿关键帧（不解码到那一帧，快很多）；再细的要准确的那一帧，不然相邻几张是同一个关键帧
const KEYFRAME_TIER: f64 = 10.0;

/// 这一段时间、要这么多张，用哪一级：不超过「每张占多少秒」的最大一级（再粗相邻两张就是同一张了）
pub fn tier_for(span: f64, n: usize) -> f64 {
    let per = span / n.max(1) as f64;
    TIERS.iter().rev().copied().find(|t| *t <= per).unwrap_or(TIERS[0])
}

/// `[from, to]` 均匀分成 n 格，每一格用这一级里的第几张（格子正中落在哪张上）
pub fn frame_slots(from: f64, to: f64, n: usize, tier: f64) -> Vec<u64> {
    let span = (to - from).max(0.0);
    (0..n).map(|i| ((from + span * (i as f64 + 0.5) / n as f64) / tier).floor().max(0.0) as u64).collect()
}

/// 这一级的第 idx 张取哪一秒：那一格的正中，不超过片尾前一点（最后一帧后面取不出画面）
pub fn frame_time(idx: u64, tier: f64, dur: f64) -> f64 {
    ((idx as f64 + 0.5) * tier).min((dur - 0.5).max(0.0)).max(0.0)
}

/// 取一张小图（高 120）写到 `out`。先写到旁边的临时文件、写完再改名：取到一半被结束时不会留下半张图被当成取好的
pub async fn grab_frame(tools: &Toolbox, src: &Path, t: f64, tier: f64, out: &Path) -> Result<()> {
    // 临时文件名每次不一样：同一张小图同时有两次在取时（快速拖时间轴，新的请求不等旧的那个 ffmpeg），
    // 原来两个进程写同一个 N.part.jpg，先完的改了名，后完的找不到自己的临时文件、被当成没取到
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = out.with_extension(format!("{}.part.jpg", SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-ss", &format!("{t:.3}")]);
    if tier >= KEYFRAME_TIER {
        c.arg("-noaccurate_seek");
    }
    c.arg("-i").arg(src).args(["-an", "-sn", "-frames:v", "1", "-vf", "scale=-2:120", "-q:v", "5"]).arg(&tmp);
    let r = crate::tools::run_ok(c).await;
    if r.is_ok() && tmp.exists() {
        tokio::fs::rename(&tmp, out).await?;
        return Ok(());
    }
    let _ = tokio::fs::remove_file(&tmp).await;
    r.map(|_| ()).and_then(|_| Err(anyhow!(tr!("没能从视频里取出画面"))))
}

/* ---------------- 波形 ---------------- */

/// 存下来的峰值一秒几个。时间轴最多放大到一屏 12 秒、150 根，一秒 12.5 根，50 个够分
pub const PEAK_RATE: u32 = 50;
/// 解码成多少赫兹再取峰值（和 `ffmpeg::peaks` 一样）
const PEAK_HZ: u32 = 4000;

/// 整条声音的峰值：每秒 [`PEAK_RATE`] 个，一个字节（0–255）。边解码边算，不把整条声音放进内存（一小时的原始数据有 28 MB）
pub async fn peaks_hi(tools: &Toolbox, src: &Path) -> Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut c = tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"]).arg(src).args(["-vn", "-sn", "-ac", "1", "-ar", &PEAK_HZ.to_string(), "-f", "s16le", "-"]);
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut p = crate::tools::spawn(&mut c).map_err(|e| crate::tools::spawn_failure("ffmpeg", &e))?;
    p.discard_stderr();
    let mut out = p.stdout.take().ok_or_else(|| anyhow!(tr!("读取声音失败")))?;
    let per = (PEAK_HZ / PEAK_RATE) as usize;
    let mut peaks = PeakFold::new(per);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = out.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        peaks.feed(&buf[..n]);
    }
    let st = p.wait().await?;
    let v = peaks.finish();
    if v.is_empty() || (!st.success() && v.len() < PEAK_RATE as usize) {
        bail!(tr!("读取声音失败"));
    }
    Ok(v)
}

/// 一段段喂进来的 s16le 单声道数据 → 每 `per` 个采样一个峰值
struct PeakFold {
    per: usize,
    out: Vec<u8>,
    max: u32,
    count: usize,
    /// 上一段剩下的半个采样
    odd: Option<u8>,
}

impl PeakFold {
    fn new(per: usize) -> Self {
        PeakFold { per: per.max(1), out: vec![], max: 0, count: 0, odd: None }
    }

    fn feed(&mut self, mut b: &[u8]) {
        if let Some(lo) = self.odd.take() {
            if let Some((hi, rest)) = b.split_first() {
                self.sample(i16::from_le_bytes([lo, *hi]));
                b = rest;
            } else {
                self.odd = Some(lo);
                return;
            }
        }
        let mut it = b.chunks_exact(2);
        for x in &mut it {
            self.sample(i16::from_le_bytes([x[0], x[1]]));
        }
        self.odd = it.remainder().first().copied();
    }

    fn sample(&mut self, x: i16) {
        self.max = self.max.max((x as i32).unsigned_abs());
        self.count += 1;
        if self.count == self.per {
            self.flush();
        }
    }

    fn flush(&mut self) {
        self.out.push((self.max >> 7).min(255) as u8);
        self.max = 0;
        self.count = 0;
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.flush();
        }
        self.out
    }
}

/// 从整条的峰值里取 `[from, to]` 这一段、分成 n 根：每根取它盖住的那几个里最大的，按整条的最大值归一化到 0..1
/// （按整条归一化，放大以后高低和全长时看到的是同一个比例）。超出声音长度的是 0
pub fn peaks_window(hi: &[u8], from: f64, to: f64, n: usize) -> Vec<f32> {
    let top = hi.iter().copied().max().unwrap_or(0) as f32;
    if top <= 0.0 || n == 0 {
        return vec![0.0; n];
    }
    let span = (to - from).max(0.0);
    let at = |k: usize| ((from + span * k as f64 / n as f64) * PEAK_RATE as f64).floor().max(0.0) as usize;
    (0..n)
        .map(|k| {
            let a = at(k).min(hi.len());
            let b = at(k + 1).max(a + 1).min(hi.len());
            hi[a..b.max(a)].iter().copied().max().unwrap_or(0) as f32 / top
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_from_ffprobe_csv() {
        let out = "packet,0.000000,K__\npacket,0.083333,___\npacket,0.041667,__D\npacket,2.000000,K__\npacket,N/A,K__\npacket,4.000000,KD_\nformat,0.000000\n";
        assert_eq!(parse_keyframes(out), [0.0, 2.0, 4.0]);
        // 文件不是从 0 开始的（TS、有的 MP4）：减掉起始时间
        let out = "packet,1.400000,K_\npacket,1.440000,__\npacket,3.400000,K_\nformat,1.400000\n";
        assert_eq!(parse_keyframes(out), [0.0, 2.0]);
        // 起始时间读不到：当成 0
        assert_eq!(parse_keyframes("packet,0.5,K_\nformat,N/A\n"), [0.5]);
        assert!(parse_keyframes("").is_empty());
    }

    #[test]
    fn nearest_keyframe_before() {
        let k = [0.0, 2.0, 4.0, 10.0];
        assert_eq!(key_before(&k, 3.9), 2.0);
        assert_eq!(key_before(&k, 4.0), 4.0);
        assert_eq!(key_before(&k, 3.9995), 4.0, "差不到一毫秒算落在上面");
        assert_eq!(key_before(&k, 99.0), 10.0);
        assert_eq!(key_before(&[2.0, 4.0], 1.0), 1.0, "比第一个关键帧还早");
        assert_eq!(key_before(&[], 7.5), 7.5);
    }

    #[test]
    fn tiers_and_slots() {
        // 一小时全长、12 张：每张 300 秒
        assert_eq!(tier_for(3600.0, 12), 300.0);
        // 14 分 48 秒全长：每张 74 秒，用 60 秒这一级
        assert_eq!(tier_for(888.0, 12), 60.0);
        // 放大到 12 秒：1 秒这一级；再短也不低于最细的一级
        assert_eq!(tier_for(12.0, 12), 1.0);
        assert_eq!(tier_for(3.0, 12), 0.5);
        assert_eq!(tier_for(1e6, 12), 3600.0);
        // 格子落在固定的位置上：往右挪半屏，重叠的那一半用的是同一批小图
        let a = frame_slots(0.0, 120.0, 12, 10.0);
        let b = frame_slots(60.0, 180.0, 12, 10.0);
        assert_eq!(a, (0..12).collect::<Vec<u64>>());
        assert_eq!(b[..6], a[6..]);
        // 一格里有两张时用正中的那张；比最细的一级还细时相邻几格是同一张
        assert_eq!(frame_slots(0.0, 3.0, 12, 0.5), [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
        // 取哪一秒：格子正中，不超过片尾
        assert_eq!(frame_time(0, 10.0, 100.0), 5.0);
        assert_eq!(frame_time(9, 10.0, 96.0), 95.0);
        assert_eq!(frame_time(9, 10.0, 95.2), 94.7);
        assert_eq!(frame_time(0, 10.0, 0.3), 0.0);
    }

    #[test]
    fn peaks_fold_and_window() {
        // 80 个采样一个峰值；数据分成奇数长度的几段喂进去也一样
        let mut raw = vec![];
        for k in 0..400i32 {
            let v: i16 = if k / 80 == 2 { 16384 } else { 256 * (k / 80) as i16 };
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let whole = {
            let mut f = PeakFold::new(80);
            f.feed(&raw);
            f.finish()
        };
        assert_eq!(whole, [0, 2, 128, 6, 8]);
        let mut f = PeakFold::new(80);
        for part in raw.chunks(37) {
            f.feed(part);
        }
        assert_eq!(f.finish(), whole);
        // 最响的地方不超过 255；不满一格的尾巴也算一个
        let mut f = PeakFold::new(80);
        f.feed(&i16::MIN.to_le_bytes());
        assert_eq!(f.finish(), [255]);
        // 取一段：5 个峰值是 0.1 秒；分成 5 根就是原样（按整条的最大值归一化）
        let w = peaks_window(&whole, 0.0, 0.1, 5);
        assert_eq!(w, [0.0, 2.0 / 128.0, 1.0, 6.0 / 128.0, 8.0 / 128.0]);
        // 根数比峰值少：每根取盖住的里面最大的
        assert_eq!(peaks_window(&whole, 0.0, 0.1, 1), [1.0]);
        // 只看后半段：还是按整条的最大值归一化，不会因为这一段安静就被拉高
        let w = peaks_window(&whole, 0.06, 0.1, 2);
        assert_eq!(w, [6.0 / 128.0, 8.0 / 128.0]);
        // 超出声音长度的、没有声音的：0
        assert_eq!(peaks_window(&whole, 1.0, 2.0, 3), [0.0, 0.0, 0.0]);
        assert_eq!(peaks_window(&[], 0.0, 1.0, 2), [0.0, 0.0]);
        assert_eq!(peaks_window(&[0, 0], 0.0, 1.0, 2), [0.0, 0.0]);
    }
}
