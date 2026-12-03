//! 简单剪辑给 Swift / Kotlin 的那一部分（1.0 第 4 阶段）：剪辑方案的样子、按字幕改方案的换算、时间轴小图的格子、
//! 手机本地素材的剪辑方案和逐句字幕。
//!
//! 按字幕删句子、只留几句、恢复这套换算只有核心库的 `edl.rs` 一份（桌面端的界面另有一份 TypeScript 的，靠 `edl_cases.json` 和它对齐）；
//! 这里只是把它包出去，手机端不再写第三份。测试里用同一组例子核对包出去以后没走样。
//! 电脑上的素材的方案经 `RemoteHub` 读写（`remote/edit.rs`），手机本地素材的存在手机自己的素材库里（核心库的 `edls` 表）。

use crate::{MobileCore, MobileError};
use captae_core::edl::{self, Edl, Line, Segment};
use captae_core::timeline;

/// 留下的一段：`[start, end)`，秒。`id` 只是界面上认它用的，同一份方案里不重复
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileSegment {
    pub id: u32,
    pub start: f64,
    pub end: f64,
}

/// 剪辑方案（`docs/DESIGN.md` 6.2）：`segments` 是留下的段，先后就是导出的先后，空的 = 还没标过（整条都在）；
/// `cut` 是按字幕删掉的那几句（记句子的开始秒），只用来在逐句列表里划掉、可以恢复；`pad` 是留下的句子前后各多留的秒数
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileEdl {
    pub segments: Vec<MobileSegment>,
    pub cut: Vec<f64>,
    pub pad: f64,
}

/// 一句字幕的起止（秒）。句子用开始秒认
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MobileLine {
    pub start: f64,
    pub end: f64,
}

