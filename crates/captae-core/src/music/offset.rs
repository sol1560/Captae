//! 这段音频和原曲的时间对应：用 Shazam 认出的几段画出来。
//!
//! 歌词库（AMLL、LRCLIB）的时间是按原曲标的，MV 的声音常常前面多一段剧情、中间或结尾剪过（S4：23 首 MV 里开头对得上的只有 5 首，4 首中间或结尾剪过）。
//! 每段的偏移 = 这段在这段音频里的位置 − 在原曲里的位置（Shazam 的 match offset，S1 实测中位误差 0.03 秒）。
//! 相邻几段偏移相差 0.3 秒以内的归成一组；一组只有一段、夹在同一组的两段之间的是认错了（副歌重复时常对到另一遍）丢掉；
//! 其他只有一段的地方（剪辑点附近、开头结尾只来得及认到一段）当「时间不确定」。各组在原曲里的位置要一路往后走。
//! 偏移先变了又变回前面某一组的（4.94 → −0.14 → 4.94，M1 实测 Rolling in the Deep 的 MV）不像剪辑，是重复的乐句被认到了别的地方：整个不信（不挪、不剪）。

use serde::{Deserialize, Serialize};

/// 同一组的偏移最多差多少秒
const TOL: f64 = 0.3;
/// 每段多长（秒），和 `identify` 里切的一样。不能到 12 秒：ShazamKit 的签名最长 12 秒，切出来 12.0003 秒的报 201（M1 实测：11.9999 秒的都认出来了）
pub const SEG: f64 = 10.0;

/// 认出来的一段：在这段音频里从哪开始、在原曲里从哪开始
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub at: f64,
    pub orig: f64,
}

/// 一组：原曲 `[from, to)` 这一段在这段音频里往后挪了 `shift` 秒
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub shift: f64,
    pub from: f64,
    /// 到原曲结尾时是无穷大（JSON 里写成 null，见 [`inf`]）
    #[serde(with = "inf")]
    pub to: f64,
}

/// 无穷大存成 JSON 的 null（JSON 没有无穷大，serde_json 写成 null 以后读不回来），读回来再换成无穷大
mod inf {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
        if v.is_finite() {
            s.serialize_f64(*v)
        } else {
            s.serialize_none()
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::INFINITY))
    }
}

/// 原曲时间到这段音频时间的对应
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    /// 按原曲时间排好，互不重叠；第一组从 0 开始、最后一组到无穷（除非那一头时间不确定）
    pub groups: Vec<Group>,
}

impl Mapping {
    /// 原曲里的一段 `[a, b]` 在这段音频里的位置要挪多少；跨了两组、落在不确定的地方回 None
    pub fn shift_for(&self, a: f64, b: f64) -> Option<f64> {
        self.groups.iter().find(|g| a >= g.from - 1e-6 && b <= g.to + 1e-6).map(|g| g.shift)
    }

    /// 只有一组、从头到尾都确定：整份平移
    pub fn whole(&self) -> Option<f64> {
        match self.groups.as_slice() {
            [g] if g.from <= 0.0 && g.to.is_infinite() => Some(g.shift),
            _ => None,
        }
    }

    /// 歌在这段音频里从哪到哪（剪掉前后多出来的用）：开头那组要从原曲 0 开始、结尾那组要到原曲的结尾，不然不知道
    pub fn song_in_audio(&self, song_dur: f64) -> Option<(f64, f64)> {
        let first = self.groups.first()?;
        let last = self.groups.last()?;
        (first.from <= 0.0 && last.to.is_infinite()).then(|| (first.shift.max(0.0), song_dur + last.shift))
    }
}

/// 从认出来的几段画出对应。认出的不到两段、或者没有一组有两段以上，回 None（时间对不上）
pub fn map(hits: &[Hit]) -> Option<Mapping> {
    let mut hs: Vec<Hit> = hits.to_vec();
    hs.sort_by(|a, b| a.at.total_cmp(&b.at));
    // 按顺序归组
    let mut groups: Vec<Vec<Hit>> = vec![];
    for h in hs {
        let shift = h.at - h.orig;
        match groups.last_mut() {
            Some(g) if (mean(g) - shift).abs() <= TOL => g.push(h),
            _ => groups.push(vec![h]),
        }
    }
    // 夹在同一组两边的单独一段：认错了，丢掉，两边合成一组
    let mut i = 1;
    while i + 1 < groups.len() {
        if groups[i].len() == 1 && (mean(&groups[i - 1]) - mean(&groups[i + 1])).abs() <= TOL {
            let next = groups.remove(i + 1);
            groups.remove(i);
            groups[i - 1].extend(next);
        } else {
            i += 1;
        }
    }
    if !groups.iter().any(|g| g.len() >= 2) {
        return None;
    }
    // 只认两段以上的组；单独一段的地方当不确定（不画进对应）
    let solid: Vec<(f64, f64, f64)> = groups
        .iter()
        .map(|g| (mean(g), g.iter().map(|h| h.orig).fold(f64::INFINITY, f64::min), g.iter().map(|h| h.orig + SEG).fold(f64::NEG_INFINITY, f64::max)))
        .collect();
    let lonely_at_start = groups.first().is_some_and(|g| g.len() == 1);
    let lonely_at_end = groups.last().is_some_and(|g| g.len() == 1);
    let keep: Vec<(f64, f64, f64)> = groups.iter().zip(&solid).filter(|(g, _)| g.len() >= 2).map(|(_, s)| *s).collect();
    // 原曲里的位置要一路往后走（不然是认错了，整个不要）
    if keep.windows(2).any(|w| w[1].1 < w[0].1) {
        return None;
    }
    let n = keep.len();
    let mut out = vec![];
    for (k, &(shift, lo, hi)) in keep.iter().enumerate() {
        // 两组之间：各自认到的那段以外的部分不确定
        let from = if k == 0 && !lonely_at_start { 0.0 } else { lo };
        let to = if k + 1 == n && !lonely_at_end { f64::INFINITY } else { hi };
        out.push(Group { shift, from, to });
    }
    // 偏移变回了前面某一组的（不相邻）：不像剪辑，整个不信
    for i in 0..keep.len() {
        for j in i + 2..keep.len() {
            if (keep[i].0 - keep[j].0).abs() <= TOL && keep[i + 1..j].iter().any(|k| (k.0 - keep[i].0).abs() > TOL) {
                return None;
            }
        }
    }
    // 相邻两组偏移一样（中间那段只是没认出来）：合并
    let mut merged: Vec<Group> = vec![];
    for g in out {
        match merged.last_mut() {
            Some(m) if (m.shift - g.shift).abs() <= TOL => {
                m.to = g.to;
            }
            _ => merged.push(g),
        }
    }
    Some(Mapping { groups: merged })
}

