//! 看不见的网页的另一种实现：无界面浏览器（Chromium），经调试接口（CDP）读。给没有桌面端的机器当退路（1.0 的验证 S5 的 C 路）。
//!
//! 和桌面端那块 webview（`page_reader.rs`）做的是同一件事：打开网页，接住地址里含 [`super::APIS`] 某一段的请求的回复，交给 [`Capture::judge`]。
//! 不同的地方：
//! - 不往页面里挂脚本，回复正文直接从调试接口的 Network 域拿
//! - 可以不让网页加载某些地址（[`CdpReader::block`]）。抖音要挡掉 `*bdms*`：网页的详情请求就不带 a_bogus，
//!   2026-12-03 实测照常开网页有两段时间几乎全被 403 拦住，挡掉以后同一时段 29/29
//! - 浏览器不常驻：读一次起一个、读完就关（启动 0.15 秒左右）。数据目录是固定的一个（磁盘缓存留着，第二次起快很多），所以同一时间只读一个网页
//!
//! 浏览器程序在哪由环境变量 `CAPTAE_BROWSER` 说（[`browser_path`]），没有就没有这一路。带浏览器的服务器镜像里设它。
//! 认 `chromium-headless-shell` / `chrome-headless-shell`（文件名里有 headless），也认完整的 Chromium / Chrome（加 `--headless=new`）。
//!
//! 必须改的两处（不改时抖音的详情请求全是 403）：User-Agent 里的 `HeadlessChrome` 换成 `Chrome`；
//! 加 `--disable-blink-features=AutomationControlled`（`navigator.webdriver` 变 false）。
//!
//! 调试接口走本机回环上的 WebSocket。只用到「连上、发文本、收文本」，自己写了最小的一份（[`Ws`]），不为它加依赖。

use super::{Capture, Seen, Verdict, APIS};
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

/// 等浏览器起来最多多久
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);
/// 调试接口的一次调用最多等多久
const CALL_TIMEOUT: Duration = Duration::from_secs(15);
/// 一条 WebSocket 消息最大多少字节（详情 JSON 十几万字节，留足）
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
/// 没要的回复留开头多少个字（报错原文用）
const LAST_CHARS: usize = 300;

/// 无界面浏览器在哪：环境变量 `CAPTAE_BROWSER`（要是个存在的文件）。没有就是 None
pub fn browser_path() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("CAPTAE_BROWSER").filter(|v| !v.is_empty())?);
    p.is_file().then_some(p)
}

/// 同一时间只读一个网页（数据目录是同一个，Chromium 不许两个进程同时用）
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 无界面浏览器实现的 [`super::Reader`]
#[derive(Debug, Clone)]
pub struct CdpReader {
    /// 浏览器程序
    pub bin: PathBuf,
    /// 浏览器的数据目录（Captae 自己的，不是用户的浏览器）
    pub profile: PathBuf,
    /// 不让网页加载的地址（`*` 通配，CDP 的 `Network.setBlockedURLs`）
    pub block: Vec<String>,
}

impl CdpReader {
    /// `data_dir`：Captae 的数据目录，浏览器的数据放在它下面的 `cache/headless`；没有就用系统的临时目录
    pub fn new(bin: PathBuf, data_dir: Option<&Path>) -> CdpReader {
        let profile = match data_dir {
            Some(d) => d.join("cache").join("headless"),
            None => std::env::temp_dir().join("captae-headless"),
        };
        CdpReader { bin, profile, block: vec![] }
    }

    pub fn block(mut self, urls: &[&str]) -> CdpReader {
        self.block = urls.iter().map(|s| s.to_string()).collect();
        self
    }
}

impl super::Reader for CdpReader {
    fn capture(&self, c: Capture) -> BoxFuture<'static, Result<Seen>> {
        let me = self.clone();
        Box::pin(async move {
            let _g = BUSY.lock().await;
            let t = Instant::now();
            let mut b = launch(&me.bin, &me.profile).await?;
            let res = capture(&mut b.cdp, c, &me.block).await;
            b.quit().await;
            if let Ok(seen) = &res {
                tracing::info!("无界面浏览器：用了 {} 毫秒，接住 {} 份，{}", t.elapsed().as_millis(), seen.count, if seen.taken.is_some() { "拿到了" } else if seen.stopped { "不用再等了" } else { "没等到" });
            }
            res
        })
    }
}

