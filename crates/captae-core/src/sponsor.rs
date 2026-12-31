//! 去掉赞助片段（2026-12-30，用户要的）：YouTube 视频里的口播广告、自我推广这些，按 SponsorBlock 上观众标的时间剪掉。
//!
//! - **数据**：SponsorBlock（<https://sponsor.ajay.app>，数据按 CC BY-NC-SA 4.0 提供）。照它建议的隐私写法查：
//!   只把视频编号 SHA-256 的前 4 位发过去，回来的是这一批视频的标注，在本机挑出要的那一个，它不知道下的是哪个视频。
//! - **剪**：整个下完再剪，不重新编码（`edl_export`）。留下的每一段只能从关键帧开始，所以赞助片段的结尾往前收到最近的关键帧：
//!   可能剩几秒没剪干净，不会多剪掉正片。
//! - **字幕**：网站字幕是原来那条视频的时间，剪过的素材按 [`Cuts`] 挪到剪完以后的时间（`Cuts::cues`）。`Cuts` 存在素材库的
//!   `asset_cache`（键 [`KEY`]）。
//!
//! 只做 YouTube。查不到、连不上、剪不了时整个保存并说明，不让下好的视频白下。

use crate::edl::Segment;
use crate::subtitle::Cue;
use crate::{edl_export, ffmpeg, timeline, tr, Core};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// 能去掉的几种（SponsorBlock 的 category）。设置里勾哪几种，默认只有第一种
pub const KINDS: [&str; 6] = ["sponsor", "selfpromo", "interaction", "intro", "outro", "music_offtopic"];
/// `asset_cache` 里的键
pub const KEY: &str = "sponsor_cuts";
/// 数据服务的地址。自己搭了镜像的、测试时用环境变量换
const API: &str = "https://sponsor.ajay.app";
/// 回来的标注最多多大（一批正常几十 KB）
const MAX_BODY: usize = 8 * 1024 * 1024;
/// 收到关键帧以后短于这么多秒的不剪：接缝比片段本身还显眼
const MIN_CUT: f64 = 1.0;
/// 两段赞助中间、开头、结尾剩下不到这么长的一小截一起去掉（秒）
const MIN_KEEP: f64 = 1.0;

/// 一段标注（原视频的时间，秒）
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub start: f64,
    pub end: f64,
}

/// 一条剪过的素材：原来多长、留下了原视频的哪几段。`keep` 只有一段、就是整条时，是查到了标注但是都太短、没剪
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cuts {
    /// 原视频的时长
    pub dur: f64,
    /// 留下的几段（原视频的时间，按先后）
    pub keep: Vec<(f64, f64)>,
    /// 这几段在剪完的文件里各从第几秒开始（导出时量的，每段会多带几帧）。空的就一段接一段算
    #[serde(default)]
    pub starts: Vec<f64>,
    /// 去掉的是哪几种：设置里换了种类以后，以前剪的不当成同一条
    pub kinds: Vec<String>,
}

impl Cuts {
    /// 一共去掉了多少秒
    pub fn removed(&self) -> f64 {
        (self.dur - self.keep.iter().map(|(a, b)| b - a).sum::<f64>()).max(0.0)
    }

    /// 去掉了几处
    pub fn count(&self) -> usize {
        let mut n = 0;
        let mut at = 0.0;
        for (a, b) in &self.keep {
            n += usize::from(a - at > 0.05);
            at = *b;
        }
        n + usize::from(self.dur - at > 0.05)
    }

    /// 原视频的某一秒，在剪完以后是第几秒。落在剪掉的那几段里的，算接缝那一刻（章节的开始、结束这样挪；挪完开始和结束一样的就是整个剪掉了）
    pub fn at(&self, t: f64) -> f64 {
        let mut to = 0.0;
        for ((a, b), s) in self.keep.iter().zip(self.placed()) {
            if t <= *b {
                return s + (t - a).max(0.0);
            }
            to = s + b - a;
        }
        to
    }

    /// 每一段在剪完的文件里从哪开始
    fn placed(&self) -> Vec<f64> {
        if self.starts.len() == self.keep.len() {
            return self.starts.clone();
        }
        let mut at = 0.0;
        let next = |(a, b): &(f64, f64)| {
            let s = at;
            at += b - a;
            s
        };
        self.keep.iter().map(next).collect()
    }

