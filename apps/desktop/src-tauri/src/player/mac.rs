//! macOS 上的播放器：一个 mpv 实例（第一次打开素材时才建）、一条事件线程、主窗口 webview 下面的一个原生画面视图（native.m）。
//! 同一时刻只播一条素材，原生层也只有一个：右栏的小预览和放大后的预览是同一个播放器换位置。
//!
//! 照 S1 验证定下来的几条（`docs/DESIGN.md` 第 9.4 节）：
//! - `config=no`，用不到的内置脚本逐个关掉（`load-scripts=no` 关不掉它们）
//! - 「跳转完成」认 `playback-restart`，不认 `time-pos`（命令发出去不到 3 毫秒它就变成目标值了，那时一帧都还没解）
//! - 位置一秒最多推十次
//! - 窗口看不见（被完全挡住、最小化、锁屏）时视频先停下，看得见了接着播；这段时间图层画不了，掉帧数不作数
//! - 退出顺序：先摘掉原生层（里面释放渲染上下文），再让 mpv 退出、等事件线程结束，最后销毁

use super::mpv::{self, Mpv, PropValue};
use super::{Cmd, Info, Snapshot};
use crate::{e, R};
use captae_core::ops::player::{self as core_player, AudioTrack, ExtSub, Source, SubTrack};
use captae_core::tr;
use serde_json::{json, Value};
#[cfg(debug_assertions)]
use std::ffi::c_char;
use std::ffi::{c_int, c_void, CStr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

extern "C" {
    fn cap_player_attach(wk: *mut c_void, mpv: *mut c_void, fns: *const mpv::RenderFns, on_visible: extern "C" fn(c_int, *mut c_void), ud: *mut c_void, soft: c_int, err: *mut c_int) -> *mut c_void;
    fn cap_player_set_rect(view: *mut c_void, x: f64, y: f64, w: f64, h: f64, vh: f64, fill: c_int);
    fn cap_fs_observe(wk: *mut c_void, f: extern "C" fn(c_int)) -> c_int;
    fn cap_window_is_key(wk: *mut c_void) -> c_int;
    fn cap_send_undo(redo: c_int);
    fn cap_player_visible(view: *mut c_void) -> c_int;
    fn cap_player_stats(view: *mut c_void, out: *mut f64);
    fn cap_player_detach(view: *mut c_void);
    fn cap_webview_draws_background(wk: *mut c_void, set: c_int) -> c_int;
    fn cap_activity_begin(display: c_int) -> *mut c_void;
    fn cap_activity_end(token: *mut c_void);
    #[cfg(debug_assertions)]
    fn cap_debug_hit_class(wk: *mut c_void, x: f64, y: f64, buf: *mut c_char, n: usize);
    #[cfg(debug_assertions)]
    fn cap_debug_mouse(wk: *mut c_void, kind: c_int, x: f64, y: f64);
    #[cfg(debug_assertions)]
    fn cap_debug_block_activation();
    #[cfg(debug_assertions)]
    fn cap_debug_window_setup(wk: *mut c_void) -> std::ffi::c_long;
    #[cfg(debug_assertions)]
    fn cap_debug_window_resize(wk: *mut c_void, w: f64, h: f64);
    #[cfg(debug_assertions)]
    fn cap_debug_key(wk: *mut c_void, code: c_int, chars: *const c_char, raw: *const c_char, flags: c_int);
    #[cfg(debug_assertions)]
    fn cap_debug_key_stat(wk: *mut c_void, out: *mut f64, last: *mut c_char, n: usize);
    #[cfg(debug_assertions)]
    fn cap_debug_window_info(wk: *mut c_void, out: *mut f64);
}

/// 调试版的测试开关 CAPTAE_TEST_NO_ACTIVATE：窗口显示出来但不抢焦点、台前调度下不被收进侧边条（验证画面时用，见 docs/DESIGN.md 第 11 节）。
/// 要在应用启动之前调（main 一开头）
#[cfg(debug_assertions)]
pub fn debug_before_launch() {
    if std::env::var_os("CAPTAE_TEST_NO_ACTIVATE").is_some() {
        unsafe { cap_debug_block_activation() };
    }
}

/// 调试版：主窗口的窗口号（按窗口取画面用）。顺带让它在台前调度下留在桌面上
#[cfg(debug_assertions)]
static DEBUG_WINDOW: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// 调试版：一步步改主窗口内容区的大小（每步 1/60 秒），模拟拖窗口边
#[cfg(debug_assertions)]
fn debug_resize(app: &AppHandle, w: f64, h: f64, ms: u64) {
    let Some(win) = app.get_webview_window("main") else { return };
    let scale = win.scale_factor().unwrap_or(1.0);
    let Ok(now) = win.inner_size().map(|s| s.to_logical::<f64>(scale)) else { return };
    let n = (ms as f64 / 16.667).round().max(1.0) as u64;
    for i in 1..=n {
        let k = i as f64 / n as f64;
        let (cw, ch) = ((now.width + (w - now.width) * k).round(), (now.height + (h - now.height) * k).round());
        let _ = win.with_webview(move |wv| unsafe { cap_debug_window_resize(wv.inner() as *mut c_void, cw, ch) });
        std::thread::sleep(Duration::from_micros(16_667));
    }
}

/// 事件名：页面在 `lib/bridge.ts` 里听它
const EVENT: &str = "captae://player";
/// 打开一条素材最多等多久出第一帧
const OPEN_TIMEOUT: Duration = Duration::from_secs(20);
/// 位置最快多久推一次
const POS_EVERY: Duration = Duration::from_millis(100);

/// libmpv 在哪。正式版只认安装包里的（`Captae.app/Contents/Frameworks`）：不去找系统里装的 mpv，那是别的版本、别的编译选项。
/// 调试版另外认两处：环境变量 `CAPTAE_LIBMPV`，和 `scripts/fetch-sidecars.sh` 编出来放的地方
fn find_lib() -> Result<PathBuf, String> {
    let mut tried: Vec<PathBuf> = vec![];
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("CAPTAE_LIBMPV").map(PathBuf::from) {
        tried.push(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(macos) = exe.parent() {
            tried.push(macos.join("../Frameworks/libmpv.2.dylib"));
        }
    }
    #[cfg(debug_assertions)]
    tried.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries/libmpv/libmpv.2.dylib"));
    for p in &tried {
        if p.is_file() {
            return Ok(p.canonicalize().unwrap_or_else(|_| p.clone()));
        }
    }
    Err(format!("没有找到 libmpv（找过：{}）", tried.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("、")))
}

/// 调试版的测试开关 CAPTAE_TEST_PLAYER_SOFTGL：不试硬件加速的 OpenGL，直接走软件渲染器那一路（native.m 的 initWithMpv）。
/// 真的 Mac 上都有硬件渲染器，那一路只有虚拟机走得到，本机要靠它验证
fn soft_gl() -> c_int {
    #[cfg(debug_assertions)]
    return std::env::var_os("CAPTAE_TEST_PLAYER_SOFTGL").is_some() as c_int;
    #[cfg(not(debug_assertions))]
    0
}

/// 调试版的测试开关：窗口看不见时也照常播（藏着窗口的测试版永远「看不见」，不设它一播就被停下）
fn test_background() -> bool {
    #[cfg(debug_assertions)]
    return std::env::var_os("CAPTAE_TEST_PLAYER_BG").is_some();
    #[cfg(not(debug_assertions))]
    false
}

#[derive(Debug, Clone, PartialEq)]
enum Status {
    /// 没有素材开着
    Idle,
    /// 发了 loadfile，还没出第一帧
    Loading,
    Ready,
    Failed(String),
}

/// 事件线程和命令共用的状态
struct Live {
    /// 第几次打开（每开一条加一）：等第一帧的那一头靠它知道自己是不是已经被后来的顶掉了
    gen: u64,
    asset: Option<i64>,
    kind: &'static str,
    status: Status,
    dur: f64,
    fps: Option<f64>,
    pos: f64,
    paused: bool,
    speed: f64,
    volume: f64,
    muted: bool,
    sid: Option<i64>,
    aid: Option<i64>,
    subs: Vec<SubTrack>,
    audio: Vec<AudioTrack>,
    seeking: bool,
    ended: bool,
    restarts: u64,
    /// 这条素材要挂上去的 Captae 字幕（文件加载好以后加）
    ext: Vec<ExtSub>,
    /// 因为窗口看不见才停下的（看得见了要接着播）
    auto_paused: bool,
    /// 窗口看不见的那段时间里 mpv 记的掉帧数（不作数，排查时从总数里减掉）
    hidden_drops: f64,
    drops_at_hide: Option<f64>,
    last_emit: Instant,
}

impl Live {
    fn new() -> Live {
        Live {
            gen: 0,
            asset: None,
            kind: "video",
            status: Status::Idle,
            dur: 0.0,
            fps: None,
            pos: 0.0,
            paused: true,
            speed: 1.0,
            volume: 100.0,
            muted: false,
            sid: None,
            aid: None,
            subs: vec![],
            audio: vec![],
            seeking: false,
            ended: false,
            restarts: 0,
            ext: vec![],
            auto_paused: false,
            hidden_drops: 0.0,
            drops_at_hide: None,
            last_emit: Instant::now(),
        }
    }

    fn snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot {
            id: self.asset?,
            dur: self.dur,
            fps: self.fps,
            pos: self.pos,
            // 因为窗口看不见才停下的，对页面来说还是「在播」（按钮不该变成播放）
            paused: self.paused && !self.auto_paused,
            speed: self.speed,
            volume: self.volume,
            muted: self.muted,
            sid: self.sid,
            aid: self.aid,
            subs: self.subs.clone(),
            audio: self.audio.clone(),
            seeking: self.seeking,
            ended: self.ended,
            restarts: self.restarts,
        })
    }

    fn info(&self) -> Info {
        Info { status: "ready", kind: self.kind, dur: self.dur, subs: self.subs.clone(), audio: self.audio.clone(), sid: self.sid, aid: self.aid, fps: self.fps, reason: None }
    }
}