/// 这个浏览器程序是不是 headless shell（老的无界面模式，不用加 `--headless`）
fn is_shell(bin: &Path) -> bool {
    bin.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).is_some_and(|n| n.contains("headless"))
}

/// `--version` 的输出（「Chromium 156.0.8078.114」「Google Chrome for Testing 159.0.1.2」）→ 大版本号
pub fn major_of(version: &str) -> Option<u32> {
    version.split_whitespace().find_map(|w| {
        let mut parts = w.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        (parts.count() >= 2).then_some(major)
    })
}

/// 普通 Chrome 的 User-Agent（无界面的自己会写成 HeadlessChrome）
pub fn plain_ua(major: u32) -> String {
    let os = if cfg!(target_os = "macos") {
        "Macintosh; Intel Mac OS X 10_15_7"
    } else if cfg!(windows) {
        "Windows NT 10.0; Win64; x64"
    } else {
        "X11; Linux x86_64"
    };
    format!("Mozilla/5.0 ({os}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36")
}

/// 启动参数（不含程序本身）
pub fn launch_args(bin: &Path, profile: &Path, ua: &str, as_root: bool) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    if !is_shell(bin) {
        a.push("--headless=new".into());
    }
    a.extend(
        [
            "--remote-debugging-port=0",
            "--mute-audio",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-gpu",
            "--window-size=1280,800",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-sync",
            "--password-store=basic",
            "--use-mock-keychain",
            "--lang=zh-CN",
            "--disable-blink-features=AutomationControlled",
        ]
        .map(String::from),
    );
    a.push(format!("--user-data-dir={}", profile.display()));
    a.push(format!("--user-agent={ua}"));
    if cfg!(target_os = "linux") {
        // 容器里 /dev/shm 很小
        a.push("--disable-dev-shm-usage".into());
        // 以 root 运行（容器里通常是）时 Chromium 的沙箱起不来，只能关掉；普通用户照常开着
        if as_root {
            a.push("--no-sandbox".into());
        }
    }
    a.push("about:blank".into());
    a
}

#[cfg(unix)]
fn running_as_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid() == 0).unwrap_or(false)
}
#[cfg(not(unix))]
fn running_as_root() -> bool {
    false
}

struct Browser {
    cdp: Cdp,
    proc: crate::tools::Proc,
}

impl Browser {
    async fn quit(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(2), self.cdp.call("Browser.close", json!({}), None)).await;
        let _ = tokio::time::timeout(Duration::from_secs(3), self.proc.wait()).await;
        // 还没退的：proc 被丢掉时连同子进程一起结束
    }
}

