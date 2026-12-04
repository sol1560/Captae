//! 停止以后接着下：起真的 `captae-server` 程序，一条直链下到一半时
//!   - 发 SIGTERM（重启容器、换镜像、平台重新部署都是这样停的）：再起来以后任务自己接着下，从断的地方下完，文件一个字节不差；
//!   - 发 SIGKILL（硬停、断电）：没有记号，再起来以后暂停着等人点「继续」（和桌面端一样），点了以后接着下完。
//! 这台机器上没有 ffprobe、没有 1.37 以上的 aria2c 时跳过（这条测试里直链是 aria2c 下的，见下面设置那一行的说明）。
//! 放在这里而不是 `src/tests.rs`：核心库「正在退出」的标记是整个进程一份，同一个进程里收过尾以后下载不会再有进展，也会影响并着跑的别的测试。
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// 假网站上那个文件：一个 24 MB 的 WAV（下完以后要过 ffprobe 才入库，所以得是真的媒体文件）。头 44 个字节，后面是有规律的数据
const SIZE: u64 = 24 << 20;
fn wav_header() -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&((SIZE - 8) as u32).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&2u16.to_le_bytes()); // 两个声道
    h[24..28].copy_from_slice(&44_100u32.to_le_bytes());
    h[28..32].copy_from_slice(&176_400u32.to_le_bytes());
    h[32..34].copy_from_slice(&4u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&((SIZE - 44) as u32).to_le_bytes());
    h
}
/// 第 i 个字节是什么
fn byte_at(i: u64) -> u8 {
    if i < 44 {
        wav_header()[i as usize]
    } else {
        (i % 251) as u8
    }
}

