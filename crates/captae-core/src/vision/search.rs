//! 按文字查画面的算术：查询向量减去同语言的平均向量、给每一帧打分、过两道门、按素材分组。
//! 这里不碰模型，也不碰数据库（文字向量由 [`super::model`] 算，帧向量由 [`super::store::load`] 读进来），所以不开 `vision` 特性也编、也测。
//!
//! 数值都出自 `work/1.0/spikes/s2/RESULT.md`，和型号（siglip2-base-patch16-224）、精度（图、文都是 int8）、α 绑定，
//! 换任何一个都要重新定。S2 自己也说了：测试集小（498 帧、20 对有答案的查询、8 对没答案的），标注没人复核，要用更大的测试集重定。
//! Linux、Windows 用的 fp16（[`super::Precision`]）有自己的平均向量；两道门先用同一组数，在同一个测试集上重算过（`eval_tests.rs`，结果见 `docs/DESIGN.md` 6.3）。

use super::quant;
use super::store::Loaded;
use super::{Precision, DIM};

/// 减多少平均向量。S2 第 6 节：中文查询的向量里九成是「这是一段中文」这个共同成分，正好和「画面里有汉字」对得上，
/// 不减的话搜「有猫的镜头」排第一的是正在打中文字的编辑器。减一半：中文前 1 从 60% 到 80%，英文不受影响；
/// 减整个（1.0）中文前 5 更高（93%），但分数下限更难定，所以先用 0.5
pub const ALPHA: f32 = 0.5;

/// 第一道门：相似度下限（余弦）。S2 第 8 节：
/// 英文 0.165：有答案的查询最低 0.169，没答案的最高 0.164（「煎鸡蛋」），刚好分开，8 条没答案的全挡掉、20 条有答案的全留下。
/// S2 这组数是拿没量化的向量量的。正式实现里向量存成 int8、分数有 ±0.005 的误差，同一个测试集上「煎鸡蛋」是 0.168，漏过去了
/// （7/8，`eval_tests.rs`；别的都和 S2 一样）：两边本来只隔 0.005，和量化误差一样大。数没有改，等更大的测试集一起重定
pub const FLOOR_EN: f32 = 0.165;
/// 中文 0.12：8 条没答案的挡掉 7 条（漏「滑雪的人」0.147），20 条有答案的留下 19 条（丢「幻灯片上有柱状图」）。中文分不干净
pub const FLOOR_ZH: f32 = 0.12;

/// 第二道门：和第一名的分差不超过这个数。S2 第 8 节：只有下限时中文平均每条查询显示 19.8 张、对的只占 32%；
/// 加上分差 ≤ 0.04：中文 9.2 张、对的 54%（18/20 条还出得了对的），英文 4.2 张、对的 98%
pub const MARGIN: f32 = 0.04;

/// 过了两道门的帧最多留这么多（库很大、里面有很多几乎一样的画面时兜个上限，界面上也摆不下更多）
pub const MAX_FRAMES: usize = 120;

/// 每条素材默认给几帧（界面上一排小图；多出来的记在 `more` 里）
pub const PER_ASSET: usize = 6;

/// 查询按哪种语言处理（用哪个平均向量、哪个下限）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

/// 有汉字就按中文，否则按英文（S2 第 8 节：分语言定下限只需要看有没有汉字）。
/// 日文（有汉字时）、韩文和别的 5 种界面语言这一阶段都没有自己的平均向量，先这么分，没验证过
pub fn lang_of(q: &str) -> Lang {
    let han = |c: char| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2EBEF | 0x30000..=0x323AF);
    if q.chars().any(han) {
        Lang::Zh
    } else {
        Lang::En
    }
}

impl Lang {
    pub fn floor(self) -> f32 {
        match self {
            Lang::Zh => FLOOR_ZH,
            Lang::En => FLOOR_EN,
        }
    }
}

