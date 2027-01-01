//! App 里的网页（iOS 完整版、Android）：登录网站、读抖音。
//!
//! 桌面端这两件事都在内嵌的网页里做：登录窗口（登录状态留在网页自己的存储里，下载时按网站读 cookies），
//! 和一块看不见的网页（抖音的视频信息只有网页自己拿得到，见 `captae_core::webpage`）。手机上由 App 实现 [`WebHost`]（iOS 用 WKWebView，
//! Android 用 WebView），两件事用同一份存储。没登记过的（iOS 上架版）照旧：不能登录，抖音读不了。
//!
//! 值得留意的：cookies 只在内存里、和给 yt-dlp 的临时文件里出现，不写日志。

use crate::{fail, MobileCore, MobileError};
use captae_core::login::{self, Cookie, How};
use captae_core::ops::login as ops;
use captae_core::webpage::{self, Capture, Seen, Verdict};
use captae_core::{i18n, tr, util};
use futures_util::future::BoxFuture;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

/// 等 App 回话最多多久（它在主线程上读网页的存储）
const REPLY: Duration = Duration::from_secs(10);

/// 网页存储里的一个 cookie
#[derive(Clone, uniffi::Record)]
pub struct WebCookie {
    pub name: String,
    pub value: String,
    /// 原样给（`.bilibili.com` 或 `www.bilibili.com`）
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// 过期时间（Unix 秒），会话 cookie 没有
    pub expires: Option<i64>,
}

impl From<WebCookie> for Cookie {
    fn from(c: WebCookie) -> Cookie {
        // 域名不以点开头的只给那一个主机（WKHTTPCookieStore 和 Netscape 的写法一样）
        let host_only = !c.domain.starts_with('.');
        Cookie { name: c.name, value: c.value, domain: c.domain, path: c.path, secure: c.secure, http_only: c.http_only, host_only, expires: c.expires }
    }
}

/// App 读完存储以后调一次 `done`
#[derive(uniffi::Object)]
pub struct CookieReply {
    tx: Mutex<Option<oneshot::Sender<Vec<WebCookie>>>>,
}

#[uniffi::export]
impl CookieReply {
    pub fn done(&self, cookies: Vec<WebCookie>) {
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(cookies);
        }
    }
}

/// 要在看不见的网页里读的一页
#[derive(uniffi::Object)]
pub struct PageTask {
    id: u64,
    url: String,
    block: &'static [&'static str],
    inner: Mutex<Option<Reading>>,
}

struct Reading {
    judge: Box<dyn FnMut(&str, &str) -> Verdict + Send>,
    seen: Seen,
    done: oneshot::Sender<Seen>,
}

#[uniffi::export]
impl PageTask {
    pub fn id(&self) -> u64 {
        self.id
    }
    /// 打开哪个网页
    pub fn url(&self) -> String {
        self.url.clone()
    }
    /// 地址里含这几段的请求不要放行（Android 用；iOS 的网页挡不了单个请求，不调）
    pub fn block(&self) -> Vec<String> {
        self.block.iter().map(|s| s.to_string()).collect()
    }
    /// 页面一开始（文档开头，只在主框架）要挂上的脚本
    pub fn script(&self) -> String {
        webpage::init_script()
    }
    /// 网页要跳到 `url` 时先问这里。返回真：这是脚本交出来的内容，已经收下，要拦住这次跳转
    pub fn take(&self, url: String) -> bool {
        if !url::Url::parse(&url).is_ok_and(|u| webpage::is_report(&u)) {
            return false;
        }
        let Some((api, body)) = webpage::parse_report(&url) else { return true };
        let mut g = self.inner.lock().unwrap();
        let Some(r) = g.as_mut() else { return true };
        r.seen.count += 1;
        match (r.judge)(&api, &body) {
            Verdict::Take => r.seen.taken = Some(body),
            v => {
                r.seen.last = Some(body.chars().take(300).collect());
                if v == Verdict::Wait {
                    return true;
                }
                r.seen.stopped = true;
            }
        }
        if let Some(r) = g.take() {
            let _ = r.done.send(r.seen);
        }
        true
    }
}

