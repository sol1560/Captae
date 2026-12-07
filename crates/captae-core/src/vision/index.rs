//! 后台队列：一条条看素材里的画面（抽帧、算向量、存进素材库）。
//!
//! - **排队**：不另存一份队列，每次问素材库「还有哪些视频、图片没用现在的型号看过」，新入库的在前。
//!   所以新下载的自动排上，已有的一条条补；退出重开接着做（看完一条存一条，看到一半的那条重来）；换了型号、精度（[`super::model_tag`]）就都重新看。
//! - **只在空闲时做**：有下载在跑、有转换 / 剪辑 / 字幕这些后台任务在跑时让路，等它们完了再接着；一条长视频看到一半时也是每帧看一眼。
//! - **暂停、继续、关掉、重新来过**：都是素材库里的记号（[`super::store`] 的 `vision_meta`），这个循环每一帧都看一眼。
//! - **模型自检**：模型在、还没核对过时先自检（[`super::ensure_checked`]）；没过就不看（这台电脑上这种精度算不对，建出来的索引搜不出东西）。
//! - **状态**：看完一条、开始 / 停下时发 `frame_index` 事件（[`super::tell`]）。
//!
//! 常驻的进程启动时调一次 [`spawn`]（`ops::background` 里）；命令行、MCP 临时起的 `Core` 不调（它们只查，不建）。

#[cfg(feature = "vision")]
use super::frames::{self, Shot};
use super::store::{self, NewFrame, Pending};
use super::model_tag;
use crate::{Core, Event};
#[cfg(feature = "vision")]
use anyhow::anyhow;
use anyhow::Result;
use futures_util::future::BoxFuture;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

/// 循环里各处等多久。[`Timing::default`] 是正式用的；测试里换成短的
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// 启动多久以后开始（让启动时的别的事先做完）
    pub start_after: Duration,
    /// 没事做（都看完了、关着、暂停着、模型没下）时隔多久自己醒一次；有事会被叫醒（新入库、点了继续、模型下好了）
    pub idle: Duration,
    /// 在让路（有下载、转换在跑）时隔多久再看一眼
    pub busy: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { start_after: Duration::from_secs(45), idle: Duration::from_secs(120), busy: Duration::from_secs(5) }
    }
}

/// 看一条素材时循环交给后台那一步的把手：问「还接着做吗」
pub struct Ctl<'a> {
    core: &'a Core,
    t: Timing,
    /// 开始看这条素材时「重新来过」的次数
    epoch: u64,
}

/// 这次没看成、但不是这条素材的毛病，过一阵再试（`store::later`）：文件这时不在、对象存储取不回来、模型起不来
#[derive(Debug)]
pub struct Later(pub String);

impl std::fmt::Display for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Later {}

#[cfg(any(feature = "vision", test))]
fn later(e: impl std::fmt::Display) -> anyhow::Error {
    anyhow::Error::new(Later(e.to_string()))
}

impl Ctl<'_> {
    /// 每帧之间调：有下载、转换在跑就在这里等；回 false 是不做了（关掉、暂停、模型删了），这条素材看到一半的丢掉、下次重来
    pub async fn keep_going(&self) -> bool {
        loop {
            // 中途点了「重新来过」：截好的小图已经被清掉了，这条从头再来
            if !runnable(self.core) || self.core.vision.epoch.load(std::sync::atomic::Ordering::SeqCst) != self.epoch {
                return false;
            }
            if !busy(self.core) {
                return true;
            }
            tokio::time::sleep(self.t.busy).await;
        }
    }
}

/// 「抽帧 + 算向量」那一步。正式的是 [`Real`]（ffmpeg + 图片塔）；测试里换成假的，不用模型也能测队列
pub trait Backend: Send + Sync {
    /// 这条素材的帧和向量。回 `Ok(None)`：中途不做了（[`Ctl::keep_going`] 回了 false）
    fn frames<'a>(&'a self, core: &'a Core, a: &'a Pending, ctl: &'a Ctl<'a>) -> BoxFuture<'a, Result<Option<Vec<NewFrame>>>>;
}

