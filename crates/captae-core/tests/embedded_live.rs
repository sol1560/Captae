//! iOS 完整版的引擎真的接起来跑一遍（在 Linux 上）：核心库 → `inproc` → 引擎的动态库里的 Python / yt-dlp / ffmpeg → 真的网站。
//! 先 `scripts/mobile/ios-engine/{fetch,build-libs,build-engine,stage}.sh`，再
//!   CAPTAE_TEST_ENGINE="$PWD/target/ios-engine" cargo test -p captae-core --test embedded_live -- --nocapture --ignored
//! 要联网，没设环境变量就失败（不悄悄跳过）。换链接：CAPTAE_TEST_URLS="网址 网址"
#![cfg(target_os = "linux")]

use captae_core::tools::{self, inproc, EmbeddedRunner, Tool};
use captae_core::{AddRequest, Core, JobState, Options, Paths};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

extern "C" {
    fn dlopen(p: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, n: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}

type RunFn = unsafe extern "C" fn(u32, *const c_char, c_int, *const *const c_char, c_int, c_int, c_int) -> c_int;

struct Lib {
    run: RunFn,
    kill: unsafe extern "C" fn(u32),
    interrupt: unsafe extern "C" fn(u32) -> c_int,
}

impl inproc::Host for Lib {
    fn run(&self, id: u32, tool: &str, args: Vec<String>, i: i32, o: i32, e: i32) -> i32 {
        let tool = CString::new(tool).unwrap();
        let args: Vec<CString> = args.into_iter().map(|a| CString::new(a).unwrap()).collect();
        let ptr: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        unsafe { (self.run)(id, tool.as_ptr(), ptr.len() as c_int, ptr.as_ptr(), i, o, e) }
    }
    fn kill(&self, id: u32) {
        unsafe { (self.kill)(id) }
    }
    fn interrupt(&self, id: u32) -> bool {
        unsafe { (self.interrupt)(id) != 0 }
    }
}

/// 打开引擎，返回占位文件的目录
fn engine() -> PathBuf {
    let root = PathBuf::from(std::env::var("CAPTAE_TEST_ENGINE").expect("要设 CAPTAE_TEST_ENGINE")).canonicalize().unwrap();
    let c = |s: &std::path::Path| CString::new(s.to_str().unwrap()).unwrap();
    let sym = |h, n: &str| unsafe {
        let p = dlsym(h, CString::new(n).unwrap().as_ptr());
        assert!(!p.is_null(), "没有 {n}");
        p
    };
    unsafe {
        let h = dlopen(c(&root.join("build/host/libcaptae_engine.so")).as_ptr(), 2);
        assert!(!h.is_null(), "{:?}", CStr::from_ptr(dlerror()));
        let init: unsafe extern "C" fn(*const c_char, *const c_char) -> *const c_char = std::mem::transmute(sym(h, "captae_engine_init"));
        let home = std::fs::read_to_string(root.join("build/host/python-home")).unwrap();
        let bad = init(CString::new(home.trim()).unwrap().as_ptr(), c(&root.join("stage/engine/app")).as_ptr());
        assert!(bad.is_null(), "{:?}", CStr::from_ptr(bad));
        let lib = Lib {
            run: std::mem::transmute::<*mut c_void, RunFn>(sym(h, "captae_engine_run")),
            kill: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32)>(sym(h, "captae_engine_kill")),
            interrupt: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u32) -> c_int>(sym(h, "captae_engine_interrupt")),
        };
        let bin = root.join("stage/engine/bin");
        inproc::install(&bin, Arc::new(lib));
        bin
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "要先编引擎、要联网"]
async fn downloads_like_the_app() {
    let bin = engine();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    let core = Core::open_with(Options { paths: Paths::portable(dir.path()), sidecar_dir: None, restore: false }, Arc::new(EmbeddedRunner::new(&bin))).await.unwrap();
    let tb = core.toolbox();
    for (t, a) in [(Tool::YtDlp, "--version"), (Tool::Ffmpeg, "-version"), (Tool::Ffprobe, "-version")] {
        let mut c = tb.command(t).unwrap();
        let o = tools::output(c.arg(a)).await.unwrap();
        assert!(o.status.success());
        println!("{}: {}", t.exe(), String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or(""));
    }
    let urls = std::env::var("CAPTAE_TEST_URLS").unwrap_or_else(|_| {
        "https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/360/Big_Buck_Bunny_360_10s_1MB.mp4 https://test-streams.mux.dev/x36xhzz/url_0/193039199_mp4_h264_aac_hd_7.m3u8 https://vimeo.com/76979871"
            .into()
    });
    let mut left: Vec<u64> = urls.split_whitespace().map(|u| core.add(AddRequest { url: u.into(), origin: Some("ui".into()), ..Default::default() }).unwrap().id).collect();
    let t0 = Instant::now();
    let mut failed = 0;
    while !left.is_empty() && t0.elapsed() < Duration::from_secs(90) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        left.retain(|id| {
            let j = core.job(*id).unwrap();
            match j.state {
                JobState::Done | JobState::Failed => {
                    println!("{:>5.1}s {:?} {} | {} | {:.1} MB {:?} {:?}", t0.elapsed().as_secs_f32(), j.state, j.url, j.title, j.size, j.path, j.fail.as_ref().map(|f| (&f.code, &f.message, &f.raw)));
                    for l in &j.log {
                        println!("        {}", l.1);
                    }
                    failed += (j.state == JobState::Failed) as u32;
                    false
                }
                _ => true,
            }
        });
    }
    println!("失败 {failed}，没做完 {}", left.len());
    assert!(failed == 0 && left.is_empty());
}