/// App 里的网页，Swift、Kotlin 各实现一份。都在 Rust 的后台线程上调，自己切回主线程
#[uniffi::export(with_foreign)]
pub trait WebHost: Send + Sync {
    /// 读出网页存储里全部的 cookies，读完调 `reply.done`
    fn cookies(&self, reply: Arc<CookieReply>);
    /// 删掉域名是这些、或者在它们底下的 cookies（和别的网站数据）
    fn clear(&self, domains: Vec<String>);
    /// 在看不见的网页里打开 `task.url()`：挂上 `task.script()`，每次跳转先问 `task.take()`，静音
    fn open_page(&self, task: Arc<PageTask>);
    /// 不用了（读到了、超时、任务取消）：马上关掉这一页
    fn close_page(&self, id: u64);
}

#[derive(Clone)]
pub struct Web(Arc<dyn WebHost>);

impl Web {
    async fn all(&self) -> anyhow::Result<Vec<Cookie>> {
        let (tx, rx) = oneshot::channel();
        self.0.cookies(Arc::new(CookieReply { tx: Mutex::new(Some(tx)) }));
        let v = tokio::time::timeout(REPLY, rx).await.map_err(|_| anyhow::anyhow!("web store: timed out"))?.map_err(|_| anyhow::anyhow!("web store: gone"))?;
        Ok(v.into_iter().map(Cookie::from).collect())
    }
}

impl login::Store for Web {
    fn cookies(&self, domains: Vec<String>) -> BoxFuture<'static, anyhow::Result<Vec<Cookie>>> {
        let me = self.clone();
        Box::pin(async move { Ok(me.all().await?.into_iter().filter(|c| domains.iter().any(|d| c.related_to(d))).collect()) })
    }
}

impl ops::LoginJar for Web {
    fn all(&self) -> ops::Fut<Vec<Cookie>> {
        let me = self.clone();
        Box::pin(async move { Web::all(&me).await })
    }
    fn delete(&self, domains: Vec<String>) -> ops::Fut<usize> {
        let me = self.clone();
        Box::pin(async move {
            let n = Web::all(&me).await?.iter().filter(|c| domains.iter().any(|d| c.related_to(d))).count();
            me.0.clear(domains);
            Ok(n)
        })
    }
}

/// 一次只读一个网页：几个一起开，抖音更容易当成机器人
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static NEXT: AtomicU64 = AtomicU64::new(1);

impl webpage::Reader for Web {
    fn capture(&self, c: Capture) -> BoxFuture<'static, anyhow::Result<Seen>> {
        let host = self.0.clone();
        Box::pin(async move {
            let _g = BUSY.lock().await;
            let (tx, rx) = oneshot::channel();
            let task = Arc::new(PageTask {
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                url: c.url,
                block: c.block,
                inner: Mutex::new(Some(Reading { judge: c.judge, seen: Seen::default(), done: tx })),
            });
            // 不管怎么结束（读到、超时、任务取消时整个 future 被丢掉）都关掉那一页
            struct Close(Arc<dyn WebHost>, u64);
            impl Drop for Close {
                fn drop(&mut self) {
                    self.0.close_page(self.1);
                }
            }
            let _close = Close(host.clone(), task.id);
            host.open_page(task.clone());
            match tokio::time::timeout(c.timeout, rx).await {
                Ok(Ok(seen)) => Ok(seen),
                _ => Ok(task.inner.lock().unwrap().take().map(|r| r.seen).unwrap_or_default()),
            }
        })
    }
}

/// 「已登录的网站」里的一行
#[derive(Debug, Clone, uniffi::Record)]
pub struct LoginSite {
    /// 网站代号（youtube / bilibili / host:example.com）
    pub key: String,
    /// 网站名（当前语言）
    pub name: String,
    /// in 登录着 / verified 验证过 / out 没登录
    pub state: String,
    /// 下面那行小字（当前语言）
    pub note: String,
}