/// 随应用带的平均文字向量（768 个 f32，小端），每种精度各两个：`data/bank.txt` 里 60 对和测试查询无关的中英短语（先 60 条中文、再 60 条英文，S2 的
/// `scripts/make_bank.py`），用**这种精度的**文字塔算出向量、归一化、各取平均。没有再归一化：长度本身就是要减的量（中文 0.92 左右）。
/// int8 的那两个是 S2 算的（`scripts/center.py`）；fp16 的是 `model.rs` 的 `write_mean_vectors` 在 macOS 上拿 fp16 的文字塔算的。
/// 两套各用各的，不能混（int8 的文字塔和 fp32 的余弦是 0.994–0.999，平均向量跟着偏）。
/// 换型号或精度要重算（`model.rs` 的测试 `mean_vectors_match_the_bank_*` 在有模型时会重算一遍对照）
static MEAN_ZH_INT8: &[u8] = include_bytes!("data/mean_zh_int8.f32");
static MEAN_EN_INT8: &[u8] = include_bytes!("data/mean_en_int8.f32");
static MEAN_ZH_FP16: &[u8] = include_bytes!("data/mean_zh_fp16.f32");
static MEAN_EN_FP16: &[u8] = include_bytes!("data/mean_en_fp16.f32");

/// 这种语言、这种精度的平均文字向量
pub fn mean(lang: Lang, p: Precision) -> Vec<f32> {
    let b = match (lang, p) {
        (Lang::Zh, Precision::Int8) => MEAN_ZH_INT8,
        (Lang::En, Precision::Int8) => MEAN_EN_INT8,
        (Lang::Zh, Precision::Fp16) => MEAN_ZH_FP16,
        (Lang::En, Precision::Fp16) => MEAN_EN_FP16,
    };
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// 查询向量（已经归一化，`p` 这种精度的文字塔算的）减去同语言平均向量的 [`ALPHA`] 倍，再归一化
pub fn debias(v: &mut [f32], lang: Lang, p: Precision) {
    debias_with(v, &mean(lang, p), ALPHA);
}

/// 同上，平均向量和倍数自己给
pub fn debias_with(v: &mut [f32], mean: &[f32], alpha: f32) {
    v.iter_mut().zip(mean).for_each(|(x, m)| *x -= alpha * m);
    quant::l2(v);
}

/// 给每一帧打分：查询也量化成 int8，和每一帧逐个做整数点积，再乘回两边的缩放系数，得到余弦（两边都是归一化的）。
/// 回的分数和 `loaded` 里的帧一一对应
pub fn scores(loaded: &Loaded, q: &[f32]) -> Vec<f32> {
    debug_assert_eq!(q.len(), DIM);
    let (qs, q8) = quant::quantize(q);
    loaded.data.chunks_exact(DIM).zip(&loaded.scale).map(|(d, s)| quant::dot(&q8, d) as f32 * s * qs).collect()
}

/// 过两道门：分数不低于这种语言的下限，而且和第一名的分差不超过 [`MARGIN`]。回（第几帧，分数），分数高的在前，最多 [`MAX_FRAMES`] 个
pub fn gate(scores: &[f32], lang: Lang) -> Vec<(usize, f32)> {
    gate_with(scores, lang.floor(), MARGIN, MAX_FRAMES)
}

/// 同上，数值自己给（评测用）
pub fn gate_with(scores: &[f32], floor: f32, margin: f32, max: usize) -> Vec<(usize, f32)> {
    let top = scores.iter().copied().fold(f32::MIN, f32::max);
    if scores.is_empty() || top < floor {
        return vec![];
    }
    let low = floor.max(top - margin);
    let mut v: Vec<(usize, f32)> = scores.iter().copied().enumerate().filter(|(_, s)| *s >= low).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(max);
    v
}

/// 分数最高的 `k` 帧，不过门（评测命中率用：命中 = 前 k 里有对的）
pub fn top_k(scores: &[f32], k: usize) -> Vec<(usize, f32)> {
    let mut v: Vec<(usize, f32)> = scores.iter().copied().enumerate().collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(k);
    v
}

/// 一条素材里命中的帧
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub asset: i64,
    /// 这条素材里最高的分数（素材之间按它排）
    pub best: f32,
    /// 给界面的那几帧：（第几毫秒，分数），按时间排
    pub hits: Vec<(i64, f32)>,
    /// 这条素材里过了门、但没放进 `hits` 的还有几帧
    pub more: usize,
}