    /// 原视频时间的字幕挪到剪完以后的时间。去掉的那几段里的句子不要；跨在接缝上的归重叠多的那一边
    pub fn cues(&self, cues: &[Cue]) -> Vec<Cue> {
        let mut out = vec![];
        let placed = self.placed();
        for c in cues {
            let mut best: Option<(f64, Cue)> = None;
            for ((a, b), at) in self.keep.iter().zip(&placed) {
                let (s, e) = (c.start.max(*a), c.end.min(*b));
                let over = e - s;
                if over > best.as_ref().map_or(0.0, |x| x.0) {
                    best = Some((over, Cue { start: at + s - a, end: at + e - a, text: c.text.clone() }));
                }
            }
            // 只沾到一点边的是赞助里的那一句
            if let Some((over, cue)) = best {
                if over >= 0.3 || over >= (c.end - c.start) * 0.5 {
                    out.push(cue);
                }
            }
        }
        out
    }
}

/// 这条素材剪过没有（没剪过、读不出都是 None）
pub fn of(core: &Core, asset_id: i64) -> Option<Cuts> {
    let (v, _) = core.lib.cache_get(asset_id, KEY).ok()??;
    serde_json::from_str(&v).ok()
}

/// 跟着素材记下剪了哪些；没剪的清掉以前记的（同一个文件名重新下了完整的）。
/// 记不下来只写日志：视频已经好了，不因为这个算失败
pub fn remember(core: &Core, asset_id: i64, cuts: Option<&Cuts>) {
    if cuts.is_none() && of(core, asset_id).is_none() {
        return;
    }
    let v = serde_json::to_string(&cuts).unwrap_or_default();
    if let Err(e) = core.lib.cache_set(asset_id, KEY, &v) {
        tracing::warn!("去掉的赞助片段没记下来（素材 {asset_id}）：{e:#}");
    }
}

/// 网站字幕放到这条素材上：剪过赞助片段的挪好时间，别的原样
pub fn fit_cues(core: &Core, asset_id: i64, cues: Vec<Cue>) -> Vec<Cue> {
    match of(core, asset_id) {
        Some(c) => c.cues(&cues),
        None => cues,
    }
}

/// 设置里勾的几种：只留认得的，去重、排好
pub fn kinds(want: &[String]) -> Vec<String> {
    KINDS.iter().filter(|k| want.iter().any(|w| w == *k)).map(|k| k.to_string()).collect()
}

fn api() -> String {
    std::env::var("CAPTAE_SPONSORBLOCK_API").ok().filter(|s| s.starts_with("http")).unwrap_or_else(|| API.into()).trim_end_matches('/').to_string()
}

/// 查一个 YouTube 视频的标注：合并好、按先后。没人标过是空的
pub async fn lookup(http: &reqwest::Client, id: &str, dur: Option<f64>, kinds: &[String]) -> Result<Vec<Mark>> {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(id.as_bytes());
    let mut url = url::Url::parse(&format!("{}/api/skipSegments/{:02x}{:02x}", api(), hash[0], hash[1]))?;
    url.query_pairs_mut().append_pair("service", "YouTube").append_pair("actionTypes", r#"["skip"]"#).append_pair("categories", &serde_json::to_string(kinds)?);
    let get = || async {
        let mut r = http.get(url.clone()).timeout(Duration::from_secs(10)).send().await?;
        // 这一批视频都没人标过
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(Value::Null);
        }
        if !r.status().is_success() {
            bail!("HTTP {}", r.status().as_u16());
        }
        let mut body = vec![];
        while let Some(b) = r.chunk().await? {
            body.extend_from_slice(&b);
            if body.len() > MAX_BODY {
                bail!("response too large");
            }
        }
        Ok::<Value, anyhow::Error>(serde_json::from_slice(&body)?)
    };
    let v = match get().await {
        Ok(v) => v,
        Err(e) => {
            tracing::info!("SponsorBlock 没查到，再试一次：{e:#}");
            tokio::time::sleep(Duration::from_secs(1)).await;
            get().await?
        }
    };
    Ok(marks(&v, id, dur, kinds))
}

/// 从回来的一批里挑出这个视频的，去掉对不上的，合并
pub fn marks(v: &Value, id: &str, dur: Option<f64>, kinds: &[String]) -> Vec<Mark> {
    let mut out: Vec<Mark> = vec![];
    let of_id = v.as_array().into_iter().flatten().filter(|x| x["videoID"] == id);
    for s in of_id.flat_map(|x| x["segments"].as_array().into_iter().flatten()) {
        if s["actionType"] != "skip" || !s["category"].as_str().is_some_and(|c| kinds.iter().any(|k| k == c)) {
            continue;
        }
        let (Some(mut a), Some(mut b)) = (s["segment"][0].as_f64(), s["segment"][1].as_f64()) else { continue };
        if !(a.is_finite() && b.is_finite()) || a < 0.0 {
            continue;
        }
        if let Some(d) = dur {
            // 标的时候视频多长：和现在差得多，说明视频后来换过、剪过，时间对不上了（和 yt-dlp 的规矩一样）。0 是没记
            let was = s["videoDuration"].as_f64().filter(|x| *x > 0.0).unwrap_or(d);
            let diff = (d - was).abs();
            if !(diff < 1.0 || (diff < 5.0 && diff / (b - a).max(0.001) < 0.05)) {
                continue;
            }
            b = b.min(d);
        }
        if a < MIN_KEEP {
            a = 0.0;
        }
        if b > a {
            out.push(Mark { start: a, end: b });
        }
    }
    merge(out)
}

