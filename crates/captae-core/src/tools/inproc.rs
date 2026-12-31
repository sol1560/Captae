//! 在自己的进程里运行 yt-dlp、ffmpeg、ffprobe、QuickJS（iOS 完整版）。
//!
//! iOS 不让 App 起子进程。核心库里用到外部程序的地方很多（下载、合并、缩略图、查格式……），都是「拼一条命令 → `tools::spawn` →
//! 读它的输出 → 等它结束」。这里让 `spawn` 认出这几个程序，改成在一个线程里调用引擎（`Host`，App 那边实现，
//! `apps/ios/Engine/`），输入输出还是系统的管道，别的代码不用改。
//!
//! 认的办法：App 启动时用 `install` 登记一个目录和引擎。目录里放着几个占位文件（yt-dlp、ffmpeg、ffprobe、qjs），
//! `EmbeddedRunner` 找到的「程序」就是它们；`spawn` 看到要起的程序在这个目录里，就交给引擎。
//! 没有进程号，用一段系统不会用到的号码（`BASE` 起）代替，`kill_tree`、`interrupt` 看到这种号码就转给引擎。

use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use tokio::process::Command;
use tokio::sync::watch;

/// 引擎：在进程里运行一个程序。`apps/ios/Engine/captae_engine.h` 有每个函数的说明
pub trait Host: Send + Sync {
    /// 运行一个程序直到结束，返回退出码。在专门给它开的线程上调，可以一直占着。
    /// `tool` 是 yt-dlp / ffmpeg / ffprobe / qjs，`args` 不含程序名。三个描述符由调用方关
    fn run(&self, id: u32, tool: &str, args: Vec<String>, stdin: RawFd, stdout: RawFd, stderr: RawFd) -> i32;
    /// 马上停（和 SIGKILL 一个用处，连同它启动的 ffmpeg）。不等它停完就返回
    fn kill(&self, id: u32);
    /// 请它自己收尾（和 Ctrl-C 一个用处）。返回送没送到
    fn interrupt(&self, id: u32) -> bool;
}

static HOST: RwLock<Option<(PathBuf, Arc<dyn Host>)>> = RwLock::new(None);
static NEXT: AtomicU32 = AtomicU32::new(1);

/// 代替进程号的号码从这里开始：iOS、macOS 的进程号最大 99999，Linux 最大 4194304
pub(super) const BASE: u32 = 0x7000_0000;
/// 引擎线程的栈：yt-dlp 的解析、QuickJS 的递归都很深，默认的 512 KB（iOS）不够
const STACK: usize = 16 << 20;

/// 登记引擎。`dir` 里要有占位文件。App 启动时、打开数据目录之前调一次
pub fn install(dir: impl Into<PathBuf>, host: Arc<dyn Host>) {
    *HOST.write().unwrap() = Some((dir.into(), host));
}

fn host_for(program: &Path) -> Option<Arc<dyn Host>> {
    let g = HOST.read().unwrap();
    let (dir, h) = g.as_ref()?;
    (program.parent() == Some(dir)).then(|| h.clone())
}

pub(super) fn host() -> Option<Arc<dyn Host>> {
    HOST.read().unwrap().as_ref().map(|(_, h)| h.clone())
}

/// 正在进程里运行的一个程序
pub(super) struct Running {
    pub id: u32,
    code: watch::Receiver<Option<i32>>,
}

impl Running {
    pub fn pid(&self) -> u32 {
        BASE + self.id
    }
    pub fn exited(&self) -> Option<i32> {
        *self.code.borrow()
    }
    pub async fn wait(&mut self) -> i32 {
        match self.code.wait_for(|c| c.is_some()).await {
            Ok(c) => c.unwrap_or(1),
            // 线程没给结果就没了：不该发生，当作失败
            Err(_) => 1,
        }
    }
}

pub(super) type Pipes = (Running, tokio::net::unix::pipe::Receiver, tokio::net::unix::pipe::Receiver);

