//! Captae 的服务器程序：自己部署的网页版。一个进程里给：
//!
//! - 界面的静态文件（`web.rs`；登录前的几页是单独的一小份，在 `/_login/` 下面，不用登录就能拿）；
//! - `captae-api` 的命令、事件、文件（入口 `Web`）：`POST /api/<命令>`、`GET /events`（WebSocket）、`GET /files`；
//! - 登录的那几个地址（`/auth/*`，`auth.rs`）；
//! - 服务器才有的命令（`cmds.rs`：通行密钥、已登录的网站、服务器状态、测试代理……），和 `captae-api` 的命令并排在 `/api/` 下面，先查自己的；
//! - 上传（`POST /upload`，`upload.rs`）；
//! - 给浏览器插件用的地址（`/ext/v1/*`，认设备令牌，`ext.rs`）；
//! - 给手机 App 用的地址（`/v1/*`，认范围 `phone` 的设备令牌，`phone.rs`）：和手机对局域网里的电脑说的是同一套。
//!
//! **谁能进来**只在一个地方管：[`gate`] 挂在整个路由上（静态文件、找不到的路径都过它）。不带会话能到的只有
//! [`is_public`] 列的那几个；`/ext/` 下面认设备令牌；别的一律要会话，没有就是 401。
//! 改东西的请求和 WebSocket 另外核对 `Origin`。

pub mod auth;
pub mod cmds;
pub mod config;
pub mod ext;
pub mod limit;
pub mod phone;
pub mod play;
pub mod status;
#[cfg(test)]
mod tests;
pub mod upload;
pub mod web;

use auth::{Auth, Deny, Device, Session};
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use captae_api::{Api, Entry, Fail};
use captae_core::login_server::ServerJar;
use captae_core::ops::background::{Background, Timing};
use captae_core::{Core, Options, Paths};
use config::Config;
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct Inner {
    pub core: Core,
    pub cfg: Arc<Config>,
    pub auth: Auth,
    pub api: Api,
    pub jar: ServerJar,
    pub uploads: upload::Uploads,
    pub status: status::Cache,
    /// 配对过的手机和给它们的那套接口（`/v1/*`）
    pub phones: phone::Phones,
    background: Mutex<Option<Background>>,
    /// 对象存储那一圈后台工作（对账、补传、清理取回来的文件）
    storage_bg: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// 正在替定时触发看到期的订阅（`POST /internal/tick`）
    ticking: Arc<std::sync::atomic::AtomicBool>,
}

/// 服务器程序的全部状态。便宜，可以随便 clone
#[derive(Clone)]
pub struct Srv(Arc<Inner>);

