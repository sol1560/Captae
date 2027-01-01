//! M3U8 里只有算术的那部分：哪一档排前面、选哪一档、一段在文件的哪个位置、直播从第几段接着录。
//!
//! 列表是网站给的，数多大都可能，所以这里全部用不会溢出的写法。`proofs.rs` 用 Kani 证明（docs/DESIGN.md 11.1）。

use std::cmp::Ordering;

/// 一档清晰度里排序要看的：画面短边（没写分辨率是 None，多半是只有声音的那一路）、码率（bit/s）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub side: Option<u32>,
    pub bps: f64,
}

/// 从好到差：先比清晰度，一样的再比码率。没写分辨率的排最后。
/// 原来只比码率：720p 的码率比 1080p 高时，「最高」和选 1080p 拿到的都是 720p
pub fn better(a: Level, b: Level) -> Ordering {
    b.side.cmp(&a.side).then(b.bps.total_cmp(&a.bps))
}

/// 选了 `want`（短边）该用第几档：不超过它的里面最大的；都比它大就用最小的；都没写分辨率就用最后一档
pub fn pick(sides: &[Option<u32>], want: u32) -> Option<usize> {
    let mut best: Option<(usize, u32)> = None;
    for (i, s) in sides.iter().enumerate() {
        let Some(s) = *s else { continue };
        let take = match best {
            None => true,
            Some((_, b)) if b > want => s < b,
            Some((_, b)) => s <= want && s > b,
        };
        if take {
            best = Some((i, s));
        }
    }
    best.map(|(i, _)| i).or_else(|| sides.len().checked_sub(1))
}

/// 列表里写的码率：不是数、负的、大得没边的当成没写
pub fn rate(x: f64) -> f64 {
    if (0.0..=1e12).contains(&x) { x } else { 0.0 }
}

/// 列表里写的秒数（一段多长）能不能用。上限 1e7 秒，差不多 115 天
pub fn good_secs(x: f64) -> bool {
    (0.0..=1e7).contains(&x)
}

/// 录直播时隔几秒再读列表：有新分段过一段的时长，没有过半段（HLS 规范的建议），最少 1 秒、最多 10 秒
#[allow(clippy::manual_clamp)]
pub fn wait_secs(target: f64, got_new: bool) -> f64 {
    let t = if got_new { target } else { target / 2.0 };
    // 不是数的时候 max 取 1.0，`clamp` 会原样留着，换成 Duration 就崩
    t.max(1.0).min(10.0)
}

/// 一段在文件里的位置，含开头不含结尾。没写偏移的接着 `prev`（同一个文件上一段的结尾）。超出 64 位的是 None
pub fn span(len: u64, off: Option<u64>, prev: u64) -> Option<(u64, u64)> {
    let start = off.unwrap_or(prev);
    Some((start, start.checked_add(len)?))
}

/// 服务器没理会 Range、从头回整个文件时，刚收到的这一块（从文件第 `pos` 字节起，共 `n` 字节）里该留下哪几个字节
pub fn keep(pos: u64, n: usize, start: u64, end: u64) -> std::ops::Range<usize> {
    let cut = |x: u64| x.saturating_sub(pos).min(n as u64) as usize;
    let a = cut(start);
    a..cut(end).max(a)
}

/// 直播重新读了一次列表（第一段、最后一段的序号），从第几段接着录、中间漏了几段。
/// `next`：上次录完以后该接的那一段，第一次是 None
pub fn resume(next: Option<u64>, first: u64, last: u64) -> (u64, u64) {
    match next {
        // 列表比要接的旧一点：网站的缓存还没更新，等着
        Some(n) if n <= last || n - last <= 30 => (n, first.saturating_sub(n)),
        // 第一次从最新的 3 段接起（和 ffmpeg、yt-dlp 录直播一样，留一点余量，不会一开始就等）；
        // 序号从头算了（新列表的最后一段比要接的早很多）：直播重新开始，也从最新的 3 段接
        _ => (last.saturating_sub(2).max(first), 0),
    }
}