struct Engine {
    app: AppHandle,
    mpv: Mpv,
    /// 原生画面视图（native.m 的 CapVideoView），只在主线程上碰
    view: AtomicPtr<c_void>,
    live: Mutex<Live>,
    changed: Condvar,
    loop_done: AtomicBool,
    visible: AtomicBool,
    /// 播放期间向系统做的声明（native.m 的 cap_activity_begin）：(现在是哪一种, 系统给的凭据)。0 没有，1 不让系统睡，2 连显示器也不让熄
    activity: Mutex<(u8, usize)>,
}

pub struct Mac {
    app: AppHandle,
    eng: Mutex<Option<Arc<Engine>>>,
    /// 建引擎的时候拿着（同时来的两次打开只建一个）。不拿 `eng` 那把锁去建：建的时候要等主线程把原生层接上，
    /// 而主线程上的 `set_rect`、退出时的 `shutdown` 都要读 `eng`，那样会互相等到 10 秒超时
    init: Mutex<()>,
    /// 页面最近一次要的是哪一次打开（每次 open、close 加一）。第一次建引擎要一会儿，这期间页面换了素材、关了播放器的，
    /// 建好以后就不再去加载原来那一条（不然它在没有界面的地方自己放起来）
    seq: AtomicU64,
}

fn yes(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

impl Mac {
    pub fn new(app: AppHandle) -> Mac {
        Mac { app, eng: Mutex::new(None), init: Mutex::new(()), seq: AtomicU64::new(0) }
    }

    fn current(&self) -> Option<Arc<Engine>> {
        self.eng.lock().unwrap().clone()
    }

    /// 取引擎，没有就建（加载 libmpv、建 mpv、接上原生层）。在阻塞线程上调
    fn engine(&self) -> Result<Arc<Engine>, String> {
        if let Some(e) = self.current() {
            return Ok(e);
        }
        let _one = self.init.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = self.current() {
            return Ok(e);
        }
        let e = Engine::start(self.app.clone())?;
        *self.eng.lock().unwrap() = Some(e.clone());
        Ok(e)
    }

    pub async fn open(&self, src: Source, at: Option<f64>, play: Option<bool>, volume: Option<f64>, muted: Option<bool>) -> R<Info> {
        let (kind, dur) = (src.kind, src.asset.duration.unwrap_or(0.0));
        let mine = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        // 引擎在阻塞线程上建：要等主线程把原生层接好
        let eng = {
            let app = self.app.clone();
            tokio::task::spawn_blocking(move || app.state::<super::Player>().mac.engine()).await.map_err(e)?
        };
        let eng = match eng {
            Ok(x) => x,
            Err(why) => {
                tracing::warn!("播放器不可用：{why}");
                return Ok(Info::cant(kind, dur, why));
            }
        };
        let app = self.app.clone();
        tokio::task::spawn_blocking(move || {
            // 建引擎的这一会儿页面已经换了一条、关掉了：这一条不加载了（页面按自己的序号不认这次的结果）
            if app.state::<super::Player>().mac.seq.load(Ordering::SeqCst) != mine {
                return Err(tr!("已经换了一条素材"));
            }
            eng.open(src, at, play, volume, muted)
        })
        .await
        .map_err(e)?
    }

    pub fn close(&self) {
        self.seq.fetch_add(1, Ordering::SeqCst);
        let Some(eng) = self.current() else { return };
        {
            let mut l = eng.live.lock().unwrap();
            l.gen += 1;
            l.asset = None;
            l.status = Status::Idle;
            l.auto_paused = false;
            eng.changed.notify_all();
        }
        eng.sync_activity();
        let _ = eng.mpv.command_async(&["stop"]);
        let e2 = eng.clone();
        let _ = self.app.run_on_main_thread(move || e2.set_rect(0.0, 0.0, 0.0, 0.0, 0.0, false, false, false));
    }

    pub fn cmd(&self, c: Cmd) -> R<Value> {
        let Some(eng) = self.current() else { return Ok(Value::Null) };
        eng.cmd(c)
    }

    /// 在主线程上调
    #[allow(clippy::too_many_arguments)]
    pub fn set_rect(&self, x: f64, y: f64, w: f64, h: f64, vh: f64, fill: bool, wait: bool, keep_bg: bool) {
        if let Some(eng) = self.current() {
            eng.set_rect(x, y, w, h, vh, fill, wait, keep_bg);
        }
    }

    /// 这条素材正开着的话，现在播到第几秒
    pub fn position_of(&self, id: i64) -> Option<f64> {
        let eng = self.current()?;
        let l = eng.live.lock().unwrap();
        (l.asset == Some(id) && l.status == Status::Ready).then_some(l.pos)
    }

    /// 截现在这一帧（不带字幕、不带缩放，原片的大小）存成文件
    pub async fn screenshot(&self, file: PathBuf) -> R<()> {
        let eng = self.current().ok_or_else(|| tr!("这条素材没有在播放"))?;
        tokio::task::spawn_blocking(move || eng.mpv.command(&["screenshot-to-file", &file.to_string_lossy(), "video"]).map_err(|err| tr!("没能截下这一帧：{err}", err = err)))
            .await
            .map_err(e)?
    }

    /// 退出时（主线程）
    pub fn shutdown(&self) {
        let Some(eng) = self.eng.lock().unwrap().take() else { return };
        {
            let mut l = eng.live.lock().unwrap();
            l.gen += 1;
            l.asset = None;
            l.status = Status::Idle;
        }
        eng.changed.notify_all();
        eng.sync_activity();
        // 1. 摘掉原生层：里面先摘更新回调、等绘制队列空、在它的 GL 上下文里释放渲染上下文
        let v = eng.view.swap(std::ptr::null_mut(), Ordering::SeqCst);
        if !v.is_null() {
            unsafe { cap_player_detach(v) };
        }
        // 2. 让 mpv 退出，等事件线程收到 SHUTDOWN 结束（它还在 mpv_wait_event 里时销毁会崩，S1 第 8 节第 6 条）
        let _ = eng.mpv.command_async(&["quit"]);
        let t0 = Instant::now();
        while !eng.loop_done.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        // 3. 销毁。事件线程 3 秒还没结束就不销毁了（进程马上要退，留着比崩掉好）
        if eng.loop_done.load(Ordering::SeqCst) {
            eng.mpv.destroy();
        } else {
            tracing::warn!("mpv 的事件线程 3 秒没结束，不销毁它直接退出");
        }
    }
}

/// 窗口看得见 / 看不见了（native.m 在主线程上调）。ud 是 Engine（建的时候多留了一个引用，一直不放）
extern "C" fn on_visible(visible: c_int, ud: *mut c_void) {
    if ud.is_null() {
        return;
    }
    let eng = unsafe { &*(ud as *const Engine) };
    eng.on_visible(visible != 0);
}

impl Engine {
    fn start(app: AppHandle) -> Result<Arc<Engine>, String> {
        let path = find_lib()?;
        let lib = mpv::Lib::load(&path).map_err(|err| format!("libmpv 加载不了（{}）：{err}", path.display()))?;
        let (maj, min) = lib.api_version();
        let m = Mpv::create(lib)?;
        // 不读用户自己的 mpv 配置、不开终端和 OSD、不听键盘鼠标和媒体键：这些都由页面管
        for (k, v) in [
            ("config", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            // 播到头停在最后一帧（eof-reached），不关文件：还能往回拖
            ("keep-open", "yes"),
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("osd-bar", "no"),
            // 内置脚本：load-scripts=no 只管用户目录里的，内置的要逐个关（S1 实测不关会多出 6 条 Lua 线程）。各版本名字不全一样，没有的选项会被跳过
            ("load-scripts", "no"),
            ("load-stats-overlay", "no"),
            ("load-console", "no"),
            ("load-osd-console", "no"),
            ("load-auto-profiles", "no"),
            ("load-select", "no"),
            ("load-positioning", "no"),
            ("load-commands", "no"),
            ("load-context-menu", "no"),
            ("ytdl", "no"),
            ("input-default-bindings", "no"),
            ("input-builtin-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-cursor", "no"),
            ("input-media-keys", "no"),
            // 字幕、音轨只用文件里的和 Captae 自己挂上去的，不去旁边的文件夹里找同名文件
            ("sub-auto", "no"),
            ("audio-file-auto", "no"),
            // 纯音频带的封面不当成画面
            ("audio-display", "no"),
            ("screenshot-format", "png"),
            // 10bit 的片子截出来也存 8 位 PNG（16 位的一张 4K 要 20 MB）
            ("screenshot-high-bit-depth", "no"),
            ("volume-max", "100"),
        ] {
            m.option(k, v);
        }
        // 调试版的测试开关：声音输出换掉（CAPTAE_TEST_PLAYER_AO=null：别人正用着的电脑上测试不出声）
        #[cfg(debug_assertions)]
        if let Ok(ao) = std::env::var("CAPTAE_TEST_PLAYER_AO") {
            m.option("ao", &ao);
        }
        m.log_level("warn");
        m.initialize()?;
        tracing::info!("libmpv 已加载：{}，客户端接口 {maj}.{min}，{}", m.lib.path.display(), m.get("mpv-version").unwrap_or_default());
        for (i, (name, fmt)) in [
            ("time-pos", mpv::FORMAT_DOUBLE),
            ("pause", mpv::FORMAT_FLAG),
            ("duration", mpv::FORMAT_DOUBLE),
            ("speed", mpv::FORMAT_DOUBLE),
            ("volume", mpv::FORMAT_DOUBLE),
            ("mute", mpv::FORMAT_FLAG),
            ("sid", mpv::FORMAT_STRING),
            ("aid", mpv::FORMAT_STRING),
            ("track-list", mpv::FORMAT_STRING),
            ("eof-reached", mpv::FORMAT_FLAG),
            ("seeking", mpv::FORMAT_FLAG),
            ("container-fps", mpv::FORMAT_DOUBLE),
        ]
        .iter()
        .enumerate()
        {
            m.observe(i as u64 + 1, name, *fmt);
        }
        let eng = Arc::new(Engine {
            app: app.clone(),
            mpv: m,
            view: AtomicPtr::new(std::ptr::null_mut()),
            live: Mutex::new(Live::new()),
            changed: Condvar::new(),
            loop_done: AtomicBool::new(false),
            visible: AtomicBool::new(false),
            activity: Mutex::new((0, 0)),
        });
        {
            let e2 = eng.clone();
            std::thread::Builder::new().name("captae-mpv-events".into()).spawn(move || e2.run()).map_err(|x| x.to_string())?;
        }
        // 原生画面层要在主线程上接
        let attach = || -> Result<(), String> {
            let win = app.get_webview_window("main").ok_or("没有主窗口")?;
            let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
            let e2 = eng.clone();
            // （接的结果，这边是不是已经不等了）。等的这一头超时以后会让 mpv 退出、销毁；排在主线程队列里的这一段要是那以后才轮到，
            // 手里的 mpv 句柄已经没了，不能再拿去接（主线程卡过 10 秒以上才会碰到）。两头靠这把锁分先后：
            // 这一段拿着锁接；那一头超时以后拿锁，已经接完了就照接完的结果算，还没开始就标上「不等了」
            let state = Arc::new(Mutex::new((None::<Result<(), String>>, false)));
            let st2 = state.clone();
            win.with_webview(move |wv| {
                let mut g = st2.lock().unwrap_or_else(|e| e.into_inner());
                if g.1 {
                    return;
                }
                let wk = wv.inner() as *mut c_void;
                let r = unsafe {
                    // 没有背景的 webview 才透得出下面的画面。wry 0.57 在窗口配了背景色时自己关的；万一没关，这里关
                    if cap_webview_draws_background(wk, -1) != 0 {
                        tracing::warn!("主窗口的 webview 在画背景（wry 的行为变了？），播放器自己把它关掉");
                        cap_webview_draws_background(wk, 0);
                    }
                    let mut err: c_int = 0;
                    // 多留一个引用给「看得见 / 看不见」的回调，一直不放（引擎活到退出）
                    let ud = Arc::into_raw(e2.clone()) as *mut c_void;
                    let v = cap_player_attach(wk, e2.mpv.h as *mut c_void, &e2.mpv.lib.render, on_visible, ud, soft_gl(), &mut err);
                    if v.is_null() {
                        drop(Arc::from_raw(ud as *const Engine));
                        Err(format!("原生画面层没接上（错误码 {err}{}）", if (-100..0).contains(&err) { format!("：{}", e2.mpv.err(err)) } else { String::new() }))
                    } else {
                        if err == 1 {
                            tracing::warn!("播放器：这台电脑没有硬件加速的 OpenGL（虚拟机里常见），画面改用系统的软件渲染器，会慢一些、费 CPU");
                        }
                        e2.visible.store(cap_player_visible(v) != 0, Ordering::SeqCst);
                        e2.view.store(v, Ordering::SeqCst);
                        Ok(())
                    }
                };
                g.0 = Some(r.clone());
                let _ = tx.send(r);
            })
            .map_err(|x| x.to_string())?;
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(r) => r,
                Err(_) => {
                    let mut g = state.lock().unwrap_or_else(|e| e.into_inner());
                    match g.0.take() {
                        Some(r) => r,
                        None => {
                            g.1 = true;
                            Err("等主线程接原生画面层超时".to_string())
                        }
                    }
                }
            }
        };
        if let Err(why) = attach() {
            // 没接上：让 mpv 退出、等事件线程结束再销毁
            let _ = eng.mpv.command_async(&["quit"]);
            let t0 = Instant::now();
            while !eng.loop_done.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(10));
            }
            if eng.loop_done.load(Ordering::SeqCst) {
                eng.mpv.destroy();
            }
            return Err(why);
        }
        Ok(eng)
    }

    fn lock(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap()
    }

    fn emit(&self, l: &mut Live) {
        if let Some(s) = l.snapshot() {
            l.last_emit = Instant::now();
            let _ = self.app.emit(EVENT, s);
        }
    }

    /// 打开一条素材，等到出第一帧（或者放不了）才回来。在阻塞线程上调
    fn open(self: &Arc<Self>, src: Source, at: Option<f64>, play: Option<bool>, volume: Option<f64>, muted: Option<bool>) -> R<Info> {
        let id = src.asset.id;
        let dur = src.asset.duration.unwrap_or(0.0);
        let kind = src.kind;
        // 已经开着这一条：不重新加载
        {
            let l = self.lock();
            if l.asset == Some(id) && l.status == Status::Ready {
                let pos = l.pos;
                drop(l);
                if let Some(t) = at {
                    if (pos - t).abs() > 0.3 {
                        let _ = self.cmd(Cmd::Seek { to: t, exact: true });
                    }
                }
                if play == Some(true) {
                    let _ = self.cmd(Cmd::Pause { on: false });
                }
                return Ok(self.lock().info());
            }
        }
        let want_play = play.unwrap_or(false);
        // 窗口这会儿看不见：视频先不播，看得见了再播（见 on_visible）
        let hold = want_play && kind == "video" && !self.visible.load(Ordering::SeqCst) && !test_background();
        let gen = {
            let mut l = self.lock();
            let keep = (l.speed, l.volume, l.muted, l.restarts);
            let g = l.gen + 1;
            *l = Live::new();
            (l.speed, l.volume, l.muted, l.restarts) = keep;
            l.gen = g;
            l.asset = Some(id);
            l.kind = kind;
            l.status = Status::Loading;
            l.dur = dur;
            l.pos = at.unwrap_or(0.0).max(0.0);
            l.paused = !want_play || hold;
            l.auto_paused = hold;
            l.ext = src.ext_subs.clone();
            // 页面记着的音量、静音（上次用到哪）：先记上，下面在加载文件之前设给 mpv
            if let Some(v) = volume.filter(|v| v.is_finite()) {
                l.volume = v.clamp(0.0, 100.0);
            }
            if let Some(m) = muted {
                l.muted = m;
            }
            g
        };
        if let Some(v) = volume.filter(|v| v.is_finite()) {
            let _ = self.mpv.set("volume", &format!("{:.1}", v.clamp(0.0, 100.0)));
        }
        if let Some(m) = muted {
            let _ = self.mpv.set("mute", yes(m));
        }
        let _ = self.mpv.set("pause", yes(!want_play || hold));
        let _ = self.mpv.set("sub-pos", "100");
        // 每个文件自己的选项：从哪开始、字幕先不选（内嵌的不自动开；有 Captae 的字幕时加载完选它）
        let opts = format!("start={:.3},sid=no", at.unwrap_or(0.0).max(0.0));
        let path = src.path.to_string_lossy().into_owned();
        // mpv 0.38 起 loadfile 在选项前面多了一个「插到第几个」的参数
        let sent = self.mpv.command(&["loadfile", &path, "replace", "-1", &opts]).or_else(|_| self.mpv.command(&["loadfile", &path, "replace", &opts]));
        if let Err(why) = sent {
            let mut l = self.lock();
            if l.gen == gen {
                l.status = Status::Idle;
                l.asset = None;
            }
            return Ok(Info::cant(kind, dur, why));
        }
        let l = self.lock();
        let (mut l, _) = self.changed.wait_timeout_while(l, OPEN_TIMEOUT, |l| l.gen == gen && l.status == Status::Loading).unwrap();
        if l.gen != gen {
            // 这期间页面关掉了播放器（不是换成了另一条）：关的那一下「stop」可能到得比上面的 loadfile 早，
            // 这里再停一次，不留一个没有界面的在放
            if l.asset.is_none() {
                drop(l);
                let _ = self.mpv.command_async(&["stop"]);
            }
            return Err(tr!("已经换了一条素材"));
        }
        match l.status.clone() {
            Status::Ready => Ok(l.info()),
            Status::Failed(why) => {
                tracing::info!("素材 {id} 放不了：{why}");
                l.asset = None;
                l.status = Status::Idle;
                Ok(Info::cant(kind, dur, why))
            }
            _ => {
                tracing::warn!("素材 {id}：{} 秒没有读出第一帧", OPEN_TIMEOUT.as_secs());
                l.asset = None;
                l.status = Status::Idle;
                drop(l);
                let _ = self.mpv.command_async(&["stop"]);
                Ok(Info::cant(kind, dur, "没有读出第一帧".into()))
            }
        }
    }

    fn cmd(&self, c: Cmd) -> R<Value> {
        let m = &self.mpv;
        match c {
            Cmd::Pause { on } => {
                let ended = {
                    let mut l = self.lock();
                    l.auto_paused = false;
                    l.ended
                };
                // 播到头了再按播放：从头来
                if !on && ended {
                    let _ = m.command(&["seek", "0", "absolute+exact"]);
                }
                // 窗口看不见时按了播放：记成「等看得见再播」
                if !on && !self.visible.load(Ordering::SeqCst) && !test_background() && self.lock().kind == "video" {
                    let mut l = self.lock();
                    l.auto_paused = true;
                    self.emit(&mut l);
                    return Ok(Value::Null);
                }
                m.set("pause", yes(on))?;
            }
            Cmd::Seek { to, exact } => {
                let to = {
                    let mut l = self.lock();
                    if l.status != Status::Ready {
                        return Ok(Value::Null);
                    }
                    let to = if l.dur > 0.0 { to.clamp(0.0, l.dur) } else { to.max(0.0) };
                    l.seeking = true;
                    to
                };
                m.command_async(&["seek", &format!("{to:.3}"), if exact { "absolute+exact" } else { "absolute+keyframes" }])?;
            }
            Cmd::Step { frames } => {
                self.lock().auto_paused = false;
                let name = if frames >= 0 { "frame-step" } else { "frame-back-step" };
                for _ in 0..frames.unsigned_abs().min(120) {
                    m.command_async(&[name])?;
                }
            }
            Cmd::Speed { v } => m.set("speed", &format!("{:.3}", v.clamp(0.1, 4.0)))?,
            Cmd::Volume { v } => m.set("volume", &format!("{:.1}", v.clamp(0.0, 100.0)))?,
            Cmd::Mute { on } => m.set("mute", yes(on))?,
            Cmd::Sid { id } => m.set("sid", &id.map(|x| x.to_string()).unwrap_or_else(|| "no".into()))?,
            Cmd::Aid { id } => m.set("aid", &id.to_string())?,
            Cmd::SubLift { frac } => {
                let lift = if frac.is_finite() { frac.clamp(0.0, 0.5) } else { 0.0 };
                m.set("sub-pos", &format!("{:.1}", 100.0 - lift * 100.0))?;
            }
            Cmd::Info => return Ok(self.diag()),
            Cmd::Hit { x, y } => {
                #[cfg(debug_assertions)]
                return Ok(json!(debug_hit_class(&self.app, x, y)));
                #[cfg(not(debug_assertions))]
                let _ = (x, y);
            }
            Cmd::TestWindow { w, h, ms } => {
                #[cfg(debug_assertions)]
                debug_resize(&self.app, w, h, ms);
                #[cfg(not(debug_assertions))]
                let _ = (w, h, ms);
            }
            Cmd::TestMouse { kind, x, y } => {
                #[cfg(debug_assertions)]
                if let Some(win) = self.app.get_webview_window("main") {
                    let _ = win.with_webview(move |wv| unsafe { cap_debug_mouse(wv.inner() as *mut c_void, kind, x, y) });
                }
                #[cfg(not(debug_assertions))]
                let _ = (kind, x, y);
            }
            // 全屏、调试用的按键和窗口信息在 mod.rs 里就处理掉了（它们管的是窗口，不用播放器开着），到不了这里
            Cmd::Fullscreen { .. } | Cmd::FsState | Cmd::UndoKeys { .. } | Cmd::TestKey { .. } | Cmd::TestWin => {}
            Cmd::TestMini { on } => {
                #[cfg(debug_assertions)]
                if let Some(win) = self.app.get_webview_window("main") {
                    let _ = if on { win.minimize() } else { win.unminimize() };
                }
                #[cfg(not(debug_assertions))]
                let _ = on;
            }
        }
        Ok(Value::Null)
    }

    /// 在主线程上调
    #[allow(clippy::too_many_arguments)]
    fn set_rect(&self, x: f64, y: f64, w: f64, h: f64, vh: f64, fill: bool, wait: bool, keep_bg: bool) {
        // 调试版的测试开关 CAPTAE_TEST_PLAYER_OFFSET=<点>：原生层故意偏这么多（横竖都偏）。量位置同步的方法先拿它做对照，确认量得出错位
        #[cfg(debug_assertions)]
        let (x, y) = {
            let off: f64 = std::env::var("CAPTAE_TEST_PLAYER_OFFSET").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
            (x + off, y + off)
        };
        let v = self.view.load(Ordering::SeqCst);
        if !v.is_null() {
            // 标记见 native.m 的 cap_player_set_rect：1 钉满，2 等窗口变了大小再钉，4 钉着时不把窗口底色换成黑的
            #[cfg_attr(not(debug_assertions), allow(unused_mut))]
            let mut flags = (fill as c_int) | ((wait as c_int) << 1) | ((keep_bg as c_int) << 2);
            // 调试版的测试开关 CAPTAE_TEST_PLAYER_KEEP_BG：量位置同步时窗口底色是洋红，钉着时也留着（不然露出来的是黑的，数不出来）
            #[cfg(debug_assertions)]
            if std::env::var_os("CAPTAE_TEST_PLAYER_KEEP_BG").is_some() {
                flags |= 4;
            }
            unsafe { cap_player_set_rect(v, x, y, w, h, vh, flags) };
        }
    }

    fn drops(&self) -> f64 {
        self.mpv.get_f64("frame-drop-count").unwrap_or(0.0)
    }

    /// 窗口看得见 / 看不见了（主线程）
    fn on_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::SeqCst);
        self.visibility_changed(visible);
        self.sync_activity();
    }

    /// 在播没在播、放的是什么、窗口看不看得见变了以后调：按现在的情况向系统声明（或者撤掉）。
    /// 在放视频、窗口看得见：连显示器也不让熄；在放声音、或者窗口被挡住了还在出声：只是不让系统睡、不被 App Nap 降速；停着：不声明
    fn sync_activity(&self) {
        let want = {
            let l = self.lock();
            let playing = l.status == Status::Ready && l.asset.is_some() && !l.paused && !l.ended;
            match (playing, l.kind == "video" && self.visible.load(Ordering::SeqCst)) {
                (false, _) => 0u8,
                (true, false) => 1,
                (true, true) => 2,
            }
        };
        let mut a = self.activity.lock().unwrap();
        if a.0 == want {
            return;
        }
        if a.1 != 0 {
            unsafe { cap_activity_end(a.1 as *mut c_void) };
        }
        *a = (want, if want == 0 { 0 } else { unsafe { cap_activity_begin((want == 2) as c_int) as usize } });
    }

    fn visibility_changed(&self, visible: bool) {
        let mut l = self.lock();
        if !visible {
            l.drops_at_hide = Some(self.drops());
            if l.kind == "video" && l.status == Status::Ready && !l.paused && !test_background() {
                l.auto_paused = true;
                drop(l);
                let _ = self.mpv.set("pause", "yes");
            }
        } else {
            if let Some(d) = l.drops_at_hide.take() {
                l.hidden_drops += (self.drops() - d).max(0.0);
            }
            if l.auto_paused {
                l.auto_paused = false;
                drop(l);
                let _ = self.mpv.set("pause", "no");
            }
        }
    }

    /// 事件线程
    fn run(self: Arc<Self>) {
        loop {
            let ev = self.mpv.wait_event(1.0);
            match ev.event_id {
                mpv::EVENT_NONE => continue,
                mpv::EVENT_SHUTDOWN => break,
                mpv::EVENT_LOG_MESSAGE => {
                    let m = unsafe { &*(ev.data as *const mpv::mpv_event_log_message) };
                    let (p, lv, x) = unsafe { (CStr::from_ptr(m.prefix).to_string_lossy(), CStr::from_ptr(m.level).to_string_lossy(), CStr::from_ptr(m.text).to_string_lossy()) };
                    tracing::debug!("mpv [{lv}] {p}: {}", x.trim_end());
                }
                mpv::EVENT_FILE_LOADED => self.on_loaded(),
                mpv::EVENT_PLAYBACK_RESTART => {
                    let mut l = self.lock();
                    l.seeking = false;
                    l.restarts += 1;
                    if l.status == Status::Loading {
                        l.status = Status::Ready;
                        // 这几样加载时就有了，属性事件可能还没到：直接读一遍
                        if let Some(d) = self.mpv.get_f64("duration") {
                            l.dur = d;
                        }
                        if let Some(p) = self.mpv.get_f64("time-pos") {
                            l.pos = p;
                        }
                        if l.kind == "video" {
                            l.fps = self.mpv.get_f64("container-fps").filter(|f| *f > 0.0);
                        }
                        if let Some(t) = self.mpv.get("track-list") {
                            Self::tracks(&mut l, &t);
                        }
                        l.sid = self.mpv.get("sid").and_then(|s| s.parse().ok());
                        l.aid = self.mpv.get("aid").and_then(|s| s.parse().ok());
                        self.changed.notify_all();
                    }
                    self.emit(&mut l);
                    drop(l);
                    self.sync_activity();
                }
                mpv::EVENT_END_FILE => {
                    let d = unsafe { &*(ev.data as *const mpv::mpv_event_end_file) };
                    if d.reason == mpv::END_FILE_REASON_ERROR {
                        let mut l = self.lock();
                        if l.status == Status::Loading {
                            l.status = Status::Failed(self.mpv.err(d.error));
                            self.changed.notify_all();
                        }
                    }
                }
                mpv::EVENT_PROPERTY_CHANGE => {
                    let p = unsafe { &*(ev.data as *const mpv::mpv_event_property) };
                    let name = unsafe { CStr::from_ptr(p.name).to_string_lossy().into_owned() };
                    let v = unsafe { mpv::prop_value(p) };
                    self.on_prop(&name, v);
                }
                _ => {}
            }
        }
        self.loop_done.store(true, Ordering::SeqCst);
    }

    /// 文件加载好了：把 Captae 的字幕挂上去，第一条选上（原文那一份）
    fn on_loaded(&self) {
        let ext = self.lock().ext.clone();
        for (i, s) in ext.iter().enumerate() {
            let p = s.path.to_string_lossy();
            if let Err(why) = self.mpv.command(&["sub-add", &p, if i == 0 { "select" } else { "auto" }, "Captae", &s.lang]) {
                tracing::info!("字幕没挂上（{}）：{why}", s.path.display());
            }
        }
    }

    /// 从 mpv 的轨道列表（JSON）整理出界面上的字幕轨和音轨
    fn tracks(l: &mut Live, json: &str) {
        let list: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
        l.subs.clear();
        l.audio.clear();
        for t in &list {
            let Some(id) = t["id"].as_i64() else { continue };
            let lang = t["lang"].as_str();
            match t["type"].as_str() {
                Some("sub") => {
                    let external = t["external"].as_bool().unwrap_or(false);
                    l.subs.push(SubTrack { id, source: if external { "captae" } else { "embedded" }, lang: core_player::sub_lang_label(lang.unwrap_or("")) });
                }
                Some("audio") => {
                    let ch = t["demux-channel-count"].as_u64().map(|n| n as u32);
                    l.audio.push(AudioTrack { id, label: core_player::audio_label(id, lang, t["title"].as_str(), ch) });
                }
                _ => {}
            }
        }
    }

    fn on_prop(&self, name: &str, v: PropValue) {
        let mut l = self.lock();
        if l.asset.is_none() {
            return;
        }
        let mut now = true;
        match (name, v) {
            ("time-pos", PropValue::Num(x)) => {
                l.pos = x;
                // 播放中的位置一秒最多推十次；停着的时候（逐帧、拖动）每次都推
                now = l.paused || l.last_emit.elapsed() >= POS_EVERY;
            }
            ("pause", PropValue::Flag(b)) => l.paused = b,
            ("duration", PropValue::Num(x)) => l.dur = x,
            ("speed", PropValue::Num(x)) => l.speed = x,
            ("volume", PropValue::Num(x)) => l.volume = x,
            ("mute", PropValue::Flag(b)) => l.muted = b,
            ("sid", PropValue::Str(s)) => l.sid = s.parse().ok(),
            ("aid", PropValue::Str(s)) => l.aid = s.parse().ok(),
            ("track-list", PropValue::Str(s)) => Self::tracks(&mut l, &s),
            ("eof-reached", PropValue::Flag(b)) => l.ended = b,
            ("seeking", PropValue::Flag(b)) => l.seeking = b,
            ("container-fps", PropValue::Num(x)) => l.fps = (l.kind == "video" && x > 0.0).then_some(x),
            _ => now = false,
        }
        // 还没出第一帧时不推（player_open 回去的那一份才是起点）
        if now && l.status == Status::Ready {
            self.emit(&mut l);
        }
        drop(l);
        if matches!(name, "pause" | "eof-reached") {
            self.sync_activity();
        }
    }

    /// 排查用的一份状态
    fn diag(&self) -> Value {
        let g = |n: &str| self.mpv.get(n);
        let f = |n: &str| self.mpv.get_f64(n);
        let mut stats = [0f64; 8];
        let v = self.view.load(Ordering::SeqCst);
        // 视图只该在主线程上碰；这里读的是原子计数和几个数，排查用，不改它
        if !v.is_null() {
            unsafe { cap_player_stats(v, stats.as_mut_ptr()) };
        }
        let l = self.lock();
        let (maj, min) = self.mpv.lib.api_version();
        json!({
            "lib": self.mpv.lib.path,
            "api": format!("{maj}.{min}"),
            "mpv": g("mpv-version"),
            "ffmpeg": g("ffmpeg-version"),
            "asset": l.asset,
            "status": format!("{:?}", l.status),
            "visible": self.visible.load(Ordering::SeqCst),
            "autoPaused": l.auto_paused,
            "hwdec": g("hwdec-current"),
            "videoCodec": g("video-codec"),
            "videoFormat": g("video-format"),
            "audioCodec": g("audio-codec-name"),
            "width": f("width"),
            "height": f("height"),
            "fps": f("container-fps"),
            "duration": f("duration"),
            "pos": f("time-pos"),
            "paused": g("pause"),
            "frameDrops": f("frame-drop-count"),
            "hiddenDrops": l.hidden_drops,
            "decoderDrops": f("decoder-frame-drop-count"),
            "delayed": f("vo-delayed-frame-count"),
            "draws": stats[0],
            "skipped": stats[1],
            "depth": stats[2],
            "viewHidden": stats[3] != 0.0,
            "viewFrame": [stats[4], stats[5], stats[6], stats[7]],
            "tracks": g("track-list").and_then(|s| serde_json::from_str::<Value>(&s).ok()),
            "restarts": l.restarts,
            "ended": l.ended,
            "activity": self.activity.lock().unwrap().0,
            "window": debug_window(),
        })
    }
}

