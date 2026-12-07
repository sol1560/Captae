//! 服务器上的登录状态存储（crates/captae-server 用，1.0 第 3 阶段）。
//!
//! 服务器没有登录窗口：cookies 是主人从自己的浏览器交上来的（上传 `cookies.txt`，或者浏览器插件交某个网站的），
//! 存在素材库那个 SQLite 文件的 `server_cookies` 表里（表在 library.rs 里建），下载时照桌面端的路读出来：
//! [`ServerJar`] 同时实现下载用的 [`login::Store`]（按域名读）和设置里列表用的 [`ops::login::LoginJar`]（读全部、按域名删）。
//!
//! 规矩和桌面端一样：cookie 的值只在这张表、内存和这一次下载的临时文件里出现，不进日志、不进任何状态接口。
//! 给界面的列表（[`ServerJar::summary`]）只有网站、条数、最早过期的时间。

use crate::login::{self, Cookie};
use crate::ops::login::{Fut, LoginJar};
use crate::Core;
use anyhow::{anyhow, bail, Result};
use rusqlite::params;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Weak;

/// 一份 cookies.txt 最多多大、最多多少条（上传的；插件交的按条数同样管）。
/// 浏览器导出的整份一般几百 KB、两三千条；再大多半不是 cookies 文件
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_COOKIES: usize = 5000;
/// 一行（一个 cookie）最多多长：浏览器自己限制 4 KB 左右，留些余量
const MAX_LINE: usize = 16 * 1024;

/// 交上来的 cookies 是怎么来的
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// 上传的 cookies.txt
    File,
    /// 浏览器插件交的
    Extension,
}

impl Via {
    fn as_str(self) -> &'static str {
        match self {
            Via::File => "file",
            Via::Extension => "extension",
        }
    }
}

/// 列表里的一行：一个网站。没有任何 cookie 的名字和值
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SiteCookies {
    /// 网站代号：youtube / bilibili / host:example.com
    pub site: String,
    /// 给人看的名字（中文名存的是原文，界面自己翻译）
    pub name: String,
    pub host: String,
    /// 最近一次交上来的时间（毫秒）
    pub at: i64,
    pub via: Via,
    /// 插件交的：哪个浏览器
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub count: usize,
    /// 最早过期的时间（毫秒）：登录用的那几个 cookie 里最早的；网站没有规则时是全部里最早的。都是会话 cookie 时是 None
    pub expires: Option<i64>,
}

/// cookies.txt 读不了的地方：第几行、为什么
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadLine {
    pub line: usize,
    pub why: String,
}

impl std::fmt::Display for BadLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", crate::tr!("第 {n} 行读不了：{why}", n = self.line, why = self.why))
    }
}

impl std::error::Error for BadLine {}

/// 读 Netscape 格式的 cookies.txt（浏览器扩展「Get cookies.txt」、curl、yt-dlp 导出的都是它）：
/// 每行七列，制表符隔开：域名、子域名带不带（TRUE / FALSE）、路径、只走 https（TRUE / FALSE）、过期时间（Unix 秒，0 是会话）、名字、值。
/// `#HttpOnly_` 开头的行是 HttpOnly 的 cookie（curl 的写法），别的 `#` 开头的是注释。格式不对的说出是哪一行。
pub fn parse_netscape(text: &str) -> Result<Vec<Cookie>> {
    if text.len() > MAX_BYTES {
        bail!(crate::tr!("这个文件太大了（最多 {n} MB）", n = MAX_BYTES / 1024 / 1024));
    }
    let bad = |line: usize, why: String| anyhow::Error::new(BadLine { line, why });
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        if line.len() > MAX_LINE {
            return Err(bad(n, crate::tr!("这一行太长了")));
        }
        let (line, http_only) = match line.strip_prefix("#HttpOnly_") {
            Some(rest) => (rest, true),
            None if line.starts_with('#') => continue,
            None => (line, false),
        };
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 7 {
            // 整份都不是这个格式（比如把 JSON、网页另存成了 .txt）：第一行就说清楚
            return Err(bad(n, crate::tr!("要用制表符隔开的 7 列，这一行有 {k} 列（要 Netscape 格式的 cookies.txt）", k = cols.len())));
        }
        let flag = |s: &str, what: &str| match s.to_ascii_uppercase().as_str() {
            "TRUE" => Ok(true),
            "FALSE" => Ok(false),
            _ => Err(bad(n, crate::tr!("{what}那一列要写 TRUE 或 FALSE", what = what))),
        };
        let domain = cols[0].trim().to_ascii_lowercase();
        let sub = flag(cols[1], &crate::tr!("子域名"))?;
        let secure = flag(cols[3], &crate::tr!("只走 https"))?;
        let expires: i64 = cols[4].trim().parse::<f64>().map(|x| x as i64).map_err(|_| bad(n, crate::tr!("过期时间那一列要是数字")))?;
        let c = Cookie {
            name: cols[5].to_string(),
            value: cols[6].to_string(),
            // 第一列以点开头 ⇔ 子域名也带。两边不一致时照第二列的（yt-dlp 也是这样读的）
            domain: if sub && !domain.starts_with('.') { format!(".{domain}") } else { domain },
            path: if cols[2].is_empty() { "/".into() } else { cols[2].to_string() },
            secure,
            http_only,
            host_only: !sub,
            expires: (expires > 0).then_some(expires),
        };
        if !c.writable() || !c.bare_domain().contains('.') {
            return Err(bad(n, crate::tr!("域名、名字或值里有不能用的字符")));
        }
        out.push(c);
        if out.len() > MAX_COOKIES {
            bail!(crate::tr!("这个文件里的 cookie 太多了（最多 {n} 个）。只导出要用的那几个网站的", n = MAX_COOKIES));
        }
    }
    if out.is_empty() {
        bail!(crate::tr!("这个文件里没有 cookie（要 Netscape 格式的 cookies.txt）"));
    }
    Ok(out)
}

