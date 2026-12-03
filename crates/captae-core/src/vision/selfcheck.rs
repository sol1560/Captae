//! 模型自检：模型下好（和改存好）以后、第一次用之前，拿程序里自带的固定输入各算一遍，和随程序带的参考向量比。
//! 算出来的和参考差得太多，就判这台电脑上这种精度算不对：状态里说清楚，不建索引、不出画面结果，别的搜索照常。
//!
//! **为什么要有它**（2026-12-03 在四台机器上量的，`docs/DESIGN.md` 6.3 有表）：同一份 int8 的模型、同一个版本的 ONNX Runtime，
//! 在 macOS 上算得对（图片向量对 fp32 的余弦 0.986–0.998），在 Linux（arm64、x86_64）和 Windows 上算不对（0.64–0.91），
//! 不报错、不提示，建出来的索引搜不出东西。原因没有查到底（出在运行库算那几个量化算子的那一步）。现在 Linux、Windows 换成了 fp16，
//! 但哪天 macOS 上的运行库换了版本、int8 也算不对了，或者哪种 CPU 上 fp16 也出问题，有了自检就是一句说明，不是悄悄搜不出东西。
//!
//! - **输入**：[`IMAGES`] 张在代码里画出来的图（[`image`]，只用整数算，各平台逐字节相同，不带图片文件）和 [`TEXTS`] 里的几句话。
//! - **参考**：这些输入用 fp32 的模型在 macOS 上算好的向量，随程序带（`data/selfcheck_fp32.f32`，[`reference`]；怎么重算见测试 `write_reference`）。
//! - **线**：图片向量的最小余弦不低于 [`MIN_IMAGE`]、文字向量的不低于 [`MIN_TEXT`] 才算过。理由写在这两个常量上。
//! - **记录**：结论记在模型目录的 `selfcheck.json`（连同精度、运行库自己报的版本和编译信息、系统、模型是什么时候放到位的）。
//!   这些都没变就不重算（[`ensure`]），所以不是每次启动都算；换了运行库（更新 Captae）、换了精度、重新下了模型、搬到别的系统上，就重做。
//!   模型加载不了这类「没做成」不记，下次启动再试。

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// 输入、参考、两条线里哪一样变了就加一：旧的记录作废，重做
pub const VERSION: u32 = 1;

/// 图片塔的线：自检的几张图里，和 fp32 参考的余弦最小的那个不能低于它。
///
/// 量到的（2026-12-03，这四张图上的最小值）：
///
/// | | 算得对的 | 算不对的 |
/// |---|---|---|
/// | macOS arm64（静态的 ONNX Runtime 1.31.0） | int8 0.9859，fp16 1.0000 | 权重坏了三分之一的 int8 0.43 |
/// | Linux arm64（Docker，官方 1.32.0） | fp16 0.9947 | **int8 0.8463**（四张里最高的一张也只有 0.9056），权重坏了的 fp16 0.23 |
///
/// 六张真照片上是同一个样子（对的 0.9858 以上，不对的 0.64–0.92，`docs/DESIGN.md` 6.3 的表）。
/// 线画在 0.95：离对的那一边有 0.036（int8 量化本身的误差只有 0.01 上下），离不对的那一边有 0.10。
/// 宁可错杀：没过的话画面搜不了、有一句说明，标题和字幕照常；放过去的话是悄悄搜不出东西
pub const MIN_IMAGE: f32 = 0.95;

/// 文字塔的线：自检的几句话里，和 fp32 参考的余弦最小的那个不能低于它。文字塔偏得没有图片塔厉害，所以单画一条更高的线。
///
/// 量到的（同上，这四句话上的最小值）：算得对的 macOS 的 int8 是 0.9969，fp16 在两个平台上都是 1.0000；
/// 算不对的 Linux arm64 上的 int8 是 **0.9296**，权重坏了的 0.80。文字偏到 0.93–0.98 时图文分数会差到 0.05
/// （Linux 上「图 fp32 + 文 int8」对 fp32 的分数最大差 0.049），和两道门的下限（0.12、0.165）、分差（0.04）是一个量级，不能放过。
/// 线画在 0.98：离对的那一边 0.017，离不对的那一边 0.05。
/// （这条线只对这几句固定的话有意义：别的句子上不对的也有到 0.988 的，所以取的是几句里最小的那个）
pub const MIN_TEXT: f32 = 0.98;

