//! 下载任务状态的规则：点了什么、到了什么时候，状态能变成什么；调度器轮到一个任务时给不给它开始。
//!
//! 只有规则，不碰锁和进程。`queue.rs` 改状态都先问这里（`Core::shift`），`proofs.rs` 用 Kani 证明（docs/DESIGN.md 11.1）。

use crate::model::JobState::{self, Done, Failed, Pause, Queue, Run};

/// 定规则时要看的几样
#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub state: JobState,
    /// 正在录直播，或者正在保存录到的部分：停下来再接着录，中间会缺一段
    pub recording: bool,
    /// 停着等人选：播放列表选条目、选存到哪。选好了才能开始
    pub waiting: bool,
    /// 图集里有没下成的几张：下完了也能再下那几张
    pub patchy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    Pause,
    Resume,
    /// 马上开始
    Now,
    Retry,
    /// 到点自动重试
    AutoRetry,
    /// 调度器：开始
    Start,
    /// 调度器：让出位置，回去排队
    Yield,
}

/// 状态该变成什么。None：这时候不该动它
pub fn after(l: Look, ask: Ask) -> Option<JobState> {
    match (ask, l.state) {
        (Ask::Pause, Queue | Run) if !l.recording => Some(Pause),
        (Ask::Resume | Ask::Now, Pause) if !l.waiting => Some(Queue),
        (Ask::Now, Queue | Run) => Some(l.state),
        (Ask::Retry | Ask::AutoRetry, Failed) => Some(Queue),
        (Ask::Retry, Done) if l.patchy => Some(Queue),
        (Ask::Start, Queue | Run) => Some(Run),
        (Ask::Yield, Queue | Run) if !l.recording => Some(Queue),
        _ => None,
    }
}

/// 状态改了以后，正在跑的要不要结束掉
pub fn stops(ask: Ask) -> bool {
    matches!(ask, Ask::Pause | Ask::Yield)
}

/// 调度器轮到一个任务时怎么办
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Turn {
    Start,
    /// 已经在跑，接着跑；或者还没跑，接着等
    Leave,
    /// 在跑，但是没有位置了：让出来
    Yield,
}

/// 按先后一个一个问。`slots`：还剩几个位置，给了一个就少一个。
/// `free`：不占位置（点了「马上开始」的、录直播的）；`blocked`：现在不能开始（同一个链接的另一个正在下）
pub fn turn(slots: &mut usize, running: bool, free: bool, blocked: bool) -> Turn {
    if blocked && !running {
        return Turn::Leave;
    }
    if !free {
        match slots.checked_sub(1) {
            Some(n) => *slots = n,
            None => return if running { Turn::Yield } else { Turn::Leave },
        }
    }
    if running {
        Turn::Leave
    } else {
        Turn::Start
    }
}