/// 这个 cookie 归到哪个网站：内置了规则的网站按它的域名认；别的按域名本身（`host:example.com`，去掉 www.）
pub fn site_of_cookie(c: &Cookie) -> String {
    let d = c.bare_domain();
    if let Some(s) = login::SITES.iter().find(|s| s.domains.iter().any(|x| login::host_under(d, x))) {
        return s.id.to_string();
    }
    // YouTube 是用 Google 账号登录的：google.com 的 cookies 跟着 YouTube 走（退出时也一起清，见 Site::logout_also）
    if let Some(s) = login::SITES.iter().find(|s| s.logout_also.iter().any(|x| login::host_under(d, x))) {
        return s.id.to_string();
    }
    format!("host:{}", d.trim_start_matches("www."))
}

/// 服务器上的登录状态存储。拿着 `Core` 的弱引用：`Core` 自己存着它（`set_login_store`），不能互相拽着不放
#[derive(Clone)]
pub struct ServerJar {
    core: Weak<crate::queue::Inner>,
}

impl ServerJar {
    pub fn new(core: &Core) -> ServerJar {
        ServerJar { core: std::sync::Arc::downgrade(&core.0) }
    }

    fn core(&self) -> Result<Core> {
        self.core.upgrade().map(Core).ok_or_else(|| anyhow!("Captae 正在退出"))
    }