/// 按素材分组：素材按各自最高的分数排，每条素材留分数最高的 `per` 帧、按时间排好，多出来的只报数。
/// `keep` 说这条素材要不要（按类型筛选时用）
pub fn group(loaded: &Loaded, hits: &[(usize, f32)], per: usize, mut keep: impl FnMut(i64) -> bool) -> (usize, Vec<Group>) {
    let mut groups: Vec<Group> = vec![];
    let mut total = 0;
    // hits 已经按分数从高到低排好：每条素材第一次出现时的分数就是它的最高分，组的先后也就定了
    for (i, s) in hits {
        let id = loaded.asset[*i];
        let pos = match groups.iter().position(|g| g.asset == id) {
            Some(p) => p,
            None => {
                if !keep(id) {
                    continue;
                }
                groups.push(Group { asset: id, best: *s, hits: vec![], more: 0 });
                groups.len() - 1
            }
        };
        total += 1;
        let g = &mut groups[pos];
        if g.hits.len() < per {
            g.hits.push((loaded.at_ms[*i], *s));
        } else {
            g.more += 1;
        }
    }
    for g in &mut groups {
        g.hits.sort_by_key(|h| h.0);
    }
    (total, groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision::quant::tests::Rng;

    #[test]
    fn language_by_han_characters() {
        assert_eq!(lang_of("有猫的镜头"), Lang::Zh);
        assert_eq!(lang_of("a rocket launch"), Lang::En);
        assert_eq!(lang_of("Sintel 的龙"), Lang::Zh);
        // 日文里有汉字的按中文；只有假名、韩文的这一阶段按英文（没验证）
        assert_eq!(lang_of("猫の動画"), Lang::Zh);
        assert_eq!(lang_of("ねこ"), Lang::En);
        assert_eq!(lang_of("고양이"), Lang::En);
        assert_eq!(lang_of(""), Lang::En);
    }

    #[test]
    fn each_precision_has_its_own_mean_vectors() {
        let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        for p in Precision::ALL {
            let (zh, en) = (mean(Lang::Zh, p), mean(Lang::En, p));
            assert_eq!((zh.len(), en.len()), (768, 768));
            // S2 第 6 节：60 句不相干的中文取平均，长度 0.92（每句的向量里九成是共同成分）
            assert!((norm(&zh) - 0.92).abs() < 0.03, "{p:?} {}", norm(&zh));
            assert!(norm(&en) > 0.8 && norm(&en) < 1.0, "{p:?} {}", norm(&en));
        }
        // 两套是两份不同的数（各用各的文字塔算的），但指的是同一个方向：余弦 0.99 以上
        for lang in [Lang::Zh, Lang::En] {
            let (a, b) = (mean(lang, Precision::Int8), mean(lang, Precision::Fp16));
            assert_ne!(a, b, "{lang:?}：fp16 不能照搬 int8 的平均向量");
            let cos = quant::dot_f32(&a, &b) / (norm(&a) * norm(&b));
            assert!(cos > 0.99 && cos < 0.99999, "{lang:?} {cos}");
        }
    }

    #[test]
    fn debias_keeps_unit_length_and_moves_away_from_the_mean() {
        let m = mean(Lang::Zh, Precision::Int8);
        let mut r = Rng(3);
        // 造一个「九成是平均向量」的查询
        let mut q: Vec<f32> = m.iter().zip(r.unit()).map(|(a, b)| a + 0.4 * b).collect();
        quant::l2(&mut q);
        let before = quant::dot_f32(&q, &m);
        debias(&mut q, Lang::Zh, Precision::Int8);
        let n = q.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((n - 1.0).abs() < 1e-4);
        assert!(quant::dot_f32(&q, &m) < before);
    }

    #[test]
    fn two_gates() {
        // 第一名不到下限：什么都不出（库里没有的东西）
        assert!(gate(&[0.10, 0.11, 0.119], Lang::Zh).is_empty());
        assert!(gate(&[0.16, 0.164], Lang::En).is_empty());
        assert!(gate(&[], Lang::En).is_empty());
        // 同样的分数，中文过得了（下限 0.12）、英文过不了（下限 0.165）
        assert_eq!(gate(&[0.13, 0.05], Lang::Zh), vec![(0, 0.13)]);
        assert!(gate(&[0.13, 0.05], Lang::En).is_empty());
        // 第二道门：离第一名 0.04 以内的才留。0.22 是第一名，0.185 留、0.175 不留（差 0.045）
        let g = gate(&[0.175, 0.22, 0.185, 0.17, 0.19], Lang::En);
        assert_eq!(g.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1, 4, 2]);
        // 第一名刚过下限时，下限说了算（不会因为分差放进低于下限的）
        let g = gate(&[0.13, 0.125, 0.10, 0.119], Lang::Zh);
        assert_eq!(g.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 1]);
        // 上限
        assert_eq!(gate_with(&[0.5; 300], 0.1, 0.04, 120).len(), 120);
        assert_eq!(top_k(&[0.1, 0.3, 0.2], 2), vec![(1, 0.3), (2, 0.2)]);
    }

    #[test]
    fn groups_by_asset_best_first_hits_by_time() {
        let loaded = Loaded { asset: vec![1, 1, 1, 2, 2, 3, 1], at_ms: vec![5000, 1000, 9000, 0, 3000, 0, 2000], scale: vec![0.0; 7], data: vec![], ..Default::default() };
        // 分数从高到低：素材 2 的 3 秒、素材 1 的 9 秒、1 秒、5 秒、2 秒、素材 3
        let hits = vec![(4, 0.30), (2, 0.29), (1, 0.28), (0, 0.27), (6, 0.265), (5, 0.26)];
        let (total, g) = group(&loaded, &hits, 3, |_| true);
        assert_eq!(total, 6);
        assert_eq!(g.iter().map(|x| x.asset).collect::<Vec<_>>(), vec![2, 1, 3]);
        // 素材 1：留分数最高的 3 帧，按时间排；第 4 帧只报数
        assert_eq!(g[1].hits.iter().map(|h| h.0).collect::<Vec<_>>(), vec![1000, 5000, 9000]);
        assert_eq!((g[1].more, g[1].best), (1, 0.29));
        // 按类型筛掉素材 1：总数也跟着少
        let (total, g) = group(&loaded, &hits, 3, |id| id != 1);
        assert_eq!((total, g.len()), (2, 2));
    }

    #[test]
    fn scores_match_float_dot_products() {
        let mut r = Rng(5);
        let docs: Vec<Vec<f32>> = (0..50).map(|_| r.unit()).collect();
        let mut loaded = Loaded::default();
        for (i, d) in docs.iter().enumerate() {
            let (s, q) = quant::quantize(d);
            loaded.asset.push(i as i64);
            loaded.at_ms.push(0);
            loaded.scale.push(s);
            loaded.data.extend_from_slice(&q);
        }
        let q = r.unit();
        let sc = scores(&loaded, &q);
        assert_eq!(sc.len(), 50);
        for (d, s) in docs.iter().zip(&sc) {
            assert!((quant::dot_f32(&q, d) - s).abs() < 0.01);
        }
    }
}