/// 一句字幕
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileCue {
    /// 秒
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// 某条素材的逐句字幕：`lang` 是这一份的语言，`langs` 是有哪几种。没有逐句字幕时 `cues` 是空的
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CueSheet {
    pub lang: String,
    pub langs: Vec<String>,
    pub cues: Vec<MobileCue>,
}

impl From<&Edl> for MobileEdl {
    fn from(e: &Edl) -> Self {
        MobileEdl { segments: e.segments.iter().map(|s| MobileSegment { id: s.id, start: s.start, end: s.end }).collect(), cut: e.cut.clone(), pad: e.pad }
    }
}

impl MobileEdl {
    pub(crate) fn core(&self) -> Edl {
        Edl { v: edl::VERSION, segments: self.segments.iter().map(|s| Segment { id: s.id, start: s.start, end: s.end }).collect(), cut: self.cut.clone(), pad: self.pad }
    }
}

fn lines(all: &[MobileLine]) -> Vec<Line> {
    all.iter().map(|l| Line { start: l.start, end: l.end }).collect()
}

/// 没存过时的方案：没有段、没删句子、留白 0.3 秒
#[uniffi::export]
pub fn edl_default() -> MobileEdl {
    MobileEdl::from(&Edl::default())
}

/// 留下的一共多长（秒）；还没标过段时是 0（整条都在，界面按片长写）
#[uniffi::export]
pub fn edl_total(edl: MobileEdl) -> f64 {
    edl.core().total()
}

/// 删掉几句（`lines` 是要删的句子的开始秒，`all` 是这条素材全部的句子，按时间排）：从留下的段里减去句子自己的时间，回新的方案
#[uniffi::export]
pub fn edl_cut_lines(duration: f64, edl: MobileEdl, lines_to_cut: Vec<f64>, all: Vec<MobileLine>) -> MobileEdl {
    MobileEdl::from(&edl::cut_lines(duration, &edl.core(), &lines_to_cut, &lines(&all)))
}

/// 只留这几句：每句前后各多留 `pad` 秒，留白重叠的并成一段；其余的句子都记成删掉的
#[uniffi::export]
pub fn edl_keep_lines(duration: f64, edl: MobileEdl, lines_to_keep: Vec<f64>, all: Vec<MobileLine>) -> MobileEdl {
    MobileEdl::from(&edl::keep_lines(duration, &edl.core(), &lines_to_keep, &lines(&all)))
}

/// 恢复一句：把这一句自己的时间加回去，和挨着的段并起来
#[uniffi::export]
pub fn edl_restore_line(duration: f64, edl: MobileEdl, line: MobileLine) -> MobileEdl {
    MobileEdl::from(&edl::restore_line(duration, &edl.core(), Line { start: line.start, end: line.end }))
}

/// 无损时起点吸到哪：`t` 前面最近的关键帧（含正好落在上面的）；没有关键帧表、或者 `t` 比第一个还早，就是 `t` 自己
#[uniffi::export]
pub fn edl_snap_start(keys: Vec<f64>, t: f64) -> f64 {
    timeline::key_before(&keys, t)
}

/// 时间轴的一张小图：这一级里的第几张、取的是第几秒
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct FrameSlot {
    pub index: u64,
    pub time: f64,
}

/// `[from, to]` 这一段要 n 张小图时用哪一级、每一格是这一级里的第几张（和电脑端同一套分级，取过的左右挪、同一级里放大缩小都用得上）
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FramePlan {
    /// 这一级相邻两张隔多少毫秒
    pub tier_ms: u64,
    /// 照时间先后，n 个
    pub slots: Vec<FrameSlot>,
}

/// 时间轴胶片条的格子：`[from, to]` 均匀放 `count` 张（最多 40）。`duration` 是片长
#[uniffi::export]
pub fn frame_plan(from: f64, to: f64, count: u32, duration: f64) -> FramePlan {
    let n = (count as usize).clamp(1, timeline::MAX_FRAMES_AT);
    let dur = duration.max(0.0);
    let from = from.clamp(0.0, dur);
    let to = to.clamp(from, dur);
    let tier = timeline::tier_for(to - from, n);
    // 整个落在片尾以后的格子（片长不是这一级的整数倍时最后一格）退到片子里的最后一张
    let last = if dur > 0.0 { ((dur - 0.001).max(0.0) / tier).floor() as u64 } else { 0 };
    let slots = timeline::frame_slots(from, to, n, tier).into_iter().map(|i| i.min(last)).map(|i| FrameSlot { index: i, time: timeline::frame_time(i, tier, dur) }).collect();
    FramePlan { tier_ms: (tier * 1000.0).round() as u64, slots }
}

#[uniffi::export]
impl MobileCore {
    /// 手机本地这条素材的剪辑方案；没存过回默认的
    pub fn edl_get(&self, id: i64) -> Result<MobileEdl, MobileError> {
        Ok(MobileEdl::from(&edl::get(&self.core, id)?))
    }

    /// 存手机本地这条素材的剪辑方案（校验：段在片长以内、起点小于终点），回存下的那一份
    pub fn edl_set(&self, id: i64, edl: MobileEdl) -> Result<MobileEdl, MobileError> {
        Ok(MobileEdl::from(&edl::set(&self.core, id, edl.core())?))
    }

    /// 手机本地这条素材的逐句字幕（从电脑存到手机时跟着带过来的）。没有时 `cues` 是空的
    pub fn cues(&self, id: i64, lang: Option<String>) -> Result<CueSheet, MobileError> {
        let (l, cues) = self.core.lib.cues(id, lang.as_deref())?;
        let langs = self.core.lib.cue_langs(id)?.into_iter().map(|x| x.0).collect();
        Ok(CueSheet { lang: l, langs, cues: cues.into_iter().map(|c| MobileCue { start: c.start, end: c.end, text: c.text }).collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// 和核心库、桌面端界面共用的那组例子（`crates/captae-core/src/edl_cases.json`）：经绑定的类型走一遍，结果一样
    #[test]
    fn shared_cases_through_the_binding() {
        let all: Value = serde_json::from_str(include_str!("../../captae-core/src/edl_cases.json")).unwrap();
        let cases = all["cases"].as_array().unwrap();
        assert!(cases.len() >= 12);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let dur = c["dur"].as_f64().unwrap();
            let edl = MobileEdl::from(&serde_json::from_value::<Edl>(c["edl"].clone()).unwrap());
            let lines: Vec<MobileLine> = c["all"].as_array().unwrap().iter().map(|x| MobileLine { start: x[0].as_f64().unwrap(), end: x[1].as_f64().unwrap() }).collect();
            let picked: Vec<f64> = c["lines"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let got = match c["op"].as_str().unwrap() {
                "cut" => edl_cut_lines(dur, edl, picked, lines),
                "keep" => edl_keep_lines(dur, edl, picked, lines),
                "restore" => {
                    let line = *lines.iter().find(|l| l.start == picked[0]).unwrap();
                    edl_restore_line(dur, edl, line)
                }
                other => panic!("{name}：不认识的操作 {other}"),
            };
            let want: Vec<(f64, f64)> = c["want"]["segments"].as_array().unwrap().iter().map(|x| (x[0].as_f64().unwrap(), x[1].as_f64().unwrap())).collect();
            let segs: Vec<(f64, f64)> = got.segments.iter().map(|s| ((s.start * 1e6).round() / 1e6, (s.end * 1e6).round() / 1e6)).collect();
            assert_eq!(segs, want, "{name}：留下的段");
            let cut: Vec<f64> = c["want"]["cut"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            assert_eq!(got.cut, cut, "{name}：删掉的句子");
            assert_eq!(got.segments.iter().map(|s| s.id).collect::<Vec<_>>(), (1..=got.segments.len() as u32).collect::<Vec<_>>(), "{name}：编号从 1 排");
        }
    }

    #[test]
    fn frame_plan_matches_the_desktop_tiers() {
        // 全长 20 秒要 10 张：2 秒一级，第 0–9 张
        let p = frame_plan(0.0, 20.0, 10, 20.0);
        assert_eq!((p.tier_ms, p.slots.len()), (2000, 10));
        assert_eq!(p.slots.iter().map(|s| s.index).collect::<Vec<_>>(), (0..10).collect::<Vec<_>>());
        assert_eq!(p.slots[3].time, 7.0);
        // 往右挪一半：重叠的那几张是同一批
        let half = frame_plan(10.0, 20.0, 5, 20.0);
        assert_eq!((half.tier_ms, half.slots.iter().map(|s| s.index).collect::<Vec<_>>()), (2000, vec![5, 6, 7, 8, 9]));
        // 放大换一级
        assert_eq!(frame_plan(4.0, 8.0, 4, 20.0).tier_ms, 1000);
        // 片长不是这一级的整数倍：最后一格不指到片尾以后
        let odd = frame_plan(0.0, 19.0, 10, 19.0);
        assert!(odd.slots.iter().all(|s| (s.index as f64) * (odd.tier_ms as f64 / 1000.0) < 19.0), "{odd:?}");
        // 一次最多 40 张；范围收在片长以内
        assert_eq!(frame_plan(-5.0, 999.0, 400, 60.0).slots.len(), 40);
        assert_eq!(edl_snap_start(vec![0.0, 2.0, 4.0], 3.9), 2.0);
        assert_eq!(edl_snap_start(vec![], 3.9), 3.9);
        assert_eq!(edl_total(edl_default()), 0.0);
    }
}