/// 这条命令归引擎管时在进程里启动它；不归它管时 None（照常起子进程）
pub(super) fn start(c: &Command) -> Option<std::io::Result<Pipes>> {
    let c = c.as_std();
    let program = Path::new(c.get_program());
    let h = host_for(program)?;
    let tool = program.file_name()?.to_string_lossy().into_owned();
    let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    let env = |k: &str| c.get_envs().find(|(n, _)| *n == k).and_then(|(_, v)| v).map(|v| v.to_string_lossy().into_owned());
    let args = with_proxy(&tool, args, env("https_proxy").as_deref(), env("http_proxy").as_deref());
    Some(launch(h, tool, args))
}

fn launch(h: Arc<dyn Host>, tool: String, args: Vec<String>) -> std::io::Result<Pipes> {
    use tokio::net::unix::pipe::Receiver;
    let input: OwnedFd = std::fs::File::open("/dev/null")?.into();
    let (or, ow) = std::io::pipe()?;
    let (er, ew) = std::io::pipe()?;
    let (out, err) = (Receiver::from_owned_fd(or.into())?, Receiver::from_owned_fd(er.into())?);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, code) = watch::channel(None);
    std::thread::Builder::new().name(format!("captae-{tool}")).stack_size(STACK).spawn(move || {
        let r = h.run(id, &tool, args, input.as_raw_fd(), ow.as_raw_fd(), ew.as_raw_fd());
        // 先关管道再报结束：读的那头看到输出到头，和进程退出时一样
        drop((input, ow, ew));
        let _ = tx.send(Some(r));
    })?;
    Ok((Running { id, code }, out, err))
}