/// 登录页要打开什么
#[derive(Debug, Clone, uniffi::Record)]
pub struct LoginPage {
    pub key: String,
    pub name: String,
    pub url: String,
    /// 有登录规则：登录好了 `login_check` 自己看得出来。没有的（别的网站、人机验证）要用户点「完成」
    pub detects: bool,
}

#[uniffi::export]
impl MobileCore {
    /// 接上 App 里的网页。`MobileCore.new` 之后马上调。
    /// `safari`：这台设备上 Safari 的版本（和系统版本一样，如「27.2」），网页报的 User-Agent 照它写：报的版本和内核对不上的话，有的网站当成机器人
    pub fn set_web_host(&self, host: Arc<dyn WebHost>, safari: String) {
        if !safari.is_empty() {
            login::set_login_user_agent(login::safari_ua_for(&safari));
        }
        let w = Web(host);
        self.core.set_login_store(Arc::new(w.clone()));
        webpage::set_reader(Arc::new(w.clone()));
        *self.web.lock().unwrap() = Some(w);
    }

    /// Android：`set_web_host` 之后调。`major` 是 WebView 内核的主版本号（「143」），网页报的和下载时带的 User-Agent 都照它写
    pub fn set_web_chrome(&self, major: String) {
        if !major.is_empty() && major.chars().all(|c| c.is_ascii_digit()) {
            login::set_login_user_agent(login::chrome_linux_ua_for(&major));
        }
    }

    /// 存储里可能有 cookies 的域名：内置的网站，和登录过、验证过的别的网站。
    /// Android 的 CookieManager 只能一个网址一个网址地查，列不出全部，[`WebHost::cookies`] 照这张表查
    pub fn web_domains(&self) -> Vec<String> {
        let known = login::SITES.iter().flat_map(|s| s.domains.iter().chain(s.logout_also)).map(|d| d.to_string());
        let more = self.core.logins().sites.into_iter().filter_map(|r| r.site.strip_prefix("host:").map(str::to_string));
        let mut v: Vec<String> = known.chain(more).collect();
        v.sort();
        v.dedup();
        v
    }

    /// 网页用的 User-Agent：下载时带的是同一个，网站才认登录、验证的结果
    pub fn web_user_agent(&self) -> String {
        login::login_user_agent()
    }

    /// 「已登录的网站」：常见的都列，别的登录过、验证过的才列
    pub async fn login_sites(&self) -> Vec<LoginSite> {
        let (core, web) = (self.core.clone(), self.web());
        let task = self.rt.spawn(async move { ops::sites(&core, web.as_ref().map(|w| w as &dyn ops::LoginJar)).await });
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let rows = task.await.unwrap_or_default();
        rows.iter().map(|r| LoginSite { key: text(&r["site"]), name: i18n::dynamic(r["name"].as_str().unwrap_or_default()), state: text(&r["state"]), note: text(&r["note"]) }).collect()
    }

    /// 登录哪个网站、打开哪个地址。`site` 是网站代号（从设置里点的），或者给 `url`（失败的任务的链接）；
    /// `verify`：网站要做人机验证，打开链接本身，不打开登录页
    pub fn login_page(&self, site: Option<String>, url: Option<String>, verify: bool) -> Result<LoginPage, MobileError> {
        let key = match site.filter(|s| !s.is_empty()) {
            Some(s) => s,
            None => url.as_deref().and_then(login::site_key).ok_or_else(|| fail(anyhow::anyhow!(tr!("不知道要登录哪个网站")), ""))?,
        };
        let page = url.filter(|u| (u.starts_with("http://") || u.starts_with("https://")) && login::url_in_key(u, &key));
        let known = login::site_by_id(&key);
        // YouTube 的「确认不是机器人」实际要登录才能过，打开登录页（和桌面端一样）
        let verify = verify && key != "youtube";
        let target = match (known, page) {
            (_, Some(p)) if verify => p,
            (Some(s), _) => s.login_url.to_string(),
            (None, Some(p)) => p,
            (None, None) => match key.strip_prefix("host:") {
                Some(h) if !h.is_empty() && !h.contains(['/', ' ', '@']) => format!("https://{h}/"),
                _ => return Err(fail(anyhow::anyhow!(tr!("不知道要打开哪个网址")), "")),
            },
        };
        Ok(LoginPage { name: login::key_name(&key), url: target, detects: known.is_some() && !verify, key })
    }

