//! 剪辑方案（EDL，1.0 第 2 阶段）：一条素材「留下哪几段、按什么顺序」，存在素材库里（`edls` 表，素材删了跟着删），不动原文件。
//! 桌面端、以后的网页版和 iPad 读写的是同一份，结构带版本号，写在 `docs/DESIGN.md` 6.2。
//!
//! 这里有三样东西：
//! - 结构和校验（[`Edl`]、[`Edl::checked`]）：写进素材库之前、导出之前都过一遍；
//! - 按字幕改方案的换算（[`cut_lines`]、[`keep_lines`]、[`restore_line`]）：删句子就是从留下的段里减去句子自己的时间。
//!   界面（`apps/desktop/src/pages/library/player/edl.ts`）照同一个规则算，两边用同一组例子核对（`edl_cases.json`）；
//! - 读写（[`get`]、[`set`]）。导出在 `edl_export.rs`。
//!
//! 交互参考了 LosslessCut（标很多段、无损时从关键帧开始）和 Descript（按句子删），没有用它们的代码。

use crate::{tr, Core};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

/// 结构的版本号。以后加字段不用动它（旧版会原样丢掉不认识的字段）；改了已有字段的意思才加一
pub const VERSION: u32 = 1;
/// 一份方案最多多少段（按字幕删句子，一小时的片子几百句是常事）
pub const MAX_SEGMENTS: usize = 2000;
/// 「按字幕删掉的句子」最多记多少句
pub const MAX_CUT: usize = 20_000;
/// 留白最多几秒（界面上能选的是 不留 / 0.3 / 0.5 / 1）
pub const MAX_PAD: f64 = 2.0;
/// 没存过时的留白
pub const DEFAULT_PAD: f64 = 0.3;
/// 一段最短多长（秒）。再短的导出来只是一闪
pub const MIN_SEGMENT: f64 = 0.01;

/// 两个时间差不到这么多就当成挨着（秒）
const EPS: f64 = 0.05;
/// 终点比片长多出不到这么多（秒）的收回到片长，不算错：播放器读到的时长和素材库里记的（ffprobe 读的）能差零点几秒，拖到头就是这种
const OVER: f64 = 1.0;
/// 减完剩下不到这么长的一小截不要（秒）：界面上拖出来的段最短也是这么长
const MIN_PIECE: f64 = 0.2;
/// 前后两句都删了、中间隔着不到这么久（秒）：中间这一点也删掉，留着只是画面一闪
const JOIN: f64 = 0.5;

/// 留下的一段：`[start, end)`，秒。`id` 只是界面上认它用的（选中、拖动），同一份方案里不重复
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub id: u32,
    pub start: f64,
    pub end: f64,
}

/// 剪辑方案。`segments` 是留下的段，数组的先后就是导出的先后；空的 = 还没标过（整条都在）。
/// `cut` 是按字幕删掉的那几句（记句子的开始秒）：只用来在逐句列表里划掉、可以恢复，导出不看它，看的是 `segments`。
/// `pad` 是按字幕剪时留下的句子前后各多留的秒数
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edl {
    #[serde(default = "version")]
    pub v: u32,
    #[serde(default)]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub cut: Vec<f64>,
    #[serde(default = "default_pad")]
    pub pad: f64,
}

fn version() -> u32 {
    VERSION
}
fn default_pad() -> f64 {
    DEFAULT_PAD
}

impl Default for Edl {
    fn default() -> Self {
        Edl { v: VERSION, segments: vec![], cut: vec![], pad: DEFAULT_PAD }
    }
}

impl Edl {
    /// 留下的一共多长
    pub fn total(&self) -> f64 {
        self.segments.iter().map(|s| (s.end - s.start).max(0.0)).sum()
    }

    /// 和没存过一样（没有段、没有删句子、留白是默认的）：这样的不占一行
    pub fn is_blank(&self) -> bool {
        self.segments.is_empty() && self.cut.is_empty() && (self.pad - DEFAULT_PAD).abs() < 1e-9
    }