/// 只听 127.0.0.1 的慢网站：`/slow.wav`，认 Range，每一路一秒给 512 KB 上下（8 路一起下要六秒左右）
async fn slow_site() -> SocketAddr {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                let head = req.starts_with("head ");
                let range = req.lines().find_map(|l| l.strip_prefix("range: bytes=")).and_then(|r| {
                    let (a, b) = r.trim().split_once('-')?;
                    Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok().unwrap_or(SIZE - 1).min(SIZE - 1)))
                });
                let (status, a, b) = match range {
                    Some((a, b)) => ("206 Partial Content", a, b),
                    None => ("200 OK", 0, SIZE - 1),
                };
                let mut h = format!("HTTP/1.1 {status}\r\nContent-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n", b - a + 1);
                if range.is_some() {
                    h.push_str(&format!("Content-Range: bytes {a}-{b}/{SIZE}\r\n"));
                }
                h.push_str("\r\n");
                if s.write_all(h.as_bytes()).await.is_err() || head {
                    return;
                }
                let mut at = a;
                while at <= b {
                    let n = (b - at + 1).min(64 << 10);
                    let chunk: Vec<u8> = (at..at + n).map(byte_at).collect();
                    if s.write_all(&chunk).await.is_err() {
                        return;
                    }
                    at += n;
                    tokio::time::sleep(Duration::from_millis(125)).await;
                }
            });
        }
    });
    addr
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn spawn(home: &Path, port: u16) -> Child {
    Command::new(env!("CARGO_BIN_EXE_captae-server"))
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("CAPTAE_HOME", home)
        .env("CAPTAE_LISTEN", format!("127.0.0.1:{port}"))
        .env("CAPTAE_ORIGIN", format!("http://localhost:{port}"))
        .env("CAPTAE_ALLOW_PASSWORD", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

struct Client {
    http: reqwest::Client,
    base: String,
    origin: String,
    session: String,
}

impl Client {
    async fn wait_healthy(&self) {
        for _ in 0..400 {
            if self.http.get(format!("{}/healthz", self.base)).send().await.is_ok_and(|r| r.status().is_success()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("10 秒了服务还没起来");
    }

    async fn cmd(&self, cmd: &str, args: Value) -> Value {
        let r = self.http.post(format!("{}/api/{cmd}", self.base)).header("origin", &self.origin).header("cookie", &self.session).json(&args).send().await.unwrap();
        let status = r.status();
        let text = r.text().await.unwrap();
        assert_eq!(status, 200, "{cmd}：{text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    /// 这个地址的任务：（编号、状态、已经下了多少 MB）
    async fn job(&self, url: &str) -> Option<(i64, String, f64)> {
        let boot = self.cmd("boot", json!({})).await;
        let j = boot["jobs"].as_array()?.iter().find(|j| j["url"] == url)?;
        Some((j["id"].as_i64()?, j["state"].as_str()?.to_string(), j["got"].as_f64().unwrap_or(0.0)))
    }

    /// 等这条任务满足条件（最多 40 秒），回当时的样子
    async fn wait_job(&self, url: &str, what: &str, ok: impl Fn(&str, f64) -> bool) -> (i64, String, f64) {
        let mut last = None;
        for _ in 0..800 {
            last = self.job(url).await;
            if let Some((id, st, got)) = &last {
                if ok(st, *got) {
                    return (*id, st.clone(), *got);
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // 没等到：把这条任务的报错和记录一起打出来（哪一步、为什么）
        let boot = self.cmd("boot", json!({})).await;
        let why: Vec<String> = boot["jobs"].as_array().into_iter().flatten().filter(|j| j["url"] == url).map(|j| format!("err={} raw={} log={}", j["err"], j["fail"]["raw"], j["log"])).collect();
        panic!("等了 40 秒：{what}。现在：{last:?}。{why:?}");
    }
}

/// 下好的那个文件（保存位置在数据目录下面，不在 `data/` 里）
fn downloaded(home: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "data") {
                    walk(&p, out);
                }
            } else if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("slow") && n.ends_with(".wav")) {
                out.push(p);
            }
        }
    }
    let mut v = vec![];
    walk(home, &mut v);
    v.into_iter().next()
}

fn assert_whole(home: &Path) {
    let p = downloaded(home).expect("保存位置里有下好的文件");
    let data = std::fs::read(&p).unwrap();
    assert_eq!(data.len() as u64, SIZE, "{}", p.display());
    let bad = data.iter().enumerate().position(|(i, b)| *b != byte_at(i as u64));
    assert_eq!(bad, None, "第一个不对的字节在这个位置");
    std::fs::remove_file(&p).unwrap();
}

async fn stop(mut child: Child, sig: i32) {
    unsafe { libc::kill(child.id() as i32, sig) };
    tokio::task::spawn_blocking(move || child.wait().unwrap()).await.unwrap();
}

/// 存下来的队列。服务器模式下不在 `queue.json` 里，在素材库的 `server_state` 表（键 `queue`，值是原来那个文件的内容，见核心库 `state.rs`）。
/// 只读着开：第二次读的时候服务器还开着这个库
fn saved_queue(home: &Path) -> Vec<Value> {
    use captae_core::library::rusqlite::{Connection, OpenFlags};
    let db = Connection::open_with_flags(home.join("data/library.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let v: String = db.query_row("SELECT value FROM server_state WHERE key = 'queue'", [], |r| r.get(0)).unwrap();
    serde_json::from_str(&v).unwrap()
}

#[tokio::test]
async fn interrupted_downloads_continue_after_a_restart() {
    // 下完以后入库要 ffprobe 认这个文件；这台机器上没有就不测（和 src/tests.rs 里要 ffmpeg 的几条一样）
    if !Command::new("ffprobe").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
        eprintln!("跳过：没有 ffprobe");
        return;
    }
    // 要 1.37 以上的 aria2c（核心库传的 --no-want-digest-header 是 1.37 才有的；Ubuntu 22.04 的 apt 里是 1.36。核心库里要 aria2 的测试也是这样跳过的）
    let aria2_ok = Command::new("aria2c").arg("--version").output().ok().is_some_and(|o| {
        let v = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string();
        let mut n = v.rsplit(' ').next().unwrap_or("").split('.').filter_map(|x| x.parse::<u32>().ok());
        (n.next().unwrap_or(0), n.next().unwrap_or(0)) >= (1, 37)
    });
    if !aria2_ok {
        eprintln!("跳过：没有 aria2c，或者是不认新参数的 1.36");
        return;
    }
    let site = slow_site().await;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("data")).unwrap();
    // 不自动更新；假网站在回环上，这条测试里不拦内网、不走代理。
    // 不拦内网时直链是交给这台机器上的 aria2c 下的（拦内网时才用自带下载器，而回环上的假网站那时读不到）。
    // 这里测的是服务器这一层：停止时做记号、再起来接着下，和谁来下没有关系；自带下载器那条路的续传在容器里的脚本里验（真的镜像、默认设置）
    std::fs::write(home.join("data/settings.json"), json!({"autoUpdate": false, "blockInternal": false, "proxyMode": "off"}).to_string()).unwrap();
    let port = free_port();
    let base = format!("http://127.0.0.1:{port}");
    let origin = format!("http://localhost:{port}");
    let http = reqwest::Client::builder().no_proxy().build().unwrap();

    // 第一次启动：读认领码，认领、设访问密码
    let mut child = spawn(&home, port);
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let code = tokio::task::spawn_blocking(move || {
        let mut line = String::new();
        loop {
            line.clear();
            if out.read_line(&mut line).unwrap() == 0 {
                panic!("没等到认领码那一行");
            }
            if let Some(c) = line.trim().strip_prefix("CAPTAE_CLAIM_CODE=") {
                return c.to_string();
            }
        }
    })
    .await
    .unwrap();
    let mut c = Client { http, base, origin, session: String::new() };
    c.wait_healthy().await;
    let r = c.http.post(format!("{}/auth/claim", c.base)).header("origin", &c.origin).json(&json!({"code": code})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let setup = r.headers().get("set-cookie").unwrap().to_str().unwrap().split(';').next().unwrap().to_string();
    let r = c.http.post(format!("{}/auth/password/setup", c.base)).header("origin", &c.origin).header("cookie", &setup).json(&json!({"password": "correct horse battery staple"})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    c.session = r.headers().get("set-cookie").unwrap().to_str().unwrap().split(';').next().unwrap().to_string();

    // ---- SIGTERM：再起来自己接着下
    let url = format!("http://{site}/slow.wav?n=1");
    c.cmd("add_job", json!({"req": {"url": url, "origin": "ui"}})).await;
    let (_, _, before) = c.wait_job(&url, "下到 4 MB 以上", |st, got| st == "run" && got >= 4.0).await;
    stop(child, libc::SIGTERM).await;
    let q = saved_queue(&home);
    assert!(q.iter().any(|x| x["req"]["url"] == url.as_str() && x["held"] == true), "停止时正在下的任务在存下来的队列里有记号：{q:?}");
    let child = spawn(&home, port);
    c.wait_healthy().await;
    // 没有人点「继续」：它自己下完
    let (_, st, _) = c.wait_job(&url, "自己接着下完", |st, _| st == "done" || st == "failed").await;
    let boot = c.cmd("boot", json!({})).await;
    let log: Vec<String> = boot["jobs"].as_array().unwrap().iter().filter(|j| j["url"] == url.as_str()).flat_map(|j| j["log"].as_array().cloned().unwrap_or_default()).map(|l| l[1].as_str().unwrap_or("").to_string()).collect();
    eprintln!("SIGTERM：停之前下了 {before:.1} MB，再起来以后任务最后是 {st}。记录：{log:?}");
    assert_eq!(st, "done", "{log:?}");
    assert_whole(&home);
    let q = saved_queue(&home);
    assert!(q.iter().all(|x| x.get("held").is_none()), "接着下以后记号去掉了：{q:?}");

    // ---- SIGKILL：没有记号，再起来暂停着；点「继续」以后接着下完
    let url = format!("http://{site}/slow.wav?n=2");
    c.cmd("add_job", json!({"req": {"url": url, "origin": "ui"}})).await;
    c.wait_job(&url, "下到 4 MB 以上", |st, got| st == "run" && got >= 4.0).await;
    stop(child, libc::SIGKILL).await;
    let child = spawn(&home, port);
    c.wait_healthy().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (id, st, _) = c.job(&url).await.expect("任务恢复出来了");
    assert_eq!(st, "pause", "硬停以后的任务等人点继续");
    c.cmd("job_action", json!({"id": id, "action": "resume"})).await;
    let (_, st, _) = c.wait_job(&url, "点了继续以后下完", |st, _| st == "done" || st == "failed").await;
    assert_eq!(st, "done");
    assert_whole(&home);
    stop(child, libc::SIGTERM).await;
}
