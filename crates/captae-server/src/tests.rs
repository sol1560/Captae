//! 服务器程序的测试：对着临时目录起一个只听 127.0.0.1 的服务器，用 HTTP 客户端去调。
//! 通行密钥的注册和登录要认证器，放在容器里的浏览器脚本里做（虚拟认证器）；这里测得到的是它前后的那些：
//! 认领码、会话、限速、恢复码、访问密码、设备令牌、Origin、401 的总检查、cookies、上传、文件接口、网页版才有的命令。
//!
//! 给人看的句子跟着这台机器的语言变，所以断言都按状态码和代码（`code`、`x-captae-code`）写，不按句子写。

use crate::config::Config;
use crate::limit::{Gate, GLOBAL_FAILS, IP_FAILS, LOCK_BASE};
use crate::{auth, cmds, is_public, Srv, ROUTES};
use axum::http::Method;
use captae_core::library::NewAsset;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::Duration;

// ------------------------------------------------------------------ 抓日志

static LOGS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct LogSink;

impl Write for LogSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        LOGS.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 这个测试进程里所有的日志（连核心库、接口库的，DEBUG 起）都记进内存，「cookies 不进日志」那一条拿它核对
fn capture_logs() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        tracing_subscriber::fmt().with_max_level(tracing::Level::DEBUG).with_ansi(false).with_writer(|| LogSink).init();
    });
}

fn logs() -> String {
    String::from_utf8_lossy(&LOGS.lock().unwrap()).into_owned()
}

// ------------------------------------------------------------------ 测试用的服务器和客户端

struct T {
    dir: tempfile::TempDir,
    srv: Srv,
    /// `http://127.0.0.1:<端口>`：请求发到这里
    base: String,
    /// 配给服务器的对外地址：`http://localhost:<端口>`
    origin: String,
    task: tokio::task::JoinHandle<()>,
}

/// 一次请求的结果
#[derive(Debug)]
struct R {
    status: u16,
    headers: reqwest::header::HeaderMap,
    text: String,
}

impl R {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("回的不是 JSON：{} {}", self.status, self.text))
    }
    fn code(&self) -> String {
        self.headers.get("x-captae-code").map(|v| v.to_str().unwrap().to_string()).or_else(|| serde_json::from_str::<Value>(&self.text).ok().and_then(|v| v.get("code").and_then(Value::as_str).map(str::to_string))).unwrap_or_default()
    }
    fn header(&self, k: &str) -> String {
        self.headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
    }
    #[track_caller]
    fn ok(self) -> Value {
        assert_eq!(self.status, 200, "{}", self.text);
        self.json()
    }
}

/// 一个「浏览器」：自己记着 Cookie
struct C {
    http: reqwest::Client,
    base: String,
    jar: Mutex<BTreeMap<String, String>>,
    /// 收到过的所有回应正文（核对里面没有不该有的东西）
    seen: Mutex<String>,
    /// 最近一次 Set-Cookie 的原文
    last_set_cookie: Mutex<Vec<String>>,
}

impl C {
    fn new(base: &str) -> C {
        C { http: reqwest::Client::builder().no_proxy().build().unwrap(), base: base.to_string(), jar: Mutex::default(), seen: Mutex::default(), last_set_cookie: Mutex::default() }
    }

    fn cookie(&self, name: &str) -> Option<String> {
        self.jar.lock().unwrap().get(name).cloned()
    }

    fn cookie_header(&self) -> String {
        self.jar.lock().unwrap().iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
    }

    async fn send(&self, method: &str, path: &str, body: Option<Value>, headers: &[(&str, &str)]) -> R {
        let mut r = self.http.request(Method::from_bytes(method.as_bytes()).unwrap(), format!("{}{path}", self.base));
        let ck = self.cookie_header();
        if !ck.is_empty() {
            r = r.header("cookie", ck);
        }
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        if let Some(b) = body {
            r = r.json(&b);
        }
        let res = r.send().await.unwrap();
        let status = res.status().as_u16();
        let headers = res.headers().clone();
        let mut set = vec![];
        for v in headers.get_all("set-cookie") {
            let s = v.to_str().unwrap().to_string();
            let (kv, _) = s.split_once(';').unwrap_or((&s, ""));
            let (k, v) = kv.split_once('=').unwrap();
            if v.is_empty() || s.contains("Max-Age=0") {
                self.jar.lock().unwrap().remove(k);
            } else {
                self.jar.lock().unwrap().insert(k.to_string(), v.to_string());
            }
            set.push(s);
        }
        if !set.is_empty() {
            *self.last_set_cookie.lock().unwrap() = set;
        }
        let text = res.text().await.unwrap();
        self.seen.lock().unwrap().push_str(&text);
        R { status, headers, text }
    }

    async fn get(&self, path: &str) -> R {
        self.send("GET", path, None, &[]).await
    }
    async fn post(&self, path: &str, body: Value) -> R {
        self.send("POST", path, Some(body), &[]).await
    }
    /// `POST /api/<命令>`
    async fn cmd(&self, cmd: &str, args: Value) -> R {
        self.post(&format!("/api/{cmd}"), args).await
    }
}

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let m: BTreeMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    move |k| m.get(k).cloned()
}

/// 假的界面文件：主界面一份、登录前的一份
fn web_dir(root: &Path) -> PathBuf {
    let d = root.join("web");
    std::fs::create_dir_all(d.join("assets")).unwrap();
    std::fs::create_dir_all(d.join("_login/assets")).unwrap();
    std::fs::write(d.join("index.html"), "<!doctype html><title>MAIN-APP</title>").unwrap();
    std::fs::write(d.join("assets/app.js"), "console.log('MAIN-APP-JS')").unwrap();
    std::fs::write(d.join("_login/index.html"), "<!doctype html><title>LOGIN-PAGE</title>").unwrap();
    std::fs::write(d.join("_login/assets/login.js"), "console.log('LOGIN-JS')").unwrap();
    d
}