    /// 现在登录着的话，返回登录 cookie 的指纹（一串看不出内容的字）；没登录是 None。
    /// 登录页打开时记一次，之后每秒看一次，变了就是登录好了（原来登录着但失效了，重新登录也看得出来）
    pub async fn login_mark(&self, key: String) -> Option<String> {
        let web = self.web()?;
        let all = self.rt.spawn(async move { web.all().await }).await.ok()?.ok()?;
        let site = login::site_by_id(&key)?;
        let now = util::now_ms() / 1000;
        let mut v: Vec<String> = all.iter().filter(|c| login::is_login_cookie(site, c, now)).map(|c| format!("{}={}", c.name, c.value)).collect();
        v.sort();
        v.dedup();
        if v.is_empty() {
            return None;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        v.hash(&mut h);
        Some(format!("{:x}", h.finish()))
    }

    /// 登录好了，或者用户点了「完成」：记下来，等着这个网站的任务（加上 `job_id`）带上登录状态重试。返回重试了几个
    pub async fn login_done(&self, key: String, job_id: Option<u64>) -> u32 {
        let (core, web) = (self.core.clone(), self.web());
        let task = self.rt.spawn(async move {
            let all = match &web {
                Some(w) => w.all().await.unwrap_or_default(),
                None => vec![],
            };
            let how = if login::logged_in(&key, &all, util::now_ms() / 1000) { How::Login } else { How::Verify };
            core.login_mark(&key, how, Some(util::now_ms()));
            let mut ids = core.login_waiting(&key);
            if let Some(id) = job_id.filter(|id| !ids.contains(id)) {
                ids.push(id);
            }
            core.login_retry(&ids) as u32
        });
        task.await.unwrap_or(0)
    }

    /// 退出这个网站：删掉网页存储里它的 cookies，Captae 也忘掉它
    pub async fn logout(&self, key: String) -> Result<(), MobileError> {
        let (core, web) = (self.core.clone(), self.web());
        let task = self.rt.spawn(async move { ops::logout(&core, web.as_ref().map(|w| w as &dyn ops::LoginJar), &key).await.map(|_| ()) });
        task.await.map_err(|e| fail(anyhow::anyhow!("logout task: {e}"), ""))?.map_err(|e| fail(e, ""))
    }
}

impl MobileCore {
    fn web(&self) -> Option<Web> {
        self.web.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InitOptions, Platform};
    use base64::Engine;

    #[derive(Default)]
    struct Fake {
        jar: Mutex<Vec<WebCookie>>,
        closed: Mutex<Vec<u64>>,
    }

    impl WebHost for Fake {
        fn cookies(&self, reply: Arc<CookieReply>) {
            reply.done(self.jar.lock().unwrap().clone());
        }
        fn clear(&self, domains: Vec<String>) {
            self.jar.lock().unwrap().retain(|c| !domains.iter().any(|d| c.domain.trim_start_matches('.').ends_with(d.as_str())));
        }
        fn open_page(&self, task: Arc<PageTask>) {
            std::thread::spawn(move || {
                assert!(!task.take(task.url()), "网页自己的跳转不拦");
                for body in ["{}", "{\"ok\":1}"] {
                    let b = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body);
                    assert!(task.take(format!("https://{}/r?u=https%3A%2F%2Fa.b%2Fapi#{b}", webpage::REPORT_HOST)));
                }
            });
        }
        fn close_page(&self, id: u64) {
            self.closed.lock().unwrap().push(id);
        }
    }

