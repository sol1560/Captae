//! 抖音：不开网页取详情。用附带的 deno 执行抖音网页自己的签名脚本，再直接请求详情接口（1.0 的验证 S5 的 B 路，2026-12-03）。
//!
//! 三步：
//! 1. **访客 cookie**：请求 `https://www.douyin.com/light/<编号>`（嵌入用的网页，不用过脚本验证），回复头里发 `ttwid`、`UIFID_TEMP` 等。
//!    这是没登录的访客标识，不是账号。按出口（代理）存 [`VISITOR_TTL`]，读失败就重取。
//! 2. **签名**：抖音网页里的 `security-secsdk/runtime_bundler_<项目号>.js` 会给每个请求加 `timestamp` 和 `x-secsdk-web-signature`。
//!    脚本是抖音的代码，**运行时现取、不进仓库**：地址从 light 页的 HTML 里找（找不到用 [`DEFAULT_SCRIPT`]），存 [`SCRIPT_TTL`]（它的 `Cache-Control` 就是 2 小时）。
//!    另起一个 deno 进程执行它，**不给任何权限**（不能联网、不能读写文件）；脚本和假的浏览器环境（`sign_env.js`，Captae 自己写的）从标准输入喂进去。
//!    我们不读脚本里的算法，只看它往请求地址后面加了什么。
//! 3. **请求详情**：带着签好的地址、访客 cookie、脚本写的 `x-web-secsdk-uid`、请求头 `uifid`，请求 `/aweme/v1/web/aweme/detail/`。
//!
//! 实测到的（S5）：详情接口今天不要 `a_bogus`（带了假环境里算的反而回空），要 `uifid` 和 `x-secsdk-web-signature`。
//! 这靠的是抖音今天的校验方式，哪天变了这一路就不行，所以后面留着无界面浏览器当退路（`detail.rs`）。
//! 请求的参数表（[`params`]）是从真网页的请求里抄的，网页改版后可能要跟着改。

use super::convert::usable;
use crate::tools::Toolbox;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

/// 抖音网页
pub const ORIGIN: &str = "https://www.douyin.com";
/// 请求用的 User-Agent。和 [`params`]、`sign_env.js` 里的 navigator 是同一套（Linux 上的 Chrome），三处要对得上
pub const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
/// light 页的 HTML 里找不到签名脚本的地址时用它（2026-12-03 抖音视频页里的地址）
pub const DEFAULT_SCRIPT: &str = "https://lf-security.bytegoofy.com/obj/security-secsdk/runtime_bundler_34.js";
const DEFAULT_PROJECT: &str = "34";
/// 签名脚本存多久
pub const SCRIPT_TTL: Duration = Duration::from_secs(2 * 3600);
/// 访客 cookie 存多久（能用多久没测到，S5 只连用了 2 分钟；用着失败就重取）
pub const VISITOR_TTL: Duration = Duration::from_secs(3600);
/// 签名脚本最大多少字节（2026-12-03 是 28 万）
const SCRIPT_MAX: usize = 2 * 1024 * 1024;
/// 签名进程最多跑多久（正常 0.2 秒）
const SIGN_TIMEOUT: Duration = Duration::from_secs(15);
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);
/// 刚拿到访客 cookie 以后等一会儿再请求详情（S5 里一直是这么做的，没试过不等）
const AFTER_VISITOR: Duration = Duration::from_millis(1500);
/// 签名进程的输出里，结果那一行的开头
const MARK: &str = "CAPTAE-SIGN|";
/// 假的浏览器环境（Captae 自己写的）
const ENV_JS: &str = include_str!("sign_env.js");

/// 访客 cookie
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Visitor {
    cookies: BTreeMap<String, String>,
    at: i64,
}

impl Visitor {
    fn header(&self) -> String {
        self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ")
    }

    fn uifid(&self) -> Option<&str> {
        self.cookies.get("UIFID_TEMP").or_else(|| self.cookies.get("UIFID")).map(String::as_str).filter(|s| !s.is_empty())
    }
}

/// 签名脚本（抖音的代码，只在内存和数据目录的缓存里）
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Script {
    url: String,
    project: String,
    text: String,
    at: i64,
}

#[derive(Default)]
struct Mem {
    /// 出口 → 访客 cookie
    visitors: HashMap<String, Visitor>,
    /// 网页的来源 → 签名脚本
    scripts: HashMap<String, Script>,
}

static MEM: std::sync::LazyLock<Mutex<Mem>> = std::sync::LazyLock::new(Default::default);

fn fresh(at: i64, ttl: Duration) -> bool {
    let age = crate::util::now_ms() - at;
    age >= 0 && (age as u128) < ttl.as_millis()
}

/// 签名这一路要的东西
pub struct Signer {
    pub http: reqwest::Client,
    /// deno 程序
    pub deno: PathBuf,
    /// 抖音网页的来源。正式是 [`ORIGIN`]，测试时是本机的假服务
    pub origin: String,
    /// 磁盘上的缓存目录（`<数据目录>/cache/douyin`）；没有数据目录时只在内存里存
    pub cache: Option<PathBuf>,
    /// 出口的键（代理不同，访客 cookie 分开存）
    pub egress: String,
    /// 刚拿到访客 cookie 以后等多久
    pub pause: Duration,
}

/// 这台机器上能用来签名的 deno（node、bun、QuickJS 不行：没法不给权限）
pub fn deno_of(tools: &Toolbox) -> Option<PathBuf> {
    if tools.runner.kind() != "desktop" {
        return None;
    }
    tools.js_runtime().filter(|r| r.kind == "deno").map(|r| r.path)
}

/// 出口的键：代理设置算出来的 12 位。代理地址本身不存、不进日志
fn egress_key(tools: &Toolbox) -> String {
    use sha2::{Digest, Sha256};
    let eff = tools.proxy();
    let h = Sha256::digest(format!("{}|{:?}|{:?}", eff.mode, eff.http, eff.https).as_bytes());
    hex::encode(&h[..6])
}