impl std::ops::Deref for Srv {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// 这个请求是谁发的（[`gate`] 放进请求里，后面的处理函数取用）
#[derive(Clone)]
pub struct Ctx {
    /// 来源地址（限速按它分）
    pub ip: IpAddr,
    /// 这个请求对应的对外地址（`https://captae.example.com`）
    pub origin: String,
    /// 对外地址是不是 https（Cookie 加不加 Secure）
    pub secure: bool,
    /// 会话：令牌的哈希和内容
    pub session: Option<(String, Session)>,
    /// 设备令牌对应的设备（`/ext/` 下面）
    pub device: Option<Device>,
    /// 浏览器的 User-Agent
    pub agent: String,
}

impl Srv {
    /// 打开数据目录、核心库（服务器模式）、登录状态。还不监听、不起后台循环
    pub async fn open(cfg: Config) -> anyhow::Result<Srv> {
        let cfg = Arc::new(cfg);
        let paths = Paths::portable(&cfg.home);
        check_writable(&cfg.home, &paths)?;
        let core = Core::open_server_with(Options { paths, sidecar_dir: cfg.sidecar_dir.clone(), restore: true }, Arc::new(captae_core::tools::DesktopRunner), cfg.storage.clone()).await?;
        // 上次收到一半的上传（`upload.rs` 的 `.part`）：平时请求一断就随手删了，但进程被停掉、被系统杀掉时走不到那一步，
        // 一个最大能有 4 GB，界面的用量里还看不到。这时没有任何上传在进行，整个清掉
        let _ = std::fs::remove_dir_all(core.paths.work.join("upload"));
        if cfg.engine_update_off && core.settings().auto_update {
            // 设置里那个开关跟着关掉（它在库里，库是跟着走的）：界面上看到的和实际的一样
            core.patch_settings(&json!({"autoUpdate": false}))?;
            tracing::info!("CAPTAE_ENGINE_UPDATE=off：不自动更新下载引擎（这个平台上靠换镜像更新）");
        }
        if let Some(secs) = cfg.subs_due {
            tracing::warn!("CAPTAE_SUBS_DUE_SECS：订阅 {secs} 秒就算到期（测试用，正式的是 6 小时）");
            captae_core::subs::set_due_after(Duration::from_secs(secs));
        }
        if core.storage().is_remote() {
            // 取回文件之前核对临时盘够不够；本地那一份删掉之前先看一眼编码（之后列素材时不用为了看编码再去读对象存储）
            core.storage().set_free_space(Arc::new(|p| status::disk(p).map(|d| d.0)));
            core.storage().set_keep(Duration::from_secs(cfg.scratch_keep));
            let c2 = core.clone();
            core.storage().on_before_evict(Arc::new(move |id, path| {
                let c2 = c2.clone();
                Box::pin(async move { play::look_before_evict(&c2, id, &path).await })
            }));
        }
        // 交上来的 cookies 存在素材库里：下载时照桌面端的路读（login::Store），设置里的列表也读它（LoginJar）
        let jar = ServerJar::new(&core);
        core.set_login_store(Arc::new(jar.clone()));
        let api = Api::new(core.clone(), Entry::Web).with_login_jar(Arc::new(jar.clone()));
        let auth = Auth::open(&core, cfg.clone())?;
        // 「跟随浏览器」：页面上次告诉过的语言（设置里没指定语言时用它，不用容器的系统语言）
        if core.settings().language.is_empty() {
            if let Some(l) = auth.note("browser_lang").and_then(|l| captae_core::i18n::Lang::parse(&l)) {
                captae_core::i18n::set(l);
            }
        }
        // 手机：`/v1/info` 里报的名字是对外地址的主机名（没配对外地址时按请求的 Host 认，这里先叫 Captae）
        let phones = phone::Phones::open(&core, &api, cfg.origin.as_deref().and_then(|o| o.split_once("://")).map(|(_, h)| h.to_string()).unwrap_or_else(|| "Captae".into()))?;
        Ok(Srv(Arc::new(Inner { core, cfg, auth, api, jar, uploads: Default::default(), status: Default::default(), phones, background: Mutex::new(None), storage_bg: Mutex::new(None), ticking: Default::default() })))
    }

    /// 起后台的三件事（补归类、补逐句字幕、订阅定时检查，`captae_core::ops::background`）
    pub fn start_background(&self) {
        let mut t = Timing::default();
        if let Some(secs) = self.cfg.subs_every {
            t.subs_every = Duration::from_secs(secs);
            t.subs_after = t.subs_after.min(Duration::from_secs(secs));
        }
        *self.background.lock().unwrap() = Some(captae_core::ops::background::start_with(self.core.clone(), t));
        // 上次是收到停止信号退出的（重启容器、换镜像、平台重新部署）：那时正在下、排着队的任务做了记号（见 shutdown），这里接着下。
        // 服务器上没有人守着点「继续」；主人自己暂停的、被硬停（没收到信号）的不在这里面，照旧暂停着
        let resumed = self.core.release_held(true);
        if !resumed.is_empty() {
            tracing::info!("上次停止时正在下的 {} 个任务接着下", resumed.len());
        }
        // 对象存储：和桶里实际有的对一遍、把上次没传完的接着传，然后一直转着清理取回临时盘的文件（本地卷没有这一圈）
        *self.storage_bg.lock().unwrap() = self.core.storage_start();
        self.start_busy_hook();
    }