/// 现在能不能做：开着、没暂停、模型在、这个程序算得了、模型自检过了
pub fn runnable(core: &Core) -> bool {
    super::enabled(core) && !super::paused(core) && super::have_model(core) && super::available(core) && super::usable(core)
}

/// 要不要让路：有下载在跑，或者有转换、剪辑、字幕、预设这些后台任务在跑
pub fn busy(core: &Core) -> bool {
    core.tasks_running() > 0 || core.jobs().iter().any(|j| j.state == crate::JobState::Run)
}

/// 正式的那一步：ffmpeg 扫镜头、截帧，图片塔算向量。小图留在 [`super::frame_path`]（搜索结果里显示）
#[cfg(feature = "vision")]
pub struct Real;

#[cfg(feature = "vision")]
impl Backend for Real {
    fn frames<'a>(&'a self, core: &'a Core, a: &'a Pending, ctl: &'a Ctl<'a>) -> BoxFuture<'a, Result<Option<Vec<NewFrame>>>> {
        Box::pin(async move {
            // 模型起不来、文件取不回来、文件这时不在：都不是这条素材的毛病，过一阵再试（不记成「没看成」）
            let e = super::embedder(core).map_err(|e| later(format!("{e:#}")))?;
            let tools = core.toolbox();
            // 保存位置是对象存储时文件多半不在本地：先取回临时盘，拿着把手到这条素材看完（本地卷什么都不做）
            let _held = core.hold(&a.path).await.map_err(|e| later(format!("{e:#}")))?;
            if !a.path.exists() {
                return Err(later(crate::tr!("文件已经不在了：{path}", path = a.path.display())));
            }
            let dir = super::frames_dir(core).join(a.id.to_string());
            let _ = tokio::fs::remove_dir_all(&dir).await;
            let shots: Vec<Shot> = if a.kind == "image" {
                vec![Shot { t: 0.0, kind: "image" }]
            } else {
                let samples = frames::scan(&tools, &a.path).await?;
                let p = frames::plan(&samples);
                frames::cap(if p.is_empty() { frames::fallback(a.duration) } else { p }, frames::MAX_FRAMES)
            };
            let mut out = Vec::with_capacity(shots.len());
            for s in shots {
                if !ctl.keep_going().await {
                    let _ = tokio::fs::remove_dir_all(&dir).await;
                    return Ok(None);
                }
                let at_ms = (s.t * 1000.0).round() as i64;
                let jpg = super::frame_path(core, a.id, at_ms);
                let got = if a.kind == "image" { frames::still(&tools, &a.path, &jpg).await } else { frames::grab(&tools, &a.path, s.t, &jpg).await };
                if let Err(err) = got {
                    // 个别帧截不出来（时间戳落在结尾以后、坏帧）：跳过这一帧；一帧都没有时下面报错
                    tracing::debug!("搜画面：素材 {} 第 {:.1} 秒截不出来：{err:#}", a.id, s.t);
                    continue;
                }
                let (e2, p2) = (e.clone(), jpg.clone());
                match tokio::task::spawn_blocking(move || e2.image(&p2)).await? {
                    Ok(vec) => out.push(NewFrame { at_ms, kind: s.kind, vec }),
                    Err(err) => {
                        let _ = tokio::fs::remove_file(&jpg).await;
                        // 模型本身起不来（文件坏了、运行库加载不了）：不是这条素材的问题，整条往上报，过一阵再试
                        if out.is_empty() {
                            return Err(later(format!("{err:#}")));
                        }
                        tracing::debug!("搜画面：素材 {} 第 {:.1} 秒算不出向量：{err:#}", a.id, s.t);
                    }
                }
            }
            if out.is_empty() {
                return Err(anyhow!("no frames"));
            }
            Ok(Some(out))
        })
    }
}

fn backend(core: &Core) -> Option<std::sync::Arc<dyn Backend>> {
    if let Some(b) = core.vision.backend.lock().unwrap().clone() {
        return Some(b);
    }
    #[cfg(feature = "vision")]
    {
        Some(std::sync::Arc::new(Real))
    }
    #[cfg(not(feature = "vision"))]
    {
        None
    }
}