async fn launch(bin: &Path, profile: &Path) -> Result<Browser> {
    tokio::fs::create_dir_all(profile).await.with_context(|| format!("headless browser: can't create {}", profile.display()))?;
    let port_file = profile.join("DevToolsActivePort");
    let _ = tokio::fs::remove_file(&port_file).await;
    let mut v = tokio::process::Command::new(bin);
    v.arg("--version").stdin(std::process::Stdio::null());
    crate::tools::no_window(&mut v);
    let ver = tokio::time::timeout(Duration::from_secs(10), crate::tools::output(&mut v)).await.map_err(|_| anyhow!("headless browser: --version timed out"))?.context("headless browser: won't start")?;
    let major = major_of(&String::from_utf8_lossy(&ver.stdout)).ok_or_else(|| anyhow!("headless browser: can't read its version"))?;
    let mut c = tokio::process::Command::new(bin);
    c.args(launch_args(bin, profile, &plain_ua(major), running_as_root())).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    crate::tools::no_window(&mut c);
    let mut proc = crate::tools::spawn(&mut c).context("headless browser: won't start")?;
    // 起来以后它把调试接口的端口和路径写进数据目录里的 DevToolsActivePort
    let t = Instant::now();
    let (port, path) = loop {
        if let Ok(s) = tokio::fs::read_to_string(&port_file).await {
            let mut l = s.lines();
            if let (Some(p), Some(w)) = (l.next().and_then(|p| p.trim().parse::<u16>().ok()), l.next().map(str::trim).filter(|w| w.starts_with('/'))) {
                break (p, w.to_string());
            }
        }
        if let Ok(Some(st)) = proc.try_wait() {
            bail!("headless browser: exited at start ({st})");
        }
        if t.elapsed() > LAUNCH_TIMEOUT {
            bail!("headless browser: not ready after {}s", LAUNCH_TIMEOUT.as_secs());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let cdp = Cdp::connect(port, &path).await?;
    tracing::debug!("无界面浏览器起来了（Chrome {major}，{} 毫秒）", t.elapsed().as_millis());
    Ok(Browser { cdp, proc })
}

/// 开一个新标签页读一次
async fn capture(cdp: &mut Cdp, mut c: Capture, block: &[String]) -> Result<Seen> {
    let mut seen = Seen::default();
    let target = cdp.call("Target.createTarget", json!({"url": "about:blank"}), None).await?;
    let target = target.get("targetId").and_then(Value::as_str).ok_or_else(|| anyhow!("cdp: no targetId"))?.to_string();
    let sid = cdp.call("Target.attachToTarget", json!({"targetId": target, "flatten": true}), None).await?;
    let sid = sid.get("sessionId").and_then(Value::as_str).ok_or_else(|| anyhow!("cdp: no sessionId"))?.to_string();
    cdp.call("Network.enable", json!({}), Some(&sid)).await?;
    cdp.call("Page.enable", json!({}), Some(&sid)).await?;
    if !block.is_empty() {
        cdp.call("Network.setBlockedURLs", json!({"urls": block}), Some(&sid)).await?;
    }
    cdp.call("Page.navigate", json!({"url": c.url}), Some(&sid)).await?;
    let deadline = Instant::now() + c.timeout;
    // 要接的请求：requestId → 接口地址
    let mut pending: HashMap<String, String> = HashMap::new();
    'wait: loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let Some(ev) = cdp.event(left).await? else { break };
        if ev.get("sessionId").and_then(Value::as_str) != Some(sid.as_str()) {
            continue;
        }
        let p = &ev["params"];
        let rid = p.get("requestId").and_then(Value::as_str).unwrap_or("").to_string();
        match ev.get("method").and_then(Value::as_str).unwrap_or("") {
            "Network.responseReceived" => {
                if let Some(u) = p["response"]["url"].as_str().filter(|u| APIS.iter().any(|a| u.contains(a))) {
                    pending.insert(rid, u.to_string());
                }
            }
            m @ ("Network.loadingFinished" | "Network.loadingFailed") => {
                let Some(api) = pending.remove(&rid) else { continue };
                // 回复是空的时候调试接口取不到正文（No resource with given identifier found）：当成空的
                let body = if m == "Network.loadingFinished" {
                    match cdp.call("Network.getResponseBody", json!({"requestId": rid}), Some(&sid)).await {
                        Ok(r) => {
                            let b = r.get("body").and_then(Value::as_str).unwrap_or("");
                            if r.get("base64Encoded").and_then(Value::as_bool) == Some(true) {
                                base64::engine::general_purpose::STANDARD.decode(b).ok().map(|x| String::from_utf8_lossy(&x).to_string()).unwrap_or_default()
                            } else {
                                b.to_string()
                            }
                        }
                        Err(_) => String::new(),
                    }
                } else {
                    String::new()
                };
                seen.count += 1;
                match (c.judge)(&api, &body) {
                    Verdict::Take => {
                        seen.taken = Some(body);
                        break 'wait;
                    }
                    v => {
                        seen.last = Some(if body.is_empty() { "(empty response)".to_string() } else { body.chars().take(LAST_CHARS).collect() });
                        if v == Verdict::Stop {
                            seen.stopped = true;
                            break 'wait;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let _ = cdp.call("Target.closeTarget", json!({"targetId": target}), None).await;
    Ok(seen)
}

/// 调试接口的一条连接（浏览器级；用 flatten 模式，页面的消息带 sessionId）
struct Cdp {
    ws: Ws,
    seq: u64,
    /// 等某次调用的回复时先到的事件
    backlog: VecDeque<Value>,
}

impl Cdp {
    async fn connect(port: u16, path: &str) -> Result<Cdp> {
        Ok(Cdp { ws: Ws::connect(port, path).await?, seq: 0, backlog: VecDeque::new() })
    }

    /// 调一次，等它的回复；这期间到的事件先攒着
    async fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        self.seq += 1;
        let id = self.seq;
        let mut msg = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        self.ws.send(&msg.to_string()).await?;
        let deadline = Instant::now() + CALL_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let text = tokio::time::timeout(left, self.ws.recv()).await.map_err(|_| anyhow!("cdp: {method} timed out"))??;
            let v: Value = serde_json::from_str(&text).context("cdp: bad message")?;
            if v.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(e) = v.get("error") {
                    bail!("cdp: {method}: {}", e.get("message").and_then(Value::as_str).unwrap_or("error"));
                }
                return Ok(v.get("result").cloned().unwrap_or(Value::Null));
            }
            if v.get("method").is_some() {
                self.backlog.push_back(v);
            }
        }
    }

    /// 下一个事件；等了 `wait` 还没有就是 None
    async fn event(&mut self, wait: Duration) -> Result<Option<Value>> {
        if let Some(v) = self.backlog.pop_front() {
            return Ok(Some(v));
        }
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let text = match tokio::time::timeout(left, self.ws.recv()).await {
                Err(_) => return Ok(None),
                Ok(t) => t?,
            };
            let v: Value = serde_json::from_str(&text).context("cdp: bad message")?;
            if v.get("method").is_some() {
                return Ok(Some(v));
            }
        }
    }
}

/// 最小的 WebSocket 客户端（RFC 6455），只连本机回环上的调试接口：握手、发文本、收文本（认分片、ping、close）。
/// 不带 Origin 头（Chromium 的调试接口只在有 Origin 时才核对它）
struct Ws {
    r: OwnedReadHalf,
    w: OwnedWriteHalf,
}

impl Ws {
    async fn connect(port: u16, path: &str) -> Result<Ws> {
        let stream = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(("127.0.0.1", port))).await.map_err(|_| anyhow!("cdp: connect timed out"))?.context("cdp: connect")?;
        let _ = stream.set_nodelay(true);
        let (mut r, mut w) = stream.into_split();
        let key = base64::engine::general_purpose::STANDARD.encode(rand::random::<[u8; 16]>());
        let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n");
        w.write_all(req.as_bytes()).await?;
        // 读到空行为止（一个字节一个字节读，不多读到后面的帧）
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 8192 {
                bail!("cdp: handshake too long");
            }
            tokio::time::timeout(Duration::from_secs(5), r.read_exact(&mut b)).await.map_err(|_| anyhow!("cdp: handshake timed out"))??;
            head.push(b[0]);
        }
        let head = String::from_utf8_lossy(&head);
        if !head.starts_with("HTTP/1.1 101") {
            bail!("cdp: handshake refused: {}", head.lines().next().unwrap_or(""));
        }
        Ok(Ws { r, w })
    }

    async fn send(&mut self, text: &str) -> Result<()> {
        self.w.write_all(&frame(0x1, text.as_bytes(), rand::random())).await?;
        Ok(())
    }

    /// 下一条文本消息（分片的拼好；ping 回 pong；对面关了报错）
    async fn recv(&mut self) -> Result<String> {
        let mut msg: Vec<u8> = Vec::new();
        loop {
            let mut h = [0u8; 2];
            self.r.read_exact(&mut h).await.context("cdp: connection closed")?;
            let (fin, op, masked) = (h[0] & 0x80 != 0, h[0] & 0x0f, h[1] & 0x80 != 0);
            let mut len = (h[1] & 0x7f) as u64;
            if len == 126 {
                let mut b = [0u8; 2];
                self.r.read_exact(&mut b).await?;
                len = u16::from_be_bytes(b) as u64;
            } else if len == 127 {
                let mut b = [0u8; 8];
                self.r.read_exact(&mut b).await?;
                len = u64::from_be_bytes(b);
            }
            if len as usize > MAX_MESSAGE || msg.len() + len as usize > MAX_MESSAGE {
                bail!("cdp: message too large");
            }
            let mut mask = [0u8; 4];
            if masked {
                self.r.read_exact(&mut mask).await?;
            }
            let mut payload = vec![0u8; len as usize];
            self.r.read_exact(&mut payload).await?;
            if masked {
                payload.iter_mut().enumerate().for_each(|(i, b)| *b ^= mask[i % 4]);
            }
            match op {
                // 文本、二进制、接着上一片的
                0x0 | 0x1 | 0x2 => {
                    msg.extend_from_slice(&payload);
                    if fin {
                        return Ok(String::from_utf8_lossy(&msg).to_string());
                    }
                }
                0x8 => bail!("cdp: connection closed by browser"),
                0x9 => self.w.write_all(&frame(0xA, &payload, rand::random())).await?,
                _ => {}
            }
        }
    }
}

/// 客户端发的一帧：一整条（FIN），按规定用随机的掩码
fn frame(op: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 14);
    f.push(0x80 | op);
    match payload.len() {
        n if n < 126 => f.push(0x80 | n as u8),
        n if n <= u16::MAX as usize => {
            f.push(0x80 | 126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(0x80 | 127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(&mask);
    f.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_ua() {
        assert_eq!(major_of("Chromium 156.0.8078.114 built on Debian GNU/Linux 12"), Some(156));
        assert_eq!(major_of("Google Chrome for Testing 159.0.7801.2 "), Some(159));
        assert_eq!(major_of("no version here"), None);
        let ua = plain_ua(156);
        assert!(ua.contains("Chrome/156.0.0.0") && !ua.contains("Headless"));
    }

    #[test]
    fn args() {
        let p = Path::new("/data/cache/headless");
        let shell = launch_args(Path::new("/usr/bin/chromium-headless-shell"), p, "UA", false);
        // headless shell 不加 --headless；两处必须改的都在；数据目录是 Captae 自己的
        assert!(!shell.iter().any(|a| a.starts_with("--headless")));
        assert!(shell.contains(&"--disable-blink-features=AutomationControlled".to_string()) && shell.contains(&"--user-agent=UA".to_string()));
        assert!(shell.contains(&"--user-data-dir=/data/cache/headless".to_string()) && shell.contains(&"--remote-debugging-port=0".to_string()));
        assert_eq!(shell.last().map(String::as_str), Some("about:blank"));
        assert!(!shell.contains(&"--no-sandbox".to_string()));
        let full = launch_args(Path::new("/opt/chrome/chrome"), p, "UA", true);
        assert_eq!(full[0], "--headless=new");
        assert_eq!(full.contains(&"--no-sandbox".to_string()), cfg!(target_os = "linux"));
    }

    #[test]
    fn frames() {
        // 掩码是 0 时载荷原样；长度按 7 位、16 位、64 位三种写法
        let f = frame(0x1, b"hi", [0; 4]);
        assert_eq!(f, [0x81, 0x82, 0, 0, 0, 0, b'h', b'i']);
        let f = frame(0x1, &vec![b'a'; 300], [1, 2, 3, 4]);
        assert_eq!(&f[..4], &[0x81, 0x80 | 126, 1, 44]);
        assert_eq!(f[8], b'a' ^ 1);
        let f = frame(0x1, &vec![0u8; 70_000], [0; 4]);
        assert_eq!((f[1], f.len()), (0x80 | 127, 70_000 + 14));
    }

    /// 本机起一个假的调试接口（照 RFC 6455 握手，回复分两片发、中间夹一个 ping）：能连上、发得出去、收得回来
    #[tokio::test]
    async fn websocket_roundtrip() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut b).await.unwrap();
                head.push(b[0]);
            }
            let head = String::from_utf8_lossy(&head).to_string();
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n").await.unwrap();
            // 收客户端的一帧（带掩码）
            let mut h = [0u8; 2];
            s.read_exact(&mut h).await.unwrap();
            let n = (h[1] & 0x7f) as usize;
            let mut mask = [0u8; 4];
            s.read_exact(&mut mask).await.unwrap();
            let mut p = vec![0u8; n];
            s.read_exact(&mut p).await.unwrap();
            p.iter_mut().enumerate().for_each(|(i, b)| *b ^= mask[i % 4]);
            // 回：第一片（没完）、ping、接着的一片（完）
            s.write_all(&[0x01, 5]).await.unwrap();
            s.write_all(b"{\"id\"").await.unwrap();
            s.write_all(&[0x89, 1, b'p']).await.unwrap();
            s.write_all(&[0x80, 3]).await.unwrap();
            s.write_all(b":1}").await.unwrap();
            // 客户端回的 pong
            let mut pong = [0u8; 7];
            s.read_exact(&mut pong).await.unwrap();
            (head, String::from_utf8(p).unwrap(), pong[0])
        });
        let mut ws = Ws::connect(port, "/devtools/browser/abc").await.unwrap();
        ws.send("{\"id\":1}").await.unwrap();
        assert_eq!(ws.recv().await.unwrap(), "{\"id\":1}");
        let (head, got, pong) = server.await.unwrap();
        assert!(head.starts_with("GET /devtools/browser/abc HTTP/1.1\r\n") && head.contains("Sec-WebSocket-Key: ") && !head.to_lowercase().contains("origin:"));
        assert_eq!((got.as_str(), pong), ("{\"id\":1}", 0x8A));
    }
}