    /// 从闲变成忙的那一刻叫外面的调度一声（`CAPTAE_BUSY_HOOK`）。每 5 秒看一次；叫不通不要紧（下次变忙再叫）
    fn start_busy_hook(&self) {
        let (Some(hook), Some(key)) = (self.cfg.busy_hook.clone(), self.cfg.internal_key.clone()) else { return };
        let s = self.clone();
        tokio::spawn(async move {
            let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap_or_default();
            let mut was = false;
            loop {
                let now = s.busy()["busy"] == true;
                if now && !was {
                    if let Err(e) = http.post(&hook).header("x-captae-internal", &key).send().await {
                        tracing::debug!("没叫通外面的调度：{e}");
                    }
                }
                was = now;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        });
    }

    /// 现在有没有活在干。按用量计费的平台上，外面的调度隔一会儿问一次：忙就不让实例睡。
    /// 算忙的：在排队、在下的任务（暂停的不算），转换、字幕、导出这些后台任务，浏览器正在往这里上传，文件正在往对象存储传，
    /// 正在替定时触发查订阅
    pub fn busy(&self) -> Value {
        use captae_core::JobState;
        let jobs = self.core.jobs().iter().filter(|j| matches!(j.state, JobState::Queue | JobState::Run)).count();
        let tasks = self.core.tasks_running();
        let uploads = self.uploads.active();
        let storing = self.core.storage().uploading();
        let subs = self.ticking.load(std::sync::atomic::Ordering::SeqCst);
        // nextDue：最早到期的订阅什么时候到期（没有订阅是 null）。实例睡着以后，外面的定时触发到了这个时间才把它叫醒
        let mut v = json!({"busy": jobs + tasks + storing > 0 || uploads || subs, "jobs": jobs, "tasks": tasks, "uploads": uploads, "storing": storing, "subs": subs, "nextDue": captae_core::subs::next_due(&self.core)});
        if let Some(b) = &self.cfg.boot_note {
            v["boot"] = b.clone();
        }
        v
    }

    /// 收到停止信号：正在下的任务做上记号、结束 yt-dlp / ffmpeg / aria2 子进程（没写完的输出删掉，断点续传的留着）、停后台循环、把库写完
    pub fn shutdown(&self) {
        // 正在下载、排着队的任务先停下来做上记号（核心库给桌面端装更新用的那一套：hold_running / release_held，任务记录里那句话换成服务器的），下次启动接着下。
        // 要在结束子进程之前：不然 aria2c、yt-dlp 被结束会记成下载出错
        let held = self.core.hold_running(captae_core::tr!("服务器停止：先停下，再起来以后接着下"));
        if held > 0 {
            tracing::info!("{held} 个任务先停下，下次启动接着下");
        }
        captae_core::tools::kill_all();
        // 连着的手机：实时事件断开（它们过一会儿自己再连）
        self.phones.stop();
        if let Some(b) = self.background.lock().unwrap().take() {
            b.stop();
        }
        if let Some(b) = self.storage_bg.lock().unwrap().take() {
            b.abort();
        }
        // 库有别的程序在持续复制（Litestream）：它一直拿着读锁，这里并不了预写日志（会一直等到超时），最后一次同步由它在这个进程退出以后做
        if self.cfg.db_replicated {
            return;
        }
        // 拿一次库的锁（正在执行的那条语句执行完了才拿得到），把预写日志并回库文件：退出以后只有 library.sqlite 这一个文件是新的
        let r = self.core.lib.server_db(|db| {
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
            Ok(())
        });
        if let Err(e) = r {
            tracing::warn!("退出前没能把库的预写日志并回去（下次打开会自己并）：{e:#}");
        }
    }

    /// 这个请求对应的对外地址：配了 `CAPTAE_ORIGIN`（或者平台给了公开域名）就是它；没配时按请求的 Host 判断
    pub fn origin_of(&self, h: &HeaderMap) -> String {
        if let Some(o) = &self.cfg.origin {
            return o.clone();
        }
        let host = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
        let ok = !host.is_empty() && host.len() <= 255 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b));
        // 协议：只有说了前面有自己的反向代理，才信它带的 X-Forwarded-Proto
        let https = self.cfg.trust_proxy > 0 && h.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
        config::normalize_origin(&format!("{}://{}", if https { "https" } else { "http" }, if ok { host } else { "invalid" })).unwrap_or_else(|| "http://invalid".into())
    }

