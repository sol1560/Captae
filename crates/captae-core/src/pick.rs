//! 挑清晰度的规则，只有算术，不碰 JSON 和进程：清晰度的写法认成什么、格式表里该拿到哪一档、以前下过的能不能直接用。
//!
//! 真正挑格式的是 yt-dlp，这里算的是「它会挑哪一档」。`proofs.rs` 用 Kani 证明两边一样，
//! `format_cases.json` 里是真的 yt-dlp 挑的结果，普通测试拿它核对（docs/DESIGN.md 11.1）。

/// 清晰度的写法
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// 空着、「最高可用」
    Best,
    /// `1080p`、`1080`、`4K`：短边多少
    Side(u32),
    /// M3U8 没写分辨率时的 `800 kbps`：只拿来和那几档的名字比
    Rate,
}

/// 不认得的是 None。收不收（`Core::add`）、按多少选（yt-dlp、M3U8）都从这里来：
/// 原来各写各的，`720P`、`4K` 收是收了，到选的时候认不出来，下成了最高清晰度
pub fn quality(q: &str) -> Option<Quality> {
    let q = q.trim();
    if q.is_empty() || q == "最高可用" {
        return Some(Quality::Best);
    }
    parse(q.as_bytes())
}

pub(crate) fn parse(b: &[u8]) -> Option<Quality> {
    let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if n == 0 || n > 6 {
        return None;
    }
    let num = b[..n].iter().fold(0u32, |v, c| v * 10 + u32::from(c - b'0'));
    match &b[n..] {
        [] | [b'p' | b'P'] => Some(Quality::Side(num)),
        [b'k' | b'K'] => Some(Quality::Side(k_side(num))),
        rest if rest.trim_ascii_start().eq_ignore_ascii_case(b"kbps") => Some(Quality::Rate),
        _ => None,
    }
}

/// `4K` 这种叫法的短边：2K 是 1440（网站都这么叫），别的按 4K = 2160 算
fn k_side(k: u32) -> u32 {
    match k {
        1 => 1080,
        2 => 1440,
        5 => 2880,
        k => k * 540,
    }
}

/// 格式表里的一行，只留挑的时候看的几样
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// 画面短边，不知道的是 None
    pub side: Option<u32>,
    pub video: bool,
    pub audio: bool,
    /// 带水印的
    pub marked: bool,
}

/// `format_selector` 那一串照 `MP4_SORT` 排序，yt-dlp 会挑中的画面短边是多少。一条都挑不中、挑中的不知道多大时 None。
/// 依次试：没有水印又不超过 `max` 的、没有水印的、不超过 `max` 的、随便哪个（不要求的那几步跳过）
pub fn side_of(rows: &[Row], max: Option<u32>, no_watermark: bool) -> Option<u32> {
    // 整张表都没有声音：没有声音的也算数（yt-dlp 的 incomplete_formats）
    let silent = rows.iter().all(|r| !r.audio);
    let stage = |max: Option<u32>, clean: bool| {
        let fine = |r: &Row| !(clean && r.marked);
        // 有单独的声音：画面随便挑，配上它。没有的话只能在自己带声音的里挑
        let alone = rows.iter().any(|r| !r.video && r.audio && fine(r));
        let ok = |r: &&Row| r.video && fine(r) && (alone || silent || r.audio) && max.map_or(true, |m| r.side.is_some_and(|s| s <= m));
        rows.iter().filter(ok).map(|r| r.side.unwrap_or(0)).max()
    };
    let clean = no_watermark.then(|| max.and_then(|_| stage(max, true)).or_else(|| stage(None, true))).flatten();
    clean.or_else(|| max.and_then(|_| stage(max, false))).or_else(|| stage(None, false)).filter(|s| *s > 0)
}

/// 网站报的宽高和文件里的会差几个像素
const SLACK: i64 = 8;

/// 以前下的那一份（短边 `have`）是不是这次要的那一档：`want` 是这次该拿到的，`max` 是选的清晰度（没选是 None，比这次能拿到的还清楚也行）
pub fn same_side(have: u32, want: u32, max: Option<u32>) -> bool {
    let (have, want) = (i64::from(have), i64::from(want));
    have + SLACK >= want && max.map_or(true, |m| have <= i64::from(m).max(want) + SLACK)
}

