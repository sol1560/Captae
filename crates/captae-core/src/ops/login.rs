//! 设置里「已登录的网站」：列出来、退出。
//!
//! 登录状态存在哪由各入口自己定：桌面端是登录窗口的 cookie 存储（WKWebsiteDataStore / WebView2 / WebKitGTK），
//! 以后的服务器是基于文件的存储。这里只要它做两件事（[`LoginJar`]）：读出全部 cookies、按域名删。
//! 没有存储的入口传 `None`：列表照样列（都是没登录），退出只是让 Captae 忘掉这个网站。

use crate::login::{self, Cookie, How};
use crate::{tr, Core};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

/// [`LoginJar`] 各方法回的 future（实现的一方不用自己依赖 futures 这个包：`Box::pin(async move { … })` 就是它）
pub type Fut<T> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<T>> + Send + 'static>>;

/// 登录状态的存储要做的两件事（「已登录的网站」用）。下载时按网站读 cookies 用的是另一个接口 `login::Store`
pub trait LoginJar: Send + Sync + 'static {
    /// 存储里全部的 cookies
    fn all(&self) -> Fut<Vec<Cookie>>;
    /// 删掉和这些域名有关的 cookies（域名本身、子域名），回删了几个
    fn delete(&self, domains: Vec<String>) -> Fut<usize>;
}

/// `login_sites`：`[{site, name, state: in | verified | out, gain, at?, note}]`。
/// 常见网站没登录也列出来（方便主动登录）；其他网站登录过、验证过的才列。
pub async fn sites(core: &Core, jar: Option<&dyn LoginJar>) -> Vec<Value> {
    let all = match jar {
        Some(j) => j.all().await.unwrap_or_else(|err| {
            tracing::warn!("读登录存储失败：{err:#}");
            vec![]
        }),
        None => vec![],
    };
    let logins = core.logins();
    let now = crate::util::now_ms() / 1000;
    let has = |domains: &[String]| all.iter().any(|c| !c.expired(now) && domains.iter().any(|d| c.related_to(d)));
    let mut rows = vec![];
    for s in login::SITES {
        let logged = login::logged_in(s.id, &all, now);
        let rec = logins.get(s.id).cloned();
        if !(s.featured || logged || rec.is_some()) {
            continue;
        }
        // 登录着、但 Captae 没记下来（比如在别的网站的登录流程里顺带登录了）：补一条，下载时才会带
        if logged && rec.is_none() {
            core.login_mark(s.id, How::Login, None);
        }
        let domains: Vec<String> = s.domains.iter().map(|d| d.to_string()).collect();
        let state = if logged {
            "in"
        } else if rec.as_ref().is_some_and(|r| r.how == How::Verify) && has(&domains) {
            "verified"
        } else {
            "out"
        };
        // 登录以后有什么用：核心库 SITES 里的原文（tr_key! 标过），按现在的语言显示。name 是存着的原文，界面自己翻译（tAny）
        let gain = crate::i18n::dynamic(s.gain);
        let note = match (state, &rec) {
            ("out", Some(r)) if r.how == How::Login => tr!("登录已经失效，重新登录一次"),
            ("verified", _) => tr!("验证过"),
            _ => gain.clone(),
        };
        rows.push(json!({"site": s.id, "name": s.name, "state": state, "gain": gain, "at": rec.and_then(|r| r.at), "note": note}));
    }
    for r in logins.sites.iter().filter(|r| r.site.starts_with("host:")) {
        let domains = login::key_domains(&r.site);
        if !has(&domains) {
            continue;
        }
        let state = if r.how == How::Login { "in" } else { "verified" };
        rows.push(json!({"site": r.site, "name": login::key_name(&r.site), "state": state, "gain": "", "at": r.at, "note": if state == "in" { tr!("登录过") } else { tr!("验证过") }}));
    }
    rows
}

/// `login_logout`：退出 / 清除：删掉这个网站在登录存储里的 cookies（YouTube 连 Google 的一起），Captae 也忘掉它。回 `{site, removed}`
pub async fn logout(core: &Core, jar: Option<&dyn LoginJar>, site: &str) -> Result<Value> {
    let mut domains = login::key_domains(site);
    if domains.is_empty() {
        return Err(anyhow!(tr!("不认识的网站：{site}", site = site)));
    }
    if let Some(s) = login::site_by_id(site) {
        domains.extend(s.logout_also.iter().map(|d| d.to_string()));
    }
    let n = match jar {
        Some(j) => j.delete(domains).await?,
        None => 0,
    };
    core.login_forget(site);
    tracing::info!("已清除 {site} 的登录状态（{n} 个 cookie）");
    Ok(json!({"site": site, "removed": n}))
}