    /// 存进一批 cookies（同一个域名、路径、名字的换成新的），按网站记到「登录过的网站」里。回各个网站现在的样子。
    /// `only`：插件交的时候只收这个网站的（别的域名的丢掉，不信插件那头挑的）
    pub fn put(&self, cookies: Vec<Cookie>, via: Via, source: &str, only: Option<&str>) -> Result<Vec<SiteCookies>> {
        let core = self.core()?;
        if cookies.len() > MAX_COOKIES {
            bail!(crate::tr!("这个文件里的 cookie 太多了（最多 {n} 个）。只导出要用的那几个网站的", n = MAX_COOKIES));
        }
        let now = crate::util::now_ms();
        let mut sites: BTreeMap<String, usize> = BTreeMap::new();
        // 没有内置规则的网站（`host:主机名`）：页面在子域名上（app.example.com）时，登录用的 cookie 常常设在上级域名（.example.com）上。
        // 这些也收，一起记在交的那个网站名下（下载时本来就认上级域名的，Cookie::related_to）。
        // 原来要求每条 cookie 自己算出来的网站和页面的一字不差：上级域名的全被丢掉，交上去显示成功、下载照样没登录。
        // 属于内置网站的 cookie（按它自己的规则归类）不跟着别的网站走
        let host_only_key = only.and_then(|o| o.strip_prefix("host:"));
        let rows: Vec<(String, Cookie)> = cookies
            .into_iter()
            .filter(|c| c.writable())
            .filter_map(|c| {
                let s = site_of_cookie(&c);
                match (only, host_only_key) {
                    (None, _) => Some((s, c)),
                    (Some(o), _) if o == s => Some((s, c)),
                    (Some(o), Some(h)) if s.starts_with("host:") && c.bare_domain().contains('.') && c.related_to(h) => Some((o.to_string(), c)),
                    _ => None,
                }
            })
            .collect();
        if rows.is_empty() {
            bail!(crate::tr!("没有能用的 cookie"));
        }
        core.lib.server_db(|db| {
            let tx = db.unchecked_transaction()?;
            // 同一个网站重新交一次：整份换掉（旧的那份里退出登录以后没用了的不留着）
            for (site, _) in &rows {
                if !sites.contains_key(site) {
                    tx.execute("DELETE FROM server_cookies WHERE site = ?1", [site])?;
                }
                *sites.entry(site.clone()).or_default() += 1;
            }
            for (site, c) in &rows {
                tx.execute(
                    "INSERT OR REPLACE INTO server_cookies(domain, path, name, value, secure, http_only, host_only, expires, site, via, source, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![c.domain, c.path, c.name, c.value, c.secure, c.http_only, c.host_only, c.expires, site, via.as_str(), source, now],
                )?;
            }
            tx.commit()?;
            Ok(())
        })?;
        for site in sites.keys() {
            core.login_mark(site, login::How::Login, Some(now));
        }
        // 日志里只有网站和条数
        tracing::info!("收到登录状态：{}", sites.iter().map(|(s, n)| format!("{s} {n} 个")).collect::<Vec<_>>().join("、"));
        self.summary()
    }

    /// 删掉一个网站的（设置里那一行的「删除」）。回剩下的
    pub fn remove(&self, site: &str) -> Result<Vec<SiteCookies>> {
        let core = self.core()?;
        let n = core.lib.server_db(|db| Ok(db.execute("DELETE FROM server_cookies WHERE site = ?1", [site])?))?;
        core.login_forget(site);
        tracing::info!("已删除 {site} 的登录状态（{n} 个 cookie）");
        self.summary()
    }