fn merge(mut v: Vec<Mark>) -> Vec<Mark> {
    v.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut out: Vec<Mark> = vec![];
    for m in v {
        match out.last_mut() {
            Some(l) if m.start - l.end < MIN_KEEP => l.end = l.end.max(m.end),
            _ => out.push(m),
        }
    }
    out
}

/// 要留下的几段。`keys` 是关键帧（只有声音的给空的，哪里都能剪）：赞助的结尾往前收到关键帧，收完太短的不剪
pub fn keep(marks: &[Mark], dur: f64, keys: &[f64]) -> Vec<(f64, f64)> {
    let mut out = vec![];
    let mut at = 0.0;
    for m in marks {
        if m.start >= dur {
            break;
        }
        let end = if dur - m.end < MIN_KEEP {
            dur
        } else if keys.is_empty() {
            m.end
        } else {
            timeline::key_before(keys, m.end).min(m.end)
        };
        if end - m.start < MIN_CUT {
            continue;
        }
        if m.start - at > 0.01 {
            out.push((at, m.start));
        }
        at = end;
    }
    if dur - at > 0.01 {
        out.push((at, dur));
    }
    out
}

/// 把下好的 `full` 里的赞助片段剪掉，剪完还叫原来的名字。回剪了哪些；都太短时不动文件，`keep` 是整条。
/// 出错时 `full` 还是完整的那个。`page`：网站说这个视频多长，和文件对不上时标注的时间也对不上，不剪
pub async fn cut(core: &Core, full: &Path, page: Option<f64>, marks: &[Mark], kinds: &[String], mut on: impl FnMut(f64)) -> Result<Cuts> {
    let tools = core.toolbox();
    let info = ffmpeg::probe(&tools, full).await?;
    let dur = info.duration.filter(|d| *d > 0.0).ok_or_else(|| anyhow!(tr!("读不出这个文件有多长")))?;
    if page.is_some_and(|p| p > 0.0 && (p - dur).abs() > 3.0) {
        bail!(tr!("文件和网站上的视频不一样长"));
    }
    let video = info.width.is_some() && info.kind != "audio";
    let keys = if video { timeline::probe_keyframes(&tools, full).await? } else { vec![] };
    if video && keys.is_empty() {
        bail!(tr!("读不出关键帧"));
    }
    let keep = keep(marks, dur, &keys);
    let mut cuts = Cuts { dur, keep, starts: vec![], kinds: kinds.to_vec() };
    if cuts.keep.is_empty() {
        bail!(tr!("标注说整个视频都是要去掉的"));
    }
    if cuts.count() == 0 {
        return Ok(cuts);
    }
    let segs: Vec<Segment> = cuts.keep.iter().enumerate().map(|(i, (a, b))| Segment { id: i as u32, start: *a, end: *b }).collect();
    let got = edl_export::export(core, full, &segs, &edl_export::ExportOpts::default(), &keys, |s| on(s.p)).await?;
    let part = got.files.into_iter().next().ok_or_else(|| anyhow!("no output"))?;
    let guard = crate::tasks::Partial::new(&part);
    // 实际从哪开始以导出时核对过的为准（个别封装会退到前一个关键帧）
    cuts.keep = got.ranges;
    cuts.starts = got.starts;
    if cuts.keep.windows(2).any(|w| w[1].0 < w[0].1) {
        // 退过了头，接起来会把前面的内容又放一遍
        bail!(tr!("读不出关键帧"));
    }
    replace(&part, full).await?;
    guard.keep();
    Ok(cuts)
}