    /// 全部路由。会话检查挂在最外面，静态文件和找不到的路径也过它
    pub fn router(&self) -> Router {
        Router::new()
            .route("/healthz", get(healthz))
            .route("/auth/state", get(auth_state))
            .route("/auth/claim", post(auth_claim))
            .route("/auth/passkey/register/start", post(auth_register_start))
            .route("/auth/passkey/register/finish", post(auth_register_finish))
            .route("/auth/password/setup", post(auth_password_setup))
            .route("/auth/passkey/login/start", post(auth_login_start))
            .route("/auth/passkey/login/finish", post(auth_login_finish))
            .route("/auth/recovery", post(auth_recovery))
            .route("/auth/password/login", post(auth_password_login))
            .route("/auth/logout", post(auth_logout))
            // 命令的请求体最多 4 MB（默认 2 MB）：上传的 cookies.txt 最多 2 MB，包成 JSON 以后会大一些
            .route("/api/{cmd}", post(api).layer(axum::extract::DefaultBodyLimit::max(4 << 20)))
            .route("/upload", post(upload::serve))
            .route("/ext/v1/token", post(ext::token))
            .route("/ext/v1/me", get(ext::me))
            .route("/ext/v1/add", post(ext::add))
            .route("/ext/v1/jobs", post(ext::jobs))
            .route("/ext/v1/job", post(ext::job))
            .route("/ext/v1/downloaded", post(ext::downloaded))
            .route("/ext/v1/cookies", post(ext::cookies))
            .route("/internal/busy", get(internal_busy))
            .route("/internal/tick", post(internal_tick))
            .fallback(web::serve)
            .with_state(self.clone())
            // captae-api 的事件和文件（入口 Web）
            .merge(self.api.media_router())
            .layer(axum::middleware::from_fn_with_state(self.clone(), gate))
    }

    /// 监听并一直服务到 `stop` 完成。来源地址要用连接的对端，所以带着连接信息
    pub async fn serve(&self, listener: tokio::net::TcpListener, stop: impl std::future::Future<Output = ()> + Send + 'static) -> std::io::Result<()> {
        axum::serve(listener, self.router().into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(stop).await
    }
}

/// 登记过的路由（方法、路径），给「不带会话一律 401」那条总检查用。加了路由要跟着加
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/healthz"),
    ("GET", "/auth/state"),
    ("POST", "/auth/claim"),
    ("POST", "/auth/passkey/register/start"),
    ("POST", "/auth/passkey/register/finish"),
    ("POST", "/auth/password/setup"),
    ("POST", "/auth/passkey/login/start"),
    ("POST", "/auth/passkey/login/finish"),
    ("POST", "/auth/recovery"),
    ("POST", "/auth/password/login"),
    ("POST", "/auth/logout"),
    ("POST", "/api/boot"),
    ("POST", "/upload"),
    ("POST", "/ext/v1/token"),
    ("GET", "/ext/v1/me"),
    ("POST", "/ext/v1/add"),
    ("POST", "/ext/v1/jobs"),
    ("POST", "/ext/v1/job"),
    ("POST", "/ext/v1/downloaded"),
    ("POST", "/ext/v1/cookies"),
    ("GET", "/events"),
    ("GET", "/files"),
    ("GET", "/internal/busy"),
    ("POST", "/internal/tick"),
    ("POST", "/v1/pair"),
    ("GET", "/v1/info"),
    ("GET", "/v1/me"),
    ("GET", "/v1/library"),
    ("GET", "/v1/events"),
];