    /// 列表：每个网站一行。只有网站、条数、时间，没有 cookie 的名字和值
    pub fn summary(&self) -> Result<Vec<SiteCookies>> {
        let core = self.core()?;
        let rows: Vec<(String, String, String, i64, usize)> = core.lib.server_db(|db| {
            let mut st = db.prepare("SELECT site, via, source, MAX(at), COUNT(*) FROM server_cookies GROUP BY site ORDER BY MAX(at) DESC, site")?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, i64>(4)? as usize)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(v)
        })?;
        let mut out = Vec::with_capacity(rows.len());
        for (site, via, source, at, count) in rows {
            let all = self.of_site(&core, &site)?;
            let rule = login::site_by_id(&site);
            // 「什么时候过期」看登录用的那几个 cookie；没有规则的网站看全部
            let relevant: Vec<&Cookie> = match rule {
                Some(s) if all.iter().any(|c| s.login_cookies.contains(&c.name.as_str())) => all.iter().filter(|c| s.login_cookies.contains(&c.name.as_str())).collect(),
                _ => all.iter().collect(),
            };
            let expires = relevant.iter().filter_map(|c| c.expires).min().map(|s| s.saturating_mul(1000));
            out.push(SiteCookies {
                name: login::key_name(&site),
                host: login::key_domains(&site).into_iter().next().unwrap_or_else(|| site.trim_start_matches("host:").to_string()),
                site,
                at,
                via: if via == "extension" { Via::Extension } else { Via::File },
                from: (!source.is_empty()).then_some(source),
                count,
                expires,
            });
        }
        Ok(out)
    }

    fn of_site(&self, core: &Core, site: &str) -> Result<Vec<Cookie>> {
        core.lib.server_db(|db| {
            let mut st = db.prepare("SELECT name, value, domain, path, secure, http_only, host_only, expires FROM server_cookies WHERE site = ?1")?;
            let v = st.query_map([site], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(v)
        })
    }

    fn read_all(&self) -> Result<Vec<Cookie>> {
        self.core()?.lib.server_db(|db| {
            let mut st = db.prepare("SELECT name, value, domain, path, secure, http_only, host_only, expires FROM server_cookies")?;
            let v = st.query_map([], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(v)
        })
    }
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Cookie> {
    Ok(Cookie { name: r.get(0)?, value: r.get(1)?, domain: r.get(2)?, path: r.get(3)?, secure: r.get(4)?, http_only: r.get(5)?, host_only: r.get(6)?, expires: r.get(7)? })
}

impl login::Store for ServerJar {
    fn cookies(&self, domains: Vec<String>) -> futures_util::future::BoxFuture<'static, Result<Vec<Cookie>>> {
        let me = self.clone();
        Box::pin(async move {
            // 表很小（几千行以内）：读出来在内存里按域名挑，规则和桌面端一样（Cookie::related_to）
            let all = tokio::task::spawn_blocking(move || me.read_all()).await??;
            Ok(all.into_iter().filter(|c| domains.iter().any(|d| c.related_to(d))).collect())
        })
    }
}

impl LoginJar for ServerJar {
    fn all(&self) -> Fut<Vec<Cookie>> {
        let me = self.clone();
        Box::pin(async move { tokio::task::spawn_blocking(move || me.read_all()).await? })
    }

    fn delete(&self, domains: Vec<String>) -> Fut<usize> {
        let me = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let core = me.core()?;
                let all = me.read_all()?;
                let gone: Vec<&Cookie> = all.iter().filter(|c| domains.iter().any(|d| c.related_to(d))).collect();
                core.lib.server_db(|db| {
                    for c in &gone {
                        db.execute("DELETE FROM server_cookies WHERE domain = ?1 AND path = ?2 AND name = ?3", params![c.domain, c.path, c.name])?;
                    }
                    Ok(())
                })?;
                Ok(gone.len())
            })
            .await?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Paths};

    const SAMPLE: &str = "# Netscape HTTP Cookie File\n# https://curl.se/docs/http-cookies.html\n\n.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSAPISID\tyt-secret-1\n.youtube.com\tTRUE\t/\tTRUE\t1999999999\tPREF\tf6=1\n#HttpOnly_.bilibili.com\tTRUE\t/\tFALSE\t1800000000\tSESSDATA\tbili-secret-2\nwww.example.org\tFALSE\t/a\tFALSE\t0\tsid\tex-secret-3\n.google.com\tTRUE\t/\tTRUE\t1893456000\tSID\tgoogle-secret-4\r\n";

    #[test]
    fn netscape_is_read_line_by_line() {
        let c = parse_netscape(SAMPLE).unwrap();
        assert_eq!(c.len(), 5);
        assert_eq!((c[0].name.as_str(), c[0].domain.as_str(), c[0].secure, c[0].host_only, c[0].expires), ("SAPISID", ".youtube.com", true, false, Some(1893456000)));
        assert!(c[2].http_only && c[2].name == "SESSDATA", "#HttpOnly_ 开头的行是 cookie，不是注释");
        assert_eq!((c[3].domain.as_str(), c[3].host_only, c[3].path.as_str(), c[3].expires), ("www.example.org", true, "/a", None));
        assert_eq!(c[4].value, "google-secret-4", "行尾的 \\r 去掉");
        // 归到哪个网站
        let sites: Vec<String> = c.iter().map(site_of_cookie).collect();
        assert_eq!(sites, ["youtube", "youtube", "bilibili", "host:example.org", "youtube"]);

        // 格式不对：说是哪一行
        let e = parse_netscape("# Netscape HTTP Cookie File\n.a.com\tTRUE\t/\tTRUE\t0\tk\tv\n{\"not\": \"cookies\"}\n").unwrap_err();
        assert_eq!(e.downcast_ref::<BadLine>().map(|b| b.line), Some(3), "{e}");
        let e = parse_netscape(".a.com\tMAYBE\t/\tTRUE\t0\tk\tv\n").unwrap_err();
        assert_eq!(e.downcast_ref::<BadLine>().map(|b| b.line), Some(1));
        let e = parse_netscape(".a.com\tTRUE\t/\tTRUE\tsoon\tk\tv\n").unwrap_err();
        assert_eq!(e.downcast_ref::<BadLine>().map(|b| b.line), Some(1));
        // 值里有分号、名字是空的：写不进下载工具的文件，整份拒掉并说是哪一行
        let e = parse_netscape(".a.com\tTRUE\t/\tTRUE\t0\tk\tv\n.a.com\tTRUE\t/\tTRUE\t0\t\tv\n").unwrap_err();
        assert_eq!(e.downcast_ref::<BadLine>().map(|b| b.line), Some(2));
        assert!(parse_netscape("# only comments\n\n").is_err());
        // 上限：大小、条数
        assert!(parse_netscape(&"x".repeat(MAX_BYTES + 1)).is_err());
        let many: String = (0..=MAX_COOKIES).map(|i| format!(".a.com\tTRUE\t/\tFALSE\t0\tk{i}\tv\n")).collect();
        let e = parse_netscape(&many).unwrap_err();
        assert!(e.downcast_ref::<BadLine>().is_none(), "超了条数不是哪一行的问题");
    }

    #[tokio::test]
    async fn jar_stores_lists_and_serves_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let jar = ServerJar::new(&core);
        assert!(jar.summary().unwrap().is_empty());

        let list = jar.put(parse_netscape(SAMPLE).unwrap(), Via::File, "", None).unwrap();
        let by: BTreeMap<&str, &SiteCookies> = list.iter().map(|s| (s.site.as_str(), s)).collect();
        assert_eq!(by.keys().copied().collect::<Vec<_>>(), ["bilibili", "host:example.org", "youtube"]);
        // YouTube：三条（连 google.com 的）；过期时间看登录用的 SAPISID，不看 PREF
        assert_eq!((by["youtube"].count, by["youtube"].expires, by["youtube"].via), (3, Some(1893456000_000), Via::File));
        assert_eq!((by["bilibili"].count, by["bilibili"].host.as_str()), (1, "bilibili.com"));
        assert_eq!((by["host:example.org"].expires, by["host:example.org"].name.as_str()), (None, "example.org"));
        // 给界面的列表里没有任何 cookie 的名字和值
        let json = serde_json::to_string(&list).unwrap();
        for secret in ["yt-secret-1", "bili-secret-2", "ex-secret-3", "google-secret-4", "SAPISID", "SESSDATA"] {
            assert!(!json.contains(secret), "{json}");
        }
        // 记到了「登录过的网站」里：下载时才会去读
        assert!(core.logins().get("bilibili").is_some() && core.logins().get("youtube").is_some());

        // 下载时按域名读（login::Store）
        use login::Store;
        let got = jar.cookies(vec!["bilibili.com".into(), "b23.tv".into()]).await.unwrap();
        assert_eq!(got.iter().map(|c| c.value.as_str()).collect::<Vec<_>>(), ["bili-secret-2"]);
        // 设置里的列表（LoginJar）
        assert_eq!(jar.all().await.unwrap().len(), 5);

        // 插件交的：只收它说的那个网站的；同一个网站重新交，整份换掉
        let ext = vec![
            Cookie { name: "SESSDATA".into(), value: "bili-new".into(), domain: ".bilibili.com".into(), path: "/".into(), secure: true, http_only: true, host_only: false, expires: Some(1900000000) },
            Cookie { name: "x".into(), value: "evil".into(), domain: ".youtube.com".into(), path: "/".into(), secure: true, http_only: false, host_only: false, expires: None },
        ];
        let list = jar.put(ext, Via::Extension, "Mac 上的 Chrome", Some("bilibili")).unwrap();
        let b = list.iter().find(|s| s.site == "bilibili").unwrap();
        assert_eq!((b.count, b.via, b.from.as_deref(), b.expires), (1, Via::Extension, Some("Mac 上的 Chrome"), Some(1900000000_000)));
        assert_eq!(list.iter().find(|s| s.site == "youtube").unwrap().count, 3, "别的网站的没被动");
        assert_eq!(jar.cookies(vec!["bilibili.com".into()]).await.unwrap()[0].value, "bili-new");

        // 删掉一个网站；退出（LoginJar::delete，YouTube 连 google.com 的一起）
        let list = jar.remove("host:example.org").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(jar.delete(vec!["youtube.com".into(), "google.com".into()]).await.unwrap(), 3);
        assert_eq!(jar.summary().unwrap().iter().map(|s| s.site.as_str()).collect::<Vec<_>>(), ["bilibili"]);
        // 重新打开：还在
        drop(jar);
        let dbp = core.paths.db();
        let n: i64 = rusqlite::Connection::open(dbp).unwrap().query_row("SELECT COUNT(*) FROM server_cookies", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }
}