    /// 校验并整理：段在片长以内、起点小于终点、段数有上限、编号不重复；`cut` 去重排好。`dur` 是这条素材的时长（秒）。
    /// 终点比片长多出一点（界面上拖到头，见 OVER）的收回到片长，不算错
    pub fn checked(mut self, dur: f64) -> Result<Edl> {
        if self.v > VERSION {
            bail!(tr!("这份剪辑方案是更新版本的 Captae 保存的，这个版本读不了"));
        }
        self.v = VERSION;
        if !(dur.is_finite() && dur > 0.0) {
            bail!(tr!("不知道这个文件有多长，没法剪"));
        }
        if self.segments.len() > MAX_SEGMENTS {
            bail!(tr!("片段太多了（最多 {max} 段）", max = MAX_SEGMENTS));
        }
        if !(self.pad.is_finite() && (0.0..=MAX_PAD).contains(&self.pad)) {
            bail!(tr!("留白要在 0 到 {max} 秒之间", max = MAX_PAD as u32));
        }
        let mut ids = std::collections::HashSet::new();
        for (k, s) in self.segments.iter_mut().enumerate() {
            if !(s.start.is_finite() && s.end.is_finite()) || s.start < -EPS || s.end > dur + OVER {
                bail!(tr!("第 {n} 段不在这条素材的时长以内", n = k + 1));
            }
            s.start = s.start.max(0.0);
            s.end = s.end.min(dur);
            if s.end - s.start < MIN_SEGMENT {
                bail!(tr!("第 {n} 段的终点要晚于起点", n = k + 1));
            }
            if !ids.insert(s.id) {
                bail!(tr!("片段的编号重复了"));
            }
        }
        if self.cut.len() > MAX_CUT || self.cut.iter().any(|x| !x.is_finite() || *x < 0.0) {
            bail!(tr!("这份剪辑方案里删掉的句子不对"));
        }
        self.cut.sort_by(f64::total_cmp);
        self.cut.dedup();
        Ok(self)
    }
}

/* ---------------- 按字幕改方案 ----------------
 * 规则（界面的 edl.ts 一模一样，例子在 edl_cases.json）：
 * - 删一句：从留下的段里减去这一句自己的时间，句子之间的画面留着（电影里两句话中间常常是动作，不是空白）。
 *   还没标过段时从整条开始减。
 * - 留白：紧挨着的前一句、后一句要是还留着，给它们各留 pad 秒，这一句要减的范围相应缩一点（字幕的时间卡得紧，不留会吞字）。
 * - 紧挨着的那一句已经删了：它要减的范围按现在的情况重算一遍再减（当初给这一句留的那一点不用留了）；
 *   两句中间隔着不到 JOIN 秒的空也减掉。所以一句一句删和一次删几句，结果一样。
 * - 只留几句：每句前后各多留 pad 秒，留白重叠的并成一段。
 * - 恢复一句：把这一句自己的时间加回去，和挨着的段并起来。
 * 减完、并完的段按时间排好，编号从 1 重新排。
 */

/// 一句字幕的起止（秒）。句子用开始秒认（`Edl::cut` 里记的就是它）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub start: f64,
    pub end: f64,
}

fn sorted(segs: &[Segment]) -> Vec<Segment> {
    let mut v = segs.to_vec();
    v.sort_by(|a, b| a.start.total_cmp(&b.start));
    v
}

fn renumber(mut segs: Vec<Segment>) -> Vec<Segment> {
    for (i, s) in segs.iter_mut().enumerate() {
        s.id = i as u32 + 1;
    }
    segs
}

/// 从几段里去掉 `[from, to)` 这一截。剩下不到 MIN_PIECE 的一小截不要
pub fn subtract(segs: &[Segment], from: f64, to: f64) -> Vec<Segment> {
    if to <= from {
        return sorted(segs);
    }
    let mut out = vec![];
    for s in sorted(segs) {
        if to <= s.start || from >= s.end {
            out.push(s);
            continue;
        }
        if from - s.start >= MIN_PIECE {
            out.push(Segment { id: s.id, start: s.start, end: from });
        }
        if s.end - to >= MIN_PIECE {
            out.push(Segment { id: 0, start: to, end: s.end });
        }
    }
    out
}