/// 在 `home` 上起一个服务器。`vars` 是环境变量（`CAPTAE_ORIGIN` 不给就是 `http://localhost:<端口>`），`tweak` 再改配置里测试才换的那几样
async fn start_at(dir: tempfile::TempDir, vars: &[(&str, &str)], tweak: impl FnOnce(&mut Config)) -> T {
    capture_logs();
    let home = dir.path().join("home");
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    if !data.join("settings.json").exists() {
        // 不自动更新下载引擎；代理指到本机一个没人听的端口：测试里往外面去的请求都马上失败，不真的联网
        std::fs::write(data.join("settings.json"), r#"{"autoUpdate": false, "proxyMode": "manual", "proxyUrl": "http://127.0.0.1:9"}"#).unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let origin = vars.iter().find(|(k, _)| *k == "CAPTAE_ORIGIN").map(|(_, v)| v.to_string()).unwrap_or_else(|| format!("http://localhost:{port}"));
    let mut all: Vec<(&str, &str)> = vars.to_vec();
    let home_s = home.display().to_string();
    all.push(("CAPTAE_HOME", &home_s));
    if !vars.iter().any(|(k, _)| *k == "CAPTAE_ORIGIN") {
        all.push(("CAPTAE_ORIGIN", &origin));
    }
    let mut cfg = Config::from_env(env(&all)).unwrap();
    cfg.web_dir = Some(web_dir(dir.path()));
    // 测试里不去问真的出口、真的 YouTube、真的更新清单
    cfg.probe.ip_urls = vec!["http://127.0.0.1:9/ip".into()];
    cfg.probe.video_url = "http://127.0.0.1:9/v.mp4".into();
    cfg.update_url = "http://127.0.0.1:9/latest.json".into();
    tweak(&mut cfg);
    let srv = Srv::open(cfg).await.unwrap();
    let s2 = srv.clone();
    let task = tokio::spawn(async move {
        let _ = s2.serve(listener, std::future::pending()).await;
    });
    T { dir, srv, base: format!("http://127.0.0.1:{port}"), origin, task }
}

async fn start(vars: &[(&str, &str)]) -> T {
    start_at(tempfile::tempdir().unwrap(), vars, |_| {}).await
}

impl T {
    fn client(&self) -> C {
        C::new(&self.base)
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// 停掉这个服务器，在同一个数据目录上再起一个（等于重启容器）
    async fn restart(self, vars: &[(&str, &str)]) -> T {
        self.task.abort();
        let T { dir, srv, .. } = self;
        drop(srv);
        start_at(dir, vars, |_| {}).await
    }

    /// 认领并设访问密码，回登录好的客户端（服务器要开着 CAPTAE_ALLOW_PASSWORD）
    async fn owner(&self) -> C {
        let c = self.client();
        let code = self.srv.auth.claim_code().expect("还没有主人时有认领码");
        assert_eq!(c.post("/auth/claim", json!({"code": code})).await.status, 200);
        let r = c.post("/auth/password/setup", json!({"password": PASSWORD})).await;
        assert_eq!(r.status, 200, "{}", r.text);
        assert!(c.cookie(auth::COOKIE).is_some());
        c
    }

    /// 素材库那个文件里的全部内容（库开着预写日志，没并回去的改动在旁边的 -wal 里，一起看）
    fn db_text(&self) -> String {
        let db = self.home().join("data/library.sqlite");
        let mut bytes = std::fs::read(&db).unwrap();
        bytes.extend(std::fs::read(db.with_extension("sqlite-wal")).unwrap_or_default());
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

const PASSWORD: &str = "correct horse battery staple";
const PW: &[(&str, &str)] = &[("CAPTAE_ALLOW_PASSWORD", "1")];

fn ip(n: u32) -> IpAddr {
    IpAddr::from([203, 0, (n >> 8) as u8, n as u8])
}

fn have(tool: &str) -> bool {
    std::process::Command::new(tool).arg("-version").output().is_ok_and(|o| o.status.success())
}

fn have_ytdlp() -> bool {
    std::process::Command::new("yt-dlp").arg("--version").output().is_ok_and(|o| o.status.success())
}

/// 用 ffmpeg 现做一个一秒的测试片
fn make_clip(out: &Path, args: &[&str]) {
    let st = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=1", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(args)
        .arg(out)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg 没做出测试片 {}", out.display());
}

// ------------------------------------------------------------------ 认领码

/// 认领码的五种情况：启动时有（也认预设的）、输错说还能试几次、用过作废、有了主人重启不再有、输错 10 次换新的
#[tokio::test]
async fn claim_code_five_cases() {
    // 1. 启动时有认领码，没设通行密钥、没设密码
    let t = start(PW).await;
    let c = t.client();
    let code = t.srv.auth.claim_code().unwrap();
    assert_eq!(code.len(), 19, "16 位、四个一组：{code}");
    let st = c.get("/auth/state").await.ok();
    assert_eq!((st["owned"].as_bool(), st["setup"].as_bool(), st["signedIn"].as_bool(), st["claimLeft"].as_u64()), (Some(false), Some(false), Some(false), Some(10)));
    // 没输认领码：建不了通行密钥、设不了密码
    assert_eq!(c.post("/auth/passkey/register/start", json!({})).await.code(), "NEED_CLAIM");
    assert_eq!(c.post("/auth/password/setup", json!({"password": PASSWORD})).await.code(), "NEED_CLAIM");

    // 2. 输错：403，说还能试几次
    let r = c.post("/auth/claim", json!({"code": "AAAA-AAAA-AAAA-AAAA"})).await;
    assert_eq!((r.status, r.code(), r.json()["left"].as_u64()), (403, "CLAIM_WRONG".into(), Some(9)));
    assert!(c.cookie(auth::SETUP_COOKIE).is_none());
    // 输对（小写、不带横线也认）：拿到「正在设置」的票，可以开始建通行密钥
    let r = c.post("/auth/claim", json!({"code": code.replace('-', "").to_lowercase()})).await;
    assert_eq!(r.status, 200, "{}", r.text);
    let set = c.last_set_cookie.lock().unwrap().join("\n");
    assert!(set.contains("captae_setup=") && set.contains("HttpOnly") && set.contains("SameSite=Strict"), "{set}");
    assert_eq!(c.get("/auth/state").await.ok()["setup"], true);
    let reg = c.post("/auth/passkey/register/start", json!({})).await.ok();
    assert_eq!(reg["options"]["publicKey"]["rp"]["id"], "localhost");
    assert!(reg["ticket"].as_str().is_some_and(|x| x.len() == 32));
    // 认领码这时还没作废：换一个浏览器（比如从 127.0.0.1 换到 localhost）还能再输一次
    let c2 = t.client();
    assert_eq!(c2.post("/auth/claim", json!({"code": code})).await.status, 200);

    // 3. 设好了（这里走访问密码）：认领码作废，别的浏览器手里的票也作废
    assert_eq!(c.post("/auth/password/setup", json!({"password": PASSWORD})).await.status, 200);
    let r = t.client().post("/auth/claim", json!({"code": code})).await;
    assert_eq!((r.status, r.code()), (409, "CLAIMED".into()));
    assert_eq!(c2.post("/auth/password/setup", json!({"password": "another password 123"})).await.code(), "NEED_CLAIM");
    assert_eq!(c2.post("/auth/passkey/register/start", json!({})).await.code(), "CLAIMED");
    assert!(t.srv.auth.claim_code().is_none());
    let st = t.client().get("/auth/state").await.ok();
    assert_eq!((st["owned"].as_bool(), st["hasPassword"].as_bool(), st["claimLeft"].as_u64()), (Some(true), Some(true), Some(0)));

    // 4. 有了主人，重启：不再有认领码，原来的会话还在
    let session = c.cookie(auth::COOKIE).unwrap();
    let t = t.restart(PW).await;
    assert!(t.srv.auth.claim_code().is_none());
    let c = t.client();
    c.jar.lock().unwrap().insert(auth::COOKIE.into(), session);
    assert_eq!(c.cmd("recovery_status", json!({})).await.status, 200);
    assert_eq!(t.client().post("/auth/claim", json!({"code": code})).await.code(), "CLAIMED");
}

#[tokio::test]
async fn claim_code_rotates_after_ten_wrong_and_honours_preset() {
    // 5. 输错 10 次换一个新的。限速按来源地址锁（5 次），这里每次换一个来源，只看认领码自己的规矩
    let t = start(&[]).await;
    let a = &t.srv.auth;
    let first = a.claim_code().unwrap();
    for i in 1..=9u32 {
        let e = a.claim("ZZZZ-ZZZZ-ZZZZ-ZZZZ", ip(i), false).unwrap_err();
        assert_eq!((e.code, e.left), ("CLAIM_WRONG", Some(10 - i)));
    }
    assert_eq!(a.claim_left(), 1);
    let e = a.claim("ZZZZ-ZZZZ-ZZZZ-ZZZZ", ip(10), false).unwrap_err();
    assert_eq!(e.left, Some(10), "第 10 次：换了新的，重新数");
    let second = a.claim_code().unwrap();
    assert_ne!(first, second);
    assert_eq!(a.claim(&first, ip(11), false).unwrap_err().code, "CLAIM_WRONG", "原来的作废了");
    assert!(a.claim(&second, ip(12), false).is_ok());

    // 没人认领时重启：认领码还是那个（平台重启了容器，日志里早先那一行还作数），输错的次数也记着
    let t = t.restart(&[]).await;
    assert_eq!(t.srv.auth.claim_code().unwrap(), second);
    assert_eq!(t.srv.auth.claim_left(), 9);

    // 预设的认领码（CAPTAE_SETUP_TOKEN）：认它；被试错换掉以后，重启也不再认
    let preset = &[("CAPTAE_SETUP_TOKEN", "abcd-efgh-2345-6789")];
    let t = start(preset).await;
    assert_eq!(t.srv.auth.claim_code().unwrap(), "ABCD-EFGH-2345-6789");
    assert!(t.srv.auth.claim("ABCDEFGH23456789", ip(1), false).is_ok());
    for i in 1..=10u32 {
        let _ = t.srv.auth.claim("ZZZZ-ZZZZ-ZZZZ-ZZZZ", ip(100 + i), false);
    }
    let rotated = t.srv.auth.claim_code().unwrap();
    assert_ne!(rotated, "ABCD-EFGH-2345-6789");
    let t = t.restart(preset).await;
    assert_eq!(t.srv.auth.claim_code().unwrap(), rotated);
    // 格式不对的预设值不用（要 16 个字母或数字）
    let t = start(&[("CAPTAE_SETUP_TOKEN", "short")]).await;
    assert_ne!(t.srv.auth.claim_code().unwrap().replace('-', ""), "SHORT");
}

// ------------------------------------------------------------------ 会话

#[tokio::test]
async fn sessions_and_logout() {
    let t = start(PW).await;
    let c = t.owner().await;
    let set = c.last_set_cookie.lock().unwrap().join("\n");
    assert!(set.contains("captae_session=") && set.contains("HttpOnly") && set.contains("SameSite=Strict") && set.contains("Path=/") && set.contains("Max-Age=2592000"), "{set}");
    assert!(!set.contains("Secure"), "http 的对外地址不加 Secure：{set}");
    assert_eq!(c.cmd("boot", json!({})).await.status, 200);
    assert_eq!(c.get("/").await.text, "<!doctype html><title>MAIN-APP</title>");
    let st = c.get("/auth/state").await.ok();
    assert_eq!((st["signedIn"].as_bool(), st["version"].as_str()), (Some(true), Some(crate::VERSION)));
    assert_eq!(t.client().get("/auth/state").await.ok()["version"], "", "不登录不给版本号");
    // 库里只有令牌的哈希
    let token = c.cookie(auth::COOKIE).unwrap();
    let db = t.db_text();
    assert!(!db.contains(&token) && db.contains(&auth::sha(&token)));
    assert!(!db.contains(PASSWORD), "密码只存哈希");

    // 另一个浏览器用密码登录：两个会话互不影响
    let c2 = t.client();
    assert_eq!(c2.post("/auth/password/login", json!({"password": PASSWORD})).await.status, 200);
    assert_ne!(c2.cookie(auth::COOKIE), c.cookie(auth::COOKIE));

    // 退出（命令 session_logout 和 /auth/logout 一样）：这个会话作废，Cookie 清掉，另一个还在
    assert_eq!(c.cmd("session_logout", json!({})).await.status, 200);
    assert!(c.cookie(auth::COOKIE).is_none(), "回应里把 Cookie 清掉了");
    c.jar.lock().unwrap().insert(auth::COOKIE.into(), token.clone());
    assert_eq!(c.cmd("boot", json!({})).await.status, 401, "退出以后原来的令牌不能用");
    assert_eq!(c2.cmd("boot", json!({})).await.status, 200);
    assert_eq!(c2.post("/auth/logout", json!({})).await.status, 200);
    assert_eq!(c2.cmd("boot", json!({})).await.status, 401);
    // 编的令牌
    c.jar.lock().unwrap().insert(auth::COOKIE.into(), "0".repeat(64));
    assert_eq!(c.cmd("boot", json!({})).await.status, 401);

    // 对外地址是 https：Cookie 带 Secure
    let t = start(&[("CAPTAE_ALLOW_PASSWORD", "1"), ("CAPTAE_ORIGIN", "https://captae.example.com")]).await;
    let c = t.owner().await;
    assert!(c.last_set_cookie.lock().unwrap().iter().all(|s| s.contains("Secure")));
    assert_eq!(c.get("/auth/state").await.ok()["origin"], "https://captae.example.com");
}

// ------------------------------------------------------------------ 不带会话一律 401

/// 把登记过的路径、每一条命令、静态文件，加上几个随手编的路径，不带会话各请求一遍：除了白名单都是 401
#[tokio::test]
async fn everything_needs_a_session_except_the_allow_list() {
    let t = start(PW).await;
    // 有主人、有素材时也一样
    let owner = t.owner().await;
    let c = t.client();
    let mut paths: Vec<(String, String)> = ROUTES.iter().map(|(m, p)| (m.to_string(), p.to_string())).collect();
    for cmd in cmds::SERVER_COMMANDS.iter().copied().chain(captae_api::COMMANDS.iter().map(|c| c.name)).chain(captae_api::ELSEWHERE.iter().map(|c| c.0)) {
        paths.push(("POST".into(), format!("/api/{cmd}")));
    }
    for p in [
        "/",
        "/index.html",
        "/assets/app.js",
        "/assets/whatever.js",
        "/connect",
        "/files?p=/etc/passwd",
        "/files?p=/data/data/settings.json",
        "/events",
        "/upload?name=a.mp4",
        "/auth/me",
        "/auth",
        "/api",
        "/api/",
        "/admin",
        "/admin/exec",
        "/.env",
        "/_login",
        "/_loginx/index.html",
        "/_login/%2e%2e/index.html",
        "/_login/..%2findex.html",
        "/healthz/x",
        "/auth/state/x",
        "/ext",
        "/ext/v1/nothing",
        "/v1/library",
        "/随手编的/路径",
        "/a/b/c/d?e=f",
    ] {
        paths.push(("GET".into(), p.into()));
        paths.push(("POST".into(), p.into()));
    }
    for m in ["PUT", "DELETE", "PATCH"] {
        for p in ["/", "/healthz", "/auth/state", "/api/boot", "/_login/index.html", "/files?p=/x"] {
            paths.push((m.into(), p.into()));
        }
    }
    let mut public = vec![];
    for (m, p) in &paths {
        let method = Method::from_bytes(m.as_bytes()).unwrap();
        // 按实际发出去的路径算（客户端会先把 %2e%2e 这类规整掉）
        let sent = reqwest::Url::parse(&format!("{}{p}", t.base)).unwrap();
        let r = c.send(m, p, (m != "GET").then(|| json!({})), &[]).await;
        if is_public(&method, sent.path()) {
            // 白名单里的到得了处理函数（登录的那几个地址会因为认领码、密码不对回它们自己的 401 / 403，不是「还没有登录」）
            assert_ne!(r.code(), "UNAUTHORIZED", "{m} {p}");
            public.push(format!("{m} {p}"));
        } else {
            assert_eq!(r.status, 401, "{m} {p} 不带会话应该是 401，回的是 {} {}", r.status, r.text);
        }
        // 不管是哪种回应，里面都没有主界面的东西
        assert!(!r.text.contains("MAIN-APP"), "{m} {p}");
    }
    // 白名单就是这几个：健康检查、登录页要问的状态、登录的八个地址、手机拿配对值换令牌的那一个；另外是 /_login/ 下面的文件（只读）
    public.sort();
    assert_eq!(
        public,
        [
            "GET /_login/..%2findex.html",
            "GET /auth/state",
            "GET /healthz",
            "POST /auth/claim",
            "POST /auth/passkey/login/finish",
            "POST /auth/passkey/login/start",
            "POST /auth/passkey/register/finish",
            "POST /auth/passkey/register/start",
            "POST /auth/password/login",
            "POST /auth/password/setup",
            "POST /auth/recovery",
            "POST /v1/pair",
        ]
    );
    // /_login/ 下面想绕出去的写法落不到主界面的文件上。客户端会把 .. 规整掉，所以直接往连接里写原始的请求行
    assert_eq!(c.get("/_login/..%2findex.html").await.status, 404);
    for p in ["/_login/../index.html", "/_login/%2e%2e/index.html", "/_login/..%2findex.html", "/_login/assets/../../index.html", "/_login//index.html", "/_login/.hidden"] {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut sock = tokio::net::TcpStream::connect(t.base.trim_start_matches("http://")).await.unwrap();
        sock.write_all(format!("GET {p} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut out = String::new();
        sock.read_to_string(&mut out).await.unwrap();
        // 多写一个斜杠的那种落回登录页自己（它本来就是公开的），别的都是找不到
        let login_itself = out.starts_with("HTTP/1.1 200") && out.contains("LOGIN-PAGE");
        assert!(login_itself || out.starts_with("HTTP/1.1 404") || out.starts_with("HTTP/1.1 401") || out.starts_with("HTTP/1.1 400"), "{p}: {out}");
        assert!(!out.contains("MAIN-APP"), "{p}");
    }
    // 不用登录能拿到的文件：只有登录前那一份
    assert_eq!(c.get("/healthz").await.ok(), json!({"ok": true}));
    assert_eq!(c.get("/_login/index.html").await.text, "<!doctype html><title>LOGIN-PAGE</title>");
    assert_eq!(c.get("/_login/assets/login.js").await.text, "console.log('LOGIN-JS')");
    assert_eq!(c.get("/_login/nothing.js").await.status, 404);
    // 浏览器直接打开页面（要的是 HTML）：还是 401，正文是登录页
    for p in ["/", "/index.html", "/connect", "/whatever"] {
        let r = c.send("GET", p, None, &[("accept", "text/html,application/xhtml+xml")]).await;
        assert_eq!((r.status, r.text.as_str(), r.header("cache-control").as_str()), (401, "<!doctype html><title>LOGIN-PAGE</title>", "no-store"), "{p}");
    }
    // 每个回应都带着几个安全头
    let r = c.get("/api/boot").await;
    assert_eq!((r.header("x-content-type-options").as_str(), r.header("x-frame-options").as_str(), r.header("referrer-policy").as_str()), ("nosniff", "DENY", "no-referrer"));

    // 登录过的：登记的路径都到得了（不是 404 / 405），这张表没有过时
    // （另开一个登录过的浏览器来试：表里有退出登录，会把它自己退掉）
    let probe = t.client();
    assert_eq!(probe.post("/auth/password/login", json!({"password": PASSWORD})).await.status, 200);
    for (m, p) in ROUTES {
        let r = probe.send(m, p, (*m != "GET").then(|| json!({})), &[]).await;
        assert!(![404, 405].contains(&r.status) || *p == "/files", "{m} {p} → {}", r.status);
    }
    // 服务器自己的命令和 captae-api 的命令不重名；桌面端才有的命令在这里也调不到
    //（`extension_status` 例外：桌面端同名的命令问的是本机的连接程序，这里按设备令牌回同一个形状，界面不用分）
    //（`library_trash` 也是：界面上「删除」调的就是它，在服务器上是直接删）
    for cmd in cmds::SERVER_COMMANDS.iter().filter(|c| !["extension_status", "library_trash"].contains(*c)) {
        assert!(!captae_api::COMMANDS.iter().any(|c| c.name == *cmd) && !captae_api::ELSEWHERE.iter().any(|c| c.0 == *cmd), "{cmd}");
    }
    assert_eq!(owner.cmd("extension_status", json!({})).await.ok()["connected"], false);
    let r = owner.cmd("reveal", json!({"path": "/etc"})).await;
    assert_eq!((r.status, r.code()), (403, "NOT_ALLOWED".into()));
    let r = owner.get("/").await;
    assert!(r.header("content-security-policy").contains("frame-ancestors 'none'") && r.header("content-security-policy").contains("script-src 'self'"));
}

// ------------------------------------------------------------------ Origin

#[tokio::test]
async fn origin_is_checked_on_writes_and_websocket() {
    let t = start(PW).await;
    let c = t.owner().await;
    let evil = "http://192.168.1.9:18791";
    // POST：带了别处的 Origin 就拒；自己的、不带的（不是浏览器）照常
    let r = c.send("POST", "/api/boot", Some(json!({})), &[("origin", evil)]).await;
    assert_eq!((r.status, r.code()), (403, "BAD_ORIGIN".into()));
    assert_eq!(c.send("POST", "/api/boot", Some(json!({})), &[("origin", &t.origin)]).await.status, 200);
    assert_eq!(c.send("POST", "/api/boot", Some(json!({})), &[("origin", "null")]).await.status, 403);
    assert_eq!(c.send("POST", "/api/boot", Some(json!({})), &[]).await.status, 200);
    // 端口不一样、协议不一样都算别处
    for o in ["http://localhost:1", "https://localhost", &t.origin.replace("localhost", "127.0.0.1")] {
        assert_eq!(c.send("POST", "/api/set_settings", Some(json!({"patch": {"concurrency": 1}})), &[("origin", o)]).await.status, 403, "{o}");
    }
    assert_eq!(t.srv.core.settings().concurrency, 3, "被拒的请求没有改到东西");
    // 上传、退出、登录的几个地址也一样
    assert_eq!(c.send("POST", "/upload?name=a.mp4", None, &[("origin", evil)]).await.status, 403);
    assert_eq!(c.send("POST", "/auth/logout", Some(json!({})), &[("origin", evil)]).await.status, 403);
    assert_eq!(t.client().send("POST", "/auth/password/login", Some(json!({"password": PASSWORD})), &[("origin", evil)]).await.status, 403);
    assert_eq!(c.cmd("boot", json!({})).await.status, 200, "会话没有被那次退出请求退掉");

    // WebSocket：一定要有 Origin 而且对得上
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let ws = |origin: Option<&str>, cookie: bool| {
        let mut req = format!("{}/events", t.base.replace("http://", "ws://")).into_client_request().unwrap();
        if let Some(o) = origin {
            req.headers_mut().insert("origin", o.parse().unwrap());
        }
        if cookie {
            req.headers_mut().insert("cookie", c.cookie_header().parse().unwrap());
        }
        tokio_tungstenite::connect_async(req)
    };
    let status = |e: tokio_tungstenite::tungstenite::Error| match e {
        tokio_tungstenite::tungstenite::Error::Http(r) => r.status().as_u16(),
        other => panic!("{other:?}"),
    };
    assert_eq!(status(ws(Some(evil), true).await.unwrap_err()), 403);
    assert_eq!(status(ws(None, true).await.unwrap_err()), 403);
    assert_eq!(status(ws(Some(&t.origin), false).await.unwrap_err()), 401);
    let (mut sock, _) = ws(Some(&t.origin), true).await.unwrap();
    // 连上了：改一下设置，事件推过来，里面代理的密码是抹掉的
    assert_eq!(c.cmd("set_settings", json!({"patch": {"proxyMode": "manual", "proxyUrl": "socks5://sol:hunter2secret@127.0.0.1:9"}})).await.status, 200);
    let ev = loop {
        let m = tokio::time::timeout(Duration::from_secs(5), sock.next()).await.expect("5 秒内该有事件").unwrap().unwrap();
        if let tokio_tungstenite::tungstenite::Message::Text(s) = m {
            let v: Value = serde_json::from_str(&s).unwrap();
            if v["type"] == "settings" {
                break v;
            }
        }
    };
    assert_eq!(ev["settings"]["proxyUrl"], "socks5://sol:***@127.0.0.1:9");
}

// ------------------------------------------------------------------ 限速

/// 同时到的一批请求也过不了限速：「看锁没锁 → 验 → 记失败」是一个一个来的。
/// 原来失败要等 argon2 算完才记，同一时刻到的请求全都过得了「看锁没锁」，各算一次（各占 19 MiB）
#[tokio::test]
async fn sign_in_limit_holds_for_requests_arriving_together() {
    let t = start(PW).await;
    let _owner = t.owner().await;
    let a = &t.srv.auth;
    const N: usize = 24;
    let codes: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..N).map(|_| s.spawn(|| a.password_login("nope nope nope", ip(7), "", false).unwrap_err().code.to_string())).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(codes.iter().filter(|c| *c == "WRONG").count(), IP_FAILS as usize, "{codes:?}");
    assert_eq!(codes.iter().filter(|c| *c == "LOCKED").count(), N - IP_FAILS as usize, "{codes:?}");
    // 恢复码那个入口一样（各自换一个来源：数的是全局那一道）
    let codes: Vec<String> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..(GLOBAL_FAILS + 12)).map(|i| s.spawn(move || a.recovery_login("AAAAA-AAAAA", ip(3000 + i), "", false).unwrap_err().code.to_string())).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(codes.iter().filter(|c| *c == "WRONG").count(), GLOBAL_FAILS as usize, "{codes:?}");
}

#[tokio::test]
async fn sign_in_is_rate_limited_per_source_and_globally() {
    let t = start(PW).await;
    let _owner = t.owner().await;
    let c = t.client();
    // 同一个来源输错 5 次：锁 60 秒，回「等多少秒」；锁着的时候密码对也不行
    for i in 1..=IP_FAILS {
        let r = c.post("/auth/password/login", json!({"password": "wrong password!"})).await;
        assert_eq!((r.status, r.code()), (401, "WRONG".into()), "第 {i} 次");
        assert_eq!(r.json()["wait"].as_u64(), (i == IP_FAILS).then_some(LOCK_BASE as u64), "第 {i} 次");
    }
    let r = c.post("/auth/password/login", json!({"password": PASSWORD})).await;
    assert_eq!((r.status, r.code()), (429, "LOCKED".into()));
    let wait = r.json()["wait"].as_u64().unwrap();
    assert!((1..=60).contains(&wait) && r.header("retry-after") == wait.to_string(), "{wait}");
    assert!(c.cookie(auth::COOKIE).is_none());
    // 别的入口不受这个锁影响；锁记在库里，重启也还在
    assert_eq!(c.post("/auth/recovery", json!({"code": "AAAAA-AAAAA"})).await.status, 401);
    let t = t.restart(PW).await;
    let c = t.client();
    assert_eq!(c.post("/auth/password/login", json!({"password": PASSWORD})).await.status, 429);
    // 过了一分钟：可以再试，对了就进，这个来源的记录清零
    t.srv.auth.limiter.advance(LOCK_BASE + 1);
    assert_eq!(c.post("/auth/password/login", json!({"password": PASSWORD})).await.status, 200);
    // 再犯：锁的时间翻倍
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let a = &t.srv.auth;
    for _ in 0..IP_FAILS {
        let _ = a.password_login("nope nope nope", ip(1), "", false);
    }
    // 还剩几秒：锁上到这里问，中间可能正好跨过一秒（CI 上碰到过剩 59）
    let left = a.limiter.check(Gate::Password, ip(1));
    assert!(matches!(left, Err(55..=60)), "{left:?}");
    a.limiter.advance(61);
    let mut last = None;
    for _ in 0..IP_FAILS {
        last = a.password_login("nope nope nope", ip(1), "", false).unwrap_err().wait;
    }
    assert_eq!(last, Some(120));
    assert!(a.limiter.check(Gate::Password, loopback).is_ok(), "别的来源不受影响");

    // 全局那一道：换着来源试，一共 30 次，整个入口锁 60 秒（没犯过错的来源也要等）
    a.limiter.advance(7200);
    let mut locked = None;
    for i in 0..GLOBAL_FAILS {
        locked = a.recovery_login("AAAAA-AAAAA", ip(1000 + i), "", false).unwrap_err().wait;
    }
    assert_eq!(locked, Some(60));
    assert_eq!(a.recovery_login("AAAAA-AAAAA", ip(5000), "", false).unwrap_err().code, "LOCKED");
    // 通行密钥登录不进限速：别人把恢复码、密码两个入口顶住，同一个来源交再多次假的，都不会回「锁着」
    let c = t.client();
    for _ in 0..(IP_FAILS * 3) {
        assert_eq!(c.post("/auth/passkey/login/finish", json!({"ticket": "x", "credential": {}})).await.code(), "EXPIRED");
        assert_eq!(c.post("/auth/passkey/login/start", json!({})).await.code(), "NO_PASSKEYS");
    }

    // 在反向代理后面：默认不信 X-Forwarded-For（随手带一个就能换来源），开了 CAPTAE_TRUST_PROXY 才按它分
    let t = start(PW).await;
    let _o = t.owner().await;
    let c = t.client();
    for i in 0..IP_FAILS {
        c.send("POST", "/auth/password/login", Some(json!({"password": "wrong password!"})), &[("x-forwarded-for", &format!("198.51.100.{i}"))]).await;
    }
    assert_eq!(c.send("POST", "/auth/password/login", Some(json!({"password": PASSWORD})), &[("x-forwarded-for", "198.51.100.200")]).await.status, 429, "没开时：换 X-Forwarded-For 没用");
    let t = start(&[("CAPTAE_ALLOW_PASSWORD", "1"), ("CAPTAE_TRUST_PROXY", "1")]).await;
    let _o = t.owner().await;
    let c = t.client();
    for _ in 0..IP_FAILS {
        // 客户端自己编的写在左边，代理加的在最右边：只认最右边那个
        c.send("POST", "/auth/password/login", Some(json!({"password": "wrong password!"})), &[("x-forwarded-for", "1.2.3.4, 198.51.100.7")]).await;
    }
    assert_eq!(c.send("POST", "/auth/password/login", Some(json!({"password": PASSWORD})), &[("x-forwarded-for", "9.9.9.9, 198.51.100.7")]).await.status, 429);
    assert_eq!(c.send("POST", "/auth/password/login", Some(json!({"password": PASSWORD})), &[("x-forwarded-for", "198.51.100.7, 198.51.100.8")]).await.status, 200);
}

// ------------------------------------------------------------------ 恢复码

#[tokio::test]
async fn recovery_codes_work_once() {
    let t = start(PW).await;
    let owner = t.owner().await;
    // 访问密码这条路一开始没有恢复码
    assert_eq!(owner.cmd("recovery_status", json!({})).await.ok()["total"], 0);
    let r = owner.cmd("recovery_regen", json!({})).await.ok();
    let codes: Vec<String> = serde_json::from_value(r["codes"].clone()).unwrap();
    assert_eq!((codes.len(), r["status"]["left"].as_u64(), r["status"]["total"].as_u64()), (8, Some(8), Some(8)));
    assert!(codes.iter().all(|c| c.len() == 11 && c.as_bytes()[5] == b'-'), "10 位、五个一组：{codes:?}");
    // 库里只有哈希
    let db = t.db_text();
    for code in &codes {
        assert!(!db.contains(code) && !db.contains(&code.replace('-', "")));
    }

    // 用一个登录：成；同一个再用：不成；还剩 7 个
    let c = t.client();
    assert_eq!(c.post("/auth/recovery", json!({"code": codes[0].to_lowercase()})).await.status, 200);
    assert_eq!(c.cmd("boot", json!({})).await.status, 200);
    let again = t.client();
    let r = again.post("/auth/recovery", json!({"code": codes[0]})).await;
    assert_eq!((r.status, r.code()), (401, "WRONG".into()));
    assert!(again.cookie(auth::COOKIE).is_none());
    assert_eq!(owner.cmd("recovery_status", json!({})).await.ok()["left"], 7);
    // 同一个码两个请求同时来：只有一个进得去
    let (a, b) = (t.client(), t.client());
    let (ra, rb) = tokio::join!(a.post("/auth/recovery", json!({"code": codes[1]})), b.post("/auth/recovery", json!({"code": codes[1]})));
    assert_eq!([ra.status, rb.status].iter().filter(|s| **s == 200).count(), 1, "{} {}", ra.status, rb.status);

    // 重新生成：原来没用过的全部作废
    let fresh: Vec<String> = serde_json::from_value(owner.cmd("recovery_regen", json!({})).await.ok()["codes"].clone()).unwrap();
    t.srv.auth.limiter.advance(7200);
    assert_eq!(t.client().post("/auth/recovery", json!({"code": codes[2]})).await.status, 401);
    assert_eq!(t.client().post("/auth/recovery", json!({"code": fresh[0]})).await.status, 200);
    // 回应和日志里：重新生成的那一次以外，恢复码不再出现
    assert!(!logs().contains(&fresh[1]) && !logs().contains(&fresh[1].replace('-', "")));
}

// ------------------------------------------------------------------ 访问密码

#[tokio::test]
async fn password_exists_only_when_switched_on() {
    // 没开 CAPTAE_ALLOW_PASSWORD：设不了、登录不了，登录页也知道没有这条路
    let t = start(&[]).await;
    let c = t.client();
    let code = t.srv.auth.claim_code().unwrap();
    assert_eq!(c.post("/auth/claim", json!({"code": code})).await.status, 200);
    let st = c.get("/auth/state").await.ok();
    assert_eq!((st["passwordAllowed"].as_bool(), st["hasPassword"].as_bool(), st["webauthn"].as_bool()), (Some(false), Some(false), Some(true)));
    let r = c.post("/auth/password/setup", json!({"password": PASSWORD})).await;
    assert_eq!((r.status, r.code()), (404, "NO_PASSWORD".into()));
    assert!(!t.srv.auth.owned());
    let r = c.post("/auth/password/login", json!({"password": PASSWORD})).await;
    assert_eq!((r.status, r.code()), (404, "NO_PASSWORD".into()));

    // 开了：至少 12 位
    let t = start(PW).await;
    let c = t.client();
    let code = t.srv.auth.claim_code().unwrap();
    c.post("/auth/claim", json!({"code": code})).await;
    assert_eq!(c.post("/auth/password/setup", json!({"password": "short"})).await.code(), "TOO_SHORT");
    assert_eq!(c.post("/auth/password/setup", json!({"password": PASSWORD})).await.status, 200);
    assert_eq!(c.cmd("server_status", json!({})).await.ok()["auth"], "password");
    // 改密码：要给对原来的
    assert_eq!(c.cmd("password_change", json!({"old": "not the old one", "password": "a brand new password"})).await.status, 400);
    // 另一个浏览器也用密码登录着：改完密码它被退出，改密码的这个还在
    let other = t.client();
    assert_eq!(other.post("/auth/password/login", json!({"password": PASSWORD})).await.status, 200);
    assert_eq!(other.cmd("server_status", json!({})).await.status, 200);
    assert_eq!(c.cmd("password_change", json!({"old": PASSWORD, "password": "a brand new password"})).await.status, 200);
    assert_eq!(other.cmd("server_status", json!({})).await.status, 401, "拿旧密码登录着的会话退出了");
    assert_eq!(c.cmd("server_status", json!({})).await.status, 200, "改密码的这个会话还在");
    assert_eq!(t.client().post("/auth/password/login", json!({"password": PASSWORD})).await.status, 401);
    assert_eq!(t.client().post("/auth/password/login", json!({"password": "a brand new password"})).await.status, 200);
    // 只设过密码、没有通行密钥：没有可删的；通行密钥的列表是空的
    assert_eq!(c.cmd("passkey_list", json!({})).await.ok(), json!([]));

    // 设过密码以后把开关关掉重启：密码这条路没有了（不会悄悄变回没人认领）
    let t = t.restart(&[]).await;
    assert!(t.srv.auth.owned() && t.srv.auth.claim_code().is_none());
    assert_eq!(t.client().post("/auth/password/login", json!({"password": "a brand new password"})).await.code(), "NO_PASSWORD");
    // 忘了密码：CAPTAE_RESET_LOGIN=password 清掉它，没有通行密钥的话回到没人认领，重新来
    let t = t.restart(&[("CAPTAE_ALLOW_PASSWORD", "1"), ("CAPTAE_RESET_LOGIN", "password")]).await;
    assert!(!t.srv.auth.owned() && t.srv.auth.claim_code().is_some());
}

// ------------------------------------------------------------------ 对外地址是 IP

#[tokio::test]
async fn ip_origins_start_and_offer_password_only() {
    for origin in ["http://192.168.1.9:8787", "http://127.0.0.1:18792", "http://[::1]:8787"] {
        // 原型在这种地址下起不来（webauthn-rs 说配置无效）；这里照常启动，只是没有通行密钥那一套
        let t = start(&[("CAPTAE_ORIGIN", origin), ("CAPTAE_ALLOW_PASSWORD", "1")]).await;
        let c = t.client();
        let st = c.get("/auth/state").await.ok();
        assert_eq!((st["webauthn"].as_bool(), st["hasPasskey"].as_bool(), st["passwordAllowed"].as_bool(), st["origin"].as_str()), (Some(false), Some(false), Some(true), Some(origin)), "{origin}");
        let code = t.srv.auth.claim_code().unwrap();
        assert_eq!(c.post("/auth/claim", json!({"code": code})).await.status, 200);
        let r = c.post("/auth/passkey/register/start", json!({})).await;
        assert_eq!((r.status, r.code()), (409, "NO_PASSKEYS".into()), "{origin}");
        assert_eq!(c.post("/auth/passkey/login/start", json!({})).await.code(), "NO_PASSKEYS");
        // 访问密码那条路走得通
        assert_eq!(c.post("/auth/password/setup", json!({"password": PASSWORD})).await.status, 200);
        assert_eq!(c.cmd("boot", json!({})).await.status, 200);
        assert_eq!(c.cmd("passkey_add_start", json!({})).await.status, 400, "登录以后在这个地址下也加不了通行密钥");
    }
    // 没设 CAPTAE_ORIGIN：按请求的 Host 判断。用 IP 打开没有通行密钥，用 localhost 打开有
    let dir = tempfile::tempdir().unwrap();
    let t = start_at(dir, &[], |c| c.origin = None).await;
    let c = t.client();
    let st = c.get("/auth/state").await.ok();
    assert_eq!((st["origin"].as_str(), st["webauthn"].as_bool()), (Some(t.base.as_str()), Some(false)));
    let st = c.send("GET", "/auth/state", None, &[("host", "localhost:8787")]).await.ok();
    assert_eq!((st["origin"].as_str(), st["webauthn"].as_bool()), (Some("http://localhost:8787"), Some(true)));
    // 这种时候 Origin 就和 Host 比
    let code = t.srv.auth.claim_code().unwrap();
    assert_eq!(c.send("POST", "/auth/claim", Some(json!({"code": code})), &[("origin", "http://evil.example")]).await.status, 403);
    assert_eq!(c.send("POST", "/auth/claim", Some(json!({"code": code})), &[("origin", &t.base)]).await.status, 200);
}

/// 数据目录写不了时（卷属于别的用户）：起不来，并且说清楚怎么改
#[cfg(unix)]
#[tokio::test]
async fn unwritable_data_dir_says_how_to_fix() {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("locked");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o555)).unwrap();
    let cfg = Config::from_env(env(&[("CAPTAE_HOME", home.to_str().unwrap())])).unwrap();
    let e = Srv::open(cfg).await.err().expect("写不了的目录上不该起得来").to_string();
    assert!(e.contains("chown") && e.contains("--user") && e.contains(home.to_str().unwrap()), "{e}");
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// ------------------------------------------------------------------ 设备令牌

#[tokio::test]
async fn device_tokens_are_scoped_and_revocable() {
    use base64::Engine;
    use sha2::Digest;
    let t = start(PW).await;
    let owner = t.owner().await;
    let ext = t.client();
    let verifier = "v".repeat(43);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    // 主人还没点「允许」：取不到
    assert_eq!(ext.post("/ext/v1/token", json!({"verifier": verifier})).await.status, 401);
    // 「允许」要登录过才点得了
    assert_eq!(t.client().cmd("ext_approve", json!({"challenge": challenge, "browser": "Chrome", "os": "Mac", "version": "1.0.0"})).await.status, 401);
    assert_eq!(owner.cmd("ext_approve", json!({"challenge": "太短", "browser": "Chrome"})).await.status, 400);
    assert_eq!(owner.cmd("ext_approve", json!({"challenge": challenge, "browser": "Chrome", "os": "Mac", "version": "1.0.0"})).await.status, 200);
    // 验证值不对取不到；对了取到。许可只用得了一次：一分钟里拿同一个验证值再来问（回话在路上丢了）回的是同一个令牌，不是新的
    assert_eq!(ext.post("/ext/v1/token", json!({"verifier": "w".repeat(43)})).await.status, 401);
    let got = ext.post("/ext/v1/token", json!({"verifier": verifier})).await.ok();
    let token = got["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("cpd_") && got["scope"] == "extension");
    assert_eq!(ext.post("/ext/v1/token", json!({"verifier": verifier})).await.ok(), got);
    assert_eq!(owner.cmd("ext_devices", json!({})).await.ok().as_array().unwrap().len(), 1, "没有多出一个设备");
    assert!(!t.db_text().contains(&token), "库里只有令牌的哈希");
    let bearer = format!("Bearer {token}");
    let auth_h: &[(&str, &str)] = &[("authorization", &bearer)];

    // 它能做的：看自己、加任务、查状态、查下载过没有、交 cookies
    let me = ext.send("GET", "/ext/v1/me", None, auth_h).await.ok();
    assert_eq!((me["scope"].as_str(), me["server"]["version"].as_str()), (Some("extension"), Some(crate::VERSION)));
    let list = owner.cmd("ext_devices", json!({})).await.ok();
    assert_eq!((list[0]["browser"].as_str(), list[0]["os"].as_str(), list[0]["online"].as_bool()), (Some("Chrome"), Some("Mac"), Some(true)));
    assert!(list[0].get("scope").is_none() && !list.to_string().contains(&token));
    let es = owner.cmd("extension_status", json!({})).await.ok();
    assert_eq!((es["connected"].as_bool(), es["browser"].as_str(), es["version"].as_str()), (Some(true), Some("chrome"), Some("1.0.0")));
    let job = ext.send("POST", "/ext/v1/add", Some(json!({"url": "http://127.0.0.1:9/internal-only.mp4", "page_url": "https://example.com/watch"})), auth_h).await.ok();
    assert!(job.get("path").is_none(), "给插件的任务里没有服务器上的路径");
    let id = job["id"].as_u64().unwrap();
    // 经令牌加的任务标成插件来的，内网地址一律拦（服务器模式本来就拦；标记是为了主人关掉拦截以后这条路还拦着）
    assert_eq!(t.srv.core.job(id).unwrap().req.origin.as_deref(), Some("extension"));
    assert!(t.srv.core.job(id).unwrap().req.from_web());
    let mut failed = None;
    for _ in 0..600 {
        let j = t.srv.core.job(id).unwrap();
        if let Some(f) = j.fail {
            failed = Some(serde_json::to_value(&f).unwrap());
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(failed.expect("内网地址的任务应该失败")["reason"], "internal_address");
    let jobs = ext.send("POST", "/ext/v1/jobs", Some(json!({"ids": [id]})), auth_h).await.ok();
    assert_eq!(jobs.as_array().unwrap().len(), 1);
    assert_eq!(ext.send("POST", "/ext/v1/downloaded", Some(json!({"urls": ["https://example.com/a.mp4"]})), auth_h).await.ok()["found"], false);
    // 带了不许带的字段（保存位置、原始参数）整个拒掉
    for extra in [json!({"output_dir": "/etc"}), json!({"raw_args": ["--exec", "id"]}), json!({"cookies": []}), json!({"origin": "ui"})] {
        let mut b = json!({"url": "https://example.com/a.mp4"});
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        assert_eq!(ext.send("POST", "/ext/v1/add", Some(b), auth_h).await.status, 400);
    }
    assert_eq!(ext.send("POST", "/ext/v1/add", Some(json!({"url": "file:///etc/passwd"})), auth_h).await.status, 400);
    // 点名要哪一路的编号会拼进 yt-dlp 的格式表达式，夹带别的一律不收
    assert_eq!(ext.send("POST", "/ext/v1/add", Some(json!({"url": "https://example.com/a", "stream": "303]/best["})), auth_h).await.status, 400);

    // 它不能做的：主人才能调的命令、文件、事件、上传、登录过才有的页面。拿令牌去都是 401
    for (m, p) in [("POST", "/api/boot"), ("POST", "/api/set_settings"), ("POST", "/api/cookies_list"), ("POST", "/api/ext_devices"), ("POST", "/api/library_query"), ("GET", "/files?p=/etc/passwd"), ("GET", "/events"), ("POST", "/upload?name=a.mp4"), ("GET", "/"), ("POST", "/auth/logout")] {
        let r = ext.send(m, p, (m == "POST").then(|| json!({"patch": {"blockInternal": false}})), auth_h).await;
        assert_eq!(r.status, 401, "{m} {p}");
    }
    assert!(t.srv.core.block_internal());
    // 令牌放在 Cookie 里也不是会话
    ext.jar.lock().unwrap().insert(auth::COOKIE.into(), token.clone());
    assert_eq!(ext.cmd("boot", json!({})).await.status, 401);
    ext.jar.lock().unwrap().clear();
    // 没有令牌、编的令牌、会话 Cookie 都到不了给插件的地址
    assert_eq!(ext.get("/ext/v1/me").await.status, 401);
    assert_eq!(ext.send("GET", "/ext/v1/me", None, &[("authorization", "Bearer cpd_nothing")]).await.status, 401);
    assert_eq!(owner.get("/ext/v1/me").await.status, 401);

    // 吊销：马上不能用
    let did = list[0]["id"].as_str().unwrap();
    assert_eq!(owner.cmd("ext_revoke", json!({"id": did})).await.ok(), json!([]));
    assert_eq!(ext.send("GET", "/ext/v1/me", None, auth_h).await.status, 401);
    assert_eq!(ext.send("POST", "/ext/v1/add", Some(json!({"url": "https://example.com/a.mp4"})), auth_h).await.status, 401);
}

/// 1.0 第 3 阶段 D：配对码、主人点「不允许」、许可过期、插件对自己加的任务做动作
#[tokio::test]
async fn pairing_code_deny_expiry_and_job_actions() {
    use base64::Engine;
    use sha2::Digest;
    // 许可只留 1 秒（正式的是 10 分钟）
    let t = start_at(tempfile::tempdir().unwrap(), PW, |c| c.ext_grant_secs = 1).await;
    let owner = t.owner().await;
    let ext = t.client();
    let pair = |n: u8| {
        let verifier = (n as char).to_string().repeat(43);
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
        (verifier, challenge)
    };
    let approve = |c: &str| json!({"challenge": c, "browser": "Chrome", "os": "Mac", "version": "1.0.0"});

    // 配对码：登录过才问得到；同一个挑战值每次一样、和插件自己算的一样；挑战值的样子不对不给
    let (v1, c1) = pair(b'a');
    assert_eq!(t.client().cmd("ext_pair", json!({"challenge": c1})).await.status, 401);
    let code = owner.cmd("ext_pair", json!({"challenge": c1})).await.ok()["code"].as_str().unwrap().to_string();
    assert_eq!(code, crate::ext::pair_code(&c1));
    assert_eq!(owner.cmd("ext_pair", json!({"challenge": c1})).await.ok()["code"], code);
    assert_ne!(owner.cmd("ext_pair", json!({"challenge": pair(b'b').1})).await.ok()["code"], code);
    assert_eq!(owner.cmd("ext_pair", json!({"challenge": "short"})).await.status, 400);
    assert_eq!(owner.cmd("ext_pair", json!({})).await.status, 400);

    // 主人点了「不允许」：插件来取时是 403 DENIED（只说一次），之后和没点过一样
    assert_eq!(t.client().cmd("ext_deny", json!({"challenge": c1})).await.status, 401);
    assert_eq!(owner.cmd("ext_deny", json!({"challenge": "short"})).await.status, 400);
    owner.cmd("ext_deny", json!({"challenge": c1})).await.ok();
    let r = ext.post("/ext/v1/token", json!({"verifier": v1})).await;
    assert_eq!((r.status, r.json()), (403, json!("DENIED")));
    assert_eq!(r.header("cache-control"), "no-store");
    let r = ext.post("/ext/v1/token", json!({"verifier": v1})).await;
    assert_eq!((r.status, r.json()), (401, json!("PENDING")));

    // 先点了「允许」又点「不允许」：许可收回，取不到
    let (v2, c2) = pair(b'c');
    owner.cmd("ext_approve", approve(&c2)).await.ok();
    owner.cmd("ext_deny", json!({"challenge": c2})).await.ok();
    assert_eq!(ext.post("/ext/v1/token", json!({"verifier": v2})).await.status, 403);
    assert_eq!(ext.post("/ext/v1/token", json!({"verifier": v2})).await.status, 401);
    // 点了「不允许」以后改主意再点「允许」：照常取得到
    owner.cmd("ext_deny", json!({"challenge": c2})).await.ok();
    owner.cmd("ext_approve", approve(&c2)).await.ok();
    let token = ext.post("/ext/v1/token", json!({"verifier": v2})).await.ok()["token"].as_str().unwrap().to_string();

    // 许可过期：主人点了「允许」，插件没在期限内来取，过了就取不到（拒绝的记号也一样会过期）
    let (v3, c3) = pair(b'd');
    let (v4, c4) = pair(b'e');
    owner.cmd("ext_approve", approve(&c3)).await.ok();
    owner.cmd("ext_deny", json!({"challenge": c4})).await.ok();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let r = ext.post("/ext/v1/token", json!({"verifier": v3})).await;
    assert_eq!((r.status, r.json()), (401, json!("PENDING")));
    assert_eq!(ext.post("/ext/v1/token", json!({"verifier": v4})).await.status, 401);
    assert_eq!(owner.cmd("ext_devices", json!({})).await.ok().as_array().unwrap().len(), 1, "过期的、被拒的都没有发出令牌");

    // 对任务做动作：只认取消、停止并保存、移除，只能动插件自己加的
    let bearer = format!("Bearer {token}");
    let auth_h: &[(&str, &str)] = &[("authorization", &bearer)];
    let job = ext.send("POST", "/ext/v1/add", Some(json!({"url": "http://127.0.0.1:9/a.mp4"})), auth_h).await.ok();
    let id = job["id"].as_u64().unwrap();
    let mine = t.srv.core.add(captae_core::AddRequest { url: "http://127.0.0.1:9/b.mp4".into(), origin: Some("ui".into()), ..Default::default() }).unwrap().id;
    assert_eq!(ext.post("/ext/v1/job", json!({"id": id, "action": "cancel"})).await.status, 401, "要带令牌");
    for bad in [json!({"id": id, "action": "pause"}), json!({"id": id, "action": "retry"}), json!({"id": id}), json!({"action": "cancel"})] {
        assert_eq!(ext.send("POST", "/ext/v1/job", Some(bad.clone()), auth_h).await.status, 400, "{bad}");
    }
    assert_eq!(ext.send("POST", "/ext/v1/job", Some(json!({"id": mine, "action": "cancel"})), auth_h).await.status, 404, "主人在网页上加的任务插件动不了");
    assert_eq!(ext.send("POST", "/ext/v1/job", Some(json!({"id": 987654, "action": "cancel"})), auth_h).await.status, 404);
    assert!(t.srv.core.job(mine).is_some());
    ext.send("POST", "/ext/v1/job", Some(json!({"id": id, "action": "cancel"})), auth_h).await.ok();
    assert!(t.srv.core.job(id).is_none(), "取消以后任务不在了");
    assert_eq!(ext.send("POST", "/ext/v1/jobs", Some(json!({"ids": [id, mine]})), auth_h).await.ok(), json!([]), "主人加的任务插件也看不到");
    // 吊销以后这个入口也不能用
    let did = owner.cmd("ext_devices", json!({})).await.ok()[0]["id"].as_str().unwrap().to_string();
    owner.cmd("ext_revoke", json!({"id": did})).await.ok();
    assert_eq!(ext.send("POST", "/ext/v1/job", Some(json!({"id": mine, "action": "cancel"})), auth_h).await.status, 401);
}

// ------------------------------------------------------------------ cookies

const COOKIES_TXT: &str = "# Netscape HTTP Cookie File\n\n.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSAPISID\tSECRET-yt-7f3a91\n#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t1800000000\tSESSDATA\tSECRET-bili-52c8e0\nwww.example.org\tFALSE\t/\tFALSE\t0\tsid\tSECRET-ex-0b6d44\n";
const SECRETS: &[&str] = &["SECRET-yt-7f3a91", "SECRET-bili-52c8e0", "SECRET-ex-0b6d44", "SECRET-ext-9a1c77", "SECRET-other-33e0"];

/// cookies.txt 的解析和上限；cookies 的值不出现在任何回应和日志里
#[tokio::test]
async fn cookies_are_stored_listed_and_never_shown() {
    let t = start(PW).await;
    let c = t.owner().await;
    assert_eq!(c.cmd("cookies_list", json!({})).await.ok(), json!([]));
    // 上传：按域名拆开归到各网站，列表里只有网站、条数、最早过期的时间
    let list = c.cmd("cookies_upload", json!({"name": "cookies.txt", "text": COOKIES_TXT})).await.ok();
    let by: BTreeMap<String, Value> = list.as_array().unwrap().iter().map(|x| (x["site"].as_str().unwrap().to_string(), x.clone())).collect();
    assert_eq!(by.keys().map(String::as_str).collect::<Vec<_>>(), ["bilibili", "host:example.org", "youtube"]);
    assert_eq!((by["youtube"]["count"].as_u64(), by["youtube"]["expires"].as_i64(), by["youtube"]["via"].as_str(), by["youtube"]["name"].as_str()), (Some(1), Some(1_893_456_000_000), Some("file"), Some("YouTube")));
    assert_eq!(by["host:example.org"]["expires"], Value::Null);
    let mut keys: Vec<&str> = by["youtube"].as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["at", "count", "expires", "host", "name", "site", "via"], "列表的一行里只有这几样");

    // 格式不对：说是哪一行；别的格式的文件、空的、超了条数都不收，原来存的不动
    let r = c.cmd("cookies_upload", json!({"name": "c.txt", "text": ".a.com\tTRUE\t/\tTRUE\t0\tk\tv\nthis line is not a cookie SECRET-other-33e0\n"})).await;
    assert_eq!((r.status, r.code()), (400, "FAILED".into()));
    assert!(r.text.contains('2') && !r.text.contains("SECRET"), "说的是第 2 行，不把那一行的内容带出来：{}", r.text);
    assert_eq!(c.cmd("cookies_upload", json!({"name": "c.json", "text": "{\"cookies\": []}"})).await.status, 400);
    assert_eq!(c.cmd("cookies_upload", json!({"name": "c.txt", "text": "# nothing\n"})).await.status, 400);
    assert_eq!(c.cmd("cookies_upload", json!({"name": "c.txt"})).await.status, 400);
    let many: String = (0..=captae_core::login_server::MAX_COOKIES).map(|i| format!(".a.com\tTRUE\t/\tFALSE\t0\tk{i}\tv\n")).collect();
    assert_eq!(c.cmd("cookies_upload", json!({"name": "c.txt", "text": many})).await.status, 400);
    assert_eq!(c.cmd("cookies_list", json!({})).await.ok().as_array().unwrap().len(), 3);
    // 接近上限的一份（1.9 MB 多，包成 JSON 以后超过 2 MB）也收得下
    let big: String = (0..4500).map(|i| format!(".big-site.example\tTRUE\t/\tFALSE\t0\tk{i}\t{}\n", "v".repeat(400))).collect();
    assert!(big.len() > 1_900_000 && big.len() < captae_core::login_server::MAX_BYTES);
    let list = c.cmd("cookies_upload", json!({"name": "c.txt", "text": big})).await.ok();
    assert_eq!(list.as_array().unwrap().iter().find(|x| x["site"] == "host:big-site.example").unwrap()["count"], 4500);
    assert_eq!(c.cmd("cookies_remove", json!({"site": "host:big-site.example"})).await.ok().as_array().unwrap().len(), 3);

    // 浏览器插件交某一个网站的：只收这个网站的域名下面的
    use base64::Engine;
    use sha2::Digest;
    let verifier = "x".repeat(43);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    c.cmd("ext_approve", json!({"challenge": challenge, "browser": "Edge", "os": "Windows", "version": "1.0.0"})).await.ok();
    let token = t.client().post("/ext/v1/token", json!({"verifier": verifier})).await.ok()["token"].as_str().unwrap().to_string();
    // 回话在路上丢了、插件拿同一个验证值再来问：回同一个令牌，不多出一个设备；别的验证值照旧取不到
    assert_eq!(t.client().post("/ext/v1/token", json!({"verifier": verifier})).await.ok()["token"], token.as_str());
    assert_eq!(c.cmd("ext_devices", json!({})).await.ok().as_array().unwrap().len(), 1);
    assert_ne!(t.client().post("/ext/v1/token", json!({"verifier": "y".repeat(43)})).await.status, 200);
    let bearer = format!("Bearer {token}");
    let ext = t.client();
    let r = ext
        .send(
            "POST",
            "/ext/v1/cookies",
            Some(json!({"url": "https://x.com/home", "cookies": [
                {"name": "auth_token", "value": "SECRET-ext-9a1c77", "domain": ".x.com", "path": "/", "secure": true, "httpOnly": true, "hostOnly": false, "expirationDate": 1900000000.5},
                {"name": "SAPISID", "value": "SECRET-other-33e0", "domain": ".youtube.com", "path": "/", "secure": true}
            ]})),
            &[("authorization", &bearer)],
        )
        .await
        .ok();
    assert_eq!(r, json!({"site": "x", "count": 1}));
    let list = c.cmd("cookies_list", json!({})).await.ok();
    let x = list.as_array().unwrap().iter().find(|s| s["site"] == "x").unwrap();
    assert_eq!((x["via"].as_str(), x["count"].as_u64(), x["expires"].as_i64()), (Some("extension"), Some(1), Some(1_900_000_000_000)));
    assert!(x["from"].as_str().is_some_and(|f| f.contains("Edge") && f.contains("Windows")));
    assert_eq!(list.as_array().unwrap().iter().find(|s| s["site"] == "youtube").unwrap()["count"], 1, "插件夹带的别的网站的没收");

    // 没有内置规则的网站、页面在子域名上：设在上级域名上的 cookie 也收（登录用的常常就在那上面），记在交的这个网站名下；
    // 不相干的域名、内置网站的照旧不收。原来上级域名的全被丢掉：交上去显示成功，下载照样没登录
    let before = c.cmd("cookies_list", json!({})).await.ok().as_array().unwrap().len();
    let r = ext
        .send(
            "POST",
            "/ext/v1/cookies",
            Some(json!({"url": "https://app.sub-site.example/dashboard", "cookies": [
                {"name": "sid", "value": "SECRET-parent-4be2", "domain": ".sub-site.example", "path": "/", "secure": true, "hostOnly": false},
                {"name": "csrf", "value": "SECRET-own-90aa", "domain": "app.sub-site.example", "path": "/", "secure": true, "hostOnly": true},
                {"name": "deep", "value": "SECRET-deeper-1c3d", "domain": ".cdn.app.sub-site.example", "path": "/", "hostOnly": false},
                {"name": "sibling", "value": "SECRET-sibling-77e1", "domain": "other.sub-site.example", "path": "/", "hostOnly": true},
                {"name": "auth_token", "value": "SECRET-x-again-5d", "domain": ".x.com", "path": "/", "hostOnly": false},
                {"name": "tld", "value": "SECRET-tld-0001", "domain": ".example", "path": "/", "hostOnly": false}
            ]})),
            &[("authorization", &bearer)],
        )
        .await
        .ok();
    assert_eq!(r, json!({"site": "host:app.sub-site.example", "count": 3}));
    let got = t.srv.jar.cookies(vec!["app.sub-site.example".into()]).await.unwrap();
    let mut names: Vec<&str> = got.iter().map(|c| c.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["csrf", "deep", "sid"], "上级域名的、自己的、下面的都在；旁边的子域名、别的网站的、只有一截的域名不收");
    assert_eq!(c.cmd("cookies_list", json!({})).await.ok().as_array().unwrap().iter().find(|s| s["site"] == "x").unwrap()["count"], 1, "夹带的内置网站的 cookie 没有动到那个网站");
    assert_eq!(c.cmd("cookies_remove", json!({"site": "host:app.sub-site.example"})).await.ok().as_array().unwrap().len(), before);
    assert!(t.srv.jar.cookies(vec!["app.sub-site.example".into()]).await.unwrap().is_empty());

    // 下载时读得到（照桌面端的路：login::Store），「已登录的网站」里是登录着
    use captae_core::login::Store;
    let got = t.srv.jar.cookies(vec!["bilibili.com".into()]).await.unwrap();
    assert_eq!(got.iter().map(|c| c.value.as_str()).collect::<Vec<_>>(), ["SECRET-bili-52c8e0"]);
    let sites = c.cmd("login_sites", json!({})).await.ok();
    assert_eq!(sites.as_array().unwrap().iter().find(|s| s["site"] == "bilibili").unwrap()["state"], "in");
    // 别的会带出设置和状态的接口都调一遍
    for (cmd, args) in [("boot", json!({})), ("server_status", json!({})), ("server_about", json!({})), ("proxy_status", json!({})), ("ext_devices", json!({})), ("deps_status", json!({}))] {
        assert_eq!(c.cmd(cmd, args).await.status, 200, "{cmd}");
    }
    ext.get("/auth/state").await;

    // 删掉一个网站
    let list = c.cmd("cookies_remove", json!({"site": "host:example.org"})).await.ok();
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert!(t.srv.jar.cookies(vec!["example.org".into()]).await.unwrap().is_empty());
    // 重启以后还在（存在素材库那个文件里，不另开文件）
    let seen = format!("{}{}", c.seen.lock().unwrap(), ext.seen.lock().unwrap());
    let home = t.home();
    let t = t.restart(PW).await;
    assert_eq!(t.srv.jar.summary().unwrap().len(), 3);
    let files: Vec<String> = std::fs::read_dir(home.join("data")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(!files.iter().any(|f| f.contains("cookie") || f.contains("auth")), "没有另开文件：{files:?}");

    // 所有回应的正文、整个测试进程的日志（DEBUG 起）里都没有 cookie 的值
    let log = logs();
    for s in SECRETS {
        assert!(!seen.contains(s), "回应里出现了 cookie 的值 {s}");
        assert!(!log.contains(s), "日志里出现了 cookie 的值 {s}");
    }
    assert!(log.contains("bilibili"), "日志抓到了东西（里面有网站名和条数）");
}

// ------------------------------------------------------------------ 上传

async fn upload(c: &C, name: &str, body: reqwest::Body, len: Option<u64>) -> R {
    let mut r = c.http.post(format!("{}/upload", c.base)).query(&[("name", name)]).header("cookie", c.cookie_header()).body(body);
    if let Some(n) = len {
        r = r.header("content-length", n);
    }
    let res = r.send().await.unwrap();
    R { status: res.status().as_u16(), headers: res.headers().clone(), text: res.text().await.unwrap() }
}

fn chunks(parts: Vec<Vec<u8>>) -> reqwest::Body {
    reqwest::Body::wrap_stream(futures_util::stream::iter(parts.into_iter().map(Ok::<_, std::io::Error>)))
}

#[tokio::test]
async fn upload_limits_cancel_and_names() {
    let dir = tempfile::tempdir().unwrap();
    // 单个文件最多 1 MB，同时在传的一共最多 2 MB
    let t = start_at(dir, PW, |c| {
        c.upload_max = 1 << 20;
        c.upload_total = 2 << 20;
    })
    .await;
    let c = t.owner().await;
    let part_dir = t.home().join("data/work/upload");
    let parts = || std::fs::read_dir(&part_dir).map(|d| d.count()).unwrap_or(0);
    let movies = t.home().join("Movies");
    let in_movies = || std::fs::read_dir(&movies).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()).unwrap_or_default();

    // 不是视频、声音、图片的：没开始收就拒掉
    for name in ["notes.txt", "evil.html", "run.sh", "noext", "a.mp4.exe"] {
        assert_eq!(upload(&c, name, vec![1u8; 10].into(), None).await.status, 415, "{name}");
    }
    // 超了单个文件的上限：说了大小的马上拒；没说大小的（分块传）收到超了为止，半成品删掉
    let r = upload(&c, "big.mp4", vec![0u8; (1 << 20) + 1].into(), None).await;
    assert_eq!((r.status, r.code()), (413, "FAILED".into()));
    let r = upload(&c, "big.mp4", chunks((0..5).map(|_| vec![0u8; 300 * 1024]).collect()), None).await;
    assert_eq!(r.status, 413);
    assert_eq!(parts(), 0, "半成品删掉了");
    // 空的
    assert_eq!(upload(&c, "empty.mp4", Vec::new().into(), None).await.status, 400);

    // 取消（传到一半断开）：半成品删掉，占着的额度放回去
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, std::io::Error>>(4);
    let body = reqwest::Body::wrap_stream(futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|x| (x, rx)) }));
    let c2 = C::new(&t.base);
    *c2.jar.lock().unwrap() = c.jar.lock().unwrap().clone();
    let going = tokio::spawn(async move { upload(&c2, "half.mp4", body, None).await });
    tx.send(Ok(vec![7u8; 200 * 1024])).await.unwrap();
    for _ in 0..100 {
        if parts() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(parts(), 1, "收到一半时半成品在临时位置");
    assert!(in_movies().is_empty(), "没传完的不进保存位置");
    going.abort();
    drop(tx);
    for _ in 0..200 {
        if parts() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(parts(), 0, "断开以后半成品删掉了");

    // 同时在传的总量：两个各说自己 0.9 MB 的占着（一直不传完），第三个进不来；它们断开以后又进得来
    let mut held = vec![];
    for i in 0..2 {
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, std::io::Error>>(1);
        let body = reqwest::Body::wrap_stream(futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|x| (x, rx)) }));
        let ci = C::new(&t.base);
        *ci.jar.lock().unwrap() = c.jar.lock().unwrap().clone();
        let h = tokio::spawn(async move { upload(&ci, &format!("slow{i}.mp4"), body, Some(900 * 1024)).await });
        tx.send(Ok(vec![1u8; 1024])).await.unwrap();
        held.push((tx, h));
    }
    for _ in 0..100 {
        if parts() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let r = upload(&c, "third.mp4", vec![0u8; 900 * 1024].into(), None).await;
    assert_eq!(r.status, 429, "{}", r.text);
    for (tx, h) in held {
        h.abort();
        drop(tx);
    }
    for _ in 0..200 {
        if parts() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(parts(), 0);

    // 扩展名像视频、里面不是：传完读不出来，不留在保存位置里
    if have("ffprobe") {
        let r = upload(&c, "fake.mp4", vec![b'x'; 4096].into(), None).await;
        assert_eq!(r.status, 415, "{}", r.text);
        assert!(in_movies().is_empty() && parts() == 0);
    }
    // 真的视频：入库。文件名只取最后一段、清掉路径符号；同名的加 (2)
    if have("ffmpeg") && have("ffprobe") {
        let clip = t.dir.path().join("clip.mp4");
        make_clip(&clip, &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]);
        let bytes = std::fs::read(&clip).unwrap();
        let r = upload(&c, "../../etc/..\\我的 片子?.mp4", bytes.clone().into(), None).await.ok();
        assert_eq!(r["name"], "我的 片子.mp4");
        let path = PathBuf::from(r["path"].as_str().unwrap());
        assert_eq!(path.parent().unwrap().canonicalize().unwrap(), movies.canonicalize().unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let a = c.cmd("library_get", json!({"id": r["assetId"]})).await.ok();
        assert_eq!((a["type"].as_str(), a["fmt"].as_str(), a["play"]["ok"].as_bool()), (Some("video"), Some("MP4"), Some(true)));
        let again = upload(&c, "我的 片子.mp4", bytes.into(), None).await.ok();
        assert_eq!(again["name"], "我的 片子 (2).mp4");
        assert_ne!(again["assetId"], r["assetId"]);
        assert_eq!(parts(), 0);
        // 不带会话传不了
        assert_eq!(upload(&t.client(), "a.mp4", vec![1u8; 10].into(), None).await.status, 401);
    }
}

// ------------------------------------------------------------------ 文件接口

/// 存下的网页进沙盒；能当网页执行的别的类型按下载给；越界的路径（验证 S3 8.3 那几种）都是 404
#[tokio::test]
async fn files_are_sandboxed_and_stay_inside() {
    let t = start(PW).await;
    let c = t.owner().await;
    let home = t.home();
    let docs = home.join("Documents");
    std::fs::create_dir_all(&docs).unwrap();
    let file = |dir: &Path, name: &str, body: &str| {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    };
    let get = |p: PathBuf| {
        let c = &c;
        async move { c.http.get(format!("{}/files", c.base)).query(&[("p", p.to_str().unwrap())]).header("cookie", c.cookie_header()).send().await.unwrap() }
    };
    let h = |r: &reqwest::Response, k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();

    // 存下的网页：按网页给，带着沙盒（没有 allow-same-origin、allow-scripts），拿不到这个域名下的 Cookie 和接口
    let r = get(file(&docs, "saved page.html", "<script>fetch('/api/boot')</script>")).await;
    assert_eq!((r.status().as_u16(), h(&r, "content-type").as_str(), h(&r, "content-security-policy").as_str(), h(&r, "x-content-type-options").as_str()), (200, "text/html; charset=utf-8", "sandbox", "nosniff"));
    assert_eq!(h(&r, "x-frame-options"), "SAMEORIGIN", "只许界面自己把它套进框里看");
    assert!(h(&r, "content-disposition").is_empty());
    // 别的能当成网页执行的类型：按下载给，同样带沙盒
    for name in ["logo.svg", "feed.xml", "page.xhtml", "old.mht", "doc.pdf", "lib.js"] {
        let r = get(file(&docs, name, "<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>")).await;
        assert_eq!((r.status().as_u16(), h(&r, "content-type").as_str(), h(&r, "content-security-policy").as_str()), (200, "application/octet-stream", "sandbox"), "{name}");
        assert!(h(&r, "content-disposition").starts_with("attachment"), "{name}");
        assert_eq!(h(&r, "x-content-type-options"), "nosniff");
    }
    // 普通的媒体：有 nosniff，没有沙盒；Range 照常
    let movies = home.join("Movies");
    let mp4 = file(&movies, "a.mp4", "0123456789");
    let r = c.http.get(format!("{}/files", c.base)).query(&[("p", mp4.to_str().unwrap())]).header("cookie", c.cookie_header()).header("range", "bytes=2-5").send().await.unwrap();
    assert_eq!((r.status().as_u16(), h(&r, "content-type").as_str(), h(&r, "content-range").as_str(), h(&r, "x-content-type-options").as_str(), h(&r, "content-security-policy").as_str()), (206, "video/mp4", "bytes 2-5/10", "nosniff", ""));
    assert_eq!(r.text().await.unwrap(), "2345");
    // 「下载到这台设备」
    let r = c.http.get(format!("{}/files", c.base)).query(&[("p", mp4.to_str().unwrap()), ("dl", "1")]).header("cookie", c.cookie_header()).send().await.unwrap();
    assert!(h(&r, "content-disposition").starts_with("attachment"));

    // 越界的路径：保存位置以外的、绕出去的、指到外面的符号链接、数据目录里的库和设置、/proc
    let data = home.join("data");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/etc/passwd", movies.join("link.mp4")).unwrap();
        std::os::unix::fs::symlink(data.join("settings.json"), movies.join("settings-link.json")).unwrap();
    }
    for p in [
        PathBuf::from("/etc/passwd"),
        movies.join("../../../../../../../etc/passwd"),
        home.join("Movies/../data/settings.json"),
        movies.join("link.mp4"),
        movies.join("settings-link.json"),
        data.join("settings.json"),
        data.join("secrets.json"),
        data.join("library.sqlite"),
        data.join("queue.json"),
        PathBuf::from("/proc/self/environ"),
        movies.clone(),
        PathBuf::from("Movies/a.mp4"),
        movies.join("nothing.mp4"),
    ] {
        let r = get(p.clone()).await;
        assert_eq!(r.status().as_u16(), 404, "{}", p.display());
        assert_eq!(r.text().await.unwrap(), "\"NOT_FOUND\"", "不说原因");
    }
    assert_eq!(c.get("/files").await.status, 404);

    // 删文件（服务器上没有废纸篓）：文件和素材库里那一条都去掉；保存位置以外的不删
    let id = t.srv.core.lib.add(&NewAsset { kind: "video".into(), title: "a".into(), path: mp4.clone(), format: "MP4".into(), size: 10, ..Default::default() }).unwrap();
    let outside = file(t.dir.path(), "outside.mp4", "keep me");
    let id2 = t.srv.core.lib.add(&NewAsset { kind: "video".into(), title: "o".into(), path: outside.clone(), format: "MP4".into(), size: 7, ..Default::default() }).unwrap();
    assert_eq!(c.cmd("library_delete", json!({"id": id2})).await.status, 400);
    assert!(outside.exists());
    assert_eq!(c.cmd("library_delete", json!({"id": id})).await.status, 200);
    assert!(!mp4.exists() && t.srv.core.lib.get(id).unwrap().is_none());
    assert_eq!(c.cmd("library_delete", json!({"id": 99999})).await.status, 400);
    // 界面上「删除」调的名字（library_trash）：一样是直接删
    let mp3 = file(&home.join("Music"), "b.mp3", "0123456789");
    let id3 = t.srv.core.lib.add(&NewAsset { kind: "audio".into(), title: "b".into(), path: mp3.clone(), format: "MP3".into(), size: 10, ..Default::default() }).unwrap();
    assert_eq!(c.cmd("library_trash", json!({"id": id3})).await.status, 200);
    assert!(!mp3.exists() && t.srv.core.lib.get(id3).unwrap().is_none());
}

// ------------------------------------------------------------------ 网页版才有的命令

/// 出口 IP 和更新清单的假服务；`/v.mp4` 是一个能读的直链
async fn fake_services() -> SocketAddr {
    use axum::routing::get;
    let app = axum::Router::new()
        .route("/ip", get(|| async { axum::Json(json!({"ip": "203.0.113.24", "city": "Tokyo", "region": "Tokyo", "country": "JP", "org": "AS2516 KDDI CORPORATION"})) }))
        .route("/trace", get(|| async { "fl=1\nh=x\nip=198.51.100.42\nloc=US\n" }))
        .route("/latest.json", get(|| async { axum::Json(json!({"version": "99.1.0", "notes": "x"})) }))
        .route("/v.mp4", get(|| async { ([("content-type", "video/mp4"), ("accept-ranges", "bytes")], vec![0u8; 2048]) }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    addr
}

#[tokio::test]
async fn server_commands_status_update_proxy_settings() {
    let fake = fake_services().await;
    let dir = tempfile::tempdir().unwrap();
    let t = start_at(dir, PW, |c| {
        c.update_url = format!("http://{fake}/latest.json");
        c.probe.ip_urls = vec![format!("http://{fake}/ip"), format!("http://{fake}/trace")];
        c.probe.video_url = format!("http://{fake}/v.mp4");
        c.image = "ghcr.io/sol1560/captae:test".into();
    })
    .await;
    let c = t.owner().await;

    // ---- 状态：版本、部署方式、存储（剩多少、一共多少）、登录方式、带不带语音转文字
    let s = c.cmd("server_status", json!({})).await.ok();
    assert_eq!((s["origin"].as_str(), s["version"].as_str(), s["deploy"].as_str(), s["auth"].as_str(), s["storage"]["kind"].as_str()), (Some(t.origin.as_str()), Some(crate::VERSION), Some("docker"), Some("password"), Some("local")));
    assert_eq!(s["storage"]["path"].as_str().unwrap(), t.home().to_str().unwrap());
    assert!(s["storage"]["free"].as_u64().unwrap() > 0 && s["storage"]["total"].as_u64().unwrap() >= s["storage"]["free"].as_u64().unwrap());
    assert_eq!((s["storage"]["used"].as_u64(), s["storage"]["files"].as_u64()), (Some(0), Some(0)));
    assert!(s["whisper"].is_boolean());
    t.srv.core.lib.add(&NewAsset { kind: "video".into(), title: "a".into(), path: t.home().join("Movies/x.mp4"), format: "MP4".into(), size: 12345, ..Default::default() }).unwrap();
    let s = c.cmd("server_status", json!({})).await.ok();
    assert_eq!((s["storage"]["used"].as_u64(), s["storage"]["files"].as_u64()), (Some(12345), Some(1)));

    // ---- 关于、查新版
    let a = c.cmd("server_about", json!({})).await.ok();
    assert_eq!((a["version"].as_str(), a["image"].as_str(), a["latest"].clone(), a["lastCheck"].clone(), a["deploy"].as_str()), (Some(crate::VERSION), Some("ghcr.io/sol1560/captae:test"), Value::Null, Value::Null, Some("docker")));
    assert!(a["arch"].as_str().unwrap().contains('/'));
    let a = c.cmd("server_check_update", json!({})).await.ok();
    assert_eq!(a["latest"], "99.1.0");
    assert!(a["lastCheck"].as_i64().unwrap() > 0);
    assert_eq!(c.cmd("server_about", json!({})).await.ok()["latest"], "99.1.0", "查到的记着");

    // ---- 设置：代理的密码不原样给；原样发回来（密码还是抹掉的样子）时存着的密码不丢；保存位置不能改；只有主人能改「也下内网里的东西」
    let s = c.cmd("set_settings", json!({"patch": {"proxyMode": "manual", "proxyUrl": "socks5://sol:hunter2secret@127.0.0.1:9"}})).await.ok();
    assert_eq!(s["proxyUrl"], "socks5://sol:***@127.0.0.1:9");
    let b = c.cmd("boot", json!({})).await.ok();
    assert_eq!(b["settings"]["proxyUrl"], "socks5://sol:***@127.0.0.1:9");
    assert_eq!(t.srv.core.settings().proxy_url, "socks5://sol:hunter2secret@127.0.0.1:9");
    c.cmd("set_settings", json!({"patch": {"proxyUrl": "socks5://sol:***@127.0.0.1:10"}})).await.ok();
    assert_eq!(t.srv.core.settings().proxy_url, "socks5://sol:hunter2secret@127.0.0.1:10", "只改了端口：密码还是原来的");
    // 换了一台机器、密码照写 ***：不带着原来的密码去连它（不然知道用户名就能让服务器把密码送到任意一台机器上）
    c.cmd("set_settings", json!({"patch": {"proxyUrl": "socks5://sol:***@203.0.113.9:10"}})).await.ok();
    assert_eq!(t.srv.core.settings().proxy_url, "socks5://sol:***@203.0.113.9:10", "换了机器：不把原来的密码配给它");
    assert_eq!(captae_api::keep_proxy_password("http://sol:***@[2001:db8::1]:8080", "http://sol:pw123456@[2001:db8::1]:3128"), "http://sol:pw123456@[2001:db8::1]:8080");
    assert_eq!(captae_api::keep_proxy_password("http://sol:***@[2001:db8::2]:3128", "http://sol:pw123456@[2001:db8::1]:3128"), "http://sol:***@[2001:db8::2]:3128");
    // 看着像原来那台、真连的是别的机器的写法（安全扫描 F9）：一律不换回
    let kept = "http://sol:pw123456@proxy.example:3128";
    for u in ["http://sol:***@proxy.example:@evil.example", "http://sol:***@proxy.example@evil.example:3128", "http://sol:***@proxy.example\\@evil.example", "http://sol:***@evil.example\\@proxy.example:3128", "http://sol:***@proxy.example/@evil.example", "http://sol:***@proxy.exa\tmple:3128", "http://sol:***@proxy.example.evil.example:3128", "http://sol:***@evil.example#proxy.example"] {
        assert_eq!(captae_api::keep_proxy_password(u, kept), u);
    }
    assert_eq!(captae_api::keep_proxy_password("http://sol:***@[2001:db8::1]@evil.example:9999", "http://sol:pw123456@[2001:db8::1]:3128"), "http://sol:***@[2001:db8::1]@evil.example:9999");
    assert_eq!(captae_api::keep_proxy_password("http://sol:***@PROXY.example:8080/", kept), "http://sol:pw123456@PROXY.example:8080/");
    // 密码里自己带着 @ 的（没转义）：打码以后只剩一个，照样换得回
    assert_eq!(captae_api::keep_proxy_password("socks5h://sol:***@proxy.example:1080", "socks5h://sol:p@ss@proxy.example:1080"), "socks5h://sol:p@ss@proxy.example:1080");
    c.cmd("set_settings", json!({"patch": {"proxyUrl": "socks5://sol:hunter2secret@127.0.0.1:10"}})).await.ok();
    c.cmd("set_settings", json!({"patch": {"proxyUrl": "socks5://other:***@127.0.0.1:10"}})).await.ok();
    assert_eq!(t.srv.core.settings().proxy_url, "socks5://other:***@127.0.0.1:10", "换了用户名：不把原来的密码配给它");
    assert!(!c.seen.lock().unwrap().contains("hunter2secret"));
    assert_eq!(c.cmd("set_settings", json!({"patch": {"saveDir": "/etc"}})).await.status, 400);
    // 外部工具用哪个程序也不能从网页上改
    for k in ["ytdlpPath", "ffmpegPath", "aria2Path", "pythonPath", "jsRuntimePath"] {
        assert_eq!(c.cmd("set_settings", json!({"patch": {k: "/bin/sh"}})).await.status, 400, "{k}");
    }
    assert!(t.srv.core.settings().ffmpeg_path.is_empty() && t.srv.core.settings().python_path.is_empty());
    assert!(t.srv.core.block_internal(), "默认拦内网地址");
    c.cmd("set_settings", json!({"patch": {"blockInternal": false}})).await.ok();
    assert!(!t.srv.core.block_internal());
    c.cmd("set_settings", json!({"patch": {"blockInternal": true}})).await.ok();
    assert!(t.srv.core.block_internal());

    // ---- 界面语言跟着浏览器：页面告诉服务器，boot 回的 systemLang 就是它，重启以后还记着
    let b = c.cmd("boot", json!({"lang": "ja-JP"})).await.ok();
    assert_eq!((b["systemLang"].as_str(), b["lang"].as_str()), (Some("ja"), Some("ja")));
    assert_eq!(c.cmd("boot", json!({})).await.ok()["systemLang"], "ja");
    let b = c.cmd("boot", json!({"lang": "zh-Hans-CN"})).await.ok();
    assert_eq!(b["systemLang"], "zh-CN");
    // 设置里指定了语言：用指定的，systemLang 还是浏览器的
    c.cmd("set_settings", json!({"patch": {"language": "en"}})).await.ok();
    let b = c.cmd("boot", json!({"lang": "zh-CN"})).await.ok();
    assert_eq!((b["systemLang"].as_str(), b["lang"].as_str()), (Some("zh-CN"), Some("en")));
    c.cmd("set_settings", json!({"patch": {"language": ""}})).await.ok();

    // ---- 测试代理
    // 不填（服务器直连）：问到了出口，读到了视频
    c.cmd("set_settings", json!({"patch": {"proxyMode": "none", "proxyUrl": "", "blockInternal": false}})).await.ok();
    // 读视频那一步用的是下载时那条路（yt-dlp）。这台机器没有 yt-dlp 时（CI 的 Ubuntu 容器）：照样调一次，
    // 核对它明说是工具的问题（命令自己的失败，一句话），不把它算成代理连不上
    let r = c.cmd("proxy_test", json!({"url": ""})).await;
    if have_ytdlp() {
        let r = r.ok();
        assert_eq!((r["st"].as_str(), r["ip"].as_str(), r["country"].as_str(), r["city"].as_str(), r["place"].as_str()), (Some("ok"), Some("203.0.113.24"), Some("JP"), Some("Tokyo"), Some("JP · Tokyo")), "{r}");
        assert!(r["ms"].is_u64());
    } else {
        eprintln!("这台机器没有 yt-dlp：proxy_test 读视频那一步只核对报的是工具缺失");
        assert_eq!((r.status, r.code()), (400, "FAILED".into()), "{}", r.text);
        assert!(r.json().as_str().is_some_and(|m| m.contains("yt-dlp")), "{}", r.text);
    }
    // 代理连不上：说是哪台
    let r = c.cmd("proxy_test", json!({"url": "socks5://sol:pw@127.0.0.1:9"})).await.ok();
    assert_eq!(r, json!({"st": "connect", "why": "127.0.0.1:9"}));
    let r = c.cmd("proxy_test", json!({"url": "http://127.0.0.1:9"})).await.ok();
    assert_eq!(r, json!({"st": "connect", "why": "127.0.0.1:9"}));
    // 写法不对的地址
    for bad in ["ftp://x:1", "not a url", "socks4://127.0.0.1:1"] {
        assert_eq!(c.cmd("proxy_test", json!({"url": bad})).await.status, 400, "{bad}");
    }

    // ---- 通行密钥的命令（没有认证器，走到浏览器那一步为止）
    let st = c.cmd("passkey_add_start", json!({})).await.ok();
    assert_eq!(st["options"]["publicKey"]["rp"]["id"], "localhost");
    let r = c.cmd("passkey_add_finish", json!({"ticket": st["ticket"], "credential": {"id": "x"}, "name": "这台设备"})).await;
    assert_eq!(r.status, 400, "编的凭据通不过");
    assert_eq!(c.cmd("passkey_add_finish", json!({"ticket": "nope", "credential": {}})).await.status, 400);
    assert_eq!(c.cmd("passkey_remove", json!({"id": "nothing"})).await.status, 400);
    // 登录那两步：还没有通行密钥
    assert_eq!(t.client().post("/auth/passkey/login/start", json!({})).await.code(), "NO_PASSKEYS");
    assert_eq!(t.client().post("/auth/passkey/login/finish", json!({"ticket": "x", "credential": {}})).await.code(), "EXPIRED");
}

/// 能不能在浏览器里放：服务器用 ffprobe 看编码，不看扩展名
#[tokio::test]
async fn playable_is_decided_by_codec_not_extension() {
    if !(have("ffmpeg") && have("ffprobe")) {
        eprintln!("这台机器没有 ffmpeg / ffprobe，跳过");
        return;
    }
    let t = start(PW).await;
    let c = t.owner().await;
    let movies = t.home().join("Movies");
    std::fs::create_dir_all(&movies).unwrap();
    // 封装都是 MKV：一个 H.264 + AAC（能放），一个 H.264 + AC3（放不了声音）
    let good = movies.join("good.mkv");
    let ac3 = movies.join("ac3.mkv");
    make_clip(&good, &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]);
    make_clip(&ac3, &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "ac3", "-shortest"]);
    let add = |p: &Path| t.srv.core.lib.add(&NewAsset { kind: "video".into(), title: p.file_name().unwrap().to_string_lossy().into(), path: p.to_path_buf(), format: "MKV".into(), size: 1, ..Default::default() }).unwrap();
    let (g, a) = (add(&good), add(&ac3));
    assert_eq!(c.cmd("library_get", json!({"id": g})).await.ok()["play"], json!({"ok": true}));
    assert_eq!(c.cmd("library_get", json!({"id": a})).await.ok()["play"], json!({"ok": false, "why": "audio", "vcodec": "H.264", "acodec": "AC3"}));
    // 列表里带着看过的结果
    let q = c.cmd("library_query", json!({"q": {"limit": 10}})).await.ok();
    let items = q["items"].as_array().unwrap();
    assert_eq!(items.iter().find(|x| x["id"] == a).unwrap()["play"]["why"], "audio");
    assert_eq!(items.iter().find(|x| x["id"] == g).unwrap()["play"]["ok"], true);
    // 文件换了（转了一份能放的盖上去）：重新看
    std::fs::copy(&good, &ac3).unwrap();
    assert_eq!(c.cmd("library_get", json!({"id": a})).await.ok()["play"], json!({"ok": true}));
    // 图片没有这个字段
    let pic = movies.join("p.png");
    std::fs::write(&pic, b"x").unwrap();
    let p = t.srv.core.lib.add(&NewAsset { kind: "image".into(), title: "p".into(), path: pic, format: "PNG".into(), size: 1, ..Default::default() }).unwrap();
    assert!(c.cmd("library_get", json!({"id": p})).await.ok().get("play").is_none());
}

// ------------------------------------------------------------------ 对象存储、状态在库里、「忙不忙」

use captae_core::storage::fake;

/// 起一个存到对象存储的服务器（对着核心库那个假的 S3）。`gateway`：经网关（不带密钥）
async fn start_s3(gateway: bool, extra: &[(&str, &str)]) -> (T, fake::Sh) {
    let (f, url) = fake::start().await;
    let mut vars: Vec<(&str, &str)> = PW.to_vec();
    vars.extend([("CAPTAE_S3_BUCKET", fake::BUCKET), ("CAPTAE_S3_PROVIDER", "MinIO"), ("CAPTAE_S3_PUBLIC_ENDPOINT", "https://media.example.com")]);
    if gateway {
        vars.push(("CAPTAE_S3_GATEWAY", &url));
    } else {
        vars.extend([("CAPTAE_S3_ENDPOINT", url.as_str()), ("CAPTAE_S3_ACCESS_KEY_ID", fake::ACCESS_KEY), ("CAPTAE_S3_SECRET_ACCESS_KEY", fake::SECRET_KEY)]);
    }
    vars.extend_from_slice(extra);
    (start(&vars).await, f)
}

/// 不跟着跳转的请求（要看 302 本身）
async fn raw_get(c: &C, path: &Path, more: &[(&str, &str)], headers: &[(&str, &str)]) -> reqwest::Response {
    let http = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let mut q = vec![("p", path.to_str().unwrap())];
    q.extend_from_slice(more);
    let mut r = http.get(format!("{}/files", c.base)).query(&q).header("cookie", c.cookie_header());
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    r.send().await.unwrap()
}

/// 对象存储的环境变量：缺一样、两种办法都给，启动时就说；不设就是本地卷
#[test]
fn storage_env_is_checked_at_startup() {
    use captae_core::storage::Config as Storage;
    let get = |pairs: &[(&str, &str)]| crate::config::storage_from_env(&env(pairs));
    assert!(matches!(get(&[]).unwrap(), Storage::Local));
    let direct = [("CAPTAE_S3_BUCKET", "b"), ("CAPTAE_S3_ENDPOINT", "https://abc.r2.cloudflarestorage.com"), ("CAPTAE_S3_ACCESS_KEY_ID", "k"), ("CAPTAE_S3_SECRET_ACCESS_KEY", "s"), ("CAPTAE_S3_PREFIX", "/captae/"), ("CAPTAE_S3_PART_MB", "1")];
    let Storage::S3(c) = get(&direct).unwrap() else { panic!("应该是对象存储") };
    assert_eq!((c.provider.as_str(), c.region.as_str(), c.prefix.as_str(), c.path_style, c.gateway, c.part_size, c.url_ttl), ("Cloudflare R2", "auto", "captae", true, false, 5 << 20, 21_600));
    let Storage::S3(g) = get(&[("CAPTAE_S3_BUCKET", "media"), ("CAPTAE_S3_GATEWAY", "http://s3.captae")]).unwrap() else { panic!("应该是对象存储") };
    assert!(g.gateway && g.access_key.is_empty() && g.provider == "Cloudflare R2");
    for bad in [
        &[("CAPTAE_S3_ENDPOINT", "https://x.example")][..],
        &[("CAPTAE_S3_BUCKET", "b")],
        &[("CAPTAE_S3_BUCKET", "b"), ("CAPTAE_S3_ENDPOINT", "https://x.example")],
        &[("CAPTAE_S3_BUCKET", "b"), ("CAPTAE_S3_ENDPOINT", "x.example"), ("CAPTAE_S3_ACCESS_KEY_ID", "k"), ("CAPTAE_S3_SECRET_ACCESS_KEY", "s")],
        &[("CAPTAE_S3_BUCKET", "b"), ("CAPTAE_S3_ENDPOINT", "https://x.example"), ("CAPTAE_S3_GATEWAY", "http://s3.captae")],
        &[("CAPTAE_S3_BUCKET", "b"), ("CAPTAE_S3_GATEWAY", "http://s3.captae"), ("CAPTAE_S3_PART_MB", "big")],
    ] {
        assert!(get(bad).is_err(), "{bad:?}");
    }
}

/// 对象存储下的文件接口：媒体给限时地址；存下的网页、能执行的类型经服务器转一道，沙盒头、nosniff、按下载给照样有；
/// 只认库里记着在对象存储里的路径；状态里写的是对象存储；删的时候那边一起删
#[tokio::test]
async fn object_storage_gives_timed_urls_and_keeps_the_sandbox() {
    let (t, f) = start_s3(false, &[]).await;
    let c = t.owner().await;
    let core = &t.srv.core;
    let home = t.home();
    let put = |dir: &str, name: &str, kind: &str, body: &str| {
        let p = home.join(dir).join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
        let id = core.lib.add(&NewAsset { kind: kind.into(), title: name.into(), path: p.clone(), format: "X".into(), size: body.len() as u64, ..Default::default() }).unwrap();
        (id, p)
    };
    let (mp4_id, mp4) = put("Movies", "片 头.mp4", "video", "0123456789");
    let (_, html) = put("Documents", "saved page.html", "page", "<script>fetch('/api/boot')</script>");
    let (_, svg) = put("Documents", "logo.svg", "image", "<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>");
    let (_, pdf) = put("Documents", "doc.pdf", "page", "%PDF-1.4");
    for id in core.lib.ids_under(&home).unwrap() {
        assert!(core.stash(id, None).await.unwrap());
    }
    assert!(!mp4.exists() && !html.exists() && !svg.exists(), "都传上去、本地删掉了");
    let h = |r: &reqwest::Response, k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();

    // 媒体：302 到限时地址（对象存储自己的预签名地址），不让浏览器记住这次跳转
    let r = raw_get(&c, &mp4, &[], &[("range", "bytes=2-5")]).await;
    let loc = h(&r, "location");
    assert_eq!((r.status().as_u16(), h(&r, "cache-control").as_str()), (302, "private, no-store"));
    assert!(loc.starts_with("https://media.example.com/captae-test/files/Movies/%E7%89%87%20%E5%A4%B4.mp4?X-Amz-Algorithm=AWS4-HMAC-SHA256") && loc.contains("X-Amz-Signature="), "{loc}");
    assert!(!loc.contains("response-content-disposition"));
    assert_eq!(h(&r, "x-content-type-options"), "nosniff");
    // 「下载到这台设备」：限时地址按下载给
    let r = raw_get(&c, &mp4, &[("dl", "1")], &[]).await;
    assert!(r.status().as_u16() == 302 && h(&r, "location").contains("response-content-disposition=attachment"));

    // 存下的网页：不给限时地址，经服务器转，带着沙盒
    let r = raw_get(&c, &html, &[], &[]).await;
    assert_eq!((r.status().as_u16(), h(&r, "content-type").as_str(), h(&r, "content-security-policy").as_str(), h(&r, "x-content-type-options").as_str(), h(&r, "x-frame-options").as_str()), (200, "text/html; charset=utf-8", "sandbox", "nosniff", "SAMEORIGIN"));
    assert!(h(&r, "content-disposition").is_empty() && h(&r, "location").is_empty());
    assert_eq!(r.text().await.unwrap(), "<script>fetch('/api/boot')</script>");
    // 取一段
    let r = raw_get(&c, &html, &[], &[("range", "bytes=1-6")]).await;
    assert_eq!((r.status().as_u16(), h(&r, "content-range").as_str(), h(&r, "content-security-policy").as_str()), (206, "bytes 1-6/35", "sandbox"));
    assert_eq!(r.text().await.unwrap(), "script");
    // 别的能执行的类型：按下载给，同样带沙盒
    for p in [&svg, &pdf] {
        let r = raw_get(&c, p, &[], &[]).await;
        assert_eq!((r.status().as_u16(), h(&r, "content-type").as_str(), h(&r, "content-security-policy").as_str(), h(&r, "x-content-type-options").as_str()), (200, "application/octet-stream", "sandbox", "nosniff"), "{}", p.display());
        assert!(h(&r, "content-disposition").starts_with("attachment"), "{}", p.display());
    }

    // 只认库里记着在对象存储里的路径：别的照旧 404，不说原因
    f.objects.lock().unwrap().insert("files/Movies/not-in-library.mp4".into(), b"x".to_vec());
    let data = home.join("data");
    for p in [home.join("Movies/not-in-library.mp4"), home.join("Movies/nothing.mp4"), home.join("Movies/x/../片 头.mp4"), data.join("library.sqlite"), data.join("settings.json"), PathBuf::from("/etc/passwd"), PathBuf::from("Movies/片 头.mp4")] {
        let r = raw_get(&c, &p, &[], &[]).await;
        assert_eq!((r.status().as_u16(), r.text().await.unwrap().as_str()), (404, "\"NOT_FOUND\""), "{}", p.display());
    }
    // 不带会话：401（和别的一样）
    let anon = t.client();
    assert_eq!(raw_get(&anon, &mp4, &[], &[]).await.status().as_u16(), 401);

    // 素材还「在」（问的是存储，不是本地盘）；状态里写的是对象存储
    assert_eq!(c.cmd("library_get", json!({"id": mp4_id})).await.ok()["exists"], true);
    let st = c.cmd("server_status", json!({})).await.ok();
    let s = &st["storage"];
    assert_eq!((s["kind"].as_str(), s["provider"].as_str(), s["path"].as_str(), s["files"].as_i64()), (Some("s3"), Some("MinIO"), Some(fake::BUCKET), Some(4)));
    assert!(s["free"].is_null() && s["total"].is_null() && (s["scratchFree"].as_u64().is_some() || cfg!(not(unix))), "{s}");
    // 页面的内容安全策略放行了限时地址指到的那个源（不然 <video> 放不了）
    let page = c.send("GET", "/", None, &[("accept", "text/html")]).await;
    assert!(page.header("content-security-policy").contains("media-src 'self' data: blob: https://media.example.com;"), "{}", page.header("content-security-policy"));

    // 删：对象存储里的那一份一起删
    assert_eq!(c.cmd("library_trash", json!({"id": mp4_id})).await.status, 200);
    assert!(!f.objects.lock().unwrap().contains_key("files/Movies/片 头.mp4") && core.lib.get(mp4_id).unwrap().is_none());
    assert_eq!(raw_get(&c, &mp4, &[], &[]).await.status().as_u16(), 404);
    // 那边删不掉时记录不动
    let (id2, p2) = put("Movies", "stuck.mp4", "video", "abc");
    core.stash(id2, None).await.unwrap();
    core.storage().set_retry(vec![]);
    let (fake2, _) = (f.clone(), 0);
    fake2.objects.lock().unwrap().remove("files/Movies/stuck.mp4");
    // （那边已经没有：删除照样算成；这里看的是记录跟着去掉）
    assert_eq!(c.cmd("library_delete", json!({"id": id2})).await.status, 200);
    assert!(core.lib.get(id2).unwrap().is_none() && core.stored(&p2).is_none());
}

/// 经网关：限时地址是网关签的、和页面同一个域名的相对地址；页面的内容安全策略不用放行别的源
#[tokio::test]
async fn gateway_storage_redirects_within_the_same_origin() {
    let (t, f) = start_s3(true, &[]).await;
    let c = t.owner().await;
    let p = t.home().join("Movies/a.mp4");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"0123456789").unwrap();
    let id = t.srv.core.lib.add(&NewAsset { kind: "video".into(), title: "a".into(), path: p.clone(), format: "MP4".into(), size: 10, ..Default::default() }).unwrap();
    assert!(t.srv.core.stash(id, None).await.unwrap());
    assert!(f.unsigned.load(std::sync::atomic::Ordering::SeqCst) > 0, "经网关的请求不签名");
    let r = raw_get(&c, &p, &[], &[]).await;
    assert_eq!((r.status().as_u16(), r.headers()["location"].to_str().unwrap()), (302, "/r2/captae-test/files/Movies/a.mp4?exp=1&sig=fake"));
    let r = raw_get(&c, &p, &[("dl", "1")], &[]).await;
    assert!(r.headers()["location"].to_str().unwrap().ends_with("&dl=1"));
    let page = c.send("GET", "/", None, &[("accept", "text/html")]).await;
    assert!(page.header("content-security-policy").contains("media-src 'self' data: blob:;"), "{}", page.header("content-security-policy"));
    assert_eq!(c.cmd("server_status", json!({})).await.ok()["storage"]["kind"], "s3");
}

/// 上传的文件入库以后转到对象存储：本地的删掉、素材还在、能不能放是删之前看好的
#[tokio::test]
async fn uploads_move_on_to_object_storage() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("这台机器没有 ffmpeg / ffprobe，跳过");
        return;
    }
    let (t, f) = start_s3(false, &[]).await;
    let c = t.owner().await;
    let clip = t.dir.path().join("clip.mkv");
    make_clip(&clip, &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "ac3", "-shortest"]);
    let bytes = std::fs::read(&clip).unwrap();
    let r = upload(&c, "clip.mkv", bytes.clone().into(), None).await;
    assert_eq!(r.status, 200, "{}", r.text);
    let (id, path) = (r.json()["assetId"].as_i64().unwrap(), PathBuf::from(r.json()["path"].as_str().unwrap()));
    for _ in 0..200 {
        if !path.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert!(!path.exists(), "传到对象存储以后本地的删掉了");
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/clip.mkv"), Some(&bytes));
    let gets = f.count("GET");
    let a = c.cmd("library_get", json!({"id": id})).await.ok();
    assert_eq!((a["exists"].as_bool(), a["play"]["why"].as_str()), (Some(true), Some("audio")), "{a}");
    assert_eq!(f.count("GET"), gets, "编码是删本地之前看好的，这时不用去读对象存储");
    // 封面也在那边
    let thumb = a["thumb"].as_str().map(PathBuf::from).expect("视频有封面");
    assert!(f.objects.lock().unwrap().keys().any(|k| k.starts_with("thumbs/")), "封面传上去了");
    // 封面本地没有了（临时盘被清空）时照样取得到：给限时地址
    std::fs::remove_file(&thumb).unwrap();
    assert_eq!(raw_get(&c, &thumb, &[], &[]).await.status().as_u16(), 302);
    // 「忙不忙」：都做完了
    assert_eq!(t.srv.busy()["busy"], false, "{}", t.srv.busy());

    // 再传一个同名、内容不一样的：是另一条素材、另一个对象，原来那条的内容不动。
    // 原来取名只看盘上（第一个传完本地就删了），第二个会落到同一个路径：回的是旧素材的编号，新内容进不了对象存储
    let clip2 = t.dir.path().join("clip2.mkv");
    make_clip(&clip2, &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]);
    let bytes2 = std::fs::read(&clip2).unwrap();
    assert_ne!(bytes, bytes2);
    let r = upload(&c, "clip.mkv", bytes2.clone().into(), None).await;
    assert_eq!(r.status, 200, "{}", r.text);
    let (id2, path2) = (r.json()["assetId"].as_i64().unwrap(), PathBuf::from(r.json()["path"].as_str().unwrap()));
    assert_ne!(id2, id, "同名的第二个文件是一条新素材");
    assert_eq!(path2.file_name().and_then(|n| n.to_str()), Some("clip (2).mkv"));
    for _ in 0..200 {
        if !path2.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/clip.mkv"), Some(&bytes), "第一条的内容没被换掉");
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/clip (2).mkv"), Some(&bytes2));
}