fn debug_window() -> i64 {
    #[cfg(debug_assertions)]
    return DEBUG_WINDOW.load(Ordering::SeqCst);
    #[cfg(not(debug_assertions))]
    0
}

/// 启动时（主线程）核对：主窗口的 webview 不画背景。
/// 原生画面层在 webview 下面，靠这个才透得上来。现在是 wry 自己关的（窗口在 `tauri.conf.json` 里配了背景色时，wry 0.57.4 的
/// `wkwebview/mod.rs` 建 webview 时就把 `drawsBackground` 设成了 NO），不用 `macos-private-api`、窗口也不用透明。
/// 升级 wry 以后这个行为要是变了：调试版在这里直接断言失败（一启动就看得到），正式版记一行警告，接原生层时自己关（[`Engine::start`]）
pub fn check_webview(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let _ = win.with_webview(|wv| {
        #[cfg(debug_assertions)]
        if std::env::var_os("CAPTAE_TEST_NO_ACTIVATE").is_some() {
            DEBUG_WINDOW.store(unsafe { cap_debug_window_setup(wv.inner() as *mut c_void) } as i64, Ordering::SeqCst);
        }
        let before = unsafe { cap_webview_draws_background(wv.inner() as *mut c_void, -1) };
        if before != 0 {
            tracing::warn!("主窗口的 webview 在画背景（drawsBackground = {before}）：wry 的行为变了，播放器的画面会被它盖住，见 docs/DESIGN.md 第 9.4 节");
        }
        debug_assert_eq!(before, 0, "主窗口的 webview 应该不画背景（wry 在窗口配了背景色时自己关的）。升级 wry 以后变了的话，照 docs/DESIGN.md 第 9.4 节处理");
    });
}

