//! 用 Kani 证的性质（https://model-checking.github.io/kani/ ）。普通测试试的是几个例子，这里是对写明范围里的每一种输入都成立。
//! 怎么跑、每条管到哪、没管到什么，见 docs/DESIGN.md 11.1。
//!
//! 整串的 `String` 丢给 Kani 很慢（4 个字的名字 4 分钟都没完），所以规则写成小块：换字符的是一个字一个字的函数，
//! 截短的是 `util::Keep` 那样一步一步的，挑清晰度、读 M3U8 的只有数字（`pick.rs`、`playlist.rs`），任务状态只留规则（`flow.rs`）。

use crate::flow::{self, Ask, Look, Turn};
use crate::model::JobState;
use crate::pick::{self, model, Quality, Row};
use crate::playlist;
use crate::util::{edge, plain_char, reserved_stem, Keep};

const BAD: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// 范围：全部 Unicode 字符。清理过的名字里没有路径符号、Windows 的保留字符、控制字符，再清理一遍不会变
#[kani::proof]
#[kani::unwind(11)]
fn cleaned_chars_are_safe() {
    let c: char = kani::any();
    for p in [plain_char(c), crate::naming::wide_char(c)] {
        assert!(!BAD.contains(&p) && !p.is_control());
    }
    assert!(plain_char(plain_char(c)) == plain_char(c));
}

/// 每一步都要守住的
fn keep_ok(k: &Keep, chars: usize, bytes: usize) -> bool {
    k.start <= k.end && k.end <= k.at && k.end - k.start <= bytes && k.n <= chars && (k.n > 0) == (k.start < k.end)
}

/// 范围：任意长的名字、任意的字数和字节上限（归纳法：开始时成立，见下一条）
#[kani::proof]
fn kept_part_base() {
    assert!(keep_ok(&Keep::default(), kani::any(), kani::any()));
}

/// 归纳的那一步：任何一个成立的状态，再看任意一个字还成立。两条合起来：名字多长，留下的那一段都不超过字数、字节上限，
/// 开头结尾都不是点和空白，切口都在两个字中间；没截断的时候一个字不少
#[kani::proof]
fn kept_part_step() {
    let (chars, bytes): (usize, usize) = (kani::any(), kani::any());
    let old = Keep { at: kani::any(), start: kani::any(), end: kani::any(), n: kani::any(), full: kani::any() };
    // 一段文字最长 isize::MAX 字节
    kani::assume(old.at <= isize::MAX as usize && keep_ok(&old, chars, bytes));
    let c: char = kani::any();
    let mut k = old;
    k.step(c, chars, bytes);
    assert!(keep_ok(&k, chars, bytes));
    assert!(k.at == old.at + c.len_utf8());
    if old.n > 0 {
        assert!(k.start == old.start);
    } else if k.n > 0 {
        assert!(k.start == old.at && !edge(c));
    }
    if k.n > 0 && k.end != old.end {
        assert!(k.end == k.at && !edge(c));
    }
    if old.full {
        assert!(k.full && k.n == old.n && (k.n == 0 || k.end == old.end));
    }
    if !k.full && !edge(c) {
        assert!(k.end == k.at);
    }
}

/// 范围：`_` 开头的任意 8 个字节以内（最长的保留名 `CONOUT$` 加上 `_` 正好 8 个）。加了 `_` 的名字不会还是保留名
#[kani::proof]
#[kani::unwind(9)]
fn underscore_frees_reserved_names() {
    let b: [u8; 8] = kani::any();
    let n: usize = kani::any();
    kani::assume(n >= 1 && n <= 8 && b[0] == b'_');
    assert!(!reserved_stem(&b[..n]));
}

/// 清晰度只比大小，4 个格式加上选的那个最多 5 个不同的数，1 到 9 已经排得出所有的先后和相等
fn side() -> Option<u32> {
    let s: u8 = kani::any();
    kani::assume(s <= 9);
    (s > 0).then_some(u32::from(s))
}

fn same_as_ytdlp<const N: usize>(sort: model::Sort) {
    // 没有画面也没有声音的那种格式（预览图）不影响结果，所以格式少一些的表也在里面
    let list: [model::Format; N] = std::array::from_fn(|_| model::Format { row: Row { side: side(), video: kani::any(), audio: kani::any(), marked: kani::any() }, mp4: kani::any(), h264: kani::any() });
    let rows: [Row; N] = std::array::from_fn(|i| list[i].row);
    // 只有声音的表挑不出画面，不管它
    kani::assume(rows.iter().any(|r| r.video));
    let (max, clean): (Option<u32>, bool) = (side(), kani::any());
    let got = model::select(&list, max, clean, sort).and_then(|f| f.row.side);
    assert!(pick::side_of(&rows, max, clean) == got);
}