/// 不带会话就能到的：健康检查、登录页自己的文件（`/_login/` 下面）、登录要用的那几个地址。别的都不在这里
pub fn is_public(method: &Method, path: &str) -> bool {
    let read = method == Method::GET || method == Method::HEAD;
    match path {
        "/healthz" | "/auth/state" => read,
        "/auth/claim" | "/auth/passkey/register/start" | "/auth/passkey/register/finish" | "/auth/password/setup" | "/auth/passkey/login/start" | "/auth/passkey/login/finish" | "/auth/recovery" | "/auth/password/login" => method == Method::POST,
        // 手机拿配对值来换令牌（`phone.rs`）
        "/v1/pair" => method == Method::POST,
        _ => read && path.starts_with("/_login/"),
    }
}

/// 数据目录要能写。容器里是非 root 用户在跑，挂进来的卷属于别人时写不了：说清楚怎么改
fn check_writable(home: &std::path::Path, paths: &Paths) -> anyhow::Result<()> {
    let probe = paths.data.join(".write-test");
    let r = paths.ensure().map_err(|e| e.to_string()).and_then(|_| std::fs::write(&probe, b"ok").map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&probe);
    if let Err(e) = r {
        #[cfg(unix)]
        let who = format!("uid {}、gid {}", unsafe { libc::geteuid() }, unsafe { libc::getegid() });
        #[cfg(not(unix))]
        let who = String::from("现在这个用户");
        anyhow::bail!(
            "数据目录 {home} 写不了（{e}）。Captae 在容器里用的是普通用户（{who}），挂进来的目录要归它：在宿主机上执行 chown -R <uid>:<gid> <那个目录>，或者让容器用目录主人的身份跑（docker run --user <uid>:<gid>，compose 里写 user:）",
            home = home.display()
        );
    }
    Ok(())
}

/// 来源地址：默认就是连接的对端，不信 `X-Forwarded-For`（谁都能随手带一个）。
/// 说了前面有 n 层自己的反向代理（`CAPTAE_TRUST_PROXY=n`）时，取 `X-Forwarded-For` 从右数第 n 个：
/// 每层代理把它看到的对端加在最右边，最右边的 n 个是自己的代理加的，再往左的是客户端自己能编的。头里不够 n 个就还用对端
fn client_ip(cfg: &Config, req: &Request) -> IpAddr {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip()).unwrap_or(IpAddr::from([0, 0, 0, 0]));
    if cfg.trust_proxy == 0 {
        return peer;
    }
    let all: Vec<&str> = req.headers().get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).map(str::trim).filter(|s| !s.is_empty()).collect();
    all.len().checked_sub(cfg.trust_proxy).and_then(|i| all.get(i)).and_then(|s| s.parse().ok()).unwrap_or(peer)
}

fn plain_error(status: StatusCode, code: &'static str, message: String) -> Response {
    let mut r = (status, Json(Value::String(message))).into_response();
    r.headers_mut().insert("x-captae-code", HeaderValue::from_static(code));
    r
}