/// 自检用的几句话（中文、英文各两句）。和 [`reference`] 里的参考向量一一对应，改了要重算参考、[`VERSION`] 加一
pub const TEXTS: [&str; 4] = ["一只猫趴在沙发上", "城市夜景航拍", "a rocket launch", "someone writing on a whiteboard"];

/// 自检用几张图（[`image`] 画的）
pub const IMAGES: usize = 4;

/// 随程序带的参考向量：[`IMAGES`] 张图、再 [`TEXTS`] 里的几句话，各 768 个 f32（小端），归一化过。fp32 的模型在 macOS 上算的
static REFERENCE: &[u8] = include_bytes!("data/selfcheck_fp32.f32");

/// 参考向量：前 [`IMAGES`] 行是图，后面是话
pub fn reference() -> Vec<Vec<f32>> {
    let all: Vec<f32> = REFERENCE.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    all.chunks_exact(super::DIM).map(<[f32]>::to_vec).collect()
}

/// 记录放在模型目录里的哪个文件
const FILE: &str = "selfcheck.json";

/// 一次自检量到的：图片、文字各自和参考的最小余弦
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scores {
    pub image: f32,
    pub text: f32,
}

/// 过没过线
pub fn judge(s: Scores) -> bool {
    s.image >= MIN_IMAGE && s.text >= MIN_TEXT
}

/// 这次自检是给什么做的。和记录里的对得上就不用重做
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// 型号和精度（[`super::Precision::model`]）
    pub model: String,
    /// 运行库自己报的那一行（版本、提交号、编译选项）
    pub runtime: String,
    /// 模型是什么时候放到位的（`ready.json` 里的时间）：重新下过就重做
    pub ready_at: Option<i64>,
}

/// 记下来的结论
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// 自检本身的版本（[`VERSION`]）
    pub check: u32,
    pub model: String,
    pub runtime: String,
    pub os: String,
    pub arch: String,
    pub ready_at: Option<i64>,
    pub ok: bool,
    /// 图片、文字各自和参考的最小余弦
    pub image: f32,
    pub text: f32,
    /// 什么时候做的（毫秒）
    pub at: i64,
}

impl Record {
    /// 是不是给现在这份模型做的（不看运行库：运行库是什么要把它加载起来才知道，状态里先照这个显示）
    pub fn matches_model(&self, model: &str, ready_at: Option<i64>) -> bool {
        self.check == VERSION && self.model == model && self.os == std::env::consts::OS && self.arch == std::env::consts::ARCH && self.ready_at == ready_at
    }

    /// 精度、运行库、系统、模型都和现在的一样：结论还作数
    pub fn matches(&self, key: &Key) -> bool {
        self.matches_model(&key.model, key.ready_at) && self.runtime == key.runtime
    }
}

/// 读记下的结论（没有、读不懂都是 None）
pub fn load(dir: &Path) -> Option<Record> {
    std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// 忘掉记下的结论（删掉模型时）
pub fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE));
}

/// 有对得上的记录就用它；没有就算一遍（`compute`）、判、记下来。
/// `compute` 报错（模型加载不了）时原样往上报，不记：那不是「算不对」，下次再试
pub fn ensure(dir: &Path, key: &Key, compute: impl FnOnce() -> Result<Scores>) -> Result<Record> {
    if let Some(r) = load(dir).filter(|r| r.matches(key)) {
        return Ok(r);
    }
    let s = compute()?;
    let r = Record {
        check: VERSION,
        model: key.model.clone(),
        runtime: key.runtime.clone(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        ready_at: key.ready_at,
        ok: judge(s),
        image: s.image,
        text: s.text,
        at: crate::util::now_ms(),
    };
    // 记不下来（目录只读）不算失败：这次的结论照用，下次启动再算一遍
    if let Err(e) = serde_json::to_vec_pretty(&r).map_err(anyhow::Error::from).and_then(|b| Ok(std::fs::write(dir.join(FILE), b)?)) {
        tracing::warn!("搜画面：模型自检的结论没记下来：{e:#}");
    }
    Ok(r)
}

/// 画图用的小随机数（xorshift，只有整数运算：各平台画出来逐字节相同）
#[cfg(feature = "vision")]
struct Rng(u64);

#[cfg(feature = "vision")]
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u32 {
        ((self.next() >> 20) % n) as u32
    }
}