fn has(list: &[f64], x: f64) -> bool {
    list.iter().any(|y| *y == x)
}

/// 第 i 句要减的范围：前一句、后一句还留着的，给它留 pad 秒
fn range_of(i: usize, all: &[Line], gone: &[f64], pad: f64) -> (f64, f64) {
    let c = all[i];
    let (mut from, mut to) = (c.start, c.end);
    if let Some(p) = i.checked_sub(1).map(|k| all[k]) {
        if !has(gone, p.start) {
            from = c.start.max(p.end + pad);
        }
    }
    if let Some(n) = all.get(i + 1) {
        if !has(gone, n.start) {
            to = c.end.min(n.start - pad);
        }
    }
    (from, to)
}

/// 删掉几句（`lines` 是要删的句子的开始秒，`all` 是这条素材全部的句子，按时间排）。回新的方案
pub fn cut_lines(dur: f64, edl: &Edl, lines: &[f64], all: &[Line]) -> Edl {
    let picked: Vec<usize> = (0..all.len()).filter(|i| has(lines, all[*i].start)).collect();
    if picked.is_empty() {
        return edl.clone();
    }
    let mut gone = edl.cut.clone();
    gone.extend(picked.iter().map(|i| all[*i].start));
    gone.sort_by(f64::total_cmp);
    gone.dedup();
    let blank = edl.segments.is_empty();
    let mut segs = if blank { vec![Segment { id: 1, start: 0.0, end: dur }] } else { edl.segments.clone() };
    let sub = |segs: &mut Vec<Segment>, i: usize| {
        let (from, to) = range_of(i, all, &gone, edl.pad);
        if to - from > EPS {
            *segs = subtract(segs, from, to);
        }
    };
    for i in picked {
        let c = all[i];
        // 前一句已经删了：它的范围重算一遍（当初给这一句留的那一点不用留了），中间很短的空也减掉
        if i > 0 && has(&gone, all[i - 1].start) {
            sub(&mut segs, i - 1);
            if c.start - all[i - 1].end < JOIN {
                segs = subtract(&segs, all[i - 1].end, c.start);
            }
        }
        sub(&mut segs, i);
        if i + 1 < all.len() && has(&gone, all[i + 1].start) {
            sub(&mut segs, i + 1);
            if all[i + 1].start - c.end < JOIN {
                segs = subtract(&segs, c.end, all[i + 1].start);
            }
        }
    }
    let segs = sorted(&segs);
    // 本来没标过段、减完还是整条（留白把要删的句子占满了）：照旧算没标过
    let whole = blank && segs.len() == 1 && segs[0].start <= 0.0 && segs[0].end >= dur;
    Edl { v: VERSION, segments: if whole { vec![] } else { renumber(segs) }, cut: gone, pad: edl.pad }
}

/// 只留这几句：每句前后各多留 pad 秒，留白重叠的并成一段；其余的句子都记成删掉的
pub fn keep_lines(dur: f64, edl: &Edl, lines: &[f64], all: &[Line]) -> Edl {
    let mut segs: Vec<Segment> = vec![];
    for c in all.iter().filter(|c| has(lines, c.start)) {
        let s = (c.start - edl.pad).max(0.0);
        let e = (c.end + edl.pad).min(dur);
        // 整句都在片子结束以后（字幕比片子长：只下了一段的片子配着整条视频的字幕）：留不出东西，不算一段。
        // 不跳过的话算出来的段起点在终点后面，整个方案存不上（Edl::checked）
        if e <= s + EPS {
            continue;
        }
        match segs.last_mut() {
            Some(last) if s <= last.end + EPS => last.end = last.end.max(e),
            _ => segs.push(Segment { id: 0, start: s, end: e }),
        }
    }
    let cut = all.iter().map(|c| c.start).filter(|x| !has(lines, *x)).collect();
    Edl { v: VERSION, segments: renumber(segs), cut, pad: edl.pad }
}