/// 用剪好的换掉原来的。Windows 上改名不能盖住已有的文件时先删再改
async fn replace(part: &Path, full: &Path) -> Result<()> {
    if tokio::fs::rename(part, full).await.is_err() {
        tokio::fs::remove_file(full).await?;
        tokio::fs::rename(part, full).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(a: f64, b: f64) -> Mark {
        Mark { start: a, end: b }
    }
    fn k(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn picks_this_video_and_drops_stale_marks() {
        let seg = |cat: &str, act: &str, a: f64, b: f64, d: f64| json!({"category": cat, "actionType": act, "segment": [a, b], "videoDuration": d});
        let v = json!([
            {"videoID": "other", "segments": [seg("sponsor", "skip", 0.0, 50.0, 600.0)]},
            {"videoID": "me", "segments": [
                seg("sponsor", "skip", 100.0, 160.0, 600.2),
                seg("sponsor", "skip", 160.4, 170.0, 0.0),
                seg("sponsor", "full", 0.0, 0.0, 600.0),
                seg("sponsor", "skip", 300.0, 330.0, 480.0),
                seg("intro", "skip", 0.4, 12.0, 600.0),
                seg("sponsor", "skip", 580.0, 640.0, 600.0),
            ]},
        ]);
        assert_eq!(marks(&v, "me", Some(600.0), &k(&["sponsor"])), vec![m(100.0, 170.0), m(580.0, 600.0)], "挨着的合并、换过视频的不要、超过片长的收回来");
        assert_eq!(marks(&v, "me", Some(600.0), &k(&["intro"])), vec![m(0.0, 12.0)], "开头差零点几秒算从头");
        assert!(marks(&v, "nobody", Some(600.0), &k(&["sponsor"])).is_empty() && marks(&Value::Null, "me", None, &k(&["sponsor"])).is_empty());
        assert_eq!(kinds(&k(&["outro", "bogus", "sponsor", "sponsor"])), k(&["sponsor", "outro"]));
    }

    #[test]
    fn keeps_whole_seconds_of_the_real_video() {
        let keys: Vec<f64> = (0..20).map(|i| i as f64 * 5.0).collect();
        // 结尾 32 收到 30：留下的从关键帧开始，不会多剪
        assert_eq!(keep(&[m(12.0, 32.0)], 100.0, &keys), vec![(0.0, 12.0), (30.0, 100.0)]);
        // 夹在两个关键帧中间的剪不了，不能把前面的内容又放一遍
        assert_eq!(keep(&[m(11.0, 14.0)], 100.0, &keys), vec![(0.0, 100.0)]);
        // 开头、结尾
        assert_eq!(keep(&[m(0.0, 10.0), m(80.0, 99.5)], 100.0, &keys), vec![(10.0, 80.0)]);
        // 只有声音：哪里都能剪
        assert_eq!(keep(&[m(11.0, 14.0)], 100.0, &[]), vec![(0.0, 11.0), (14.0, 100.0)]);
        assert!(keep(&[m(0.0, 100.0)], 100.0, &keys).is_empty());
    }

    #[test]
    fn cues_follow_the_cut() {
        let c = Cuts { dur: 100.0, keep: vec![(0.0, 10.0), (30.0, 60.0), (70.0, 100.0)], starts: vec![], kinds: k(&["sponsor"]) };
        assert_eq!((c.removed(), c.count()), (30.0, 2));
        assert_eq!([5.0, 20.0, 30.0, 45.0, 65.0, 100.0, 200.0].map(|t| c.at(t)), [5.0, 10.0, 10.0, 25.0, 40.0, 70.0, 70.0]);
        let q = |a: f64, b: f64, t: &str| Cue { start: a, end: b, text: t.into() };
        let got = c.cues(&[q(1.0, 3.0, "前"), q(9.9, 14.0, "赞助开头"), q(15.0, 20.0, "赞助"), q(29.0, 33.0, "回来"), q(75.0, 80.0, "后")]);
        assert_eq!(got, vec![q(1.0, 3.0, "前"), q(10.0, 13.0, "回来"), q(45.0, 50.0, "后")]);
        // 每段多带了几帧：照实际接上的地方算
        let late = Cuts { starts: vec![0.0, 10.25, 40.5], ..c.clone() };
        assert_eq!([5.0, 20.0, 30.0, 45.0, 65.0, 100.0].map(|t| late.at(t)), [5.0, 10.25, 10.25, 25.25, 40.5, 70.5], "剪掉的那几段里的算下一段开始的那一刻");
        assert_eq!(late.cues(&[q(75.0, 80.0, "后")]), vec![q(45.5, 50.5, "后")]);
        let whole = Cuts { dur: 100.0, keep: vec![(0.0, 100.0)], starts: vec![], kinds: vec![] };
        assert_eq!((whole.removed(), whole.count()), (0.0, 0));
        assert_eq!(Cuts { dur: 100.0, keep: vec![(10.0, 90.0)], starts: vec![], kinds: vec![] }.count(), 2);
    }
}