/// 看一条素材。回 true：这条有了结果（看完了，或者记成没看成）；false：中途不做了
async fn one(core: &Core, b: &dyn Backend, a: &Pending, t: Timing) -> bool {
    *core.vision.current.lock().unwrap() = Some(a.id);
    let started = std::time::Instant::now();
    let epoch = core.vision.epoch.load(std::sync::atomic::Ordering::SeqCst);
    let r = b.frames(core, a, &Ctl { core, t, epoch }).await;
    *core.vision.current.lock().unwrap() = None;
    match r {
        // 看的时候点了「重新来过」（正好在最后一帧之后）：这一遍不算
        Ok(Some(_)) if core.vision.epoch.load(std::sync::atomic::Ordering::SeqCst) != epoch => {
            let _ = std::fs::remove_dir_all(super::frames_dir(core).join(a.id.to_string()));
            false
        }
        Ok(Some(frames)) => {
            let n = frames.len();
            match store::save(&core.lib, a.id, model_tag(), &frames) {
                Ok(true) => tracing::info!("搜画面：素材 {} 看完了，{n} 帧，{:.1} 秒", a.id, started.elapsed().as_secs_f64()),
                // 看的时候素材被删了：小图也删掉
                Ok(false) => {
                    let _ = std::fs::remove_dir_all(super::frames_dir(core).join(a.id.to_string()));
                }
                Err(e) => {
                    tracing::warn!("搜画面：素材 {} 的画面没存进去：{e:#}", a.id);
                    let _ = store::fail(&core.lib, a.id, model_tag(), &e.to_string());
                }
            }
            true
        }
        Ok(None) => false,
        Err(e) => {
            // 模型在刚才被删了（或者还没下完）：不算这条素材没看成
            if !super::have_model(core) {
                return false;
            }
            if e.downcast_ref::<Later>().is_some() {
                tracing::info!("搜画面：素材 {} 这次没看成，过一阵再试：{e:#}", a.id);
                let _ = store::later(&core.lib, a.id, model_tag(), &e.to_string());
                return true;
            }
            tracing::info!("搜画面：素材 {} 没看成：{e:#}", a.id);
            let _ = store::fail(&core.lib, a.id, model_tag(), &e.to_string());
            true
        }
    }
}

/// 等到被叫醒、素材库变了，或者过了 `dur`
async fn wait(core: &Core, rx: &mut broadcast::Receiver<Event>, dur: Duration) {
    let sleep = tokio::time::sleep(dur);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            _ = core.vision.wake.notified() => return,
            _ = &mut sleep => return,
            e = rx.recv() => match e {
                Ok(Event::Library) | Ok(Event::Finished { .. }) | Err(broadcast::error::RecvError::Lagged(_)) => return,
                Ok(_) => {}
                Err(broadcast::error::RecvError::Closed) => {
                    (&mut sleep).await;
                    return;
                }
            },
        }
    }
}