/// 恢复一句：把这一句自己的时间加回去，和挨着的段并起来。都恢复了、又回到整条，算作没标过
pub fn restore_line(dur: f64, edl: &Edl, line: Line) -> Edl {
    let mut all = edl.segments.clone();
    // 整句都在片子结束以后的加不回东西（同 keep_lines）
    let (s, e) = (line.start.max(0.0), line.end.min(dur));
    if e > s + EPS {
        all.push(Segment { id: 0, start: s, end: e });
    }
    let mut segs: Vec<Segment> = vec![];
    for s in sorted(&all) {
        match segs.last_mut() {
            Some(last) if s.start <= last.end + EPS => last.end = last.end.max(s.end),
            _ => segs.push(s),
        }
    }
    let cut: Vec<f64> = edl.cut.iter().copied().filter(|x| *x != line.start).collect();
    let whole = segs.len() == 1 && segs[0].start <= EPS && segs[0].end >= dur - EPS;
    Edl { v: VERSION, segments: if whole && cut.is_empty() { vec![] } else { renumber(segs) }, cut, pad: edl.pad }
}

/* ---------------- 读写 ---------------- */

/// 这条素材的时长；没有（图片、网页）就是不能剪的
pub fn duration_of(a: &crate::library::Asset) -> Result<f64> {
    if a.kind != "video" && a.kind != "audio" {
        bail!(tr!("只有视频和声音能剪"));
    }
    a.duration.filter(|d| d.is_finite() && *d > 0.0).ok_or_else(|| anyhow!(tr!("不知道这个文件有多长，没法剪")))
}

/// 读这条素材的剪辑方案；没存过回默认的（没有段）
pub fn get(core: &Core, id: i64) -> Result<Edl> {
    crate::ops::asset(core, id)?;
    let Some(text) = core.lib.edl_get(id)? else { return Ok(Edl::default()) };
    let e: Edl = serde_json::from_str(&text).map_err(|x| anyhow!(tr!("素材库里这条素材的剪辑方案读不了：{err}", err = x)))?;
    if e.v > VERSION {
        bail!(tr!("这份剪辑方案是更新版本的 Captae 保存的，这个版本读不了"));
    }
    Ok(e)
}

