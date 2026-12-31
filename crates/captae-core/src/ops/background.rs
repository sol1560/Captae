//! 启动后在后台做的几件事。常驻的进程（桌面端，以后的服务器）启动时调一次 [`start`]；
//! 命令行、MCP 临时起的 `Core` 不调（它们跑完就退出）。
//!
//! 1. **补归类**：启动 20 秒后 `categorize::sweep`。素材库整理过、开着自动归类时，补上还没归类的（上次没分成的、Captae 关着时命令行下的）。
//! 2. **补逐句字幕**：启动 30 秒后 `subtitle::backfill_cues`，把有文字稿、旁边有 .srt / .vtt 的旧素材读进来（搜台词用），一次最多 500 条，不联网；读进了就发素材库事件。
//! 3. **订阅定时检查**：先 `subs::reconcile` 对一遍账（队列已经恢复好了：上次加进下载、但队列里没有了的条目改回新的，任务编号换成这次的），
//!    60 秒后看一遍到期的，之后每 10 分钟看一遍（每个订阅 6 小时到期，到期时间各不相同，不会一起打网站），查出新的发 `subs` 事件。
//!
//! 4. **看直播间**（2026-12-30）：10 秒后开始，每 15 秒看一眼有没有到点的直播间（每个一分钟查一次，`live.rs`）。
//! 5. **搜画面的后台队列**（1.0 第 2 阶段加的）：`vision::index::spawn`，启动 45 秒后开始一条条看素材里的画面；间隔写在 `vision/index.rs`。
//!
//! 1.0 之前前三段写在桌面端的 `main.rs` 和 `subs_cmds.rs` 里，间隔和延迟原样搬过来。

use crate::Core;
use std::time::Duration;
use tokio::task::JoinHandle;

/// 各件事隔多久做。[`Timing::default`] 是正式用的；测试里换成短的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// 启动多久以后补归类
    pub sweep_after: Duration,
    /// 启动多久以后补逐句字幕
    pub backfill_after: Duration,
    /// 补逐句字幕一次最多几条
    pub backfill_max: usize,
    /// 启动多久以后第一次看到期的订阅
    pub subs_after: Duration,
    /// 之后每隔多久看一遍
    pub subs_every: Duration,
    /// 启动多久以后开始看直播间
    pub live_after: Duration,
    /// 之后每隔多久看一眼有没有到点的
    pub live_every: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { sweep_after: Duration::from_secs(20), backfill_after: Duration::from_secs(30), backfill_max: 500, subs_after: Duration::from_secs(60), subs_every: Duration::from_secs(600), live_after: Duration::from_secs(10), live_every: Duration::from_secs(15) }
    }
}

/// 后台那几件事的句柄。丢掉它不会停（桌面端一直跑到退出）；服务器收到停止信号时可以调 [`Background::stop`]
#[derive(Debug)]
pub struct Background {
    tasks: Vec<JoinHandle<()>>,
}

impl Background {
    /// 停掉还没做完的（正在查的那个订阅查到一半也停）
    pub fn stop(&self) {
        for t in &self.tasks {
            t.abort();
        }
    }

    /// 是不是都结束了（订阅那个循环不会自己结束，所以只有 `stop` 之后才会是真的）
    pub fn finished(&self) -> bool {
        self.tasks.iter().all(|t| t.is_finished())
    }
}

/// 启动后台工作，间隔照正式的（[`Timing::default`]）。要在 tokio 运行时里调
pub fn start(core: Core) -> Background {
    start_with(core, Timing::default())
}

/// 同 [`start`]，间隔自己给
pub fn start_with(core: Core, t: Timing) -> Background {
    // 订阅对账是同步的、马上做：要赶在页面第一次读订阅之前
    crate::subs::reconcile(&core);
    let sweep = {
        let c = core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(t.sweep_after).await;
            crate::categorize::sweep(&c).await;
        })
    };
    let backfill = {
        let c = core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(t.backfill_after).await;
            if crate::subtitle::backfill_cues(&c, t.backfill_max).await > 0 {
                c.emit_library();
            }
        })
    };
    let live = {
        let c = core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(t.live_after).await;
            loop {
                crate::live::check_due(&c).await;
                tokio::time::sleep(t.live_every).await;
            }
        })
    };
    let c2 = core.clone();
    let subs = tokio::spawn(async move {
        tokio::time::sleep(t.subs_after).await;
        loop {
            check_due_subs(&core).await;
            tokio::time::sleep(t.subs_every).await;
        }
    });
    // 搜画面的后台队列（vision/index.rs，启动 45 秒后开始）：一条条看素材里的画面，空闲时做；开关关着、模型没下时只是等着
    let frames = crate::vision::index::spawn(c2);
    Background { tasks: vec![sweep, backfill, live, subs, frames] }
}

/// 看一遍到期的订阅，有就查，查出新的发 `subs` 事件。回查了几个
pub async fn check_due_subs(core: &Core) -> usize {
    let Ok(ids) = crate::subs::due(core) else { return 0 };
    if ids.is_empty() {
        return 0;
    }
    let (news, _) = crate::subs::check_many(core, &ids).await;
    crate::subs::tell(core, news);
    ids.len()
}