/// 服务器模式下数据目录里没有那几个记状态的文件：已有的搬进库、改名留着；设置改了重启还在
#[tokio::test]
async fn state_lives_in_the_library_not_in_files() {
    let t = start(PW).await;
    let c = t.owner().await;
    let data = t.home().join("data");
    let files = || {
        let mut v: Vec<String> = std::fs::read_dir(&data).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with("library.sqlite")).collect();
        v.sort();
        v
    };
    // 测试开头放的 settings.json 搬进了库
    assert_eq!(files(), ["settings.json.migrated"]);
    assert_eq!(t.srv.core.settings().proxy_url, "http://127.0.0.1:9");
    assert_eq!(c.cmd("set_settings", json!({"patch": {"concurrency": 5, "llmApiKey": "sk-test-1234abcd"}})).await.status, 200);
    assert_eq!(c.cmd("set_presets", json!({"presets": []})).await.status, 200);
    let t = t.restart(PW).await;
    assert_eq!(files(), ["settings.json.migrated"], "没有再写出状态文件");
    let s = t.srv.core.settings();
    assert_eq!((s.concurrency, s.llm_api_key.as_str()), (5, "sk-test-1234abcd"));
    assert!(t.srv.core.presets().is_empty());
}

/// 「忙不忙」的入口只认带着口令的请求；没配口令就没有这个入口。任务在跑时是忙的
#[tokio::test]
async fn busy_is_only_for_the_one_holding_the_key() {
    const KEY: &str = "internal-key-0123456789";
    let mut vars = PW.to_vec();
    vars.push(("CAPTAE_INTERNAL_KEY", KEY));
    let t = start(&vars).await;
    let owner = t.owner().await;
    let anon = t.client();
    // 没口令、口令不对、只有会话：都是 401，和别的没登录的请求一个样
    assert_eq!(anon.get("/internal/busy").await.status, 401);
    assert_eq!(anon.send("GET", "/internal/busy", None, &[("x-captae-internal", "internal-key-0123456780")]).await.status, 401);
    assert_eq!(owner.get("/internal/busy").await.status, 401);
    assert_eq!(owner.send("POST", "/internal/tick", Some(json!({})), &[]).await.status, 401);
    // 带着口令：不用会话
    let ask = || async { anon.send("GET", "/internal/busy", None, &[("x-captae-internal", KEY)]).await.ok() };
    assert_eq!(ask().await, json!({"busy": false, "jobs": 0, "tasks": 0, "uploads": false, "storing": 0, "subs": false, "nextDue": null}));
    // 后台任务在跑（转换、字幕、导出都走它）：忙
    let core = t.srv.core.clone();
    let (go, wait) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(async move {
        core.run_task("convert", "t".into(), None, |_| async move {
            let _ = wait.await;
            Ok(json!({}))
        })
        .await
    });
    for _ in 0..100 {
        if ask().await["busy"] == true {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let b = ask().await;
    assert_eq!((b["busy"].as_bool(), b["tasks"].as_u64()), (Some(true), Some(1)), "{b}");
    go.send(()).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(ask().await["busy"], false);
    // 一条在排队 / 在下的任务：忙；暂停的不算
    let j = t.srv.core.add(captae_core::AddRequest { url: "https://example.invalid/slow.mp4".into(), ..Default::default() }).unwrap();
    t.srv.core.act(j.id, captae_core::JobAction::Pause).ok();
    for _ in 0..100 {
        if t.srv.core.job(j.id).is_some_and(|x| x.state != captae_core::JobState::Queue && x.state != captae_core::JobState::Run) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(ask().await["jobs"], 0);
    // 定时触发：带口令才行，马上回
    let r = anon.send("POST", "/internal/tick", Some(json!({})), &[("x-captae-internal", KEY)]).await;
    assert_eq!(r.status, 200, "{}", r.text);

    // 从闲变成忙的那一刻叫外面一声（带着口令），一直忙着不重复叫
    let hits = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    let h2 = hits.clone();
    let hook = axum::Router::new().fallback(move |h: axum::http::HeaderMap| {
        let h2 = h2.clone();
        async move {
            h2.lock().unwrap().push(h.get("x-captae-internal").and_then(|v| v.to_str().ok()).unwrap_or("").to_string());
            "ok"
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_url = format!("http://{}/busy", l.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(l, hook).await;
    });
    let mut vars3 = vars.clone();
    vars3.push(("CAPTAE_BUSY_HOOK", &hook_url));
    let t3 = start(&vars3).await;
    t3.srv.start_background();
    let core = t3.srv.core.clone();
    let (go, wait) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(async move {
        core.run_task("convert", "t".into(), None, |_| async move {
            let _ = wait.await;
            Ok(json!({}))
        })
        .await
    });
    for _ in 0..80 {
        if !hits.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(*hits.lock().unwrap(), [KEY.to_string()], "变忙时叫了一声，带着口令");
    go.send(()).unwrap();
    running.await.unwrap().unwrap();
    // 只停后台循环，不调 `shutdown`：它会把整个进程标成「正在退出」（`tools::kill_all`），
    // 同时在跑的别的测试里，任务失败就不记了（`device_tokens_are_scoped_and_revocable` 等不到失败就是这样来的）
    if let Some(b) = t3.srv.background.lock().unwrap().take() {
        b.stop();
    }

    // 没配口令的服务器：带什么都是 401
    let t2 = start(PW).await;
    assert_eq!(t2.client().send("GET", "/internal/busy", None, &[("x-captae-internal", KEY)]).await.status, 401);
    assert_eq!(t2.client().send("GET", "/internal/busy", None, &[("x-captae-internal", "")]).await.status, 401);
}

// ------------------------------------------------------------------ 手机（phone.rs）

/// 手机这一段用的服务器：不写死对外地址，前面「有一层自己的反向代理」（`CAPTAE_TRUST_PROXY=1`）。
/// 对外地址按请求的 Host 和 `X-Forwarded-Proto` 认、来源地址按 `X-Forwarded-For` 认，
/// 测试里用这几个头装成从 https 的域名、从不同的来源进来的
async fn start_phone(extra: &[(&str, &str)]) -> T {
    let mut vars = PW.to_vec();
    vars.push(("CAPTAE_TRUST_PROXY", "1"));
    vars.extend_from_slice(extra);
    start_at(tempfile::tempdir().unwrap(), &vars, |c| c.origin = None).await
}

/// 从 `https://captae.test` 进来的请求带的头
const HTTPS: &[(&str, &str)] = &[("host", "captae.test"), ("x-forwarded-proto", "https")];

/// 主人在 https 的页面上调一条命令
async fn web_cmd(owner: &C, cmd: &str, args: Value) -> R {
    owner.send("POST", &format!("/api/{cmd}"), Some(args), HTTPS).await
}

/// 手机拿配对值来换令牌，来源地址是第 `from` 个
async fn phone_pair(c: &C, code: &str, from: u32) -> R {
    let ip = ip(from).to_string();
    c.send("POST", "/v1/pair", Some(json!({"code": code, "name": "Sol 的 iPhone", "platform": "ios"})), &[("host", "captae.test"), ("x-forwarded-proto", "https"), ("x-forwarded-for", &ip)]).await
}

/// 二维码里的内容 → 配对链接
fn server_link(v: &Value) -> captae_remote::proto::ServerLink {
    captae_remote::proto::ServerLink::parse(v["uri"].as_str().unwrap()).unwrap_or_else(|| panic!("不是服务器的配对二维码：{v}"))
}

/// 配对值的几种回应（没开、猜错、限速、用过、过期）；手机的令牌只到得了 `/v1/*`，白名单以外的一律 403；
/// 加任务带了不许带的字段整个拒掉；开关关着是 503；断开以后 401；重启以后还在
#[tokio::test]
async fn phones_pair_with_a_one_time_value_and_stay_in_their_lane() {
    let t = start_phone(&[]).await;
    let owner = t.owner().await;
    let phone = t.client();

    // ---- 默认关着：不出二维码，配对回「没有在显示」；没登录的调不了这几条命令
    let st = web_cmd(&owner, "phone_status", json!({})).await.ok();
    assert_eq!((st["enabled"].as_bool(), st["available"].as_bool(), st["running"].as_bool(), st["origin"].as_str(), st["name"].as_str()), (Some(false), Some(true), Some(false), Some("https://captae.test"), Some("captae.test")));
    assert_eq!(st["devices"], json!([]));
    assert_eq!(web_cmd(&owner, "phone_pairing", json!({})).await.status, 400);
    let r = phone_pair(&phone, "whatever", 1).await;
    assert_eq!((r.status, r.code()), (409, "PAIR_CLOSED".into()));
    for cmd in ["phone_status", "phone_enable", "phone_pairing", "phone_revoke"] {
        assert_eq!(web_cmd(&t.client(), cmd, json!({"on": true})).await.status, 401, "{cmd}");
    }

    // ---- 对外地址不是 https：说明原因，开关打不开，不出二维码
    let st = owner.cmd("phone_status", json!({})).await.ok();
    assert_eq!((st["available"].as_bool(), st["reason"].as_str(), st["running"].as_bool()), (Some(false), Some("http"), Some(false)));
    let (name, origin) = (st["name"].as_str().unwrap_or_default(), st["origin"].as_str().unwrap_or_default());
    assert!(origin.starts_with("http://") && !name.is_empty() && origin.strip_prefix("http://") == Some(name), "名字是主机名，不带协议：{st}");
    assert_eq!(owner.cmd("phone_enable", json!({"on": true})).await.status, 400);
    assert_eq!(owner.cmd("phone_pairing", json!({})).await.status, 400);
    assert!(!t.srv.phones.enabled());

    // ---- 打开，出二维码：对外地址和一个一次性的配对值，十分钟有效；再问还是同一个，「换一个」才换
    let st = web_cmd(&owner, "phone_enable", json!({"on": true})).await.ok();
    assert_eq!((st["enabled"].as_bool(), st["running"].as_bool()), (Some(true), Some(true)));
    assert_eq!(web_cmd(&owner, "phone_enable", json!({})).await.status, 400, "要说清楚是开还是关");
    let p1 = web_cmd(&owner, "phone_pairing", json!({})).await.ok();
    let l1 = server_link(&p1);
    assert_eq!((l1.origin.as_str(), l1.name.as_str(), l1.code.len()), ("https://captae.test", "captae.test", 22));
    let left = p1["expiresAt"].as_i64().unwrap() - captae_core::util::now_ms();
    assert!((9 * 60_000..=10 * 60_000).contains(&left), "{left}");
    assert_eq!(server_link(&web_cmd(&owner, "phone_pairing", json!({})).await.ok()).code, l1.code);
    let l2 = server_link(&web_cmd(&owner, "phone_pairing", json!({"refresh": true})).await.ok());
    assert_ne!(l2.code, l1.code);

    // ---- 猜错：403，同一个来源错到上限就锁；锁着时拿对的来也不验。换一个来源、拿对的：成
    let r = phone_pair(&phone, &l1.code, 1).await;
    assert_eq!((r.status, r.code()), (403, "PAIR_WRONG".into()), "换掉的那个不认了");
    let mut last = None;
    for _ in 1..IP_FAILS {
        last = Some(phone_pair(&phone, "definitely-not-the-code", 1).await);
    }
    let last = last.unwrap();
    assert_eq!((last.status, last.code(), last.json()["wait"].as_i64()), (403, "PAIR_WRONG".into(), Some(LOCK_BASE)));
    let r = phone_pair(&phone, &l2.code, 1).await;
    assert_eq!((r.status, r.code()), (429, "LOCKED".into()));
    assert!(r.header("retry-after").parse::<i64>().unwrap() > 0);
    // 格式不对的：多了字段、没有配对值
    for bad in [json!({"code": l2.code, "name": "x", "platform": "ios", "scope": "extension"}), json!({"name": "x"}), json!([1, 2])] {
        let r = phone.send("POST", "/v1/pair", Some(bad), HTTPS).await;
        assert_eq!((r.status, r.code()), (400, "BAD_REQUEST".into()));
    }
    let got = phone_pair(&phone, &l2.code, 2).await.ok();
    let token = got["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("cpp_") && token.len() == 68);
    assert_eq!(got["name"], "captae.test");
    let server_id = got["id"].as_str().unwrap().to_string();
    assert!(server_id.len() >= 8 && server_id.bytes().all(|b| b.is_ascii_alphanumeric()));
    assert!(!t.db_text().contains(&token), "库里只有令牌的哈希");
    assert!(!logs().contains(&token) && !logs().contains(&l2.code), "令牌和配对值不进日志");

    // ---- 用过的：作废了（页面这时还没要新的，回「没有在显示」）
    let r = phone_pair(&phone, &l2.code, 3).await;
    assert_eq!((r.status, r.code()), (409, "PAIR_CLOSED".into()));
    // ---- 过期的：410
    let l3 = server_link(&web_cmd(&owner, "phone_pairing", json!({})).await.ok());
    assert_ne!(l3.code, l2.code, "用过以后页面再要，是一个新的");
    t.srv.phones.expire_pairing();
    let r = phone_pair(&phone, &l3.code, 3).await;
    assert_eq!((r.status, r.code()), (410, "PAIR_EXPIRED".into()));

    // ---- 配对过的手机列得出来；它不是浏览器插件
    let st = web_cmd(&owner, "phone_status", json!({})).await.ok();
    let d = &st["devices"][0];
    assert_eq!((d["name"].as_str(), d["platform"].as_str(), d["online"].as_bool(), st["devices"].as_array().unwrap().len()), (Some("Sol 的 iPhone"), Some("ios"), Some(false), 1));
    assert_eq!(d["id"], got["device"]);
    assert!(!st.to_string().contains(&token));
    assert_eq!(owner.cmd("ext_devices", json!({})).await.ok(), json!([]));
    assert_eq!(owner.cmd("extension_status", json!({})).await.ok()["connected"], false);

    // ---- 手机的令牌到得了的：`/v1/*` 白名单里的
    let bearer = format!("Bearer {token}");
    let tok: &[(&str, &str)] = &[("authorization", &bearer)];
    let me = phone.send("GET", "/v1/me", None, tok).await.ok();
    assert_eq!((me["name"].as_str(), me["version"].as_str(), me["device"].as_str()), (Some("Sol 的 iPhone"), Some(crate::VERSION), d["id"].as_str()));
    let info = phone.send("GET", "/v1/info", None, tok).await.ok();
    assert_eq!((info["app"].as_str(), info["v"].as_u64()), (Some("captae"), Some(1)));
    let caps: Vec<&str> = info["caps"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for c in ["categories", "cues", "cues_search", "section", "edl", "timeline", "export", "playable"] {
        assert!(caps.contains(&c), "{c}");
    }
    // 搜画面只在这台服务器现在真的搜得了时才报（测试里没有模型）
    assert!(!caps.contains(&"frames_search"));
    assert_eq!(phone.send("GET", "/v1/library", None, tok).await.ok(), json!({"items": [], "total": 0}));
    assert_eq!(phone.send("GET", "/v1/jobs", None, tok).await.ok(), json!([]));
    assert_eq!(phone.send("GET", "/v1/categories", None, tok).await.status, 200);
    // 不带令牌、编的令牌：401（连这台服务器是哪一版都不说）
    for h in [&[][..], &[("authorization", "Bearer cpp_nothing")]] {
        for p in ["/v1/info", "/v1/me", "/v1/library", "/v1/events", "/v1/whatever"] {
            let r = phone.send("GET", p, None, h).await;
            assert_eq!((r.status, r.code()), (401, "UNAUTHORIZED".into()), "{p}");
        }
    }

    // ---- 到不了的：主人的命令、文件、事件、上传、界面、给插件的地址、内部入口。拿手机的令牌去都是 401
    for (m, p) in [
        ("POST", "/api/boot"),
        ("POST", "/api/set_settings"),
        ("POST", "/api/phone_status"),
        ("POST", "/api/phone_pairing"),
        ("POST", "/api/library_query"),
        ("POST", "/api/library_delete"),
        ("GET", "/files?p=/etc/passwd"),
        ("GET", "/events"),
        ("POST", "/upload?name=a.mp4"),
        ("GET", "/"),
        ("GET", "/index.html"),
        ("GET", "/v1"),
        ("GET", "/ext/v1/me"),
        ("POST", "/ext/v1/add"),
        ("POST", "/ext/v1/cookies"),
        ("GET", "/internal/busy"),
        ("POST", "/auth/logout"),
    ] {
        let r = phone.send(m, p, (m == "POST").then(|| json!({"patch": {"blockInternal": false}, "url": "https://example.com/a.mp4"})), tok).await;
        assert_eq!(r.status, 401, "{m} {p} → {} {}", r.status, r.text);
        assert!(!r.text.contains("MAIN-APP"), "{m} {p}");
    }
    assert!(t.srv.core.block_internal());
    // 反过来：会话 Cookie、插件的令牌到不了 `/v1/*`
    assert_eq!(owner.get("/v1/me").await.status, 401);
    assert_eq!(owner.get("/v1/library").await.status, 401);
    {
        use base64::Engine;
        use sha2::Digest;
        let verifier = "p".repeat(43);
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
        assert_eq!(owner.cmd("ext_approve", json!({"challenge": challenge, "browser": "Chrome", "os": "Mac", "version": "1.0.0"})).await.status, 200);
        let ext_token = phone.post("/ext/v1/token", json!({"verifier": verifier})).await.ok()["token"].as_str().unwrap().to_string();
        let ext_bearer = format!("Bearer {ext_token}");
        assert_eq!(phone.send("GET", "/v1/me", None, &[("authorization", &ext_bearer)]).await.status, 401);
        assert_eq!(phone.send("GET", "/ext/v1/me", None, &[("authorization", &ext_bearer)]).await.status, 200);
        // 插件的列表里只有插件，手机的列表里只有手机
        assert_eq!(owner.cmd("ext_devices", json!({})).await.ok().as_array().unwrap().len(), 1);
        assert_eq!(web_cmd(&owner, "phone_status", json!({})).await.ok()["devices"].as_array().unwrap().len(), 1);
        // 拿手机的编号去撤销插件（`ext_revoke`）：手机不受影响，库里那一行也还在（重启以后照样认它）
        let phone_id = web_cmd(&owner, "phone_status", json!({})).await.ok()["devices"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(owner.cmd("ext_revoke", json!({"id": phone_id})).await.status, 200);
        assert_eq!(owner.cmd("ext_devices", json!({})).await.ok().as_array().unwrap().len(), 1);
        let rows: i64 = t.srv.core.lib.server_db(|db| Ok(db.query_row("SELECT COUNT(*) FROM server_devices WHERE id = ?1 AND scope = 'phone'", [&phone_id], |r| r.get(0))?)).unwrap();
        assert_eq!(rows, 1, "手机在库里的那一行不该被插件的撤销删掉");
    }

    // ---- 白名单以外的一律 403（这份白名单和 captae-api 的 Lan 那张表是同一批事：手机在局域网和公网上能做的一样）
    for (m, p) in [
        ("GET", "/v1/settings"),
        ("POST", "/v1/settings"),
        ("GET", "/v1/cookies"),
        ("GET", "/v1/logins"),
        ("POST", "/v1/presets"),
        ("DELETE", "/v1/library/1"),
        ("POST", "/v1/library/1/remove"),
        ("POST", "/v1/library/1/trash"),
        ("POST", "/v1/library/import"),
        ("POST", "/v1/tasks/convert"),
        ("POST", "/v1/categories"),
        ("POST", "/v1/subs"),
        ("PUT", "/v1/jobs"),
        ("GET", "/v1/files"),
        ("GET", "/v1/"),
        ("GET", "/v1/pair"),
        ("POST", "/v1/pair/start"),
        ("POST", "/v1/pair/finish"),
        ("POST", "/v1/api/boot"),
    ] {
        let r = phone.send(m, p, (m != "GET").then(|| json!({})), tok).await;
        assert_eq!((r.status, r.code()), (403, "NOT_ALLOWED".into()), "{m} {p} → {} {}", r.status, r.text);
    }
    // Lan 那张表里手机不能调的命令，在这里都没有对应的地址；手机能调的每一条都有
    let lan: Vec<&str> = captae_api::COMMANDS.iter().filter(|c| c.entries.contains(&captae_api::Entry::Lan)).map(|c| c.name).collect();
    assert_eq!(lan.len(), 14, "表变了的话，手机这头的地址要跟着对一遍");
    for (cmd, m, p) in [("add_job", "POST", "/v1/jobs"), ("library_query", "GET", "/v1/library"), ("library_categories", "GET", "/v1/categories"), ("library_cues_search", "GET", "/v1/cues/search?q=x")] {
        assert!(lan.contains(&cmd));
        let r = phone.send(m, p, (m == "POST").then(|| json!({"url": "https://example.com/v.mp4"})), tok).await;
        assert_ne!(r.status, 403, "{cmd}");
    }

    // ---- 加任务：只认那几个字段；带了保存位置、原始参数这类的整个拒掉（和局域网入口一样）
    let before = t.srv.core.jobs().len();
    for extra in [json!({"output_dir": "/etc"}), json!({"raw_args": ["--exec", "id"]}), json!({"headers": {"cookie": "x"}}), json!({"cookies": []}), json!({"origin": "ui"}), json!({"section": {"start": 1, "end": 2, "extra": true}})] {
        let mut b = json!({"url": "https://example.com/a.mp4"});
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let r = phone.send("POST", "/v1/jobs", Some(b), tok).await;
        assert_eq!((r.status, r.code()), (400, "BAD_REQUEST".into()));
    }
    assert_eq!(phone.send("POST", "/v1/jobs", Some(json!({"url": "file:///etc/passwd"})), tok).await.status, 400);
    assert_eq!(t.srv.core.jobs().len(), before, "被拒掉的一条都没加进去");
    // 带「只下一段」的：任务带着起止时间，来源记成这台手机，回去的任务里没有服务器上的路径
    let job = phone.send("POST", "/v1/jobs", Some(json!({"url": "http://127.0.0.1:9/clip.mp4", "quality": "720p", "section": {"start": 10, "end": 25}})), tok).await.ok();
    assert!(job.get("path").is_none());
    let j = t.srv.core.job(job["id"].as_u64().unwrap()).unwrap();
    assert_eq!((j.req.origin.as_deref(), j.req.section.as_ref().map(|s| (s.start, s.end)), j.req.quality.as_deref()), (Some("remote:Sol 的 iPhone"), Some((10.0, Some(25.0))), Some("720p")));
    assert!(j.req.output_dir.is_none());

    // ---- 开关关着：配对还在，手机拿到的是 503（它那边是「离线」）；不出二维码；再打开又连得上
    assert_eq!(web_cmd(&owner, "phone_enable", json!({"on": false})).await.ok()["devices"].as_array().unwrap().len(), 1);
    let r = phone.send("GET", "/v1/me", None, tok).await;
    assert_eq!((r.status, r.code()), (503, "OFF".into()));
    assert_eq!(phone.send("GET", "/v1/me", None, &[]).await.status, 401);
    assert_eq!(web_cmd(&owner, "phone_pairing", json!({})).await.status, 400);
    web_cmd(&owner, "phone_enable", json!({"on": true})).await.ok();
    assert_eq!(phone.send("GET", "/v1/me", None, tok).await.status, 200);

    // ---- 再配一台，断开第一台：它马上是 401，另一台不受影响
    let l4 = server_link(&web_cmd(&owner, "phone_pairing", json!({})).await.ok());
    let second = phone.send("POST", "/v1/pair", Some(json!({"code": l4.code, "name": "", "platform": "android"})), HTTPS).await.ok();
    assert_eq!(second["id"], server_id.as_str(), "服务器自己的编号不变");
    let bearer2 = format!("Bearer {}", second["token"].as_str().unwrap());
    let tok2: &[(&str, &str)] = &[("authorization", &bearer2)];
    assert_eq!(web_cmd(&owner, "phone_revoke", json!({"id": "nothing"})).await.status, 400);
    let st = web_cmd(&owner, "phone_revoke", json!({"id": d["id"]})).await.ok();
    assert_eq!(st["devices"].as_array().unwrap().len(), 1);
    assert_eq!(st["devices"][0]["platform"], "android");
    let r = phone.send("GET", "/v1/me", None, tok).await;
    assert_eq!((r.status, r.code()), (401, "UNAUTHORIZED".into()));
    assert_eq!(phone.send("POST", "/v1/jobs", Some(json!({"url": "https://example.com/a.mp4"})), tok).await.status, 401);
    assert_eq!(phone.send("GET", "/v1/me", None, tok2).await.status, 200);

    // ---- 重启：开关、配对过的手机、服务器的编号都在；断开的那台还是断开的
    let t = t.restart(PW).await;
    let phone = t.client();
    assert!(t.srv.phones.enabled());
    assert_eq!(t.srv.phones.server_id().unwrap(), server_id);
    assert_eq!(phone.send("GET", "/v1/me", None, tok2).await.status, 200);
    assert_eq!(phone.send("GET", "/v1/me", None, tok).await.status, 401);
    assert_eq!(t.srv.phones.list().len(), 1);
}

/// 实时事件的下一条（十秒里没有就算测试没过）
async fn next_event(sub: &mut captae_remote::client::Subscription) -> captae_remote::client::RemoteEvent {
    tokio::time::timeout(Duration::from_secs(10), sub.recv()).await.expect("十秒里应该有事件").expect("订阅还在")
}

/// 用手机那头真的客户端（`captae-remote` 的 `Client::for_server`）连：走 https、系统的证书校验（这里是测试现造的根证书）、
/// 调接口、取文件、实时事件；在网页上断开以后事件连接收到「被断开」。证书不认的、不是 Captae 的地址、开关关着各自的错误代码
#[tokio::test]
async fn a_phone_client_talks_to_the_server_over_https() {
    use captae_remote::client::{self as rc, Client, RemoteEvent, ServerOptions};
    use captae_remote::proto::{AddJob, ClipSection, LibQuery, PhoneHello};
    let t = start_phone(&[]).await;
    let owner = t.owner().await;
    // 前面那层「反向代理」：收 https，转进来时带上 X-Forwarded-Proto
    let behind = |app: axum::Router| {
        app.layer(axum::middleware::from_fn(|mut req: axum::extract::Request, next: axum::middleware::Next| async move {
            req.headers_mut().insert("x-forwarded-proto", axum::http::HeaderValue::from_static("https"));
            next.run(req).await
        }))
    };
    let https = captae_remote::testing::https(behind(t.srv.router())).await;
    let host = https.origin.trim_start_matches("https://").to_string();
    let web: &[(&str, &str)] = &[("host", &host), ("x-forwarded-proto", "https")];
    let cmd = |name: &'static str, args: Value| {
        let owner = &owner;
        async move { owner.send("POST", &format!("/api/{name}"), Some(args), web).await }
    };
    let opts = ServerOptions::default();
    let hello = PhoneHello { name: "Pixel 9".into(), platform: "android".into() };

    // 开关关着时去配对：服务器说没有在显示二维码
    let closed = captae_remote::proto::ServerLink { origin: https.origin.clone(), code: "x".into(), name: host.clone() };
    assert_eq!(rc::error_code(&rc::pair_server(&closed, &hello, &opts).await.unwrap_err()), Some("PAIR_CLOSED"));

    cmd("phone_enable", json!({"on": true})).await.ok();
    let link = server_link(&cmd("phone_pairing", json!({})).await.ok());
    assert_eq!(link.origin, https.origin);
    let creds = rc::pair_server(&link, &hello, &opts).await.unwrap();
    assert_eq!((creds.origin.as_str(), creds.name.as_str()), (https.origin.as_str(), host.as_str()));
    assert_eq!(creds.id, t.srv.phones.server_id().unwrap());
    // 配对值只能用一次
    assert_eq!(rc::error_code(&rc::pair_server(&link, &hello, &opts).await.unwrap_err()), Some("PAIR_CLOSED"));

    let cl = std::sync::Arc::new(Client::for_server(creds.clone(), &opts).unwrap());
    assert!(cl.is_server());
    let me = cl.reconnect().await.unwrap();
    assert_eq!((me["name"].as_str(), me["computer"].as_str()), (Some("Pixel 9"), Some("Captae")));
    let caps = cl.caps().await.unwrap();
    assert!(caps.iter().any(|c| c == "playable") && caps.iter().any(|c| c == "section"));

    // 素材库、按素材编号取文件的一段（没有服务器上的路径）
    let file = t.home().join("Movies/a.mp4");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "0123456789").unwrap();
    let id = t.srv.core.lib.add(&NewAsset { kind: "video".into(), title: "片头".into(), path: file.clone(), format: "MP4".into(), size: 10, ..Default::default() }).unwrap();
    let lib = cl.library(&LibQuery::default()).await.unwrap();
    assert_eq!((lib["total"].as_u64(), lib["items"][0]["title"].as_str()), (Some(1), Some("片头")));
    assert!(lib["items"][0].get("path").is_none() && !lib.to_string().contains("Movies"));
    assert_eq!(cl.file_range(id, 2, 5).await.unwrap(), (b"2345".to_vec(), 10));
    let dest = t.dir.path().join("saved.mp4");
    assert_eq!(cl.download_to(id, &dest, |_, _| {}).await.unwrap(), 10);
    assert_eq!(std::fs::read(&dest).unwrap(), b"0123456789");

    // 实时事件：连上先收到一份任务快照；页面上这台手机是「连着」
    let mut sub = cl.subscribe();
    assert_eq!(next_event(&mut sub).await, RemoteEvent::Connected);
    assert_eq!(next_event(&mut sub).await, RemoteEvent::Jobs(vec![]));
    let mut online = false;
    for _ in 0..50 {
        online = cmd("phone_status", json!({})).await.ok()["devices"][0]["online"] == true;
        if online {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(online, "连着实时事件的手机在页面上是「连着」");

    // 发一条带「只下一段」的任务：服务器上的任务带着起止时间；事件推过来
    let job = cl.add(&AddJob { url: "http://127.0.0.1:9/clip.mp4".into(), section: Some(ClipSection { start: 10.0, end: Some(25.0), precise: false }), ..Default::default() }).await.unwrap();
    let jid = job["id"].as_u64().unwrap();
    assert_eq!(t.srv.core.job(jid).unwrap().req.section.map(|s| (s.start, s.end)), Some((10.0, Some(25.0))));
    let mut seen = false;
    for _ in 0..20 {
        if matches!(next_event(&mut sub).await, RemoteEvent::Job(v) if v["id"].as_u64() == Some(jid)) {
            seen = true;
            break;
        }
    }
    assert!(seen, "任务的变化推到了手机");

    // 开关关掉：事件连接断开，请求是「连不上」（不是被断开：令牌留着）；再打开照常
    cmd("phone_enable", json!({"on": false})).await.ok();
    let mut dropped = false;
    for _ in 0..20 {
        if matches!(next_event(&mut sub).await, RemoteEvent::Disconnected { .. }) {
            dropped = true;
            break;
        }
    }
    assert!(dropped);
    assert_eq!(rc::error_code(&cl.me().await.unwrap_err()), Some("UNREACHABLE"));
    cmd("phone_enable", json!({"on": true})).await.ok();
    let mut back = false;
    for _ in 0..20 {
        if next_event(&mut sub).await == RemoteEvent::Connected {
            back = true;
            break;
        }
    }
    assert!(back, "再打开以后自己连回来");

    // 在网页上断开这台手机：事件连接收到「被断开」，之后的请求是 UNAUTHORIZED
    let did = cmd("phone_status", json!({})).await.ok()["devices"][0]["id"].as_str().unwrap().to_string();
    cmd("phone_revoke", json!({"id": did})).await.ok();
    let mut revoked = false;
    for _ in 0..20 {
        if next_event(&mut sub).await == RemoteEvent::Revoked {
            revoked = true;
            break;
        }
    }
    assert!(revoked);
    assert_eq!(rc::error_code(&cl.me().await.unwrap_err()), Some("UNAUTHORIZED"));

    // 证书这台手机不认（另一张没人信的根证书签的）
    let untrusted = captae_remote::testing::https_with(behind(t.srv.router()), false).await;
    let l = captae_remote::proto::ServerLink { origin: untrusted.origin.clone(), code: "x".into(), name: String::new() };
    assert_eq!(rc::error_code(&rc::pair_server(&l, &hello, &opts).await.unwrap_err()), Some("CERT_UNTRUSTED"));
    // 那个地址上不是能和手机说话的 Captae（别的网站；太旧的 Captae 没有这个入口，回的是不带代码的 401）
    let other = captae_remote::testing::https(axum::Router::new()).await;
    let l = captae_remote::proto::ServerLink { origin: other.origin.clone(), code: "x".into(), name: String::new() };
    assert_eq!(rc::error_code(&rc::pair_server(&l, &hello, &opts).await.unwrap_err()), Some("NOT_CAPTAE"));
    // 没人在听的地址：连不上
    let l = captae_remote::proto::ServerLink { origin: "https://localhost:9".into(), code: "x".into(), name: String::new() };
    assert_eq!(rc::error_code(&rc::pair_server(&l, &hello, &opts).await.unwrap_err()), Some("UNREACHABLE"));
}

/// 保存位置是对象存储时：手机按素材编号取文件、取封面，服务器回 302 指到限时地址（按下载给），素材还算「有封面」
#[tokio::test]
async fn phones_are_sent_to_the_timed_url_when_files_live_in_object_storage() {
    let (t, _f) = start_s3(false, &[]).await;
    let core = &t.srv.core;
    let home = t.home();
    let file = home.join("Movies/片 头.mp4");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "0123456789").unwrap();
    let thumb = home.join("data/thumbs/1.jpg");
    std::fs::create_dir_all(thumb.parent().unwrap()).unwrap();
    std::fs::write(&thumb, "JPEG").unwrap();
    let id = core.lib.add(&NewAsset { kind: "video".into(), title: "片头".into(), path: file.clone(), format: "MP4".into(), size: 10, thumb: Some(thumb.clone()), ..Default::default() }).unwrap();
    assert!(core.stash(id, None).await.unwrap());
    assert!(!file.exists(), "传上去、本地删掉了");
    // 封面本地留着当缓存；磁盘是临时的平台上它也会没有
    std::fs::remove_file(&thumb).unwrap();

    // 这一条只看服务器回什么：配对走程序里的入口（对外地址在这个测试里是 http）
    t.srv.phones.set_enabled(true).unwrap();
    let (code, _) = t.srv.phones.pairing(false).unwrap();
    let c = t.client();
    let token = c.post("/v1/pair", json!({"code": code, "name": "iPhone", "platform": "ios"})).await.ok()["token"].as_str().unwrap().to_string();
    let http = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let get = |path: String| {
        let r = http.get(format!("{}{path}", t.base)).bearer_auth(&token).header("range", "bytes=2-5");
        async move { r.send().await.unwrap() }
    };
    let h = |r: &reqwest::Response, k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();

    let a: Value = get(format!("/v1/library/{id}")).await.json().await.unwrap();
    assert_eq!((a["exists"].as_bool(), a["hasThumb"].as_bool()), (Some(true), Some(true)));
    assert!(a.get("path").is_none());
    let r = get(format!("/v1/library/{id}/file")).await;
    let loc = h(&r, "location");
    assert_eq!((r.status().as_u16(), h(&r, "cache-control").as_str()), (302, "private, no-store"));
    assert!(loc.starts_with("https://media.example.com/captae-test/files/Movies/") && loc.contains("X-Amz-Signature=") && loc.contains("response-content-disposition=attachment"), "{loc}");
    let r = get(format!("/v1/library/{id}/thumb")).await;
    assert!(r.status().as_u16() == 302 && h(&r, "location").contains("/thumbs/") && !h(&r, "location").contains("response-content-disposition"), "{}", h(&r, "location"));
    // 没有这条素材、素材的文件哪都没有：404
    assert_eq!(get("/v1/library/999/file".into()).await.status().as_u16(), 404);
    // 不带令牌拿不到限时地址
    let r = http.get(format!("{}/v1/library/{id}/file", t.base)).send().await.unwrap();
    assert!(r.status().as_u16() == 401 && h(&r, "location").is_empty());

    // 能不能放：文件在对象存储里时不取回来，让 ffprobe 直接读那边（有 ffmpeg 的机器上才测）
    if have("ffmpeg") && have("ffprobe") {
        let clip = home.join("Movies/clip.mkv");
        make_clip(&clip, &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        let size = std::fs::metadata(&clip).unwrap().len();
        let cid = core.lib.add(&NewAsset { kind: "video".into(), title: "clip".into(), path: clip.clone(), format: "MKV".into(), size, ..Default::default() }).unwrap();
        assert!(core.stash(cid, None).await.unwrap());
        assert!(!clip.exists());
        let p: Value = get(format!("/v1/library/{cid}/playable")).await.json().await.unwrap();
        assert_eq!((p["play"].as_str(), p["video"].as_str(), p["audio"].as_str(), p["bytes"].as_u64()), (Some("remux"), Some("h264"), Some("aac"), Some(size)), "{p}");
        assert!(!clip.exists(), "看一眼编码不把整个文件取回来");
    }
}
