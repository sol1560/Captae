//! `captae-server`：自己部署的网页版的服务器程序。配置只靠环境变量（`config.rs`，docs/DESIGN.md 第 17 节）。

use captae_server::config::Config;
use captae_server::Srv;
use std::time::{Duration, Instant};

/// `captae-server healthcheck`：问一下本机正在跑的那个服务器的 `/healthz`，通了退出 0，不通退出 1。
/// 给镜像的健康检查用（镜像里不另装 curl）。监听地址照同一组环境变量算
fn healthcheck() -> i32 {
    use std::io::{Read, Write};
    // 监听的是「所有地址」（0.0.0.0、::）时问本机回环；写了具体地址（192.168.1.5:8787、[::1]:8787）就问那一个——
    // 原来一律问 127.0.0.1，监听具体地址时服务好好的，健康检查却一直不通，容器显示 unhealthy
    let listen = Config::from_env(|k| std::env::var(k).ok()).map(|c| c.listen).unwrap_or_else(|_| std::net::SocketAddr::from(([127, 0, 0, 1], 8787)));
    let to = match listen.ip() {
        ip if ip.is_unspecified() && ip.is_ipv6() => std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, listen.port())),
        ip if ip.is_unspecified() => std::net::SocketAddr::from(([127, 0, 0, 1], listen.port())),
        _ => listen,
    };
    let ask = |to: std::net::SocketAddr| -> std::io::Result<bool> {
        let mut s = std::net::TcpStream::connect_timeout(&to, Duration::from_secs(3))?;
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        s.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut buf = [0u8; 64];
        let n = s.read(&mut buf)?;
        Ok(buf[..n].starts_with(b"HTTP/1.1 200"))
    };
    // `::` 上的监听在有的系统上只收 IPv6、有的两样都收：回环的 IPv6 不通时再问一次 IPv4 的
    let ok = ask(to).unwrap_or(false) || (listen.ip().is_unspecified() && listen.is_ipv6() && ask(std::net::SocketAddr::from(([127, 0, 0, 1], listen.port()))).unwrap_or(false));
    if ok {
        0
    } else {
        1
    }
}

/// glibc 的 malloc 会把用过的大块留在进程里：算一次 argon2id 要 19 MiB，首次设置（认领、通行密钥、恢复码）几个线程各算几次以后，
/// 进程一直占着 140 MB 不还（实测见 `docs/DESIGN.md` 第 17 节；256 MB 的机器上接着下一条视频整个容器被系统杀掉）。
/// 把「多大以上的块单独向系统要、用完就还」的阈值定死在 1 MiB：定死以后 glibc 不再自己把它往上调，首次设置完回到几 MiB。
/// 镜像里另有同一个开关的环境变量 `MALLOC_MMAP_THRESHOLD_`（子进程也跟着用）；这里管的是不用镜像、直接跑这个程序的人。
/// musl 和别的系统没有这个毛病，不动
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn tame_malloc() {
    // SAFETY：mallopt 只改分配器的参数，这时还只有主线程
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1 << 20);
    }
}
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn tame_malloc() {}

fn main() {
    tame_malloc();
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        std::process::exit(healthcheck());
    }
    let started = Instant::now();
    let level = std::env::var("CAPTAE_LOG").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "info".into());
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_new(&level).unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))).with_target(false).with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout())).init();
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("起不来：{e}");
            std::process::exit(1);
        }
    };
    let code = rt.block_on(async move {
        match run(started).await {
            Ok(()) => 0,
            Err(e) => {
                tracing::error!("{e:#}");
                1
            }
        }
    });
    // 不等运行时把还在跑的后台任务一个个收掉：该写的已经写完了
    std::process::exit(code);
}

async fn run(started: Instant) -> anyhow::Result<()> {
    let cfg = Config::from_env(|k| std::env::var(k).ok())?;
    let listen = cfg.listen;
    let srv = Srv::open(cfg).await?;
    let cfg = &srv.cfg;
    match &cfg.origin {
        Some(o) => tracing::info!("对外地址：{o}（来自 {}）", cfg.origin_from),
        None => tracing::info!("没有设 CAPTAE_ORIGIN：对外地址按每个请求的 Host 判断。放到公网上请设成固定的地址（https://你的域名）"),
    }
    if let Some(o) = &cfg.origin {
        if srv.auth.webauthn_for(o).is_none() {
            tracing::warn!("对外地址 {o} 是 IP，用不了通行密钥。{}", if cfg.allow_password { "这台服务器开了访问密码，用它登录" } else { "要么配一个 https 的域名，要么设 CAPTAE_ALLOW_PASSWORD=1 改用访问密码" });
        }
    }
    if cfg.web_dir.is_none() {
        tracing::warn!("没有找到界面的文件（CAPTAE_WEB_DIR）：只有接口，打开网址看不到页面");
    }
    if cfg.trust_proxy > 0 {
        tracing::info!("来源地址取 X-Forwarded-For 从右数第 {} 个（CAPTAE_TRUST_PROXY）", cfg.trust_proxy);
    }
    let listener = tokio::net::TcpListener::bind(listen).await.map_err(|e| anyhow::anyhow!("监听 {listen} 失败：{e}"))?;
    srv.start_background();
    srv.auth.announce();
    tracing::info!("captae-server {} 在 {listen} 上等着了，数据在 {}，启动用了 {} 毫秒", captae_server::VERSION, cfg.home.display(), started.elapsed().as_millis());

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let http = {
        let srv = srv.clone();
        tokio::spawn(async move {
            let _ = srv
                .serve(listener, async move {
                    let _ = rx.await;
                })
                .await;
        })
    };
    let sig = wait_signal().await;
    let t0 = Instant::now();
    tracing::info!("收到 {sig}：停止接新请求，结束下载和处理的子进程，把库写完");
    let _ = tx.send(());
    let srv2 = srv.clone();
    // 收尾整个卡在一个上限里：哪一步卡住了也照样退出（子进程已经先结束了）
    let tidy = async {
        let _ = tokio::task::spawn_blocking(move || srv2.shutdown()).await;
        // 手上的请求给一点时间做完；开着的事件连接（WebSocket）不等
        let _ = tokio::time::timeout(Duration::from_millis(300), http).await;
    };
    // 收到停止信号以后最多再等多久就退出（`CAPTAE_QUIT_MS`，默认 2500：平台只给 5 秒左右，留够余量；
    // 库另有程序在复制时它还要做最后一次同步，那边的镜像把这个数设得更小）
    let quit_within = Duration::from_millis(srv.cfg.quit_ms);
    if tokio::time::timeout(quit_within, tidy).await.is_err() {
        tracing::warn!("收尾没在 {} 毫秒里做完，直接退出", quit_within.as_millis());
    }
    tracing::info!("收尾用了 {} 毫秒，退出", t0.elapsed().as_millis());
    Ok(())
}

#[cfg(unix)]
async fn wait_signal() -> &'static str {
    use tokio::signal::unix::{signal, SignalKind};
    let (mut term, mut int) = match (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) {
        (Ok(a), Ok(b)) => (a, b),
        _ => {
            let _ = tokio::signal::ctrl_c().await;
            return "SIGINT";
        }
    };
    tokio::select! {
        _ = term.recv() => "SIGTERM",
        _ = int.recv() => "SIGINT",
    }
}

#[cfg(not(unix))]
async fn wait_signal() -> &'static str {
    let _ = tokio::signal::ctrl_c().await;
    "Ctrl-C"
}
