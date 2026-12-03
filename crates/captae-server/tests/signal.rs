//! 收到停止信号以后多久退出：起真的 `captae-server` 程序，登录、开着一条事件连接、有一个外部工具的子进程在跑，
//! 发 SIGTERM，要在 3 秒内正常退出（平台让实例休眠时只给 5 秒左右），子进程跟着结束，库的预写日志并回去，重启以后登录还在。
#![cfg(unix)]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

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

async fn wait_healthy(http: &reqwest::Client, base: &str) {
    for _ in 0..400 {
        if http.get(format!("{base}/healthz")).send().await.is_ok_and(|r| r.status().is_success()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("10 秒了服务还没起来");
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

#[tokio::test]
async fn sigterm_exits_within_three_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("data")).unwrap();
    // 假的 yt-dlp：问版本就答，别的把自己的进程号记下来、睡着不走（当成一个下到一半的任务）
    let pidfile = dir.path().join("child.pid");
    let fake = dir.path().join("yt-dlp");
    std::fs::write(&fake, format!("#!/bin/sh\ncase \"$1\" in --version) echo 2026.10.26; exit 0;; esac\necho $$ > '{}'\nexec sleep 120\n", pidfile.display())).unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // 不自动更新；代理指到没人听的端口（不真的联网，域名也不在本机解析）；yt-dlp 换成假的
    std::fs::write(home.join("data/settings.json"), json!({"autoUpdate": false, "proxyMode": "manual", "proxyUrl": "http://127.0.0.1:9", "ytdlpPath": fake}).to_string()).unwrap();

    let port = free_port();
    let base = format!("http://127.0.0.1:{port}");
    let origin = format!("http://localhost:{port}");
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut child = spawn(&home, port);
    // 启动时在标准输出打一行认领码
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
    wait_healthy(&http, &base).await;

    // 认领、设访问密码，拿到会话
    let r = http.post(format!("{base}/auth/claim")).header("origin", &origin).json(&json!({"code": code})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let setup = r.headers().get("set-cookie").unwrap().to_str().unwrap().split(';').next().unwrap().to_string();
    let r = http.post(format!("{base}/auth/password/setup")).header("origin", &origin).header("cookie", &setup).json(&json!({"password": "correct horse battery staple"})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let session = r.headers().get("set-cookie").unwrap().to_str().unwrap().split(';').next().unwrap().to_string();

    // 开着一条事件连接
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut req = format!("ws://127.0.0.1:{port}/events").into_client_request().unwrap();
    req.headers_mut().insert("origin", origin.parse().unwrap());
    req.headers_mut().insert("cookie", session.parse().unwrap());
    let (_ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();

    // 加一个任务：读取信息那一步起了（假的）yt-dlp，一直没走
    let r = http.post(format!("{base}/api/add_job")).header("origin", &origin).header("cookie", &session).json(&json!({"req": {"url": "https://example.com/watch?v=1"}})).send().await.unwrap();
    assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
    let mut pid = None;
    for _ in 0..200 {
        if let Some(p) = std::fs::read_to_string(&pidfile).ok().and_then(|s| s.trim().parse::<i32>().ok()) {
            pid = Some(p);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let pid = pid.expect("假的 yt-dlp 应该被起起来了");
    assert!(alive(pid));

    // SIGTERM：3 秒内正常退出
    let t0 = Instant::now();
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let status = tokio::task::spawn_blocking(move || child.wait().unwrap()).await.unwrap();
    let took = t0.elapsed();
    eprintln!("有事件连接、有子进程：收到 SIGTERM 到退出 {} 毫秒", took.as_millis());
    assert!(status.success(), "{status:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    // 子进程跟着结束了
    for _ in 0..40 {
        if !alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!alive(pid), "外部工具的子进程应该被结束了");
    // 库的预写日志并回去了：旁边没有剩下没并的
    let wal = home.join("data/library.sqlite-wal");
    assert!(std::fs::metadata(&wal).map(|m| m.len()).unwrap_or(0) == 0, "预写日志应该是空的");

    // 重启：不再打认领码，原来的会话还能用。空闲时再量一次 SIGINT
    let mut child = spawn(&home, port);
    wait_healthy(&http, &base).await;
    let st: Value = http.get(format!("{base}/auth/state")).header("cookie", &session).send().await.unwrap().json().await.unwrap();
    assert_eq!((st["owned"].as_bool(), st["signedIn"].as_bool()), (Some(true), Some(true)));
    let t0 = Instant::now();
    unsafe { libc::kill(child.id() as i32, libc::SIGINT) };
    let mut rest = String::new();
    let mut out = child.stdout.take().unwrap();
    let status = tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let _ = out.read_to_string(&mut rest);
        (child.wait().unwrap(), rest)
    })
    .await
    .unwrap();
    eprintln!("空闲：收到 SIGINT 到退出 {} 毫秒", t0.elapsed().as_millis());
    assert!(status.0.success() && t0.elapsed() < Duration::from_secs(3));
    assert!(!status.1.contains("CAPTAE_CLAIM_CODE="), "有了主人，重启不再打认领码");
}