    fn ck(name: &str, value: &str, domain: &str) -> WebCookie {
        WebCookie { name: name.into(), value: value.into(), domain: domain.into(), path: "/".into(), secure: true, http_only: true, expires: None }
    }

    #[test]
    fn login_flow_and_hidden_page() {
        let d = tempfile::tempdir().unwrap();
        let _g = crate::tests::lang_lock();
        let m = MobileCore::new(InitOptions {
            data_dir: d.path().join("data").display().to_string(),
            downloads_dir: d.path().join("dl").display().to_string(),
            platform: Platform::IosFull,
            // 和 remote 的测试同一种：语言是进程全局的，它们核对中文说法时没拿着锁
            language: "zh-CN".into(),
            native_lib_dir: None,
        })
        .unwrap();
        let web = Arc::new(Fake::default());
        m.set_web_host(web.clone(), String::new());
        let block = |f: BoxFuture<'_, Option<String>>| m.rt.block_on(f);

        // 打开哪个地址
        let p = m.login_page(None, Some("https://www.bilibili.com/video/BV1xx411c7mD".into()), false).unwrap();
        assert_eq!((p.key.as_str(), p.url.as_str(), p.detects), ("bilibili", "https://passport.bilibili.com/login", true));
        let p = m.login_page(None, Some("https://www.douyin.com/video/1".into()), true).unwrap();
        assert_eq!((p.key.as_str(), p.url.as_str(), p.detects), ("douyin", "https://www.douyin.com/video/1", false));
        let p = m.login_page(None, Some("https://youtu.be/aqz-KE-bpKQ".into()), true).unwrap();
        assert!(p.url.starts_with("https://accounts.google.com/") && p.detects);
        let p = m.login_page(None, Some("https://video.example.com/x".into()), false).unwrap();
        assert_eq!((p.url.as_str(), p.detects), ("https://video.example.com/x", false));
        assert!(m.login_page(None, None, false).is_err());

        // 登录、换了登录、退出
        assert_eq!(block(Box::pin(m.login_mark("bilibili".into()))), None);
        web.jar.lock().unwrap().push(ck("SESSDATA", "a", ".bilibili.com"));
        let a = block(Box::pin(m.login_mark("bilibili".into()))).unwrap();
        web.jar.lock().unwrap()[0].value = "b".into();
        assert_ne!(block(Box::pin(m.login_mark("bilibili".into()))).unwrap(), a);
        assert_eq!(m.rt.block_on(m.login_done("bilibili".into(), None)), 0);
        let state = |key: &str| m.rt.block_on(m.login_sites()).into_iter().find(|s| s.key == key).map(|s| s.state);
        assert_eq!((state("bilibili").as_deref(), state("youtube").as_deref()), (Some("in"), Some("out")));
        m.rt.block_on(m.logout("bilibili".into())).unwrap();
        assert_eq!(state("bilibili").as_deref(), Some("out"));
        assert!(web.jar.lock().unwrap().is_empty());

        // Android 照这张表查 cookies：内置的都在，验证过的别的网站加进来
        assert!(m.web_domains().contains(&"google.com".to_string()) && !m.web_domains().contains(&"video.example.com".to_string()));
        m.rt.block_on(m.login_done("host:video.example.com".into(), None));
        assert!(m.web_domains().contains(&"video.example.com".to_string()));

        // 看不见的网页：第一份不要、第二份要，读完关掉
        let r = webpage::reader().unwrap();
        let judge = Box::new(|_: &str, b: &str| if b.contains("ok") { Verdict::Take } else { Verdict::Wait });
        let seen = m.rt.block_on(r.capture(Capture { url: "https://a.b/".into(), timeout: Duration::from_secs(5), judge, block: &[] })).unwrap();
        assert_eq!((seen.taken.as_deref(), seen.count), (Some("{\"ok\":1}"), 2));
        assert_eq!(web.closed.lock().unwrap().len(), 1);
    }
}