/// 没有会话：一律 401。浏览器直接打开页面时（要的是 HTML）正文给登录页，页面照常显示；别的给一句话
fn unauthorized(s: &Srv, req: &Request, origin: &str) -> Response {
    let wants_html = req.method() == Method::GET && req.headers().get(header::ACCEPT).and_then(|v| v.to_str().ok()).is_some_and(|a| a.contains("text/html"));
    if wants_html {
        if let Some(mut r) = web::login_page(s, origin) {
            *r.status_mut() = StatusCode::UNAUTHORIZED;
            return r;
        }
    }
    plain_error(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", captae_core::tr!("还没有登录"))
}

/// 整个路由的门：认人、核对 Origin、给每个回应加上几个安全头
async fn gate(State(s): State<Srv>, mut req: Request, next: Next) -> Response {
    let ip = client_ip(&s.cfg, &req);
    let origin = s.origin_of(req.headers());
    let secure = origin.starts_with("https://");
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let agent = req.headers().get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let mut ctx = Ctx { ip, origin: origin.clone(), secure, session: None, device: None, agent };

    // ---- 给浏览器插件的地址：认设备令牌，不认会话 Cookie（令牌不是浏览器自动带的东西，不用核对 Origin）
    if path.starts_with("/ext/") {
        if path != "/ext/v1/token" {
            match s.auth.device(req.headers()) {
                Some(d) if ext::allows(&d.scope, &path) => ctx.device = Some(d),
                Some(_) => return plain_error(StatusCode::FORBIDDEN, "NOT_ALLOWED", captae_core::tr!("这个设备令牌不能做这件事")),
                None => return plain_error(StatusCode::UNAUTHORIZED, "UNAUTHORIZED", captae_core::tr!("设备令牌不对，或者已经被撤销了")),
            }
        }
        req.extensions_mut().insert(ctx);
        return secure_headers(next.run(req).await, &path);
    }

    // ---- 给手机的地址（`phone.rs`）：认范围 phone 的设备令牌，不认会话 Cookie。`/v1/` 下面的请求在这里就回答完，不往后面的路由走
    if path.starts_with("/v1/") {
        return secure_headers(phone::serve(&s, ctx, req).await, &path);
    }

    // ---- 内部入口（「忙不忙」）：只认带着口令的请求，不认会话。口令不对、没配口令时和别的没登录的请求一个样（401），
    // 不透露这台服务器有没有这个入口。外面那层（Cloudflare 的 Worker）不把公网来的 /internal/ 转进来
    if path.starts_with("/internal/") {
        let got = req.headers().get("x-captae-internal").and_then(|v| v.to_str().ok()).unwrap_or("");
        if s.cfg.internal_key.as_deref().is_some_and(|k| same_text(k, got)) {
            req.extensions_mut().insert(ctx);
            return secure_headers(next.run(req).await, &path);
        }
        return secure_headers(unauthorized(&s, &req, &origin), &path);
    }

    // ---- 会话
    ctx.session = s.auth.session(req.headers());
    if ctx.session.is_none() && !is_public(&method, &path) {
        return secure_headers(unauthorized(&s, &req, &origin), &path);
    }

    // ---- Origin：改东西的请求和 WebSocket，带了 Origin 就必须是自己的对外地址（Cookie 已经是 SameSite=Strict，这是第二道）。
    // WebSocket 不受浏览器的同源限制，一定要有 Origin 而且对得上
    let ws = req.headers().get(header::UPGRADE).is_some();
    let writes = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);
    if writes || ws {
        let got = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(|o| config::normalize_origin(o).unwrap_or_default());
        let ok = match &got {
            Some(o) => *o == origin,
            None => !ws,
        };
        if !ok {
            tracing::warn!("拒绝了来自 {} 的请求 {method} {path}（对外地址是 {origin}）", got.as_deref().unwrap_or("没有 Origin"));
            return secure_headers(plain_error(StatusCode::FORBIDDEN, "BAD_ORIGIN", captae_core::tr!("这个请求不是从这台 Captae 的页面发出来的")), &path);
        }
    }
    req.extensions_mut().insert(ctx);
    secure_headers(next.run(req).await, &path)
}

/// 每个回应都带的：不让浏览器猜类型、不把地址带给别的网站、不让别的网站把页面套进框里（存下的网页要在页面自己的沙盒框里看，`/files` 只许自己套）
fn secure_headers(mut r: Response, path: &str) -> Response {
    let h = r.headers_mut();
    h.entry("x-content-type-options").or_insert(HeaderValue::from_static("nosniff"));
    h.entry("referrer-policy").or_insert(HeaderValue::from_static("no-referrer"));
    h.entry("x-frame-options").or_insert(HeaderValue::from_static(if path == "/files" { "SAMEORIGIN" } else { "DENY" }));
    r
}

async fn healthz() -> Json<Value> {
    Json(json!({"ok": true}))
}