/// 素材删了以后留下的小图目录：清掉（向量是外键连带删的，小图是文件，要自己删）
fn sweep_thumbs(core: &Core) {
    let Ok(keep) = store::assets_with_frames(&core.lib) else { return };
    let Ok(rd) = std::fs::read_dir(super::frames_dir(core)) else { return };
    let current = *core.vision.current.lock().unwrap();
    for e in rd.flatten() {
        let id = e.file_name().to_str().and_then(|s| s.parse::<i64>().ok());
        if id.is_some_and(|id| !keep.contains(&id) && current != Some(id)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// 起后台队列，间隔照正式的。要在 tokio 运行时里调
pub fn spawn(core: Core) -> JoinHandle<()> {
    spawn_with(core, Timing::default())
}

/// 同 [`spawn`]，间隔自己给
pub fn spawn_with(core: Core, t: Timing) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut rx = core.subscribe();
        tokio::time::sleep(t.start_after).await;
        let mut swept = 0u32;
        loop {
            super::release_idle(&core);
            // 模型在、开着：没核对过就先自检（有记录时只是读一个小文件）。暂停着也做：结论要显示在状态里
            if super::enabled(&core) && super::have_model(&core) && super::available(&core) {
                super::ensure_checked(&core).await;
            }
            if !runnable(&core) {
                super::tell(&core);
                wait(&core, &mut rx, t.idle).await;
                continue;
            }
            if busy(&core) {
                tokio::time::sleep(t.busy).await;
                continue;
            }
            let next = store::pending(&core.lib, model_tag(), 1).ok().and_then(|mut v| v.pop());
            let (Some(a), Some(b)) = (next, backend(&core)) else {
                // 都看完了：顺带清一次删掉的素材留下的小图
                if swept == 0 {
                    let c = core.clone();
                    let _ = tokio::task::spawn_blocking(move || sweep_thumbs(&c)).await;
                }
                swept = (swept + 1) % 30;
                super::tell(&core);
                wait(&core, &mut rx, t.idle).await;
                continue;
            };
            swept = 0;
            one(&core, b.as_ref(), &a, t).await;
            super::tell(&core);
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::library::NewAsset;
    use crate::vision::quant::tests::Rng;
    use anyhow::anyhow;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    pub(crate) async fn core(dir: &std::path::Path) -> Core {
        Core::open(crate::Options { paths: crate::Paths::portable(dir), sidecar_dir: None, restore: false }).await.unwrap()
    }

    pub(crate) fn add(c: &Core, kind: &str, name: &str) -> i64 {
        let path = c.paths.movies.join(name);
        std::fs::write(&path, b"x").unwrap();
        c.lib.add(&NewAsset { kind: kind.into(), title: name.into(), path, duration: Some(60.0), ..Default::default() }).unwrap()
    }

    /// 假的「抽帧 + 算向量」：每条素材 `per` 帧，每帧等 `delay`，向量由素材编号和第几帧定（每次算都一样）。记下看过哪些素材
    pub(crate) struct Fake {
        pub per: usize,
        pub delay: Duration,
        pub seen: Mutex<Vec<i64>>,
        pub frames_done: AtomicUsize,
        /// 这些素材看不成
        pub broken: Vec<i64>,
    }

    impl Fake {
        pub fn new(per: usize, delay_ms: u64) -> Arc<Fake> {
            Arc::new(Fake { per, delay: Duration::from_millis(delay_ms), seen: Mutex::new(vec![]), frames_done: AtomicUsize::new(0), broken: vec![] })
        }
        pub fn vec(asset: i64, k: usize) -> Vec<f32> {
            Rng(0x9E3779B97F4A7C15 ^ ((asset as u64) << 20) ^ (k as u64 + 1)).unit()
        }
    }

    impl Backend for Fake {
        fn frames<'a>(&'a self, _core: &'a Core, a: &'a Pending, ctl: &'a Ctl<'a>) -> BoxFuture<'a, Result<Option<Vec<NewFrame>>>> {
            Box::pin(async move {
                if self.broken.contains(&a.id) {
                    return Err(anyhow!("读不了"));
                }
                if !a.path.exists() {
                    return Err(later("文件已经不在了"));
                }
                let n = if a.kind == "image" { 1 } else { self.per };
                let mut out = vec![];
                for k in 0..n {
                    if !ctl.keep_going().await {
                        return Ok(None);
                    }
                    tokio::time::sleep(self.delay).await;
                    self.frames_done.fetch_add(1, Ordering::SeqCst);
                    out.push(NewFrame { at_ms: k as i64 * 30_000, kind: if a.kind == "image" { "image" } else { "shot" }, vec: Fake::vec(a.id, k) });
                }
                self.seen.lock().unwrap().push(a.id);
                Ok(Some(out))
            })
        }
    }

    pub(crate) const FAST: Timing = Timing { start_after: Duration::from_millis(5), idle: Duration::from_millis(40), busy: Duration::from_millis(15) };

    pub(crate) fn use_fake(c: &Core, f: Arc<Fake>) {
        *c.vision.backend.lock().unwrap() = Some(f);
    }

    async fn until(what: &str, mut ok: impl FnMut() -> bool) {
        for _ in 0..400 {
            if ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("等了 4 秒还没有：{what}");
    }

    #[tokio::test]
    async fn indexes_everything_newest_first_and_picks_up_new_assets() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let a = add(&c, "video", "a.mp4");
        tokio::time::sleep(Duration::from_millis(3)).await;
        let b = add(&c, "image", "b.png");
        let au = add(&c, "audio", "c.mp3");
        let fake = Fake::new(3, 1);
        use_fake(&c, fake.clone());
        let st = crate::vision::status(&c);
        assert!(st.enabled && st.available && st.model.have && !st.paused);
        assert_eq!((st.indexed, st.total, st.frames), (0, 2, 0));

        let mut rx = c.subscribe();
        let h = spawn_with(c.clone(), FAST);
        until("两条都看完", || crate::vision::status(&c).indexed == 2).await;
        // 新入库的先看；音频不看
        assert_eq!(*fake.seen.lock().unwrap(), vec![b, a]);
        assert!(!fake.seen.lock().unwrap().contains(&au));
        let st = crate::vision::status(&c);
        assert_eq!((st.indexed, st.total, st.frames), (2, 2, 4));
        // 状态变了发过事件
        let mut told = false;
        while let Ok(e) = rx.try_recv() {
            told |= matches!(e, Event::FrameIndex { .. });
        }
        assert!(told);

        // 新入库一条：发素材库事件，队列被叫醒、自动排上
        let d = add(&c, "video", "d.mp4");
        c.emit_library();
        until("新入库的也看完", || crate::vision::status(&c).indexed == 3).await;
        assert_eq!(fake.seen.lock().unwrap().last(), Some(&d));
        assert_eq!(crate::vision::loaded(&c).unwrap().len(), 7);

        // 素材删了：向量跟着没了，内存里的那份下次读也跟着变
        c.lib.remove(a).unwrap();
        assert_eq!(crate::vision::loaded(&c).unwrap().len(), 4);
        assert_eq!(crate::vision::status(&c).total, 2);
        h.abort();
    }

    #[tokio::test]
    async fn pause_resume_and_turning_it_off() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        for i in 0..6 {
            add(&c, "video", &format!("v{i}.mp4"));
        }
        let fake = Fake::new(4, 8);
        use_fake(&c, fake.clone());
        let h = spawn_with(c.clone(), FAST);
        until("看完第一条", || crate::vision::status(&c).indexed >= 1).await;
        // 暂停：正在看的那条丢掉，之后不再往下看
        let st = crate::vision::set(&c, "pause", Some(true)).unwrap();
        assert!(st.paused);
        tokio::time::sleep(Duration::from_millis(120)).await;
        let at = crate::vision::status(&c).indexed;
        let frames = fake.frames_done.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(crate::vision::status(&c).indexed, at, "暂停着不该再往下看");
        assert_eq!(fake.frames_done.load(Ordering::SeqCst), frames);
        assert!(at < 6);
        // 继续：接着看完
        assert!(!crate::vision::set(&c, "pause", Some(false)).unwrap().paused);
        until("继续以后再看一条", || crate::vision::status(&c).indexed > at).await;
        // 关掉：停；状态里 enabled 是假的
        let st = crate::vision::set(&c, "enable", Some(false)).unwrap();
        assert!(!st.enabled);
        tokio::time::sleep(Duration::from_millis(120)).await;
        let at = crate::vision::status(&c).indexed;
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(crate::vision::status(&c).indexed, at);
        // 再打开：看完
        crate::vision::set(&c, "enable", Some(true)).unwrap();
        until("都看完", || crate::vision::status(&c).indexed == 6).await;
        // 重新来过：清掉，从头再看
        let st = crate::vision::set(&c, "rebuild", None).unwrap();
        assert_eq!((st.indexed, st.frames), (0, 0));
        until("重新来过以后又都看完", || crate::vision::status(&c).indexed == 6).await;
        assert!(fake.seen.lock().unwrap().len() >= 12);
        h.abort();
    }

    #[tokio::test]
    async fn continues_after_a_restart_and_skips_what_it_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        let (first, broken);
        {
            let c = core(dir.path()).await;
            let ids: Vec<i64> = (0..5).map(|i| add(&c, "video", &format!("v{i}.mp4"))).collect();
            broken = ids[0];
            let fake = Fake::new(3, 6);
            use_fake(&c, fake.clone());
            let h = spawn_with(c.clone(), FAST);
            until("看完两条", || crate::vision::status(&c).indexed >= 2).await;
            // 退出（正在看的那条没存）
            h.abort();
            first = fake.seen.lock().unwrap().clone();
            assert!(first.len() >= 2 && first.len() < 5);
        }
        // 重开：看过的不再看，接着看剩下的；有一条读不了，记成没看成，不卡住
        let c = core(dir.path()).await;
        let fake = Arc::new(Fake { per: 3, delay: Duration::from_millis(1), seen: Mutex::new(vec![]), frames_done: AtomicUsize::new(0), broken: vec![broken] });
        use_fake(&c, fake.clone());
        let before = crate::vision::status(&c);
        assert_eq!(before.total, 5);
        assert!(before.indexed >= 2, "上次看过的还在：{before:?}");
        let h = spawn_with(c.clone(), FAST);
        until("剩下的看完", || crate::vision::status(&c).indexed == 5).await;
        let second = fake.seen.lock().unwrap().clone();
        assert!(second.iter().all(|id| !first[..before.indexed as usize].contains(id)), "重开以后没有重看：上次 {first:?}，这次 {second:?}");
        assert!(!second.contains(&broken));
        assert_eq!(crate::vision::status(&c).frames, 4 * 3);
        h.abort();
    }

    /// 文件这时不在（外接硬盘没插）：不记成「没看成」，过一阵再排；回来了就看
    #[tokio::test]
    async fn a_file_that_is_away_is_tried_again_later() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let here = add(&c, "video", "here.mp4");
        let away = add(&c, "video", "away.mp4");
        let path = c.lib.get(away).unwrap().unwrap().path;
        std::fs::remove_file(&path).unwrap();
        let fake = Fake::new(2, 1);
        use_fake(&c, fake.clone());
        let h = spawn_with(c.clone(), FAST);
        until("两条都有了结果", || crate::vision::status(&c).indexed == 2).await;
        assert_eq!(*fake.seen.lock().unwrap(), vec![here]);
        let state = |id: i64| c.lib.with_db(|db| Ok(db.query_row("SELECT state FROM frame_assets WHERE asset_id = ?1", [id], |r| r.get::<_, String>(0))?)).unwrap();
        assert_eq!((state(here), state(away)), ("done".to_string(), "later".to_string()));
        assert!(store::pending(&c.lib, model_tag(), 10).unwrap().is_empty(), "刚记下的先不排");
        // 文件回来了、过了那一阵：再排一次，这回看成了
        std::fs::write(&path, b"x").unwrap();
        c.lib.with_db(|db| Ok(db.execute("UPDATE frame_assets SET at = at - ?1 WHERE asset_id = ?2", rusqlite::params![store::RETRY_LATER_MS + 1, away])?)).unwrap();
        assert_eq!(store::pending(&c.lib, model_tag(), 10).unwrap().iter().map(|p| p.id).collect::<Vec<_>>(), vec![away]);
        c.vision.wake.notify_one();
        until("回来的那条看完", || state(away) == "done").await;
        assert_eq!(crate::vision::status(&c).frames, 4);
        h.abort();
    }

    /// 看到一半点「重新来过」：这一条从头再看，不把被清掉小图的那几帧当成看完了存进去
    #[tokio::test]
    async fn rebuild_in_the_middle_of_an_asset_starts_it_over() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let id = add(&c, "video", "long.mp4");
        let fake = Fake::new(6, 25);
        use_fake(&c, fake.clone());
        let h = spawn_with(c.clone(), FAST);
        until("看了两帧", || fake.frames_done.load(Ordering::SeqCst) >= 2).await;
        crate::vision::rebuild(&c).unwrap();
        assert!(fake.seen.lock().unwrap().is_empty(), "第一遍还没看完");
        until("重新看完", || crate::vision::status(&c).indexed == 1).await;
        // 第一遍在点的那一刻就停了（没有把 6 帧截完），第二遍从头截了 6 帧
        assert_eq!(*fake.seen.lock().unwrap(), vec![id]);
        let done = fake.frames_done.load(Ordering::SeqCst);
        assert!((8..12).contains(&done), "第一遍中途停下、第二遍 6 帧：一共 {done} 帧");
        assert_eq!(crate::vision::status(&c).frames, 6);
        h.abort();
    }

    #[tokio::test]
    async fn another_model_tag_means_everything_is_looked_at_again() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let ids: Vec<i64> = (0..3).map(|i| add(&c, "video", &format!("v{i}.mp4"))).collect();
        // 素材库里留着另一种精度算的向量（素材库从 Mac 搬到 Windows 就是这样：int8 → fp16）
        let other = crate::vision::Precision::ALL.into_iter().find(|p| *p != crate::vision::Precision::current()).unwrap().tag();
        assert_ne!(other, model_tag());
        let mut r = Rng(1);
        for id in &ids {
            store::save(&c.lib, *id, other, &[NewFrame { at_ms: 0, kind: "shot", vec: r.unit() }]).unwrap();
        }
        let fake = Fake::new(2, 1);
        use_fake(&c, fake.clone());
        let st = crate::vision::status(&c);
        assert_eq!((st.indexed, st.frames), (0, 0), "别的精度算的不算看过");
        assert!(crate::vision::loaded(&c).unwrap().is_empty(), "也不拿来比");
        let h = spawn_with(c.clone(), FAST);
        until("用现在的型号都重看一遍", || crate::vision::status(&c).indexed == 3).await;
        assert_eq!(crate::vision::loaded(&c).unwrap().len(), 6);
        assert_eq!(store::load(&c.lib, other).unwrap().len(), 0, "旧的被换掉了");
        h.abort();
    }

    #[tokio::test]
    async fn gives_way_while_a_background_task_runs() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        add(&c, "video", "a.mp4");
        let fake = Fake::new(2, 1);
        use_fake(&c, fake.clone());
        // 一个跑 200 毫秒的后台任务（转换、剪辑都是这种）
        let done = Arc::new(AtomicU64::new(0));
        let task = tokio::spawn({
            let (c, done) = (c.clone(), done.clone());
            async move {
                let _ = c
                    .run_task("convert", "转换".into(), None, |_r| async move {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        Ok(serde_json::json!({}))
                    })
                    .await;
                done.store(1, Ordering::SeqCst);
            }
        });
        until("后台任务跑起来", || busy(&c)).await;
        let h = spawn_with(c.clone(), FAST);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(fake.frames_done.load(Ordering::SeqCst), 0, "有任务在跑，先不看");
        task.await.unwrap();
        until("任务完了再看", || crate::vision::status(&c).indexed == 1).await;
        assert_eq!(done.load(Ordering::SeqCst), 1);
        h.abort();
    }

    /// 量建索引多久（平时不执行）：真的流程（ffmpeg 扫镜头、一帧一帧截图、图片塔算向量、存库），用这个平台的精度。
    /// `CAPTAE_VISION_INDEX_VIDEOS=<视频文件，逗号分开>`，ffmpeg 从 PATH 里找，模型用 S2 改存好的那一份（链接进一个临时的数据目录）。
    /// 顺带把整条路走了一遍：模型在 → 自检（要过）→ 建索引 → 按一句话查。
    /// `cargo test --release -p captae-core --lib vision::index::tests::index_timing -- --ignored --nocapture`
    #[cfg(all(feature = "vision", unix))]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "量建索引多久，要真模型、ffmpeg 和 CAPTAE_VISION_INDEX_VIDEOS"]
    async fn index_timing() {
        use crate::vision::model::testkit::{of, s2_models};
        use crate::vision::model::Files;
        use crate::vision::{manifest, Precision};
        let m = s2_models("index_timing").expect("要真模型");
        let videos: Vec<std::path::PathBuf> = std::env::var("CAPTAE_VISION_INDEX_VIDEOS").expect("设 CAPTAE_VISION_INDEX_VIDEOS").split(',').map(|v| v.trim().into()).collect();
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let (p, md) = (Precision::current(), crate::vision::model_dir(&c));
        std::fs::create_dir_all(&md).unwrap();
        let (src, dst) = (of(&m, p), Files::in_dir(&md, p));
        let data = |f: &std::path::Path| f.with_file_name(format!("{}_data", f.file_name().unwrap().to_str().unwrap()));
        for (a, b) in [(&src.image, &dst.image), (&src.text, &dst.text), (&src.tokenizer, &dst.tokenizer), (&data(&src.image), &data(&dst.image)), (&data(&src.text), &data(&dst.text))] {
            std::os::unix::fs::symlink(a, b).unwrap();
        }
        manifest::mark_ready(&md, &manifest::Manifest::builtin());
        assert!(crate::vision::have_model(&c) && crate::vision::available(&c));
        let t = std::time::Instant::now();
        assert!(crate::vision::ensure_checked(&c).await, "模型自检要过：{:?}", crate::vision::status(&c).model);
        let rec = crate::vision::selfcheck::load(&md).unwrap();
        eprintln!("INDEX {}：模型自检 {:.1} 秒（图片 {:.4}，文字 {:.4}；{}）", p.name(), t.elapsed().as_secs_f64(), rec.image, rec.text, rec.runtime);
        let (mut all_secs, mut all_frames) = (0.0, 0u64);
        for v in &videos {
            let id = c.lib.add(&NewAsset { kind: "video".into(), title: v.file_name().unwrap().to_string_lossy().into(), path: v.clone(), ..Default::default() }).unwrap();
            let a = store::pending(&c.lib, model_tag(), 1).unwrap().pop().unwrap();
            assert_eq!(a.id, id);
            let before = crate::vision::status(&c).frames;
            let t = std::time::Instant::now();
            assert!(one(&c, &Real, &a, FAST).await);
            let (secs, frames) = (t.elapsed().as_secs_f64(), crate::vision::status(&c).frames - before);
            assert!(frames > 0, "{} 一帧都没看成", v.display());
            eprintln!("INDEX {}：{} 帧，{secs:.1} 秒，每帧 {:.2} 秒", v.display(), frames, secs / frames as f64);
            all_secs += secs;
            all_frames += frames;
        }
        eprintln!("INDEX 合计：{} 条视频，{all_frames} 帧，{all_secs:.1} 秒，每帧 {:.2} 秒", videos.len(), all_secs / all_frames.max(1) as f64);
        // 建好的索引查得出东西（两道门照常）：只看有没有结果和多久，对不对由 eval_tests 管
        for q in ["a robot", "有人在讲课"] {
            let t = std::time::Instant::now();
            let f = crate::vision::find(&c, q, None, 6).await.unwrap();
            eprintln!("INDEX 查「{q}」：{} 帧、{} 条素材，{:.0} 毫秒；最高分 {:?}", f.total, f.groups.len(), t.elapsed().as_secs_f64() * 1000.0, f.groups.first().and_then(|g| g.hits.iter().map(|h| h.score).reduce(f32::max)));
        }
    }

    /// 查询的后半段（拿着查询向量去比、过门、分组、带上小图的位置）不用模型也测得了
    #[tokio::test]
    async fn finds_frames_by_vector_and_respects_the_kind_filter() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let (v, img) = (add(&c, "video", "v.mp4"), add(&c, "image", "p.png"));
        let fake = Fake::new(4, 0);
        use_fake(&c, fake.clone());
        let h = spawn_with(c.clone(), FAST);
        until("看完", || crate::vision::status(&c).indexed == 2).await;
        h.abort();
        // 查询向量 = 视频第 3 帧的向量混进图片那一帧的一点：视频那帧分数接近 1，图片那帧 0.2 左右
        let st = crate::vision::status(&c);
        let q = Fake::vec(v, 2);
        let f = crate::vision::find_by_vector(&c, st.clone(), &q, crate::vision::search::Lang::En, None, 6);
        assert_eq!((f.total, f.groups.len()), (1, 1));
        assert_eq!(f.groups[0].asset.id, v);
        assert_eq!(f.groups[0].hits[0].at, 60.0);
        assert!(f.groups[0].hits[0].score > 0.98);
        assert_eq!(f.groups[0].hits[0].thumb, crate::vision::frame_path(&c, v, 60_000));
        // 只看图片：视频的那一帧不出
        let f = crate::vision::find_by_vector(&c, st.clone(), &q, crate::vision::search::Lang::En, Some("image"), 6);
        assert_eq!(f.total, 0);
        let f = crate::vision::find_by_vector(&c, st, &Fake::vec(img, 0), crate::vision::search::Lang::Zh, Some("image"), 6);
        assert_eq!((f.total, f.groups[0].asset.id, f.groups[0].hits[0].at), (1, img, 0.0));
    }
}
