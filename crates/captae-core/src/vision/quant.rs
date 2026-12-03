//! 向量量化成 int8：每个向量除以自己的最大绝对值、乘 127、取整，存 768 个 int8 加一个 4 字节的缩放系数，一帧 772 字节。
//!
//! 出处：`work/1.0/spikes/s2/RESULT.md` 第 7 节。498 帧、56 条查询上量的：命中率一条没掉，分数最大误差 0.0053（查询也量化成 int8 时 0.0056），
//! 比「对的」和「不对的」之间的差距（0.05 以上）小一个量级。第 10 节：int8 对 int8 逐个算，十万帧单线程 1.2 毫秒。

use super::DIM;

/// 一帧存进素材库的字节数：4 字节缩放系数（f32 小端）+ 768 个 int8
pub const BYTES: usize = DIM + 4;

/// 量化一个向量（应该已经归一化；全零的向量缩放系数是 0）。回 772 字节
pub fn pack(v: &[f32]) -> Vec<u8> {
    debug_assert_eq!(v.len(), DIM);
    let (scale, q) = quantize(v);
    let mut out = Vec::with_capacity(BYTES);
    out.extend_from_slice(&scale.to_le_bytes());
    out.extend(q.iter().map(|x| *x as u8));
    out
}

/// 量化：回（缩放系数，int8）。还原是 `int8 × 缩放系数`
pub fn quantize(v: &[f32]) -> (f32, Vec<i8>) {
    let m = v.iter().fold(0f32, |m, x| m.max(x.abs()));
    if m <= 0.0 || !m.is_finite() {
        return (0.0, vec![0; v.len()]);
    }
    (m / 127.0, v.iter().map(|x| (x / m * 127.0).round() as i8).collect())
}

/// 读出存下的一帧：回（缩放系数，768 个 int8）。长度不对的回 None（别的版本写的、写坏了的）
pub fn unpack(b: &[u8]) -> Option<(f32, &[i8])> {
    if b.len() != BYTES {
        return None;
    }
    let scale = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let body = &b[4..];
    // u8 和 i8 一样大、一样对齐，按位换个看法
    let q = unsafe { std::slice::from_raw_parts(body.as_ptr() as *const i8, body.len()) };
    Some((scale, q))
}

/// int8 点积。这样写编译器会用 SIMD（先扩成 i32 再乘、再加，整数加法可以随便换顺序）
#[inline]
pub fn dot(a: &[i8], b: &[i8]) -> i32 {
    a.iter().zip(b).map(|(x, y)| *x as i32 * *y as i32).sum()
}

/// 浮点点积（测试里对照用，也用来算两个没量化的向量的余弦）
pub fn dot_f32(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// 归一化成长度 1（全零的不动）
pub fn l2(v: &mut [f32]) {
    let n = v.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>().sqrt() as f32;
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 测试用的小随机数（不引入随机数的种子问题：每次一样）
    pub(crate) struct Rng(pub u64);
    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        /// 近似正态（12 个均匀数相加）
        pub fn gauss(&mut self) -> f32 {
            let mut s = 0f32;
            for _ in 0..12 {
                s += (self.next() >> 40) as f32 / (1u64 << 24) as f32;
            }
            s - 6.0
        }
        /// 一个归一化的随机向量
        pub fn unit(&mut self) -> Vec<f32> {
            let mut v: Vec<f32> = (0..DIM).map(|_| self.gauss()).collect();
            l2(&mut v);
            v
        }
    }

    #[test]
    fn pack_is_772_bytes_and_reads_back() {
        let mut r = Rng(0x9E3779B97F4A7C15);
        let v = r.unit();
        let b = pack(&v);
        assert_eq!(b.len(), 772);
        let (scale, q) = unpack(&b).unwrap();
        let (s2, q2) = quantize(&v);
        assert_eq!(scale, s2);
        assert_eq!(q, &q2[..]);
        // 最大的那个元素正好是 ±127
        assert_eq!(q.iter().map(|x| x.unsigned_abs()).max(), Some(127));
        assert!(unpack(&b[..771]).is_none());
        assert!(unpack(&[]).is_none());
    }

    #[test]
    fn zero_vector_does_not_blow_up() {
        let (s, q) = quantize(&vec![0.0; DIM]);
        assert_eq!(s, 0.0);
        assert!(q.iter().all(|x| *x == 0));
    }

    /// 量化前后的分数误差：S2 第 7 节量的是 0.0053（图片向量量化）、0.0056（查询也量化）。
    /// 这里用随机向量再加一批「彼此相近」的向量（分数在 0.1–0.3，和真实的图文分数一个量级）核对，误差不超过 0.01
    #[test]
    fn score_error_after_quantization_is_small() {
        let mut r = Rng(42);
        let mut worst = 0f32;
        for _ in 0..200 {
            let q = r.unit();
            // 一个和查询有点像的向量：混进去两成
            let mut d = r.unit();
            let mix = (r.next() % 30) as f32 / 100.0;
            d.iter_mut().zip(&q).for_each(|(x, y)| *x += mix * y);
            l2(&mut d);
            let exact = dot_f32(&q, &d);
            let (ds, d8) = quantize(&d);
            let (qs, q8) = quantize(&q);
            let approx = dot(&q8, &d8) as f32 * ds * qs;
            worst = worst.max((exact - approx).abs());
        }
        assert!(worst < 0.01, "量化以后分数最大差了 {worst}");
    }
}