/// 调试版的测试开关：`CAPTAE_TEST_DOUYIN_ORIGIN=http://127.0.0.1:端口` 时抖音网页改到本机的测试服务上（只认本机）。
/// 正式版编译不进去，永远是 None（打包检查会查程序里有没有 CAPTAE_TEST_ 这类字样）
#[cfg(debug_assertions)]
pub fn test_origin() -> Option<String> {
    std::env::var("CAPTAE_TEST_DOUYIN_ORIGIN").ok().filter(|o| o.starts_with("http://127.0.0.1:"))
}
#[cfg(not(debug_assertions))]
pub fn test_origin() -> Option<String> {
    None
}

impl Signer {
    /// 这台机器上有 deno 才有这一路
    pub fn new(tools: &Toolbox, http: &reqwest::Client) -> Option<Signer> {
        let deno = deno_of(tools)?;
        let test = test_origin();
        Some(Signer {
            http: http.clone(),
            deno,
            pause: if test.is_some() { Duration::ZERO } else { AFTER_VISITOR },
            origin: test.unwrap_or_else(|| ORIGIN.to_string()),
            cache: tools.data_dir.as_ref().map(|d| d.join("cache").join("douyin")),
            egress: egress_key(tools),
        })
    }

    fn real(&self) -> bool {
        self.origin == ORIGIN
    }

    fn visitor_key(&self) -> String {
        format!("{}|{}", self.origin, self.egress)
    }

    fn visitor_file(&self) -> Option<PathBuf> {
        Some(self.cache.as_ref()?.join(format!("visitor-{}.json", self.egress)))
    }

    fn script_file(&self) -> Option<PathBuf> {
        Some(self.cache.as_ref()?.join("secsdk-runtime.json"))
    }

    fn cached_visitor(&self) -> Option<Visitor> {
        if let Some(v) = MEM.lock().unwrap().visitors.get(&self.visitor_key()).filter(|v| fresh(v.at, VISITOR_TTL)) {
            return Some(v.clone());
        }
        let v: Visitor = read_json(&self.visitor_file()?)?;
        fresh(v.at, VISITOR_TTL).then_some(v)
    }

    fn cached_script(&self) -> Option<Script> {
        if let Some(s) = MEM.lock().unwrap().scripts.get(&self.origin).filter(|s| fresh(s.at, SCRIPT_TTL)) {
            return Some(s.clone());
        }
        let s: Script = read_json(&self.script_file()?)?;
        (fresh(s.at, SCRIPT_TTL) && self.script_url_ok(&s.url)).then_some(s)
    }

    fn remember_visitor(&self, v: &Visitor) {
        MEM.lock().unwrap().visitors.insert(self.visitor_key(), v.clone());
        if let Some(f) = self.visitor_file() {
            write_json(&f, v);
        }
    }

    fn remember_script(&self, s: &Script) {
        MEM.lock().unwrap().scripts.insert(self.origin.clone(), s.clone());
        if let Some(f) = self.script_file() {
            write_json(&f, s);
        }
    }

    /// 签名脚本的地址只认 https 的普通主机名（测试时认本机的假服务）
    fn script_url_ok(&self, u: &str) -> bool {
        if !self.real() {
            return u.starts_with(&format!("{}/", self.origin));
        }
        url::Url::parse(u).is_ok_and(|x| x.scheme() == "https" && x.username().is_empty() && x.password().is_none() && matches!(x.host(), Some(url::Host::Domain(d)) if d.contains('.')))
    }

    /// 访客 cookie 和签名脚本：有没过期的就用，没有（或者 `renew`）就请求一次 light 页
    async fn prepare(&self, id: &str, renew: bool) -> Result<(Visitor, Script, bool), String> {
        let (v, s) = if renew { (None, None) } else { (self.cached_visitor(), self.cached_script()) };
        if let (Some(v), Some(s)) = (&v, &s) {
            return Ok((v.clone(), s.clone(), false));
        }
        let url = format!("{}/light/{id}", self.origin);
        let resp = send(self.http.get(&url).header("User-Agent", UA).header("Accept-Language", "zh-CN,zh;q=0.9")).await.map_err(|e| format!("light page: {e}"))?;
        let status = resp.status().as_u16();
        let mut cookies = BTreeMap::new();
        for c in resp.headers().get_all(reqwest::header::SET_COOKIE) {
            if let Some((k, val)) = c.to_str().ok().and_then(|c| c.split(';').next()).and_then(|kv| kv.split_once('=')) {
                let (k, val) = (k.trim(), val.trim());
                // 只要普通的名字和值（要拼进 Cookie 头和脚本的参数里）
                if !k.is_empty() && !val.is_empty() && k.len() <= 64 && val.len() <= 4096 && (k.to_string() + val).chars().all(|c| c.is_ascii_graphic() && c != ';' && c != ',' && c != '"') {
                    cookies.insert(k.to_string(), val.to_string());
                }
            }
        }
        let fresh_visitor = Visitor { cookies, at: crate::util::now_ms() };
        if fresh_visitor.uifid().is_none() {
            return Err(format!("light page: HTTP {status}, no UIFID_TEMP cookie (got: {})", fresh_visitor.cookies.keys().cloned().collect::<Vec<_>>().join(",")));
        }
        let script = match s {
            Some(s) => s,
            None => {
                let html = body(resp, 4 * 1024 * 1024).await.map_err(|e| format!("light page: {e}"))?;
                let (su, project) = find_script(&html).filter(|(u, _)| self.script_url_ok(u)).unwrap_or_else(|| {
                    tracing::info!("抖音：light 页里没找到签名脚本的地址，用默认的");
                    (if self.real() { DEFAULT_SCRIPT.to_string() } else { format!("{}/obj/security-secsdk/runtime_bundler_34.js", self.origin) }, DEFAULT_PROJECT.to_string())
                });
                let r = send(self.http.get(&su).header("User-Agent", UA).header("Referer", format!("{}/", self.origin))).await.map_err(|e| format!("sign script: {e}"))?;
                if !r.status().is_success() {
                    return Err(format!("sign script: HTTP {} {su}", r.status().as_u16()));
                }
                let text = body(r, SCRIPT_MAX).await.map_err(|e| format!("sign script: {e}"))?;
                if text.trim().is_empty() {
                    return Err(format!("sign script: empty {su}"));
                }
                tracing::info!("抖音：取了签名脚本（{} 字节）", text.len());
                let s = Script { url: su, project, text, at: crate::util::now_ms() };
                self.remember_script(&s);
                s
            }
        };
        self.remember_visitor(&fresh_visitor);
        Ok((fresh_visitor, script, true))
    }