/// 调试版：这个点（网页坐标）上最上面的原生视图是哪个类（验证鼠标归网页，不归画面层）
#[cfg(debug_assertions)]
fn debug_hit_class(app: &AppHandle, x: f64, y: f64) -> Option<String> {
    let win = app.get_webview_window("main")?;
    let (tx, rx) = std::sync::mpsc::channel();
    win.with_webview(move |wv| {
        let mut buf = vec![0u8; 128];
        let s = unsafe {
            cap_debug_hit_class(wv.inner() as *mut c_void, x, y, buf.as_mut_ptr() as *mut c_char, buf.len());
            CStr::from_ptr(buf.as_ptr() as *const c_char).to_string_lossy().into_owned()
        };
        let _ = tx.send(s);
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(5)).ok()
}

/// 主窗口的全屏状态变了（native.m 的 CapFsWatcher，在主线程上调）
extern "C" fn on_fullscreen(state: c_int) {
    if let Some(app) = FS_APP.get() {
        super::fs_changed(app, super::FsState::from(state.clamp(0, 3) as u8));
    }
}
static FS_APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// 启动时（主线程）：听主窗口进出全屏，变了告诉页面（事件 `captae://player-fs`）。播放器的「全屏」靠它知道系统的过渡什么时候做完，
/// 也靠它知道窗口被别的办法（绿色按钮、菜单、调度中心）弄进、弄出了全屏
pub fn watch_fullscreen(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let _ = FS_APP.set(app.clone());
    let app2 = app.clone();
    let _ = win.with_webview(move |wv| {
        let now = unsafe { cap_fs_observe(wv.inner() as *mut c_void, on_fullscreen) };
        super::fs_changed(&app2, super::FsState::from(now.clamp(0, 3) as u8));
    });
}

/// 菜单栏的「撤销 / 重做」被点了、或者按了 ⌘Z / ⇧⌘Z（`menu.rs`，主线程）。
/// `page_wants`：页面说过这两个键归它（剪辑页开着）。这时主窗口又正好是键窗口，就交给页面（事件 `captae://player-undo`）；
/// 别的时候照系统的老办法发给第一响应者（输入框、登录窗口里的网页自己撤销文字）
pub fn menu_undo(app: &AppHandle, redo: bool, page_wants: bool) {
    let Some(win) = app.get_webview_window("main") else { return unsafe { cap_send_undo(redo as c_int) } };
    let app2 = app.clone();
    let sent = win.with_webview(move |wv| {
        if page_wants && unsafe { cap_window_is_key(wv.inner() as *mut c_void) } != 0 {
            let _ = app2.emit_to("main", "captae://player-undo", json!({ "redo": redo }));
        } else {
            unsafe { cap_send_undo(redo as c_int) };
        }
    });
    if sent.is_err() {
        unsafe { cap_send_undo(redo as c_int) };
    }
}

/// 调试版：往测试窗口自己发一次按键（见 native.m 的 cap_debug_key）
#[cfg(debug_assertions)]
pub fn debug_key(app: &AppHandle, code: u16, chars: &str, raw: &str, meta: bool, shift: bool, menu: bool) {
    let Some(win) = app.get_webview_window("main") else { return };
    let (Ok(c), Ok(r)) = (std::ffi::CString::new(chars), std::ffi::CString::new(raw)) else { return };
    let flags = (meta as c_int) | ((shift as c_int) << 1) | ((menu as c_int) << 2);
    let _ = win.with_webview(move |wv| unsafe { cap_debug_key(wv.inner() as *mut c_void, code as c_int, c.as_ptr(), r.as_ptr(), flags) });
}

/// 调试版：菜单项发过几次动作、测试窗口是不是键窗口、是不是全屏、在不在当前的桌面上、窗口和屏幕多大
#[cfg(debug_assertions)]
pub fn debug_win(app: &AppHandle) -> Value {
    let Some(win) = app.get_webview_window("main") else { return Value::Null };
    let (tx, rx) = std::sync::mpsc::channel();
    let sent = win.with_webview(move |wv| {
        let wk = wv.inner() as *mut c_void;
        let (mut k, mut w, mut last) = ([0f64; 6], [0f64; 12], vec![0u8; 96]);
        let name = unsafe {
            cap_debug_key_stat(wk, k.as_mut_ptr(), last.as_mut_ptr() as *mut c_char, last.len());
            cap_debug_window_info(wk, w.as_mut_ptr());
            CStr::from_ptr(last.as_ptr() as *const c_char).to_string_lossy().into_owned()
        };
        let _ = tx.send(json!({
            "menuActions": k[0], "menuLast": name, "isKey": k[1] != 0.0, "webFocused": k[2] != 0.0, "appActive": k[3] != 0.0, "keyPath": k[4], "keyResent": k[5],
            "fullscreen": w[0] != 0.0, "onActiveSpace": w[1] != 0.0, "visible": w[2] != 0.0,
            "frame": [w[3], w[4], w[5], w[6]], "screen": [w[7], w[8]], "scale": w[9], "content": [w[10], w[11]],
            "window": debug_window(),
        }));
    });
    if sent.is_err() {
        return Value::Null;
    }
    rx.recv_timeout(Duration::from_secs(5)).unwrap_or(Value::Null)
}