/// 两段文字一不一样，比的时间不随「前面有几个字符相同」变
fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// `GET /internal/busy`：现在忙不忙（[`Srv::busy`]）
async fn internal_busy(State(s): State<Srv>) -> Json<Value> {
    Json(s.busy())
}

/// `POST /internal/tick`：定时触发把实例叫醒以后调：马上看一遍到期的订阅（不等后台那个循环的下一圈），回现在忙不忙。
/// 查订阅在后台做，这个请求马上回；查的时候算忙
async fn internal_tick(State(s): State<Srv>) -> Json<Value> {
    use std::sync::atomic::Ordering;
    if !s.ticking.swap(true, Ordering::SeqCst) {
        let s2 = s.clone();
        tokio::spawn(async move {
            let n = captae_core::ops::background::check_due_subs(&s2.core).await;
            if n > 0 {
                tracing::info!("定时触发：查了 {n} 个到期的订阅");
            }
            s2.ticking.store(false, Ordering::SeqCst);
        });
    }
    Json(s.busy())
}

// ------------------------------------------------------------------ 登录的几个地址

fn deny(d: Deny) -> Response {
    let mut r = (StatusCode::from_u16(d.status).unwrap_or(StatusCode::BAD_REQUEST), Json(d.json())).into_response();
    if let Some(w) = d.wait {
        if let Ok(v) = HeaderValue::from_str(&w.to_string()) {
            r.headers_mut().insert(header::RETRY_AFTER, v);
        }
    }
    r
}