    /// 给详情请求签名：返回签好的地址和要带的 Cookie
    async fn sign(&self, api: &str, page: &str, v: &Visitor, s: &Script) -> Result<(String, String), String> {
        let cfg = serde_json::json!({
            "script": s.text, "scriptUrl": s.url, "projectId": s.project,
            "api": api, "page": page, "ua": UA, "cookie": v.header(), "waitMs": 3000,
        });
        let out = run_sandboxed(&self.deno, &format!("const CFG = {cfg};\n{ENV_JS}")).await?;
        let line = out.lines().rev().find_map(|l| l.strip_prefix(MARK)).ok_or_else(|| format!("sign: no result line ({})", head(&out, 160)))?;
        let r: serde_json::Value = serde_json::from_str(line).map_err(|e| format!("sign: bad result: {e}"))?;
        let missing = r.get("missing").and_then(|m| m.as_array()).map(|m| m.len()).unwrap_or(0);
        if r.get("ok").and_then(|x| x.as_bool()) != Some(true) {
            // 脚本改版后签不出来时，照这份「它要了而假环境里没有的」补 sign_env.js
            tracing::warn!("抖音：签名脚本没签出来：{}；假环境里缺的 {} 项：{}", r.get("error").and_then(|e| e.as_str()).unwrap_or("-"), missing, r.get("missing").map(|m| m.to_string()).unwrap_or_default());
            return Err(format!("sign: {}", head(r.get("error").and_then(|e| e.as_str()).unwrap_or("no signature"), 200)));
        }
        let signed = r.get("url").and_then(|u| u.as_str()).unwrap_or("");
        if !same_request_signed(api, signed) {
            return Err(format!("sign: unexpected signed url ({})", head(signed, 120)));
        }
        let cookie = r.get("cookie").and_then(|c| c.as_str()).filter(|c| !c.is_empty() && c.len() < 8192 && c.chars().all(|ch| ch.is_ascii_graphic() || ch == ' ')).map(str::to_string).unwrap_or_else(|| v.header());
        Ok((signed.to_string(), cookie))
    }

    /// 读一次：准备 → 签名 → 请求接口
    async fn once(&self, ask: &Ask<'_>, renew: bool) -> Result<String, String> {
        let (v, s, new_visitor) = self.prepare(ask.light, renew).await?;
        if new_visitor && !self.pause.is_zero() {
            tokio::time::sleep(self.pause).await;
        }
        let uifid = v.uifid().unwrap_or_default().to_string();
        let page = format!("{}{}", self.origin, ask.page);
        let api = format!("{}{}?{}", self.origin, ask.path, params(&ask.query, &uifid));
        let (signed, cookie) = self.sign(&api, &page, &v, &s).await?;
        let req = self
            .http
            .get(&signed)
            .header("User-Agent", UA)
            .header("Referer", &page)
            .header("Accept", "application/json, text/plain, */*")
            .header("Accept-Language", "zh-CN,zh;q=0.9")
            .header("uifid", &uifid)
            .header("Cookie", cookie);
        let what = ask.what;
        let resp = send(req).await.map_err(|e| format!("{what}: {e}"))?;
        let status = resp.status().as_u16();
        let text = body(resp, 16 * 1024 * 1024).await.map_err(|e| format!("{what}: {e}"))?;
        if (ask.ok)(&text) {
            return Ok(text);
        }
        Err(format!("{what}: HTTP {status}, {}", if text.trim().is_empty() { "empty body".to_string() } else { head(&text, 120) }))
    }

    /// 取一条视频或图集的详情
    pub async fn fetch(&self, id: &str) -> Result<String, String> {
        self.get(&Ask {
            what: "detail",
            light: id,
            page: format!("/video/{id}"),
            path: "/aweme/v1/web/aweme/detail/",
            query: vec![("aweme_id", id.to_string()), ("request_source", "600".into()), ("origin_type", "video_page".into())],
            ok: usable,
        })
        .await
    }

    /// 请求一个接口。第一次用存着的访客 cookie 和脚本；不行就都重取再来一次。两次都不行返回最后的原因
    pub async fn get(&self, ask: &Ask<'_>) -> Result<String, String> {
        let (t, what, page) = (std::time::Instant::now(), ask.what, &ask.page);
        let first = match self.once(ask, false).await {
            Ok(b) => {
                tracing::info!("抖音 {page}：deno 签名读到了 {what}，用了 {} 毫秒", t.elapsed().as_millis());
                return Ok(b);
            }
            Err(e) => e,
        };
        tracing::info!("抖音 {page}：deno 签名这次没读到（{first}），重取访客 cookie 和签名脚本再试一次");
        tokio::time::sleep(if self.pause.is_zero() { Duration::ZERO } else { Duration::from_secs(1) }).await;
        match self.once(ask, true).await {
            Ok(b) => {
                tracing::info!("抖音 {page}：第二次读到了 {what}，一共用了 {} 毫秒", t.elapsed().as_millis());
                Ok(b)
            }
            Err(second) => Err(format!("{second} (first try: {first})")),
        }
    }
}

/// 要请求的一个接口
pub struct Ask<'a> {
    /// 报错和日志里叫什么
    pub what: &'static str,
    /// 取访客 cookie 时打开哪条视频的 light 页
    pub light: &'a str,
    /// 从哪个网页请求的（Referer），比如 `/video/<编号>`
    pub page: String,
    /// 接口的路径
    pub path: &'static str,
    /// 这个接口自己的参数
    pub query: Vec<(&'static str, String)>,
    /// 回复能不能用
    pub ok: fn(&str) -> bool,
}