/// 范围：4 个以内的格式，清晰度、有没有画面和声音、水印、封装、编码随便组合，选什么清晰度、去不去水印都算上。
/// yt-dlp（照源码写的模型）挑中的那一档，就是 `side_of` 说的那一档：不超过所选的里面最大的
#[kani::proof]
#[kani::unwind(6)]
fn picks_the_wanted_side() {
    same_as_ytdlp::<4>(model::Sort::SideFirst);
}

/// issue #26：换回原来的排序（先比 H.264 再比清晰度），上面那条就不成立，Kani 找得出反例
#[kani::proof]
#[kani::unwind(5)]
#[kani::should_panic]
fn old_sort_picks_the_wrong_side() {
    same_as_ytdlp::<3>(model::Sort::CodecFirst);
}

/// 范围：全部 32 位的数。刚下好的那一档下次一定认得出来；认成同一档的，不会比该拿到的低、也不会比选的高（差 8 个像素以内算一样）
#[kani::proof]
fn reuse_keeps_to_the_side() {
    let (have, want, max): (u32, u32, Option<u32>) = (kani::any(), kani::any(), kani::any());
    assert!(pick::same_side(want, want, max));
    if pick::same_side(have, want, max) {
        assert!(have >= want || want - have <= 8);
        if let Some(m) = max {
            assert!(have <= m.max(want) || have - m.max(want) <= 8);
        }
    }
}

/// 范围：1 到 6 位数字，后面什么都不接、接 p、P、k、K。收下来的写法都认得出是多少，不会当成没选
#[kani::proof]
#[kani::unwind(9)]
fn quality_is_never_lost() {
    let mut b: [u8; 7] = kani::any();
    let n: usize = kani::any();
    kani::assume(n >= 1 && n <= 6);
    let mut num = 0u32;
    for i in 0..6 {
        if i < n {
            kani::assume(b[i].is_ascii_digit());
            num = num * 10 + u32::from(b[i] - b'0');
        }
    }
    let end: u8 = kani::any();
    let len = match end {
        0 => n,
        _ => {
            kani::assume(matches!(end, b'p' | b'P' | b'k' | b'K'));
            b[n] = end;
            n + 1
        }
    };
    match pick::parse(&b[..len]) {
        Some(Quality::Side(s)) => assert!(matches!(end, b'k' | b'K') || s == num),
        _ => panic!(),
    }
}

// ---------------------------------------------------------------- M3U8（playlist.rs）

/// 范围：5 档以内，短边随便是多少、有没有写都算上，顺序随便。选出来的不超过要的，而且是不超过的里面最大的；
/// 都比要的大时是最小的。只要有一档写了分辨率，就不会选到没写的（只有声音的）那一路
#[kani::proof]
#[kani::unwind(7)]
fn playlist_picks_the_wanted_side() {
    let sides: [Option<u32>; 5] = kani::any();
    let n: usize = kani::any();
    kani::assume(n >= 1 && n <= 5);
    let want: u32 = kani::any();
    let i = playlist::pick(&sides[..n], want).unwrap();
    assert!(i < n);
    let k: usize = kani::any();
    kani::assume(k < n);
    if let Some(other) = sides[k] {
        let got = sides[i].unwrap();
        if got <= want {
            assert!(other > want || other <= got);
        } else {
            assert!(other >= got);
        }
    }
}

fn level() -> playlist::Level {
    playlist::Level { side: kani::any(), bps: playlist::rate(kani::any()) }
}

/// 范围：任意三档，码率可以是任意浮点数（包括不是数、无穷大）。排序的规则前后一致（排序不会乱、不会崩），
/// 清晰度高的一定在前面
#[kani::proof]
fn sharper_goes_first() {
    use std::cmp::Ordering::*;
    let (a, b, c) = (level(), level(), level());
    assert!(a.bps >= 0.0 && a.bps <= 1e12);
    assert!(playlist::better(a, b) == playlist::better(b, a).reverse());
    if playlist::better(a, b) != Greater && playlist::better(b, c) != Greater {
        assert!(playlist::better(a, c) != Greater);
    }
    if a.side > b.side {
        assert!(playlist::better(a, b) == Less);
    }
}