fn with_cookies(cookies: &[String], body: Value) -> Response {
    let mut r = Json(body).into_response();
    for c in cookies {
        if let Ok(v) = HeaderValue::from_str(c) {
            r.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// 请求体里的一个字符串
fn field(b: &Value, k: &str) -> String {
    b.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn need_claim() -> Deny {
    Deny { status: 403, code: "NEED_CLAIM", message: captae_core::tr!("先输入认领码"), left: None, wait: None }
}

/// 算 argon2 的几步放到阻塞线程里（一次几十毫秒、十几 MB 内存）
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, Deny> + Send + 'static) -> Result<T, Deny> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(Deny::internal(e)))
}

/// 登录页要知道的：有没有主人、这个浏览器是不是正在设置、登录没有、这个地址下能用哪几种登录
async fn auth_state(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, h: HeaderMap) -> Response {
    let a = &s.auth;
    let owned = a.owned();
    let body = json!({
        "owned": owned,
        "setup": a.setting_up(&h),
        "signedIn": ctx.session.is_some(),
        // 服务器这头这个地址能不能用通行密钥（地址是 IP 时不能）；浏览器那头还要自己看是不是安全环境
        "webauthn": a.webauthn_for(&ctx.origin).is_some(),
        "hasPasskey": a.has_passkey_at(&ctx.origin),
        "hasPassword": s.cfg.allow_password && a.has_password(),
        "passwordAllowed": s.cfg.allow_password,
        "origin": ctx.origin,
        // 版本号只给登录过的（不登录的人不用知道这台服务器是哪一版）
        "version": if ctx.session.is_some() { VERSION } else { "" },
        "claimLeft": if owned { 0 } else { a.claim_left() },
    });
    with_cookies(&[], body)
}

async fn auth_claim(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, Json(b): Json<Value>) -> Response {
    match s.auth.claim(&field(&b, "code"), ctx.ip, ctx.secure) {
        Ok(c) => with_cookies(&[c], json!({"ok": true})),
        Err(d) => deny(d),
    }
}

async fn auth_register_start(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, h: HeaderMap) -> Response {
    if !s.auth.setting_up(&h) {
        return deny(if s.auth.owned() { Deny { status: 409, code: "CLAIMED", message: captae_core::tr!("这台 Captae 已经有主人了，请直接登录"), left: None, wait: None } } else { need_claim() });
    }
    match s.auth.passkey_start(&ctx.origin, true) {
        Ok(v) => with_cookies(&[], v),
        Err(d) => deny(d),
    }
}

async fn auth_register_finish(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    if !s.auth.setting_up(&h) {
        return deny(need_claim());
    }
    let s2 = s.clone();
    let r = blocking(move || {
        let id = s2.auth.passkey_finish(&ctx.origin, &field(&b, "ticket"), b.get("credential").unwrap_or(&Value::Null), &field(&b, "name"), true)?;
        // 第一把建成：给一组恢复码（只在这一次给出去），直接登录
        let codes = s2.auth.recovery_regen()?;
        let c = s2.auth.new_session("passkey", Some(id), &ctx.agent, ctx.secure)?;
        Ok((c, codes, ctx.secure))
    })
    .await;
    match r {
        Ok((c, codes, secure)) => with_cookies(&[c, format!("{}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict{}", auth::SETUP_COOKIE, if secure { "; Secure" } else { "" })], json!({"ok": true, "recovery": codes})),
        Err(d) => deny(d),
    }
}

async fn auth_password_setup(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    if !s.auth.setting_up(&h) {
        return deny(need_claim());
    }
    let s2 = s.clone();
    match blocking(move || s2.auth.password_setup(&field(&b, "password"), &ctx.agent, ctx.secure)).await {
        Ok(c) => with_cookies(&[c], json!({"ok": true})),
        Err(d) => deny(d),
    }
}

async fn auth_login_start(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>) -> Response {
    match s.auth.login_start(&ctx.origin, ctx.ip) {
        Ok(v) => with_cookies(&[], v),
        Err(d) => deny(d),
    }
}

async fn auth_login_finish(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, Json(b): Json<Value>) -> Response {
    let s2 = s.clone();
    match blocking(move || s2.auth.login_finish(&ctx.origin, &field(&b, "ticket"), b.get("credential").unwrap_or(&Value::Null), ctx.ip, &ctx.agent, ctx.secure)).await {
        Ok(c) => with_cookies(&[c], json!({"ok": true})),
        Err(d) => deny(d),
    }
}

async fn auth_recovery(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, Json(b): Json<Value>) -> Response {
    let s2 = s.clone();
    match blocking(move || s2.auth.recovery_login(&field(&b, "code"), ctx.ip, &ctx.agent, ctx.secure)).await {
        Ok(c) => with_cookies(&[c], json!({"ok": true})),
        Err(d) => deny(d),
    }
}

async fn auth_password_login(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>, Json(b): Json<Value>) -> Response {
    let s2 = s.clone();
    match blocking(move || s2.auth.password_login(&field(&b, "password"), ctx.ip, &ctx.agent, ctx.secure)).await {
        Ok(c) => with_cookies(&[c], json!({"ok": true})),
        Err(d) => deny(d),
    }
}

async fn auth_logout(State(s): State<Srv>, axum::Extension(ctx): axum::Extension<Ctx>) -> Response {
    let c = match &ctx.session {
        Some((hash, _)) => s.auth.logout(hash, ctx.secure),
        None => auth::clear_cookie(ctx.secure),
    };
    with_cookies(&[c], json!({"ok": true}))
}

// ------------------------------------------------------------------ 命令

/// `POST /api/<命令名>`：先查服务器自己的命令（`cmds.rs`），没有再交给 `captae-api`（入口 Web 的权限表）。
/// 参数、返回值、失败的样子都和 `captae-api` 一样。命令在另一个任务里执行：请求断了也做完
async fn api(State(s): State<Srv>, Path(cmd): Path<String>, axum::Extension(ctx): axum::Extension<Ctx>, body: Bytes) -> Response {
    let args: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => return Fail::BadRequest(captae_core::tr!("请求的格式不对")).into_response(),
        }
    };
    let done = tokio::spawn(async move { cmds::run(&s, &cmd, args, &ctx).await }).await;
    match done {
        Ok(Ok(reply)) => with_cookies(reply.cookie.as_slice(), reply.value),
        Ok(Err(f)) => f.into_response(),
        Err(e) => {
            tracing::error!("命令的任务没跑完：{e}");
            Fail::Failed(e.to_string()).into_response()
        }
    }
}