/// yt-dlp 挑格式的样子，照 2026.10.26 的源码写（`FormatSorter`、`build_format_selector`），只留会影响挑哪一档的：
/// 先排序，再按表达式一条一条试，每一条取排在最后的那个。只给证明和测试用。
/// 没写进来的：网站自己给的 `preference`（排在清晰度前面）、只有一部分格式是竖屏的视频、点名要某一路、WebM 和 MKV 的排序
#[cfg(any(test, kani))]
pub(crate) mod model {
    use super::Row;

    #[derive(Debug, Clone, Copy)]
    pub struct Format {
        pub row: Row,
        pub mp4: bool,
        pub h264: bool,
    }

    #[derive(Clone, Copy, PartialEq)]
    pub enum Sort {
        /// 现在的 `MP4_SORT`：`res,ext:mp4:m4a,vcodec:h264`
        SideFirst,
        /// 1.0 以前的：`vcodec:h264,ext:mp4:m4a,res`（issue #26）
        CodecFirst,
    }

    fn key(f: &Format, sort: Sort) -> (bool, u32, u32, u32) {
        let (side, mp4, h264) = (f.row.side.unwrap_or(0), u32::from(f.mp4), u32::from(f.h264));
        match sort {
            Sort::SideFirst => (f.row.video, side, mp4, h264),
            Sort::CodecFirst => (f.row.video, h264, mp4, side),
        }
    }

    /// 符合条件的里面排在最后的
    fn best(list: &[Format], sort: Sort, ok: impl Fn(&Row) -> bool) -> Option<Format> {
        let mut top: Option<Format> = None;
        for f in list {
            if ok(&f.row) && top.map_or(true, |t| key(f, sort) >= key(&t, sort)) {
                top = Some(*f);
            }
        }
        top
    }

    /// 挑中的那一路画面
    pub fn select(list: &[Format], max: Option<u32>, no_watermark: bool, sort: Sort) -> Option<Format> {
        let incomplete = list.iter().all(|f| !f.row.video) || list.iter().all(|f| !f.row.audio);
        for clean in [true, false] {
            for side in [max, None] {
                if clean && !no_watermark {
                    continue;
                }
                let fits = |r: &Row| side.map_or(true, |m| r.side.is_some_and(|s| s <= m)) && !(clean && r.marked);
                // bv*[…]+ba：清晰度的条件只管画面
                let picture = best(list, sort, |r| r.video && fits(r));
                let sound = best(list, sort, |r| !r.video && r.audio && !(clean && r.marked));
                if let (Some(p), Some(_)) = (picture, sound) {
                    return Some(p);
                }
                // b[…]：画面声音都有的；整张表缺一样时，缺的也行
                let whole = best(list, sort, |r| r.video && r.audio && fits(r));
                if let Some(f) = whole.or_else(|| incomplete.then(|| best(list, sort, |r| (r.video || r.audio) && fits(r))).flatten()) {
                    return Some(f);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualities() {
        for (q, want) in [("", Quality::Best), ("最高可用", Quality::Best), ("1080p", Quality::Side(1080)), ("720P", Quality::Side(720)), (" 1080 ", Quality::Side(1080)), ("4K", Quality::Side(2160)), ("2k", Quality::Side(1440)), ("800 kbps", Quality::Rate), ("800kbps", Quality::Rate)] {
            assert_eq!(quality(q), Some(want), "{q}");
        }
        for q in ["最高", "p", "1080pp", "1080p<i>", "1111111p", "+720p", "-1", "1080 p", "4 K", "7２0p"] {
            assert_eq!(quality(q), None, "{q}");
        }
    }

    /// issue #26：4K 只有 AV1 的表，原来的排序挑 1080p
    #[test]
    fn four_k_is_picked() {
        let f = |side, video, audio, mp4, h264| model::Format { row: Row { side, video, audio, marked: false }, mp4, h264 };
        let list = [f(None, false, true, false, false), f(Some(1080), true, false, true, true), f(Some(2160), true, false, true, false)];
        let side = |s| model::select(&list, None, false, s).unwrap().row.side;
        assert_eq!((side(model::Sort::CodecFirst), side(model::Sort::SideFirst)), (Some(1080), Some(2160)));
    }
}