fn mean(g: &[Hit]) -> f64 {
    g.iter().map(|h| h.at - h.orig).sum::<f64>() / g.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(v: &[(f64, f64)]) -> Vec<Hit> {
        v.iter().map(|&(at, orig)| Hit { at, orig }).collect()
    }

    #[test]
    fn whole_shift() {
        // 前面多了 14.36 秒（晴天的 MV，S4）
        let m = map(&hits(&[(30.0, 15.64), (60.0, 45.64), (90.0, 75.65), (120.0, 105.63)])).unwrap();
        assert!((m.whole().unwrap() - 14.36).abs() < 0.02);
        let (a, b) = m.song_in_audio(269.5).unwrap();
        assert!((a - 14.36).abs() < 0.02 && (b - 283.86).abs() < 0.02);
    }

    #[test]
    fn repeated_chorus_is_dropped() {
        // 第三段对到另一遍副歌，夹在同一组中间：丢掉
        let m = map(&hits(&[(20.0, 20.0), (50.0, 50.0), (80.0, 160.0), (110.0, 110.0), (140.0, 140.0)])).unwrap();
        assert_eq!(m.whole(), Some(0.0));
    }

    #[test]
    fn cut_near_the_end_is_uncertain() {
        // Shivers 的 MV（S4）：开头多 8.72 秒，90% 以后剪过，最后一段偏移变了
        let m = map(&hits(&[(20.0, 11.28), (45.0, 36.28), (70.0, 61.28), (95.0, 86.28), (120.0, 111.28), (145.0, 136.28), (170.0, 161.28), (220.0, 197.65)])).unwrap();
        assert_eq!(m.whole(), None, "最后那段不确定，不能整份平移");
        assert!((m.shift_for(20.0, 25.0).unwrap() - 8.72).abs() < 0.01);
        assert_eq!(m.shift_for(190.0, 195.0), None, "最后一组认到的那段以后不确定");
        assert_eq!(m.song_in_audio(208.0), None, "结尾不确定，不剪");
    }

    #[test]
    fn two_cuts() {
        // 中间剪过：前一半偏移 1.0，后一半 22.0，两边各认到几段
        let m = map(&hits(&[(10.0, 9.0), (40.0, 39.0), (70.0, 69.0), (130.0, 108.0), (160.0, 138.0), (190.0, 168.0)])).unwrap();
        assert_eq!(m.groups.len(), 2);
        assert_eq!(m.shift_for(0.0, 50.0), Some(1.0));
        assert_eq!(m.shift_for(150.0, 160.0), Some(22.0));
        assert_eq!(m.shift_for(85.0, 95.0), None, "两组之间认不到的那段不确定");
        assert!(m.song_in_audio(200.0).is_some());
    }

    #[test]
    fn shift_coming_back_is_not_trusted() {
        // Rolling in the Deep 的 MV（M1 实测）：重复的乐句被认到 5 秒以外，偏移 4.94 → −0.14 → 4.94
        let h = hits(&[(11.7, 6.76), (40.0, 35.06), (68.4, 68.54), (96.7, 96.84), (125.1, 125.24), (153.4, 148.46), (181.8, 176.86), (210.1, 205.16)]);
        assert!(map(&h).is_none());
    }

    #[test]
    fn json_round_trip() {
        let m = Mapping { groups: vec![Group { shift: 1.5, from: 0.0, to: f64::INFINITY }] };
        let j = serde_json::to_string(&m).unwrap();
        assert!(j.contains("null"), "{j}");
        assert_eq!(serde_json::from_str::<Mapping>(&j).unwrap(), m);
    }

    #[test]
    fn too_few() {
        assert!(map(&hits(&[(10.0, 9.0)])).is_none());
        assert!(map(&hits(&[(10.0, 9.0), (40.0, 100.0)])).is_none(), "两段各说各的");
        // 原曲位置往回走：整个不要
        assert!(map(&hits(&[(10.0, 100.0), (40.0, 130.0), (70.0, 10.0), (100.0, 40.0)])).is_none());
    }
}