/// 原来只按码率排，上面那条就不成立，Kani 找得出反例
#[kani::proof]
#[kani::should_panic]
fn old_order_puts_bitrate_first() {
    let (a, b) = (level(), level());
    if a.side > b.side {
        assert!(b.bps.total_cmp(&a.bps) == std::cmp::Ordering::Less);
    }
}

/// 范围：全部 64 位的长度和偏移。一段的结尾不会绕回开头，长度对得上；没写偏移的紧接着上一段，一个字节不多不少
#[kani::proof]
fn byte_ranges_are_contiguous() {
    let (len, off, prev): (u64, Option<u64>, u64) = (kani::any(), kani::any(), kani::any());
    if let Some((start, end)) = playlist::span(len, off, prev) {
        assert!(start <= end && end - start == len && start == off.unwrap_or(prev));
        if let Some((s2, e2)) = playlist::span(kani::any(), None, end) {
            assert!(s2 == end && e2 >= end);
        }
    } else {
        assert!(off.unwrap_or(prev) as u128 + len as u128 > u64::MAX as u128);
    }
}

/// 范围：任意位置、任意大小的一块，任意的一段。块里每一个字节，留下的正好是落在这一段里的那些，不多不少。
/// 每一块都这样，接起来就是要的那一段
#[kani::proof]
fn ignored_range_keeps_exact_bytes() {
    let (pos, n, start, end): (u64, usize, u64, u64) = (kani::any(), kani::any(), kani::any(), kani::any());
    kani::assume(start <= end && pos.checked_add(n as u64).is_some());
    let r = playlist::keep(pos, n, start, end);
    assert!(r.start <= r.end && r.end <= n);
    let i: usize = kani::any();
    kani::assume(i < n);
    let at = pos + i as u64;
    assert!(r.contains(&i) == (at >= start && at < end));
}

/// 范围：任意序号，录了多少次都算（这一次成立，下一次接着它也成立）。同一段不会录两遍；
/// 漏掉的段数报得准；直播重新开始时从新列表里的段接起
#[kani::proof]
fn live_never_repeats_or_hides_a_gap() {
    let (next, first, last): (Option<u64>, u64, u64) = (kani::any(), kani::any(), kani::any());
    kani::assume(first <= last && last < u64::MAX);
    let (start, lost) = playlist::resume(next, first, last);
    // 这次真正录的第一段（列表里从 start 起的）
    let begin = start.max(first);
    match next {
        Some(n) if n <= last || n - last <= 30 => {
            assert!(begin >= n && begin - n == lost);
        }
        _ => {
            assert!(lost == 0 && begin == start && start >= first && start <= last && last - start <= 2);
        }
    }
}

/// 范围：全部浮点数，包括不是数、无穷大。等多久总在 1 到 10 秒之间，换成 Duration 不会崩
#[kani::proof]
fn live_wait_is_sane() {
    let w = playlist::wait_secs(kani::any(), kani::any());
    assert!(w >= 1.0 && w <= 10.0);
    let x: f64 = kani::any();
    assert!(!playlist::good_secs(x) || (x.is_finite() && x >= 0.0));
}

// ---------------------------------------------------------------- 下载任务的状态（flow.rs）

fn any_ask() -> Ask {
    match kani::any::<u8>() % 7 {
        0 => Ask::Pause,
        1 => Ask::Resume,
        2 => Ask::Now,
        3 => Ask::Retry,
        4 => Ask::AutoRetry,
        5 => Ask::Start,
        _ => Ask::Yield,
    }
}

fn any_look() -> Look {
    let state = match kani::any::<u8>() % 5 {
        0 => JobState::Queue,
        1 => JobState::Run,
        2 => JobState::Pause,
        3 => JobState::Done,
        _ => JobState::Failed,
    };
    Look { state, recording: kani::any(), waiting: kani::any(), patchy: kani::any() }
}