/// 子进程的代理靠环境变量，进程里大家共用一份环境变量、不能各设各的，所以换成参数。
/// ffmpeg 的 `-http_proxy` 只有网址输入才认（本机文件带上会报错），每个网址前面放一个
fn with_proxy(tool: &str, mut args: Vec<String>, https: Option<&str>, http: Option<&str>) -> Vec<String> {
    let Some(p) = https.or(http) else { return args };
    let web = |a: &str| a.starts_with("http://") || a.starts_with("https://");
    match tool {
        "yt-dlp" => {
            if !args.iter().any(|a| a == "--proxy" || a.starts_with("--proxy=")) {
                args.splice(0..0, ["--proxy".to_string(), p.to_string()]);
            }
            args
        }
        // ffmpeg 不支持 socks 代理
        "ffmpeg" if p.starts_with("http") => {
            let mut v = Vec::with_capacity(args.len() + 2);
            let mut it = args.into_iter().peekable();
            while let Some(a) = it.next() {
                if a == "-i" && it.peek().is_some_and(|u| web(u)) {
                    v.extend(["-http_proxy".to_string(), p.to_string()]);
                }
                v.push(a);
            }
            v
        }
        "ffprobe" if p.starts_with("http") && args.iter().any(|a| web(a)) => {
            args.splice(0..0, ["-http_proxy".to_string(), p.to_string()]);
            args
        }
        _ => args,
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::Mutex;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt};

    /// 假引擎：第一个参数决定做什么
    #[derive(Default)]
    struct Fake {
        stop: Mutex<HashMap<u32, i32>>,
    }

    fn fd(raw: RawFd) -> std::fs::File {
        use std::os::fd::BorrowedFd;
        unsafe { BorrowedFd::borrow_raw(raw) }.try_clone_to_owned().unwrap().into()
    }

    impl Host for Fake {
        fn run(&self, id: u32, tool: &str, args: Vec<String>, _i: RawFd, o: RawFd, e: RawFd) -> i32 {
            let (mut o, mut e) = (fd(o), fd(e));
            match args[0].as_str() {
                "echo" => {
                    writeln!(o, "{tool} {}", args[1..].join(" ")).unwrap();
                    writeln!(e, "err").unwrap();
                    7
                }
                // 比管道的缓冲大得多：没人读的话会卡住
                "flood" => {
                    for _ in 0..4000 {
                        writeln!(e, "{}", "x".repeat(100)).unwrap();
                    }
                    0
                }
                _ => {
                    writeln!(o, "started").unwrap();
                    loop {
                        if let Some(c) = self.stop.lock().unwrap().get(&id) {
                            return *c;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        }
        fn kill(&self, id: u32) {
            self.stop.lock().unwrap().insert(id, 255);
        }
        fn interrupt(&self, id: u32) -> bool {
            self.stop.lock().unwrap().insert(id, 0);
            true
        }
    }

    /// 引擎整个进程只登记一个，所以几种情况写在一个测试里
    #[tokio::test]
    async fn runs_through_spawn() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["yt-dlp", "ffmpeg", "ffprobe", "qjs"] {
            std::fs::write(dir.path().join(n), "").unwrap();
        }
        let fake = Arc::new(Fake::default());
        install(dir.path(), fake.clone());
        let tb = Toolbox { proxy_mode: "none".into(), ..Default::default() }.with_runner(Arc::new(EmbeddedRunner::new(dir.path())));
        assert!(tb.has(Tool::YtDlp) && tb.has(Tool::Ffmpeg) && !tb.has(Tool::Aria2) && !tb.has(Tool::Python));
        assert_eq!(tb.js_runtime().unwrap().kind, "quickjs");
        assert_eq!(tb.ytdlp_source(), "bundled");

        // 输出、退出码
        let r = run_full(ff(&tb, "echo a b"), Duration::from_secs(5)).await.unwrap();
        assert_eq!((r.ok, r.code, String::from_utf8_lossy(&r.stdout).as_ref(), r.stderr.as_str()), (false, Some(7), "ffmpeg a b\n", "err\n"));

        // 没人要的输出不会让它卡住
        let mut p = spawn(&mut ff(&tb, "flood")).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(5), p.wait()).await.unwrap().unwrap().success());
        let mut p = spawn(&mut ff(&tb, "flood")).unwrap();
        p.discard_stderr();
        let mut s = String::new();
        tokio::time::timeout(Duration::from_secs(5), p.stdout.take().unwrap().read_to_string(&mut s)).await.unwrap().unwrap();

        // 请它收尾、结束它、丢掉它
        for how in ["interrupt", "kill_tree", "drop"] {
            let mut p = spawn(&mut ff(&tb, "loop")).unwrap();
            let pid = p.id().unwrap();
            assert!(pid >= BASE);
            let mut l = tokio::io::BufReader::new(p.stdout.take().unwrap()).lines();
            assert_eq!(l.next_line().await.unwrap().as_deref(), Some("started"));
            assert!(p.try_wait().unwrap().is_none());
            match how {
                "interrupt" => assert!(interrupt(pid)),
                "kill_tree" => kill_tree(pid),
                _ => {
                    drop(p);
                    assert_eq!(fake.stop.lock().unwrap().get(&(pid - BASE)), Some(&255));
                    continue;
                }
            }
            let st = tokio::time::timeout(Duration::from_secs(5), p.wait()).await.unwrap().unwrap();
            assert_eq!(st.code(), Some(if how == "interrupt" { 0 } else { 255 }));
            assert!(p.id().is_none());
        }
    }

    fn ff(tb: &Toolbox, args: &str) -> Command {
        let mut c = tb.command(Tool::Ffmpeg).unwrap();
        c.args(args.split(' '));
        c
    }

    #[test]
    fn proxy_becomes_args() {
        let v = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        let p = Some("http://127.0.0.1:9");
        assert_eq!(with_proxy("yt-dlp", v("-J x"), p, None), v("--proxy http://127.0.0.1:9 -J x"));
        assert_eq!(with_proxy("yt-dlp", v("--proxy  -J x"), p, None), v("--proxy  -J x"));
        assert_eq!(with_proxy("ffmpeg", v("-y -i https://a/b -i c.m4a o.mp4"), p, None), v("-y -http_proxy http://127.0.0.1:9 -i https://a/b -i c.m4a o.mp4"));
        assert_eq!(with_proxy("ffprobe", v("-v error c.m4a"), p, None), v("-v error c.m4a"));
        assert_eq!(with_proxy("ffmpeg", v("-i https://a/b o"), None, None), v("-i https://a/b o"));
    }
}