/// 自检用的第 `i` 张图（640×360，和抽出来的帧一样大，所以缩放那一步也在自检里）。四张是四种画面：
/// 0 有天、有地、有房子和树的色块风景；1 像软件界面的（侧栏、一行行的「字」、按钮）；2 夜里的一排楼（亮着的窗、月亮、马路）；3 高反差的图形（棋盘格、斜条纹、同心圆）。
/// 只用整数算。改了画法要重算参考、[`VERSION`] 加一（测试 `images_are_the_ones_the_reference_was_made_from` 看着）
#[cfg(feature = "vision")]
pub fn image(i: usize) -> image::RgbImage {
    const W: u32 = 640;
    const H: u32 = 360;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (i as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    let inside = |x: u32, y: u32, cx: i64, cy: i64, r: i64| (x as i64 - cx).pow(2) + (y as i64 - cy).pow(2) < r * r;
    match i % IMAGES {
        0 => image::RgbImage::from_fn(W, H, |x, y| {
            let p = if inside(x, y, 387, 150, 46) {
                [30, 105, 50]
            } else if (380..395).contains(&x) && (170..262).contains(&y) {
                [110, 70, 40]
            } else if (80..180).contains(&x) && (205..272).contains(&y) {
                if (118..142).contains(&x) && (228..272).contains(&y) {
                    [90, 55, 35]
                } else {
                    [205, 85, 60]
                }
            } else if y < 205 && y as i64 > 150 + (x as i64 - 130).abs() * 55 / 60 && (70..190).contains(&x) {
                [120, 50, 45]
            } else if inside(x, y, 520, 72, 38) {
                [255, 238, 170]
            } else if y < 230 {
                let m = 130 - (x as i64 - 250).abs() * 130 / 210;
                if m > 0 && y as i64 > 230 - m {
                    [78, 88, 104]
                } else {
                    [(90 + y * 100 / 230) as u8, (150 + y * 70 / 230) as u8, (235 - y * 20 / 230) as u8]
                }
            } else {
                [60, (118 + ((x / 40 + y / 22) % 2) * 26) as u8, 52]
            };
            image::Rgb(p)
        }),
        1 => {
            let side: Vec<u32> = (0..10).map(|_| 44 + rng.below(50)).collect();
            let rows: Vec<u32> = (0..13).map(|_| 180 + rng.below(280)).collect();
            image::RgbImage::from_fn(W, H, |x, y| {
                let p = if x < 120 {
                    let k = (y / 34) as usize;
                    if y > 14 && k < side.len() && (10..22).contains(&(y % 34)) && (16..16 + side[k]).contains(&x) {
                        [125, 135, 155]
                    } else {
                        [40, 44, 52]
                    }
                } else if y < 40 {
                    if inside(x, y, 610, 20, 11) {
                        [230, 70, 70]
                    } else {
                        [225, 228, 235]
                    }
                } else if (500..604).contains(&x) && (304..338).contains(&y) {
                    [40, 110, 240]
                } else {
                    let (k, off) = (((y.max(58) - 58) / 22) as usize, (y.max(58) - 58) % 22);
                    if y >= 58 && k < rows.len() && off < 9 && (150..150 + rows[k]).contains(&x) {
                        [52, 52, 62]
                    } else {
                        [245, 245, 248]
                    }
                };
                image::Rgb(p)
            })
        }
        2 => {
            // 夜里的一排楼：每栋的宽、高和哪些窗亮着是随机的（整数）
            let mut towers: Vec<(u32, u32, u32, u64)> = vec![];
            let mut x0 = 10;
            while x0 < W - 40 {
                let w = 50 + rng.below(60);
                towers.push((x0, w, 90 + rng.below(190), rng.next()));
                x0 += w + 8 + rng.below(14);
            }
            image::RgbImage::from_fn(W, H, |x, y| {
                let tower = towers.iter().find(|t| x >= t.0 && x < t.0 + t.1 && y >= H - 30 - t.2 && y < H - 30);
                let p = if let Some((tx, _, th, lit)) = tower {
                    let (cx, cy) = ((x - tx) / 14, (y - (H - 30 - th)) / 18);
                    let window = (x - tx) % 14 >= 4 && (x - tx) % 14 < 11 && (y - (H - 30 - th)) % 18 >= 5 && (y - (H - 30 - th)) % 18 < 14;
                    if window && (lit >> ((cx * 5 + cy * 3) % 61)) & 1 == 1 {
                        [250, 215, 120]
                    } else if window {
                        [38, 44, 62]
                    } else {
                        [58, 62, 78]
                    }
                } else if y >= H - 30 {
                    if y % 30 >= 12 && y % 30 < 16 && (x / 40) % 2 == 0 {
                        [220, 220, 200]
                    } else {
                        [44, 44, 48]
                    }
                } else if inside(x, y, 110, 64, 30) && !inside(x, y, 124, 56, 28) {
                    [240, 240, 225]
                } else {
                    [(12 + y / 12) as u8, (18 + y / 9) as u8, (48 + y / 5) as u8]
                };
                image::Rgb(p)
            })
        }
        _ => image::RgbImage::from_fn(W, H, |x, y| {
            let p = if x < 210 {
                if (x / 21 + y / 20) % 2 == 0 {
                    [240, 240, 240]
                } else {
                    [16, 16, 16]
                }
            } else if x < 420 {
                if ((x + y) / 16) % 2 == 0 {
                    [240, 200, 40]
                } else {
                    [30, 30, 34]
                }
            } else if inside(x, y, 530, 180, 42) {
                [40, 70, 220]
            } else if inside(x, y, 530, 180, 82) {
                [245, 245, 245]
            } else if inside(x, y, 530, 180, 122) {
                [215, 40, 45]
            } else {
                [20, 20, 28]
            };
            image::Rgb(p)
        }),
    }
}

/// 拿自带的输入各算一遍，回每张图、每句话和参考的余弦。两个塔都要加载（一两秒），同步的，放在 `spawn_blocking` 里调
#[cfg(feature = "vision")]
pub fn measure_each(e: &super::model::Embedder) -> Result<(Vec<f32>, Vec<f32>)> {
    let want = reference();
    anyhow::ensure!(want.len() == IMAGES + TEXTS.len(), "随程序带的自检参考不完整");
    // 算出来不是数（坏掉的模型会这样）：当成 0，过不了线
    let num = |x: f32| if x.is_finite() { x } else { 0.0 };
    let mut images = Vec::with_capacity(IMAGES);
    for (i, w) in want[..IMAGES].iter().enumerate() {
        images.push(num(super::quant::dot_f32(&e.image_rgb(&self::image(i))?, w)));
    }
    let mut texts = Vec::with_capacity(TEXTS.len());
    for (t, w) in TEXTS.iter().zip(&want[IMAGES..]) {
        texts.push(num(super::quant::dot_f32(&e.text(t)?, w)));
    }
    Ok((images, texts))
}

/// 自检量的那两个数：图片、文字各自和参考的最小余弦
#[cfg(feature = "vision")]
pub fn measure(e: &super::model::Embedder) -> Result<Scores> {
    let (images, texts) = measure_each(e)?;
    let min = |v: &[f32]| v.iter().copied().fold(1f32, f32::min);
    Ok(Scores { image: min(&images), text: min(&texts) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn key(runtime: &str) -> Key {
        Key { model: "siglip2-base-patch16-224/fp16".into(), runtime: runtime.into(), ready_at: Some(1000) }
    }

    #[test]
    fn the_two_lines() {
        // 2026-12-03 量到的。对的：macOS 的 int8、Linux 的 fp16
        assert!(judge(Scores { image: 0.9859, text: 0.9969 }));
        assert!(judge(Scores { image: 0.9947, text: 1.0 }));
        assert!(judge(Scores { image: MIN_IMAGE, text: MIN_TEXT }));
        // 不对的：Linux 上的 int8（两边都不过）；只坏了一个塔的也不过
        assert!(!judge(Scores { image: 0.8463, text: 0.9296 }));
        assert!(!judge(Scores { image: 0.9056, text: 1.0 }));
        assert!(!judge(Scores { image: 1.0, text: 0.9296 }));
        assert!(!judge(Scores { image: 0.0, text: 0.0 }));
        // 两条线之间留着余地：对的离线至少 0.015，不对的离线至少 0.04
        assert!(0.9859 - MIN_IMAGE > 0.03 && MIN_IMAGE - 0.9056 > 0.04);
        assert!(0.9969 - MIN_TEXT > 0.015 && MIN_TEXT - 0.9296 > 0.04);
    }

    #[test]
    fn the_reference_has_a_unit_vector_for_each_input() {
        let r = reference();
        assert_eq!(r.len(), IMAGES + TEXTS.len());
        for v in &r {
            assert_eq!(v.len(), 768);
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!((n - 1.0).abs() < 1e-3, "{n}");
        }
        // 不是同一个向量抄了几遍：图和图、话和话之间都分得开
        for a in 0..r.len() {
            for b in a + 1..r.len() {
                assert!(crate::vision::quant::dot_f32(&r[a], &r[b]) < 0.97, "{a} {b}");
            }
        }
    }

    /// 结论有记录就不重做；精度、运行库、模型、自检本身换了哪一样才重做；没过的结论也一样记着
    #[test]
    fn the_verdict_is_recorded_and_only_redone_when_something_changed() {
        let dir = tempfile::tempdir().unwrap();
        let runs = Cell::new(0);
        let good = || {
            runs.set(runs.get() + 1);
            Ok(Scores { image: 0.999, text: 0.9999 })
        };
        let bad = || {
            runs.set(runs.get() + 1);
            Ok(Scores { image: 0.71, text: 0.97 })
        };
        assert!(load(dir.path()).is_none());
        // 第一次：算，记下来
        let r = ensure(dir.path(), &key("ort 1.32.0"), good).unwrap();
        assert!(r.ok && runs.get() == 1);
        assert_eq!((r.model.as_str(), r.runtime.as_str(), r.check, r.ready_at), ("siglip2-base-patch16-224/fp16", "ort 1.32.0", VERSION, Some(1000)));
        assert_eq!(load(dir.path()), Some(r.clone()));
        // 再来：有记录，不重做（给的是会算出「不对」的那一步，要是真重做了结论会变）
        assert_eq!(ensure(dir.path(), &key("ort 1.32.0"), bad).unwrap(), r);
        assert_eq!(runs.get(), 1);
        // 换了运行库的版本：重做。这次算不对，记下「没过」
        let r2 = ensure(dir.path(), &key("ort 1.33.0"), bad).unwrap();
        assert!(!r2.ok && runs.get() == 2);
        assert_eq!((r2.image, r2.text), (0.71, 0.97));
        // 没过的结论也记着，不是每次启动都再算一遍
        assert_eq!(ensure(dir.path(), &key("ort 1.33.0"), good).unwrap(), r2);
        assert_eq!(runs.get(), 2);
        // 换了精度：重做
        let k = Key { model: "siglip2-base-patch16-224/int8".into(), ..key("ort 1.33.0") };
        assert!(ensure(dir.path(), &k, good).unwrap().ok && runs.get() == 3);
        // 模型重新下过（放到位的时间变了）：重做
        let k2 = Key { ready_at: Some(2000), ..k.clone() };
        assert!(ensure(dir.path(), &k2, good).unwrap().ok && runs.get() == 4);
        // 自检本身换了版本（输入、参考、线变了）：旧记录作废
        let mut old = load(dir.path()).unwrap();
        old.check = VERSION + 1;
        std::fs::write(dir.path().join(FILE), serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(!old.matches(&k2) && !old.matches_model(&k2.model, k2.ready_at));
        ensure(dir.path(), &k2, good).unwrap();
        assert_eq!(runs.get(), 5);
        // 别的系统上记的（数据目录搬过来的）：不作数
        let mut other = load(dir.path()).unwrap();
        other.arch = "别的".into();
        std::fs::write(dir.path().join(FILE), serde_json::to_vec(&other).unwrap()).unwrap();
        ensure(dir.path(), &k2, good).unwrap();
        assert_eq!(runs.get(), 6);
        // 忘掉（删模型时）：重做
        forget(dir.path());
        ensure(dir.path(), &k2, good).unwrap();
        assert_eq!(runs.get(), 7);
        // 没做成（模型加载不了）：报错，不记
        forget(dir.path());
        assert!(ensure(dir.path(), &k2, || anyhow::bail!("加载模型失败")).is_err());
        assert!(load(dir.path()).is_none());
        // 记录读不懂：当没有
        std::fs::write(dir.path().join(FILE), b"{").unwrap();
        ensure(dir.path(), &k2, good).unwrap();
        assert_eq!(runs.get(), 8);
    }

    /// 画出来的图就是算参考时的那几张：逐字节的校验值写死在这里。画法动了这条会红，那时要重算参考、[`VERSION`] 加一
    #[cfg(feature = "vision")]
    #[test]
    fn images_are_the_ones_the_reference_was_made_from() {
        let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ *x as u64).wrapping_mul(0x0000_0100_0000_01b3));
        let got: Vec<u64> = (0..IMAGES).map(|i| fnv(image(i).as_raw())).collect();
        assert!((0..IMAGES).all(|i| image(i).dimensions() == (640, 360)));
        assert_eq!(got, IMAGE_SUMS, "{got:#x?}");
    }

    #[cfg(feature = "vision")]
    const IMAGE_SUMS: [u64; IMAGES] = [0x0e82_0d6f_fcf3_7865, 0x9c5f_78fa_3a45_4cb3, 0x6de1_9865_94aa_b1f4, 0xe3e0_5729_7077_bcc1];

    #[cfg(feature = "vision")]
    mod real {
        use super::super::*;
        use crate::vision::model::testkit::*;
        use crate::vision::model::{Embedder, Files};
        use crate::vision::Precision;

        /// 重算随程序带的参考向量（fp32 的模型），写到 `CAPTAE_VISION_WRITE` 指的目录里的 `selfcheck_fp32.f32`。平时不执行：
        /// `CAPTAE_TEST_VISION_MODELS=… CAPTAE_VISION_WRITE=<目录> cargo test --release -p captae-core --lib vision::selfcheck::tests::real::write_reference -- --ignored --nocapture`，
        /// 核对过以后拷进 `src/vision/data/`。现在带的那份是 2026-12-03 在 macOS（Apple M5 Max，静态的 ONNX Runtime 1.31.0）上算的
        #[test]
        #[ignore = "生成随程序带的数据，要真模型和 CAPTAE_VISION_WRITE"]
        fn write_reference() {
            let m = s2_models("write_reference").expect("要真模型");
            let out = std::path::PathBuf::from(std::env::var_os("CAPTAE_VISION_WRITE").expect("设 CAPTAE_VISION_WRITE=<写到哪个目录>"));
            std::fs::create_dir_all(&out).unwrap();
            let e = Embedder::new(fp32(&m), vec![]);
            let mut rows: Vec<Vec<f32>> = (0..IMAGES).map(|i| e.image_rgb(&image(i)).unwrap()).collect();
            rows.extend(TEXTS.iter().map(|t| e.text(t).unwrap()));
            write_f32(&out.join("selfcheck_fp32.f32"), &rows);
            // 顺手把几张图存出来看一眼
            for i in 0..IMAGES {
                image(i).save(out.join(format!("selfcheck_{i}.png"))).unwrap();
            }
        }

        /// 算一遍，把每张图、每句话的余弦都打印出来（`what` 是这一份模型的说法）
        fn scores(what: &str, files: Files) -> Scores {
            let e = Embedder::new(files, vec![]);
            let (images, texts) = measure_each(&e).unwrap();
            let s = measure(&e).unwrap();
            let f = |v: &[f32]| v.iter().map(|x| format!("{x:.4}")).collect::<Vec<_>>().join(" ");
            eprintln!("自检 {what}：图片 {:.4}（各张 {}），文字 {:.4}（各句 {}）", s.image, f(&images), s.text, f(&texts));
            s
        }

        /// 算得对的都过：fp32（参考就是它算的，Linux 上也该几乎是 1）、fp16（各平台都对），macOS 上再加 int8
        #[test]
        fn models_that_compute_correctly_pass() {
            let Some(m) = s2_models("models_that_compute_correctly_pass") else { return };
            let s = scores("fp32", fp32(&m));
            assert!(judge(s) && s.image > 0.999 && s.text > 0.999, "{s:?}");
            let s = scores("fp16", of(&m, Precision::Fp16));
            assert!(judge(s), "{s:?}");
            if cfg!(target_os = "macos") {
                let s = scores("int8", of(&m, Precision::Int8));
                assert!(judge(s), "{s:?}");
            }
            // 这个平台正式用的那种一定在上面试过了
            assert!(Precision::platform() == Precision::Fp16 || cfg!(target_os = "macos"));
        }

        /// 故意给一份算不对的：在 macOS 以外，int8 的模型就是（2026-12-03 量的：图片向量对 fp32 的余弦只有 0.64–0.91）。自检要判它不过。
        /// 哪天 ONNX Runtime 把这件事修好了，这条会红：那是好消息，届时可以重新考虑这些平台用哪种精度
        #[cfg(not(target_os = "macos"))]
        #[test]
        fn int8_fails_the_self_check_off_macos() {
            let Some(m) = s2_models("int8_fails_the_self_check_off_macos") else { return };
            let s = scores("int8（这个平台上不该过）", of(&m, Precision::Int8));
            assert!(!judge(s), "int8 在这个平台上过了自检：{s:?}");
        }

        /// 故意给一份算不对的（各平台都执行）：这个平台正式用的那种精度，把权重文件里的一段换成零。模型照样加载得了、算得出向量，只是不对。自检要判它不过
        #[test]
        fn damaged_weights_fail() {
            let Some(m) = s2_models("damaged_weights_fail") else { return };
            let p = Precision::platform();
            let good = of(&m, p);
            for tower in ["image", "text"] {
                let dir = tempfile::tempdir().unwrap();
                let mut bad = good.clone();
                let src = if tower == "image" { &good.image } else { &good.text };
                let dst = dir.path().join(src.file_name().unwrap());
                std::fs::copy(src, &dst).unwrap();
                let data_name = format!("{}_data", src.file_name().unwrap().to_str().unwrap());
                let mut data = std::fs::read(src.with_file_name(&data_name)).unwrap();
                // 中间的三分之一换成零
                let n = data.len();
                data[n / 3..n * 2 / 3].fill(0);
                std::fs::write(dir.path().join(&data_name), data).unwrap();
                if tower == "image" {
                    bad.image = dst;
                } else {
                    bad.text = dst;
                }
                let s = scores(&format!("{}，{tower} 的权重坏了三分之一", p.name()), bad);
                assert!(!judge(s), "{tower}：{s:?}");
                if tower == "image" {
                    assert!(s.image < MIN_IMAGE && s.text >= MIN_TEXT, "{s:?}");
                } else {
                    assert!(s.text < MIN_TEXT && s.image >= MIN_IMAGE, "{s:?}");
                }
            }
        }
    }
}