/// 请求的参数：接口自己的，加上每个接口都要的一套（2026-12-03 从真网页的请求里抄的，去掉和具体机器有关的值；和 [`UA`] 是同一套）
pub fn params(own: &[(&'static str, String)], uifid: &str) -> String {
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in [("device_platform", "webapp"), ("aid", "6383"), ("channel", "channel_pc_web")] {
        q.append_pair(k, v);
    }
    for (k, v) in own {
        q.append_pair(k, v);
    }
    for (k, v) in [
        ("update_version_code", "170400"),
        ("pc_client_type", "1"),
        ("pc_libra_divert", "Linux"),
        ("support_h265", "0"),
        ("support_dash", "0"),
        ("cpu_core_num", "8"),
        ("version_code", "190500"),
        ("version_name", "19.5.0"),
        ("cookie_enabled", "true"),
        ("screen_width", "1920"),
        ("screen_height", "1080"),
        ("browser_language", "zh-CN"),
        ("browser_platform", "Linux x86_64"),
        ("browser_name", "Chrome"),
        ("browser_version", "156.0.0.0"),
        ("browser_online", "true"),
        ("engine_name", "Blink"),
        ("engine_version", "156.0.0.0"),
        ("os_name", "Linux"),
        ("os_version", "x86_64"),
        ("device_memory", "8"),
        ("platform", "PC"),
        ("downlink", "10"),
        ("effective_type", "4g"),
        ("round_trip_time", "50"),
        ("uifid", uifid),
    ] {
        q.append_pair(k, v);
    }
    q.finish()
}

/// 脚本是别人的代码：它交回来的地址只认「原来那个接口、原来那些参数一个没变、另外多了签名」的。
/// 多出来的参数最多 8 个，整个地址不比原来长 1024 字节以上
pub fn same_request_signed(api: &str, signed: &str) -> bool {
    let (Ok(a), Ok(s)) = (url::Url::parse(api), url::Url::parse(signed)) else { return false };
    if (a.scheme(), a.host_str(), a.port_or_known_default(), a.path()) != (s.scheme(), s.host_str(), s.port_or_known_default(), s.path()) || !s.username().is_empty() || s.password().is_some() {
        return false;
    }
    let got: Vec<(String, String)> = s.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let orig: Vec<(String, String)> = a.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    orig.iter().all(|kv| got.contains(kv))
        && got.len() >= orig.len()
        && got.len() - orig.len() <= 8
        && got.iter().any(|(k, v)| k == "x-secsdk-web-signature" && !v.is_empty())
        && signed.is_ascii()
        && signed.len() <= api.len() + 1024
}

/// 网页 HTML 里签名脚本的 `<script src="…/security-secsdk/….js" project-id="34">`：返回（地址，项目号）。有好几个时要 runtime_bundler 那个
pub fn find_script(html: &str) -> Option<(String, String)> {
    static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"<script\b[^>]*>"#).unwrap());
    static SRC: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"\bsrc\s*=\s*"([^"]*/security-secsdk/[^"?]+\.js(?:\?[^"]*)?)""#).unwrap());
    static PID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"\bproject-id\s*=\s*"(\d{1,8})""#).unwrap());
    let mut found: Vec<(String, String)> = vec![];
    for t in TAG.find_iter(html) {
        let tag = t.as_str();
        if let (Some(s), Some(p)) = (SRC.captures(tag), PID.captures(tag)) {
            let src = s[1].replace("&amp;", "&");
            let src = if src.starts_with("//") { format!("https:{src}") } else { src };
            found.push((src, p[1].to_string()));
        }
    }
    found.iter().find(|(u, _)| u.contains("runtime_bundler")).or(found.first()).cloned()
}

/// 签名脚本的输出最多多大：真的只有一行签好的地址（几 KB）。脚本是网页给的代码，deno 的 256 MB 上限管不到它往外写多少，
/// 超时之前能写几 GB（2026-12-08 安全扫描 F16）
const MAX_OUTPUT: u64 = 1 << 20;

/// 在不给任何权限的 deno 里执行一段程序（从标准输入喂进去），返回它的标准输出。
/// 不能联网、不能读写文件、不能读环境变量、不能起进程；不读配置文件、不装也不取任何包
pub async fn run_sandboxed(deno: &Path, program: &str) -> Result<String, String> {
    use tokio::io::AsyncWriteExt;
    let mut c = tokio::process::Command::new(deno);
    c.args(["run", "--no-prompt", "--no-config", "--no-lock", "--no-npm", "--no-remote", "--ext=js", "--v8-flags=--max-old-space-size=256", "-"])
        .env("DENO_NO_UPDATE_CHECK", "1")
        .env("DENO_NO_PROMPT", "1")
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::tools::no_window(&mut c);
    let mut p = crate::tools::spawn(&mut c).map_err(|e| format!("sign: deno won't start: {e}"))?;
    let mut stdin = p.stdin.take().ok_or("sign: no stdin")?;
    let text = program.to_string();
    // 一边写一边读：程序有几十万字节，写完才读的话 deno 那边的输出一多就会互相卡住
    let feed = tokio::spawn(async move {
        let _ = stdin.write_all(text.as_bytes()).await;
        let _ = stdin.shutdown().await;
    });
    let res = tokio::time::timeout(SIGN_TIMEOUT, p.output_max(MAX_OUTPUT)).await;
    feed.abort();
    match res {
        // 超时：p 被丢掉时连同子进程一起结束
        Err(_) => Err(format!("sign: timed out after {}s", SIGN_TIMEOUT.as_secs())),
        Ok(Err(e)) => Err(format!("sign: {e}")),
        Ok(Ok(o)) => {
            let out = String::from_utf8_lossy(&o.stdout).to_string();
            if out.contains(MARK) || o.status.success() {
                Ok(out)
            } else {
                Err(format!("sign: deno exited with {:?}: {}", o.status.code(), head(&String::from_utf8_lossy(&o.stderr), 300)))
            }
        }
    }
}

async fn send(req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    match tokio::time::timeout(HTTP_TIMEOUT, req.send()).await {
        Ok(Ok(r)) => Ok(r),
        // 不带地址：里面可能有访客标识
        Ok(Err(e)) => Err(e.without_url().to_string()),
        Err(_) => Err("timeout".into()),
    }
}

/// 读回复正文，最多 `max` 字节
async fn body(mut resp: reqwest::Response, max: usize) -> Result<String, String> {
    let read = async {
        let mut buf: Vec<u8> = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url().to_string())? {
            if buf.len() + chunk.len() > max {
                return Err(format!("body larger than {max} bytes"));
            }
            buf.extend_from_slice(&chunk);
        }
        Ok(String::from_utf8_lossy(&buf).to_string())
    };
    tokio::time::timeout(HTTP_TIMEOUT, read).await.map_err(|_| "timeout reading body".to_string())?
}

fn head(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}

fn read_json<T: serde::de::DeserializeOwned>(f: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(f).ok()?).ok()
}

fn write_json<T: Serialize>(f: &Path, v: &T) {
    let res = (|| -> std::io::Result<()> {
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = f.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(v).unwrap_or_default())?;
        std::fs::rename(tmp, f)
    })();
    if let Err(e) = res {
        tracing::debug!("抖音：缓存没写成（{}）：{e}", f.display());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::extract::{Path as UrlPath, Query, State};
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// 测试用的 deno：这台机器上装了就用，没装的跳过（签名那一路的流程测试都要真的 deno）
    pub(crate) fn deno() -> Option<PathBuf> {
        let d = crate::tools::which("deno");
        if d.is_none() {
            eprintln!("这台机器上没有 deno，跳过签名的流程测试");
        }
        d
    }

    /// 本机的假抖音：light 页发访客 cookie、给出脚本地址；脚本是自己写的假签名脚本；详情接口核对签名、uifid、cookie
    #[derive(Default)]
    pub(crate) struct Fake {
        pub light: AtomicUsize,
        pub script: AtomicUsize,
        pub detail: AtomicUsize,
        /// 详情接口不认前几个访客（回 403），用来测「失败重取」
        pub reject_visitors: AtomicUsize,
        /// 详情接口一直回被拦的话
        pub always_block: std::sync::atomic::AtomicBool,
        /// light 页的 HTML 里不写脚本地址（用默认地址）
        pub no_tag: std::sync::atomic::AtomicBool,
        /// 详情请求带来的东西，留给断言看
        pub seen: Mutex<Vec<String>>,
    }

    /// 假的签名脚本。照真脚本的样子：包住 XMLHttpRequest.prototype.open，往地址后面加 timestamp 和 x-secsdk-web-signature，写一个 cookie。
    /// 顺便试着读文件、联网、读环境变量，把试的结果写进签名里（都该被拒绝）
    const FAKE_SCRIPT: &str = r#"(function () {
  var tag = document.currentScript;
  var pid = tag && tag.getAttribute('project-id');
  var probe = [];
  var done = 0;
  function note(name, ok) { probe.push(name + (ok ? '1' : '0')); done++; }
  import('node:fs').then(function (fs) { try { fs.readFileSync('/etc/hosts'); note('f', true); } catch (e) { note('f', false); } }, function () { note('f', false); });
  import('node:process').then(function (p) { try { var h = p.env.HOME; note('e', !!h); } catch (e) { note('e', false); } }, function () { note('e', false); });
  try { var ws = new WebSocket('ws://127.0.0.1:9/'); ws.onerror = function () {}; note('n', true); } catch (e) { note('n', false); }
  var open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (m, u) {
    var rest = Array.prototype.slice.call(arguments, 2);
    // 真脚本的初始化是异步的：三样都试完才开始签
    if (done >= 3 && String(u).indexOf('/aweme/v1/') >= 0) {
      u = u + '&timestamp=1796262712&x-secsdk-web-signature=' + ('p' + pid + probe.sort().join('')) ;
      document.cookie = 'x-web-secsdk-uid=fake-uid; path=/';
    }
    return open.apply(this, [m, u].concat(rest));
  };
})();"#;

    pub(crate) fn sample_detail(id: &str, note: bool) -> serde_json::Value {
        let mut d = serde_json::json!({"status_code": 0, "aweme_detail": {
            "aweme_id": id, "desc": "假服务上的视频 #测试", "create_time": 1796262712,
            "author": {"nickname": "某位作者", "sec_uid": "MS4wLjABAAAAexample"},
            "video": {"duration": 9000, "cover": {"url_list": ["https://p3-pc-sign.douyinpic.com/cover.jpeg"]},
                "play_addr": {"url_key": "k1", "width": 1920, "height": 1080, "data_size": 100, "url_list": ["https://v3-dy-o.zjcdn.com/k1/"]},
                "bit_rate": [{"gear_name": "normal_1080_0", "is_h265": 0, "FPS": 30, "bit_rate": 5000000,
                    "play_addr": {"url_key": "k1", "width": 1920, "height": 1080, "data_size": 100, "url_list": ["https://v3-dy-o.zjcdn.com/k1/"]}}]}
        }});
        if note {
            d["aweme_detail"]["images"] = serde_json::json!([{"url_list": ["https://p3-sign.douyinpic.com/a.webp", "https://p3-sign.douyinpic.com/a.jpeg"]}, {"url_list": ["https://p3-sign.douyinpic.com/b.jpeg"]}]);
        }
        d
    }

    async fn light(State(f): State<Arc<Fake>>, UrlPath(id): UrlPath<String>, headers: HeaderMap) -> impl IntoResponse {
        let n = f.light.fetch_add(1, Ordering::SeqCst) + 1;
        let host = headers.get("host").and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
        let tag = if f.no_tag.load(Ordering::SeqCst) { String::new() } else { format!(r#"<script src="http://{host}/obj/security-secsdk/runtime.js" project-id="207"></script><script nonce="x" src="http://{host}/obj/security-secsdk/runtime_bundler_34.js" project-id="34" x-nonce="argus"></script>"#) };
        let mut h = HeaderMap::new();
        h.append("set-cookie", format!("ttwid=tw{n}; Path=/; Domain=douyin.com; Max-Age=31536000; HttpOnly").parse().unwrap());
        h.append("set-cookie", "enter_pc_once=1; Path=/".parse().unwrap());
        h.append("set-cookie", format!("UIFID_TEMP=uifid{n}; Path=/; Secure").parse().unwrap());
        (h, format!("<html><head>{tag}</head><body>light {id}</body></html>"))
    }

    async fn script(State(f): State<Arc<Fake>>) -> impl IntoResponse {
        f.script.fetch_add(1, Ordering::SeqCst);
        ([("content-type", "application/javascript"), ("cache-control", "max-age=7200")], FAKE_SCRIPT)
    }

    async fn detail(State(f): State<Arc<Fake>>, Query(q): Query<HashMap<String, String>>, headers: HeaderMap) -> impl IntoResponse {
        f.detail.fetch_add(1, Ordering::SeqCst);
        let hv = |k: &str| headers.get(k).and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
        let cookie = hv("cookie");
        f.seen.lock().unwrap().push(format!("sig={} uifid={} hdr={} cookie={} ua={}", q.get("x-secsdk-web-signature").cloned().unwrap_or_default(), q.get("uifid").cloned().unwrap_or_default(), hv("uifid"), cookie, hv("user-agent")));
        let uifid = q.get("uifid").cloned().unwrap_or_default();
        if uifid.is_empty() || hv("uifid") != uifid || !cookie.contains(&format!("UIFID_TEMP={uifid}")) {
            return (StatusCode::FORBIDDEN, "Uifid Not Found".to_string());
        }
        if q.get("x-secsdk-web-signature").is_none() || q.get("timestamp").is_none() || !cookie.contains("x-web-secsdk-uid=fake-uid") {
            return (StatusCode::FORBIDDEN, "Signature Not Found".to_string());
        }
        // 带了 a_bogus 的回空（真的抖音 2026-12-03 就是这样）
        if q.contains_key("a_bogus") {
            return (StatusCode::OK, String::new());
        }
        if f.always_block.load(Ordering::SeqCst) {
            return (StatusCode::FORBIDDEN, "Blocked by ArgusSecurityPlugin Sign Invalid".to_string());
        }
        let n: usize = uifid.trim_start_matches("uifid").parse().unwrap_or(0);
        if n <= f.reject_visitors.load(Ordering::SeqCst) {
            return (StatusCode::FORBIDDEN, "Uifid Not Found".to_string());
        }
        let id = q.get("aweme_id").cloned().unwrap_or_default();
        if id == "1000000" {
            return (StatusCode::OK, r#"{"status_code":0,"aweme_detail":null,"filter_detail":{"detail_msg":"作品已失效"}}"#.to_string());
        }
        (StatusCode::OK, sample_detail(&id, id.starts_with('9')).to_string())
    }

    /// 合集和作者主页的列表：编号是 7000000000 的合集一共 5 条、一页 2 条；作者主页不登录只给第一页，第二页是空的（真的抖音 2026-12-30 就是这样）
    async fn list(Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
        let g = |k: &str| q.get(k).cloned().unwrap_or_default();
        if g("x-secsdk-web-signature").is_empty() {
            return (StatusCode::FORBIDDEN, "Signature Not Found".to_string());
        }
        let item = |n: u64| {
            serde_json::json!({"aweme_id": format!("770000000{n}"), "desc": format!("第 {n} 条 #话题"), 
            "mix_info": {"mix_id": "7000000000", "mix_name": "测试合集"}, "video": {"duration": 9000 * n, "cover": {"url_list": ["https://p3-pc-sign.douyinpic.com/c.jpeg"]}}})
        };
        let v = if g("mix_id") == "7000000002" {
            // 说还有，下一页却是空的
            match g("cursor").as_str() {
                "0" => serde_json::json!({"status_code": 0, "has_more": 1, "cursor": 2, "aweme_list": [item(1), item(2)]}),
                _ => serde_json::json!({"status_code": 0}),
            }
        } else if g("mix_id") == "7000000003" {
            // 说还有，翻页的位置却没动
            serde_json::json!({"status_code": 0, "has_more": 1, "cursor": 0, "aweme_list": [item(1), item(2)]})
        } else if g("mix_id") == "7000000000" {
            let at: u64 = g("cursor").parse().unwrap_or(0);
            let end = (at + 2).min(5);
            serde_json::json!({"status_code": 0, "has_more": u8::from(end < 5), "cursor": end, "aweme_list": (at + 1..=end).map(item).collect::<Vec<_>>()})
        } else {
            serde_json::json!({"status_code": 0, "has_more": 0, "cursor": 0, "aweme_list": []})
        };
        (StatusCode::OK, v.to_string())
    }

    /// 爬虫页（百度爬虫的 UA 才给 ld+json）
    async fn video_page(UrlPath(id): UrlPath<String>, headers: HeaderMap) -> impl IntoResponse {
        let ua = headers.get("user-agent").and_then(|h| h.to_str().ok()).unwrap_or("");
        if !ua.contains("Baiduspider") {
            return "<html><body>脚本验证页</body></html>".to_string();
        }
        format!(
            r#"<html><head><script data-rh="true" type="application/ld+json" nonce="n">{{"@context":"https://schema.org","@type":"BreadcrumbList","itemListElement":[{{"@type":"ListItem","position":1,"name":"抖音","item":"https://www.douyin.com"}},{{"@type":"ListItem","position":2,"name":"某位作者","item":"https://www.douyin.com/user/x"}},{{"@type":"ListItem","position":3,"name":"视频作品","item":"https://www.douyin.com/video/{id}"}}]}}</script>
<script data-rh="true" type="application/ld+json">{{"@context":"https://schema.org","@type":"VideoObject","name":"爬虫页上的标题 #话题 - 抖音","description":"爬虫页上的标题 #话题 - 某位作者于20261104发布在抖音","thumbnailUrl":["https://p3-pc-sign.douyinpic.com/cover~330.jpeg?a=1&amp;b=2"],"uploadDate":"2026-11-04T19:33:46+08:00Z","duration":"PT0H1M33S"}}</script></head><body></body></html>"#
        )
    }

    /// 起假服务，返回（来源，记数）
    pub(crate) async fn serve() -> (String, Arc<Fake>) {
        let f = Arc::new(Fake::default());
        let app = axum::Router::new()
            .route("/light/{id}", axum::routing::get(light))
            .route("/obj/security-secsdk/runtime_bundler_34.js", axum::routing::get(script))
            .route("/aweme/v1/web/aweme/detail/", axum::routing::get(detail))
            .route("/aweme/v1/web/mix/aweme/", axum::routing::get(list))
            .route("/video/{id}", axum::routing::get(video_page))
            .with_state(f.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        (origin, f)
    }

    pub(crate) fn signer(origin: &str, deno: PathBuf, cache: Option<PathBuf>) -> Signer {
        Signer { http: reqwest::Client::new(), deno, origin: origin.to_string(), cache, egress: "test".into(), pause: Duration::ZERO }
    }

    #[test]
    fn script_tag() {
        let html = r#"<head><script src="https://lf-security.bytegoofy.com/obj/security-secsdk/runtime.js" project-id="207" x-nonce="argus-csp-token"></script>
<script nonce="a" project-id="34" src="//lf-security.bytegoofy.com/obj/security-secsdk/runtime_bundler_34.js?x=1&amp;y=2"></script><script src="https://x/other.js"></script></head>"#;
        assert_eq!(find_script(html), Some(("https://lf-security.bytegoofy.com/obj/security-secsdk/runtime_bundler_34.js?x=1&y=2".into(), "34".into())));
        // 只有另一个项目的：用它
        assert_eq!(find_script(r#"<script src="https://a.example/obj/security-secsdk/runtime.js" project-id="207">"#).map(|x| x.1), Some("207".into()));
        assert_eq!(find_script("<script src=\"https://x/a.js\"></script>"), None);
    }

    #[test]
    fn detail_params() {
        let p = params(&[("aweme_id", "7704278089505695333".into())], "abc+/=");
        assert!(p.contains("aweme_id=7704278089505695333") && p.ends_with("uifid=abc%2B%2F%3D"));
        // 不带 a_bogus、msToken：带了假环境里算的 a_bogus 反而回空（S5）
        assert!(!p.contains("a_bogus") && !p.contains("msToken"));
    }

    #[test]
    fn signed_urls() {
        let api = "https://www.douyin.com/aweme/v1/web/aweme/detail/?aid=6383&aweme_id=7704278089505695333&uifid=a%2Fb";
        assert!(same_request_signed(api, &format!("{api}&timestamp=1796262712&x-secsdk-web-signature=ef454336b1f5a63465c08e3cf3c5bbf5")));
        // 换了主机、换了路径、改了原来的参数、没有签名、塞进一大堆东西：都不认
        for bad in [
            "https://evil.example/aweme/v1/web/aweme/detail/?aid=6383&aweme_id=7704278089505695333&uifid=a%2Fb&x-secsdk-web-signature=1",
            "https://www.douyin.com/aweme/v1/other/?aid=6383&aweme_id=7704278089505695333&uifid=a%2Fb&x-secsdk-web-signature=1",
            "https://www.douyin.com/aweme/v1/web/aweme/detail/?aid=6383&aweme_id=1&uifid=a%2Fb&x-secsdk-web-signature=1",
            "https://www.douyin.com/aweme/v1/web/aweme/detail/?aid=6383&aweme_id=7704278089505695333&uifid=a%2Fb&timestamp=1",
            "https://user@www.douyin.com/aweme/v1/web/aweme/detail/?aid=6383&aweme_id=7704278089505695333&uifid=a%2Fb&x-secsdk-web-signature=1",
            "http://www.douyin.com/aweme/v1/web/aweme/detail/?aid=6383&aweme_id=7704278089505695333&uifid=a%2Fb&x-secsdk-web-signature=1",
            "",
        ] {
            assert!(!same_request_signed(api, bad), "{bad}");
        }
        let many: String = (0..9).map(|i| format!("&k{i}=v")).collect();
        assert!(!same_request_signed(api, &format!("{api}&x-secsdk-web-signature=1{many}")));
    }

    #[test]
    fn script_urls() {
        let real = signer(ORIGIN, PathBuf::from("deno"), None);
        assert!(real.script_url_ok(DEFAULT_SCRIPT));
        for bad in ["http://lf-security.bytegoofy.com/a.js", "https://127.0.0.1/a.js", "https://user:pw@a.example/a.js", "https://localhost/a.js", "file:///etc/passwd", "not a url"] {
            assert!(!real.script_url_ok(bad), "{bad}");
        }
        let test = signer("http://127.0.0.1:9", PathBuf::from("deno"), None);
        assert!(test.script_url_ok("http://127.0.0.1:9/obj/security-secsdk/runtime_bundler_34.js"));
        assert!(!test.script_url_ok("http://127.0.0.1:99/x.js") && !test.script_url_ok(DEFAULT_SCRIPT));
    }

    /// 整条流程：light 页拿访客 cookie 和脚本地址 → 取脚本 → deno 里签 → 带着签名、uifid、两处 cookie 请求详情
    #[tokio::test]
    async fn signed_flow() {
        let Some(deno) = deno() else { return };
        let (origin, f) = serve().await;
        let cache = tempfile::tempdir().unwrap();
        let s = signer(&origin, deno, Some(cache.path().to_path_buf()));
        let body = s.fetch("7704278089505695333").await.unwrap();
        assert!(usable(&body) && body.contains("7704278089505695333"));
        assert_eq!((f.light.load(Ordering::SeqCst), f.script.load(Ordering::SeqCst), f.detail.load(Ordering::SeqCst)), (1, 1, 1));
        let seen = f.seen.lock().unwrap().join("\n");
        // 脚本看到的是 light 页里 project-id="34" 的那个标签；它试着读文件、读环境变量、联网，都被拒绝了（e0 f0 n0）
        assert!(seen.contains("sig=p34e0f0n0 "), "{seen}");
        assert!(seen.contains("uifid=uifid1 hdr=uifid1") && seen.contains("ttwid=tw1") && seen.contains("x-web-secsdk-uid=fake-uid") && seen.contains("Chrome/156"), "{seen}");
        // 第二条：访客 cookie 和脚本都用存着的，只多一次详情请求
        let b2 = s.fetch("9000001").await.unwrap();
        assert!(b2.contains("\"images\""));
        assert_eq!((f.light.load(Ordering::SeqCst), f.script.load(Ordering::SeqCst), f.detail.load(Ordering::SeqCst)), (1, 1, 2));
        // 换一个进程（内存里没有了）：从数据目录的缓存里拿，照样不重取
        MEM.lock().unwrap().visitors.remove(&s.visitor_key());
        MEM.lock().unwrap().scripts.remove(&s.origin);
        s.fetch("7704278089505695333").await.unwrap();
        assert_eq!((f.light.load(Ordering::SeqCst), f.script.load(Ordering::SeqCst)), (1, 1));
        assert!(cache.path().join("visitor-test.json").is_file() && cache.path().join("secsdk-runtime.json").is_file());
        // 视频没了也是一份能用的回复（换算那一层报「已删除」）
        assert!(s.fetch("1000000").await.unwrap().contains("作品已失效"));
    }

    /// 访客 cookie 不行了：重取一次就好；一直被拦：两次以后说原因
    #[tokio::test]
    async fn renews_visitor_then_gives_up() {
        let Some(deno) = deno() else { return };
        let (origin, f) = serve().await;
        f.reject_visitors.store(1, Ordering::SeqCst);
        let s = signer(&origin, deno, None);
        s.fetch("7704278089505695333").await.unwrap();
        // 第一个访客被拒，重取以后是第二个；脚本也重取了一次
        assert_eq!((f.light.load(Ordering::SeqCst), f.script.load(Ordering::SeqCst), f.detail.load(Ordering::SeqCst)), (2, 2, 2));
        f.always_block.store(true, Ordering::SeqCst);
        let e = s.fetch("7704278089505695333").await.unwrap_err();
        assert!(e.contains("HTTP 403") && e.contains("Sign Invalid") && e.contains("first try"), "{e}");
        assert_eq!(f.detail.load(Ordering::SeqCst), 4);
    }

    /// light 页里没写脚本地址：用默认的地址
    #[tokio::test]
    async fn default_script_url() {
        let Some(deno) = deno() else { return };
        let (origin, f) = serve().await;
        f.no_tag.store(true, Ordering::SeqCst);
        let s = signer(&origin, deno, None);
        s.fetch("7704278089505695333").await.unwrap();
        assert_eq!(f.script.load(Ordering::SeqCst), 1);
        assert!(f.seen.lock().unwrap()[0].contains("sig=p34"));
    }

    /// 签名进程什么权限都没有：读文件、写文件、读环境变量、联网、起进程、取远程模块都被拒绝
    #[tokio::test]
    async fn sandbox_has_no_permissions() {
        let Some(deno) = deno() else { return };
        let prog = r#"
const out = {};
const t = async (name, f) => { try { await f(); out[name] = "allowed"; } catch (e) { out[name] = e.name; } };
await t("read", () => Deno.readTextFile("/etc/hosts"));
await t("write", () => Deno.writeTextFile("captae-sandbox-test.txt", "x"));
await t("net", () => fetch("http://127.0.0.1:9/"));
await t("env", () => Deno.env.get("HOME"));
await t("run", () => new Deno.Command("echo", { args: ["x"] }).output());
await t("import", () => import("https://example.com/x.js"));
console.log("CAPTAE-SIGN|" + JSON.stringify(out));
"#;
        let out = run_sandboxed(&deno, prog).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(out.lines().find_map(|l| l.strip_prefix(MARK)).unwrap()).unwrap();
        for k in ["read", "write", "net", "env", "run", "import"] {
            assert!(v[k].as_str().is_some_and(|s| s != "allowed"), "{k}: {v}");
        }
        assert!(!std::path::Path::new("captae-sandbox-test.txt").exists());
        // 一直往外写的：到 1 MB 就停，不等到超时（安全扫描 F16）
        for out in ["log", "error"] {
            let t0 = std::time::Instant::now();
            let e = run_sandboxed(&deno, &format!("const s = 'x'.repeat(1 << 16); for (;;) console.{out}(s);")).await.unwrap_err();
            assert!(e.contains("over limit") && t0.elapsed() < SIGN_TIMEOUT, "{out}: {e} {:?}", t0.elapsed());
        }
        // 脚本里没人接的 Promise 出错、定时器里抛的错不会让签名进程退出（和浏览器里一样），照样签得出来
        let cfg = serde_json::json!({"script": "Promise.reject(new Error('stray')); setTimeout(() => { throw new Error('late'); }, 0); import('node:process').then(() => {}, () => {}); XMLHttpRequest.prototype.open = function (m, u) { this._u = u + '&x-secsdk-web-signature=still-signed'; };",
            "scriptUrl": "https://a.example/s.js", "projectId": "34", "api": "https://www.douyin.com/aweme/v1/web/aweme/detail/?aweme_id=1", "page": "https://www.douyin.com/video/1", "ua": UA, "cookie": "a=b", "waitMs": 500});
        let out = run_sandboxed(&deno, &format!("const CFG = {cfg};\n{ENV_JS}")).await.unwrap();
        assert!(out.contains("\"ok\":true") && out.contains("x-secsdk-web-signature=still-signed"), "{out}");
    }
}