/// 范围：状态、标记、动作的每一种组合。下完的不会被拉回去重新下（图集里没下成的几张除外）；
/// 在录的直播不会被暂停、让位；等人选的不会自己开始；暂停了的只有点继续、马上开始才会动；失败的只有重试才会动
#[kani::proof]
fn job_states_follow_the_rules() {
    let (l, a) = (any_look(), any_ask());
    let Some(to) = flow::after(l, a) else { return };
    match l.state {
        JobState::Done => assert!(a == Ask::Retry && l.patchy && to == JobState::Queue),
        JobState::Failed => assert!(matches!(a, Ask::Retry | Ask::AutoRetry) && to == JobState::Queue),
        JobState::Pause => assert!(matches!(a, Ask::Resume | Ask::Now) && !l.waiting && to == JobState::Queue),
        JobState::Run if l.recording => assert!(to == JobState::Run && !flow::stops(a)),
        JobState::Queue | JobState::Run => assert!(matches!(to, JobState::Queue | JobState::Run) || a == Ask::Pause),
    }
    // 开始只有调度器说了算；下完、失败只有跑完了才算数，点什么都变不成
    assert!(to != JobState::Run || a == Ask::Start || l.state == JobState::Run);
    assert!(!matches!(to, JobState::Done | JobState::Failed));
}

/// 范围：多少个任务、同时下几个都算（一个一个问，每一步都成立）。占位置的不超过设的并发数；
/// 有空位就不让能开始的等着；录直播、点了「马上开始」的不会被停；同一个链接的另一个在下时不开始
#[kani::proof]
fn seats_are_never_oversold() {
    let (most, used): (usize, usize) = (kani::any(), kani::any());
    kani::assume(used <= most);
    let mut slots = most - used;
    let (running, free): (bool, bool) = (kani::any(), kani::any());
    let blocked = kani::any::<bool>() && !running;
    let t = flow::turn(&mut slots, running, free, blocked);
    let runs = match t {
        Turn::Start => true,
        Turn::Leave => running,
        Turn::Yield => false,
    };
    assert!(slots == most - used - usize::from(runs && !free) && used + usize::from(runs && !free) <= most);
    assert!(t != Turn::Start || (!running && !blocked));
    assert!(t != Turn::Yield || (running && !free));
    assert!(runs || blocked || (!free && slots == 0));
}

/// 一个任务：状态，加上「正在跑」的登记。下面每一步都是 `queue.rs` 里拿着锁一次做完的
#[derive(Clone, Copy)]
struct Live {
    look: Look,
    on: bool,
}

impl Live {
    /// 点了暂停、写着已暂停，就一定没有在跑；失败了的也没有在跑
    fn honest(&self) -> bool {
        !self.on || !(matches!(self.look.state, JobState::Pause) && !self.look.waiting || self.look.state == JobState::Failed)
    }

    fn step(&mut self) {
        match kani::any::<u8>() % 5 {
            // `shift`、`start`
            0 => {
                let a = any_ask();
                if a == Ask::Start && self.on {
                    return;
                }
                if let Some(s) = flow::after(self.look, a) {
                    self.look.state = s;
                    self.on = (self.on || a == Ask::Start) && !flow::stops(a);
                }
            }
            // `settle`：还登记着才算数
            1 if self.on => {
                if kani::any() {
                    self.look.state = JobState::Failed;
                }
                self.on = false;
            }
            // 下好了（后面可能还有预设的步骤）；已经被停下来的那一次，也可能刚好在这一刻下好
            2 => self.look.state = JobState::Done,
            // 读出来是播放列表，停下来等人选
            3 => {
                self.look.state = JobState::Pause;
                self.look.waiting = true;
            }
            // 开始录、录完；图集少了几张
            4 => {
                self.look.recording = kani::any();
                self.look.patchy = kani::any();
            }
            _ => {}
        }
    }
}

/// 范围：从任何一个说得通的样子出发，随便发生什么，还是说得通（所以点多少次、什么顺序都算）：写着已暂停的，没有偷偷在下
#[kani::proof]
fn paused_means_stopped() {
    let mut j = Live { look: any_look(), on: kani::any() };
    kani::assume(j.honest());
    j.step();
    assert!(j.honest());
}

/// 原来暂停是两步：先停下、再改状态。两步中间调度器插进来一次，上面那条就不成立，Kani 找得出反例
#[kani::proof]
#[kani::should_panic]
fn old_two_step_pause_leaks() {
    let mut j = Live { look: any_look(), on: kani::any() };
    kani::assume(j.honest() && matches!(j.look.state, JobState::Queue | JobState::Run));
    j.on = false;
    j.step();
    j.look.state = JobState::Pause;
    assert!(j.honest());
}