/// 存这条素材的剪辑方案（先校验）；和没存过一样的就把那一行删掉。回存下的那一份（整理过的）
pub fn set(core: &Core, id: i64, edl: Edl) -> Result<Edl> {
    let a = crate::ops::asset(core, id)?;
    let e = edl.checked(duration_of(&a)?)?;
    if e.is_blank() {
        core.lib.edl_delete(id)?;
    } else {
        core.lib.edl_set(id, e.v, &serde_json::to_string(&e)?)?;
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::NewAsset;
    use serde_json::{json, Value};

    fn seg(id: u32, start: f64, end: f64) -> Segment {
        Segment { id, start, end }
    }

    #[test]
    fn check_rules() {
        let ok = Edl { segments: vec![seg(1, 0.0, 10.0), seg(2, 20.0, 30.0)], cut: vec![5.0, 1.0, 5.0], ..Default::default() }.checked(30.0).unwrap();
        assert_eq!(ok.cut, [1.0, 5.0], "删掉的句子去重、排好");
        assert_eq!((ok.v, ok.segments.len()), (VERSION, 2));
        // 顺序照给的来（数组的先后就是导出的先后），不重排；段可以重叠
        let e = Edl { segments: vec![seg(2, 20.0, 30.0), seg(1, 0.0, 25.0)], ..Default::default() }.checked(30.0).unwrap();
        assert_eq!(e.segments.iter().map(|s| s.id).collect::<Vec<_>>(), [2, 1]);
        // 终点多出一点点：收回到片长
        let e = Edl { segments: vec![seg(1, -0.01, 30.03)], ..Default::default() }.checked(30.0).unwrap();
        assert_eq!((e.segments[0].start, e.segments[0].end), (0.0, 30.0));
        let bad = |e: Edl, dur: f64| e.checked(dur).is_err();
        assert!(bad(Edl { segments: vec![seg(1, 0.0, 31.5)], ..Default::default() }, 30.0), "超出片长");
        assert!(bad(Edl { segments: vec![seg(1, 30.2, 30.6)], ..Default::default() }, 30.0), "收回到片长以后是空的");
        assert!(bad(Edl { segments: vec![seg(1, -1.0, 3.0)], ..Default::default() }, 30.0), "起点是负的");
        assert!(bad(Edl { segments: vec![seg(1, 5.0, 5.0)], ..Default::default() }, 30.0), "起点等于终点");
        assert!(bad(Edl { segments: vec![seg(1, 8.0, 5.0)], ..Default::default() }, 30.0), "起点晚于终点");
        assert!(bad(Edl { segments: vec![seg(1, f64::NAN, 5.0)], ..Default::default() }, 30.0), "不是数");
        assert!(bad(Edl { segments: vec![seg(1, 0.0, 5.0), seg(1, 6.0, 9.0)], ..Default::default() }, 30.0), "编号重复");
        assert!(bad(Edl { segments: (0..=MAX_SEGMENTS as u32).map(|i| seg(i, 0.0, 1.0)).collect(), ..Default::default() }, 30.0), "段数超过上限");
        assert!(!bad(Edl { segments: (0..MAX_SEGMENTS as u32).map(|i| seg(i, 0.0, 1.0)).collect(), ..Default::default() }, 30.0), "正好到上限");
        assert!(bad(Edl { pad: 9.0, ..Default::default() }, 30.0) && bad(Edl { pad: -0.1, ..Default::default() }, 30.0), "留白不对");
        assert!(bad(Edl { cut: vec![-1.0], ..Default::default() }, 30.0));
        assert!(bad(Edl { v: VERSION + 1, ..Default::default() }, 30.0), "更新的版本存的");
        assert!(bad(Edl::default(), 0.0) && bad(Edl::default(), f64::NAN), "不知道片长");
    }

    /// 不带版本号、不带留白的（旧客户端、手写的）也读得了；不认识的字段丢掉
    #[test]
    fn reads_loose_json() {
        let e: Edl = serde_json::from_value(json!({"segments": [{"id": 1, "start": 1, "end": 2}], "later": true})).unwrap();
        assert_eq!((e.v, e.pad, e.cut.len(), e.segments[0].end), (VERSION, DEFAULT_PAD, 0, 2.0));
        assert_eq!(serde_json::to_value(Edl::default()).unwrap(), json!({"v": 1, "segments": [], "cut": [], "pad": 0.3}));
    }

    #[tokio::test]
    async fn stored_in_library_and_follows_the_asset() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(crate::Options { paths: crate::Paths::portable(dir.path()), sidecar_dir: None, restore: false }).await.unwrap();
        let add = |name: &str, kind: &str, duration: Option<f64>| core.lib.add(&NewAsset { kind: kind.into(), title: name.into(), path: dir.path().join(name), duration, ..Default::default() }).unwrap();
        let v = add("a.mp4", "video", Some(60.0));
        // 没存过：默认的
        assert_eq!(get(&core, v).unwrap(), Edl::default());
        let e = Edl { segments: vec![seg(1, 3.0, 9.5), seg(2, 20.0, 60.02)], cut: vec![12.0], pad: 0.5, ..Default::default() };
        let saved = set(&core, v, e).unwrap();
        assert_eq!(saved.segments[1].end, 60.0, "收回到片长以后再存");
        assert_eq!(get(&core, v).unwrap(), saved);
        // 再存一次是换掉，不是多一行
        let two = set(&core, v, Edl { segments: vec![seg(7, 1.0, 2.0)], ..Default::default() }).unwrap();
        assert_eq!(get(&core, v).unwrap(), two);
        // 不合规的存不进去，原来的还在
        assert!(set(&core, v, Edl { segments: vec![seg(1, 50.0, 70.0)], ..Default::default() }).is_err());
        assert_eq!(get(&core, v).unwrap(), two);
        // 存回默认的：那一行删掉
        set(&core, v, Edl::default()).unwrap();
        assert_eq!(core.lib.edl_get(v).unwrap(), None);
        // 图片、不知道多长的、没有的素材：不能存
        let img = add("b.png", "image", None);
        let unknown = add("c.mp4", "video", None);
        assert!(set(&core, img, Edl::default()).is_err() && set(&core, unknown, Edl::default()).is_err() && set(&core, 999, Edl::default()).is_err());
        assert!(get(&core, 999).is_err());
        // 素材删了，方案跟着删
        set(&core, v, Edl { segments: vec![seg(1, 1.0, 2.0)], ..Default::default() }).unwrap();
        core.lib.remove(v).unwrap();
        let left: i64 = core.lib.with_db(|db| Ok(db.query_row("SELECT COUNT(*) FROM edls", [], |r| r.get(0))?)).unwrap();
        assert_eq!(left, 0);
        // 重新打开素材库，别的素材的方案还在
        let w = add("d.mp3", "audio", Some(10.0));
        let kept = set(&core, w, Edl { segments: vec![seg(1, 1.0, 2.0)], ..Default::default() }).unwrap();
        drop(core);
        let core = Core::open(crate::Options { paths: crate::Paths::portable(dir.path()), sidecar_dir: None, restore: false }).await.unwrap();
        assert_eq!(get(&core, w).unwrap(), kept);
        // 更新版本存的：读的时候说清楚，不当成空的（不然一改就把它盖掉了）
        core.lib.edl_set(w, VERSION + 1, &json!({"v": VERSION + 1, "segments": []}).to_string()).unwrap();
        assert!(get(&core, w).is_err());
    }

    fn lines(v: &Value) -> Vec<Line> {
        v.as_array().unwrap().iter().map(|x| Line { start: x[0].as_f64().unwrap(), end: x[1].as_f64().unwrap() }).collect()
    }

    fn pairs(segs: &[Segment]) -> Vec<(f64, f64)> {
        segs.iter().map(|s| ((s.start * 1e6).round() / 1e6, (s.end * 1e6).round() / 1e6)).collect()
    }

    /// 和界面共用的例子（界面那边是 apps/desktop/src/pages/library/player/edl.test.mjs）：两边算出来要一样
    #[test]
    fn shared_cases() {
        let all: Value = serde_json::from_str(include_str!("edl_cases.json")).unwrap();
        let cases = all["cases"].as_array().unwrap();
        assert!(cases.len() >= 12);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let dur = c["dur"].as_f64().unwrap();
            let edl: Edl = serde_json::from_value(c["edl"].clone()).unwrap();
            let all = lines(&c["all"]);
            let picked: Vec<f64> = c["lines"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let got = match c["op"].as_str().unwrap() {
                "cut" => cut_lines(dur, &edl, &picked, &all),
                "keep" => keep_lines(dur, &edl, &picked, &all),
                "restore" => restore_line(dur, &edl, *all.iter().find(|l| l.start == picked[0]).unwrap()),
                other => panic!("{name}：不认识的操作 {other}"),
            };
            let want: Vec<(f64, f64)> = c["want"]["segments"].as_array().unwrap().iter().map(|x| (x[0].as_f64().unwrap(), x[1].as_f64().unwrap())).collect();
            assert_eq!(pairs(&got.segments), want, "{name}：留下的段");
            let cut: Vec<f64> = c["want"]["cut"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            assert_eq!(got.cut, cut, "{name}：删掉的句子");
            assert_eq!(got.segments.iter().map(|s| s.id).collect::<Vec<_>>(), (1..=got.segments.len() as u32).collect::<Vec<_>>(), "{name}：编号从 1 排");
            // 算出来的方案存得进去
            got.checked(dur).unwrap_or_else(|e| panic!("{name}：算出来的方案不合规：{e}"));
        }
    }
}
