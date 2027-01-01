//! 网络：代理（跟随系统 / 不用 / 手动）和共用的 HTTP 客户端。
//!
//! reqwest 自带的「读系统代理」只读 HTTP、HTTPS 两项，不认系统设置里「忽略这些主机」的例外列表，
//! 也不会自动绕过 localhost；aria2c、ffmpeg 根本不读系统代理。只开系统代理、没开增强模式 / TUN 的用户，
//! M3U8 和直链就会连不上（DIAGNOSIS 第 6 节）。所以这里自己读系统设置（macOS `scutil --proxy`；Windows 注册表
//! Internet Settings；Linux 环境变量、GNOME 的 gsettings、KDE 的 kioslaverc），
//! 算出「实际要用的代理」，reqwest、aria2c、ffmpeg、yt-dlp 都用同一份：
//! - reqwest：`Proxy::http/https` + 例外列表
//! - aria2c：`--all-proxy` + `--no-proxy`（aria2 只支持 HTTP 代理）
//! - ffmpeg / ffprobe / yt-dlp：`http_proxy`、`https_proxy`、`no_proxy` 环境变量
//! - yt-dlp 手动模式另加 `--proxy`，「不用代理」时加 `--proxy ""`
//!
//! 设置里手动填的代理优先于系统代理。
//!
//! socks 代理（`socks5://`、`socks5h://`，可以带用户名密码）：reqwest 和 yt-dlp 认，aria2c 和 ffmpeg 不认、给了也是直连。
//! 所以 socks 时直链不交给 aria2c，用自己的下载器（engine/direct.rs）；要靠 ffmpeg 读网络地址的几步明确报错（见 `status` 和 docs/DESIGN.md 4.4）。
//! 代理地址里的密码不出现在状态、任务记录和错误原文里（`redact`、`scrub`）。
//!
//! 内网地址检查（`is_internal_ip`、`check_url`、`guard_url`、`build_guarded`）也在这里：服务器模式默认拦、桌面端默认不拦、
//! 浏览器插件交来的地址一律拦。要拦时外部程序从本机过滤代理出网（[`gate`]），它们跟的跳转、自己解析的域名也查得到。

pub mod gate;

use crate::config::Settings;
use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 共用的 HTTP 客户端类型（命令行等不直接依赖 reqwest 的地方用这个名字）
pub use reqwest::Client as HttpClient;

/// 和 Chrome 一样的 UA：有的网站对陌生 UA 直接 403。
pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/129.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 跟随系统
    System,
    /// 不用代理
    Off,
    /// 手动指定
    Manual,
}

impl Mode {
    pub fn parse(s: &str) -> Mode {
        match s.trim() {
            "none" | "off" | "direct" => Mode::Off,
            "manual" => Mode::Manual,
            _ => Mode::System,
        }
    }
}

/// 系统设置里的代理（macOS `scutil --proxy`、Windows 注册表、Linux 环境变量 / GNOME / KDE 的结果）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SystemProxy {
    /// "127.0.0.1:6152"
    pub http: Option<String>,
    pub https: Option<String>,
    pub socks: Option<String>,
    /// 不走代理的主机（系统设置里「忽略这些主机与域的代理设置」）
    pub exceptions: Vec<String>,
    /// 开了「自动代理配置（PAC）」：Captae 算不了 PAC，按直连处理
    pub pac: bool,
}

/// 解析 `scutil --proxy` 的输出。
pub fn parse_scutil(text: &str) -> SystemProxy {
    let mut kv = std::collections::HashMap::new();
    let mut exceptions = vec![];
    let mut in_exc = false;
    for l in text.lines().map(str::trim) {
        if l.starts_with("ExceptionsList") {
            in_exc = true;
            continue;
        }
        if in_exc {
            if l.starts_with('}') {
                in_exc = false;
            } else if let Some((_, v)) = l.split_once(" : ") {
                exceptions.push(v.trim().to_string());
            }
            continue;
        }
        if let Some((k, v)) = l.split_once(" : ") {
            kv.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let on = |k: &str| kv.get(k).map(|v| v == "1").unwrap_or(false);
    let hp = |enable: &str, host: &str, port: &str| -> Option<String> {
        if !on(enable) {
            return None;
        }
        let h = kv.get(host).filter(|h| !h.is_empty())?;
        Some(match kv.get(port) {
            Some(p) if !p.is_empty() && p != "0" => format!("{h}:{p}"),
            _ => h.clone(),
        })
    };
    SystemProxy {
        http: hp("HTTPEnable", "HTTPProxy", "HTTPPort"),
        https: hp("HTTPSEnable", "HTTPSProxy", "HTTPSPort"),
        socks: hp("SOCKSEnable", "SOCKSProxy", "SOCKSPort"),
        exceptions,
        pac: on("ProxyAutoConfigEnable"),
    }
}

#[cfg(target_os = "macos")]
fn read_system() -> Option<SystemProxy> {
    let out = std::process::Command::new("/usr/sbin/scutil").arg("--proxy").stdin(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| parse_scutil(&String::from_utf8_lossy(&out.stdout)))
}

/// Windows：读「设置 › 网络 › 代理」（`HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`）。
/// 没开手动代理时退回环境变量（命令行用户常这样设），都没有就是直连
#[cfg(windows)]
fn read_system() -> Option<SystemProxy> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let env = from_env(|k| std::env::var(k).ok());
    let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings") else { return Some(env) };
    let enable: u32 = k.get_value("ProxyEnable").unwrap_or(0);
    let server: String = k.get_value("ProxyServer").unwrap_or_default();
    let bypass: String = k.get_value("ProxyOverride").unwrap_or_default();
    let pac: String = k.get_value("AutoConfigURL").unwrap_or_default();
    let sys = parse_windows(enable != 0, &server, &bypass, &pac);
    if sys.http.is_none() && sys.https.is_none() && sys.socks.is_none() && (env.http.is_some() || env.https.is_some() || env.socks.is_some()) {
        return Some(SystemProxy { pac: sys.pac, ..env });
    }
    Some(sys)
}

/// Linux：先看环境变量（`http_proxy` 这些，终端、很多发行版的登录脚本会设）；没有再读桌面的设置：
/// KDE 桌面先读 KDE 的（`~/.config/kioslaverc`），别的桌面先读 GNOME 的（`gsettings`，Ubuntu、Fedora 默认的桌面），
/// gsettings 不在就算了
#[cfg(all(unix, not(target_os = "macos")))]
fn read_system() -> Option<SystemProxy> {
    let env = from_env(|k| std::env::var(k).ok());
    if env.http.is_some() || env.https.is_some() || env.socks.is_some() {
        return Some(env);
    }
    let kde_first = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_uppercase().contains("KDE"));
    let gnome = || {
        let out = std::process::Command::new("gsettings").args(["list-recursively", "org.gnome.system.proxy"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| parse_gsettings(&String::from_utf8_lossy(&out.stdout))).flatten()
    };
    let kde = || {
        let home = crate::util::home_dir();
        let cfg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"));
        parse_kioslaverc(&std::fs::read_to_string(cfg.join("kioslaverc")).ok()?)
    };
    let found = if kde_first { kde().or_else(gnome) } else { gnome().or_else(kde) };
    Some(found.unwrap_or(env))
}

#[cfg(not(any(unix, windows)))]
fn read_system() -> Option<SystemProxy> {
    Some(from_env(|k| std::env::var(k).ok()))
}

/// 「http://127.0.0.1:7890/」→「127.0.0.1:7890」（系统代理里只记主机和端口，协议另外按种类加）
fn host_port(u: &str) -> String {
    let u = u.trim();
    let u = u.split_once("://").map(|(_, r)| r).unwrap_or(u);
    u.trim_end_matches('/').to_string()
}

/// 环境变量里的代理：`http_proxy`、`https_proxy`、`all_proxy`（socks 开头的当 socks）、`no_proxy`，大小写都认
pub fn from_env(get: impl Fn(&str) -> Option<String>) -> SystemProxy {
    let env = |ks: &[&str]| ks.iter().find_map(|k| get(k).filter(|v| !v.trim().is_empty()));
    let all = env(&["all_proxy", "ALL_PROXY"]);
    let all_socks = all.as_deref().is_some_and(|a| a.trim().to_ascii_lowercase().starts_with("socks"));
    let (all_http, socks) = match all {
        Some(a) if all_socks => (None, Some(host_port(&a))),
        Some(a) => (Some(host_port(&a)), None),
        None => (None, None),
    };
    SystemProxy {
        http: env(&["http_proxy", "HTTP_PROXY"]).map(|u| host_port(&u)).or_else(|| all_http.clone()),
        https: env(&["https_proxy", "HTTPS_PROXY"]).map(|u| host_port(&u)).or(all_http),
        socks,
        exceptions: env(&["no_proxy", "NO_PROXY"]).map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default(),
        pac: false,
    }
}

/// Windows 的代理设置。`server` 有两种写法：`127.0.0.1:7890`（所有协议用同一个），或者按协议分开的
/// `http=127.0.0.1:7890;https=127.0.0.1:7890;socks=127.0.0.1:7891`（「socks=」是 SOCKS，按 socks5 用）。
/// `bypass`（ProxyOverride）用分号隔开：`<local>` 表示不带点的主机名，这里认不了，跳过；`127.*`、`192.168.*` 换成网段写法。
/// `pac` 是 AutoConfigURL（PAC 脚本地址），Captae 算不了 PAC，按直连处理（和 macOS 一样）
pub fn parse_windows(enable: bool, server: &str, bypass: &str, pac: &str) -> SystemProxy {
    let mut p = SystemProxy { pac: !pac.trim().is_empty(), ..Default::default() };
    if !enable || server.trim().is_empty() {
        return p;
    }
    if server.contains('=') {
        for part in server.split(';').map(str::trim).filter(|x| !x.is_empty()) {
            let Some((k, v)) = part.split_once('=') else { continue };
            let v = host_port(v);
            if v.is_empty() {
                continue;
            }
            match k.trim().to_ascii_lowercase().as_str() {
                "http" => p.http = Some(v),
                "https" => p.https = Some(v),
                "socks" => p.socks = Some(v),
                _ => {}
            }
        }
    } else {
        let v = host_port(server.split(';').next().unwrap_or(""));
        p.http = Some(v.clone());
        p.https = Some(v);
    }
    p.exceptions = bypass.split(';').map(str::trim).filter(|e| !e.is_empty() && *e != "<local>").map(wildcard_net).collect();
    p
}

/// `127.*` → `127.0.0.0/8`、`192.168.*` → `192.168.0.0/16`（reqwest、aria2 认网段，不认这种通配）；别的原样
fn wildcard_net(e: &str) -> String {
    let Some(head) = e.strip_suffix(".*") else { return e.to_string() };
    let parts: Vec<&str> = head.split('.').collect();
    if parts.is_empty() || parts.len() > 3 || !parts.iter().all(|x| x.parse::<u8>().is_ok()) {
        return e.to_string();
    }
    let mut oct: Vec<&str> = parts.clone();
    oct.resize(4, "0");
    format!("{}/{}", oct.join("."), parts.len() * 8)
}

/// GNOME 的代理设置（`gsettings list-recursively org.gnome.system.proxy` 的输出）。
/// mode 是 none 时返回直连；auto（自动配置）当 PAC；manual 读各协议的主机、端口和 ignore-hosts。
/// 没有 mode 这一行（输出不对）时 None
pub fn parse_gsettings(text: &str) -> Option<SystemProxy> {
    let mut kv = std::collections::HashMap::new();
    for l in text.lines() {
        let mut it = l.trim().splitn(3, ' ');
        let (Some(schema), Some(key), Some(val)) = (it.next(), it.next(), it.next()) else { continue };
        kv.insert(format!("{schema} {key}"), val.trim().to_string());
    }
    let unq = |v: &str| v.trim().trim_matches('\'').to_string();
    let mode = unq(kv.get("org.gnome.system.proxy mode")?);
    let mut p = SystemProxy::default();
    match mode.as_str() {
        "manual" => {}
        "auto" => {
            p.pac = true;
            return Some(p);
        }
        _ => return Some(p),
    }
    let hp = |proto: &str| -> Option<String> {
        let host = unq(kv.get(&format!("org.gnome.system.proxy.{proto} host"))?);
        if host.is_empty() {
            return None;
        }
        // 端口：「8080」或「uint32 8080」
        let port = kv.get(&format!("org.gnome.system.proxy.{proto} port")).and_then(|v| v.split_whitespace().last()).and_then(|v| v.parse::<u32>().ok()).filter(|p| *p > 0);
        Some(match port {
            Some(port) => format!("{}:{port}", host_port(&host)),
            None => host_port(&host),
        })
    };
    p.http = hp("http");
    p.https = hp("https");
    p.socks = hp("socks");
    if let Some(list) = kv.get("org.gnome.system.proxy ignore-hosts") {
        p.exceptions = list.trim_start_matches("@as").trim().trim_start_matches('[').trim_end_matches(']').split(',').map(unq).filter(|x| !x.is_empty()).collect();
    }
    Some(p)
}

/// KDE 的代理设置（`~/.config/kioslaverc` 的 [Proxy Settings]）。ProxyType：0 直连、1 手动、2 PAC 脚本、3 自动发现（当 PAC）、
/// 4 用环境变量（上面已经读过环境变量了，这里当直连）。地址写成 `http://127.0.0.1 8080`（空格隔开端口）或 `http://127.0.0.1:8080`。
/// 没有 [Proxy Settings] 时 None
pub fn parse_kioslaverc(text: &str) -> Option<SystemProxy> {
    let mut in_sec = false;
    let mut kv = std::collections::HashMap::new();
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            in_sec = l == "[Proxy Settings]";
            continue;
        }
        if in_sec {
            if let Some((k, v)) = l.split_once('=') {
                kv.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    if kv.is_empty() {
        return None;
    }
    let mut p = SystemProxy::default();
    match kv.get("ProxyType").map(String::as_str) {
        Some("1") => {}
        Some("2") | Some("3") => {
            p.pac = true;
            return Some(p);
        }
        _ => return Some(p),
    }
    let hp = |k: &str| -> Option<String> {
        let v = kv.get(k)?.trim();
        if v.is_empty() {
            return None;
        }
        let v = host_port(v);
        Some(match v.split_once(' ') {
            Some((h, port)) if !port.trim().is_empty() && port.trim() != "0" => format!("{h}:{}", port.trim()),
            Some((h, _)) => h.to_string(),
            None => v,
        })
    };
    p.http = hp("httpProxy");
    p.https = hp("httpsProxy");
    p.socks = hp("socksProxy");
    // ReversedException=true 是「只有这些走代理」，Captae 表达不了，不加例外
    if kv.get("ReversedException").map(String::as_str) != Some("true") {
        p.exceptions = kv.get("NoProxyFor").map(|v| v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
    }
    Some(p)
}

type SysCache = Mutex<Option<(Instant, Option<SystemProxy>)>>;
static SYS: once_cell::sync::Lazy<SysCache> = once_cell::sync::Lazy::new(|| Mutex::new(None));
const SYS_TTL: Duration = Duration::from_secs(30);

/// 系统代理（30 秒内复用上一次读到的结果；读不了时 None）。
pub fn system_proxy() -> Option<SystemProxy> {
    let mut g = SYS.lock().unwrap();
    if let Some((t, v)) = g.as_ref() {
        if t.elapsed() < SYS_TTL {
            return v.clone();
        }
    }
    let v = read_system();
    *g = Some((Instant::now(), v.clone()));
    v
}

/// 实际要用的代理。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Effective {
    /// system / manual / none
    pub mode: &'static str,
    /// 给 http:// 地址用的代理：`http://host:port` 或 `socks5://host:port`；None = 直连
    pub http: Option<String>,
    /// 给 https:// 地址用的代理
    pub https: Option<String>,
    /// 不走代理的主机（已经把 `*.local` 换成 `.local`，并加上 localhost）
    #[serde(rename = "noProxy")]
    pub no_proxy: Vec<String>,
    /// 系统代理读不出来（scutil 出错这类）：交给 reqwest 自己读
    #[serde(skip)]
    pub unknown: bool,
    /// 系统开了 PAC，Captae 按直连处理
    pub pac: bool,
}

impl Effective {
    pub fn direct() -> Effective {
        Effective { mode: "none", http: None, https: None, no_proxy: vec![], unknown: false, pac: false }
    }
    /// aria2c / ffmpeg 能用的 HTTP 代理（它们不支持 socks）
    pub fn http_only(&self) -> Option<&str> {
        self.https.as_deref().or(self.http.as_deref()).filter(|u| u.starts_with("http://") || u.starts_with("https://"))
    }
    pub fn no_proxy_list(&self) -> String {
        self.no_proxy.join(",")
    }
    /// 有没有在走代理（给界面显示）
    pub fn active(&self) -> bool {
        self.http.is_some() || self.https.is_some()
    }
    /// 系统代理读不出来时改成读环境变量（要自己排代理先后的地方用：`build_guarded`、[`gate`]）
    fn known(&self) -> Effective {
        if self.unknown {
            from_system(&from_env(|k| std::env::var(k).ok()))
        } else {
            self.clone()
        }
    }
}

/// 「127.0.0.1:6152」→「http://127.0.0.1:6152」；已经带协议的原样返回。
fn with_scheme(s: &str, scheme: &str) -> String {
    if s.contains("://") {
        s.to_string()
    } else {
        format!("{scheme}://{s}")
    }
}

fn normalize_exceptions(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = list
        .iter()
        .map(|e| e.trim())
        .filter(|e| !e.is_empty() && *e != "*")
        .map(|e| e.strip_prefix('*').unwrap_or(e).to_string())
        .collect();
    for d in ["localhost", "127.0.0.1", "::1"] {
        if !out.iter().any(|x| x == d) {
            out.push(d.to_string());
        }
    }
    out
}

/// 按设置算出实际要用的代理。
pub fn effective(s: &Settings) -> Effective {
    effective_from(&s.proxy_mode, &s.proxy_url)
}

pub fn effective_from(mode: &str, manual: &str) -> Effective {
    match Mode::parse(mode) {
        Mode::Off => Effective::direct(),
        Mode::Manual => {
            let u = manual.trim();
            if u.is_empty() {
                return Effective { mode: "manual", ..Effective::direct() };
            }
            let u = with_scheme(u, "http");
            remember_secret(&u);
            Effective { mode: "manual", http: Some(u.clone()), https: Some(u), no_proxy: normalize_exceptions(&[]), unknown: false, pac: false }
        }
        Mode::System => match system_proxy() {
            None => Effective { mode: "system", unknown: true, ..Effective::direct() },
            Some(sp) => from_system(&sp),
        },
    }
}

/// 系统设置里的代理 → 实际要用的（没有 http / https 那一项时用 socks）
fn from_system(sp: &SystemProxy) -> Effective {
    let socks = sp.socks.as_deref().map(|x| with_scheme(x, "socks5"));
    let http = sp.http.as_deref().map(|x| with_scheme(x, "http")).or_else(|| socks.clone());
    let https = sp.https.as_deref().map(|x| with_scheme(x, "http")).or_else(|| socks.clone());
    // 环境变量里的代理可能带用户名密码
    [&http, &https].into_iter().flatten().for_each(|u| remember_secret(u));
    Effective { mode: "system", http, https, no_proxy: normalize_exceptions(&sp.exceptions), unknown: false, pac: sp.pac }
}

/// 例外列表里有没有这个主机：`example.com`、`.example.com`（它和它下面的）、IP、网段（`192.168.0.0/16`）
fn bypassed(host: &str, list: &[String]) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
    let ip: Option<std::net::IpAddr> = host.parse().ok();
    list.iter().any(|e| {
        let e = e.trim().to_ascii_lowercase();
        if let Some(ip) = ip {
            return match e.split_once('/') {
                Some((net, bits)) => match (net.parse::<std::net::IpAddr>(), bits.parse::<u32>()) {
                    (Ok(net), Ok(bits)) => in_net(ip, net, bits),
                    _ => false,
                },
                None => e.parse::<std::net::IpAddr>().is_ok_and(|x| x == ip),
            };
        }
        let d = e.trim_start_matches('.');
        !d.is_empty() && (host == d || host.ends_with(&format!(".{d}")))
    })
}

fn in_net(ip: std::net::IpAddr, net: std::net::IpAddr, bits: u32) -> bool {
    use std::net::IpAddr::{V4, V6};
    match (ip, net) {
        (V4(a), V4(n)) if bits <= 32 => {
            let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
            u32::from(a) & mask == u32::from(n) & mask
        }
        (V6(a), V6(n)) if bits <= 128 => {
            let mask = if bits == 0 { 0 } else { u128::MAX << (128 - bits) };
            u128::from(a) & mask == u128::from(n) & mask
        }
        _ => false,
    }
}

/// 代理地址的协议（小写）：`socks5h://…` → `socks5h`
fn proxy_scheme(proxy: &str) -> String {
    proxy.trim().split("://").next().unwrap_or("").to_ascii_lowercase()
}

/// 这个代理是不是让代理那头解析域名（http / https 代理、socks5h、socks4a）；`socks5://`、`socks4://` 是本机解析
fn remote_dns(proxy: &str) -> bool {
    let p = proxy.trim().to_ascii_lowercase();
    !(p.starts_with("socks5://") || p.starts_with("socks4://"))
}

impl Effective {
    /// 这个地址实际走哪个代理（看协议和例外列表）；None = 直连。系统代理读不出来（`unknown`）时也是 None
    pub fn proxy_for(&self, url: &url::Url) -> Option<&str> {
        let p = match url.scheme() {
            "https" => self.https.as_deref(),
            _ => self.http.as_deref(),
        }?;
        if url.host_str().is_some_and(|h| bypassed(h, &self.no_proxy)) {
            return None;
        }
        Some(p)
    }

    /// 这个地址走的是不是 socks 代理（aria2c、ffmpeg 都不支持，交给它们就成了直连）
    pub fn socks_for(&self, url: &str) -> bool {
        url::Url::parse(url).ok().and_then(|u| self.proxy_for(&u).map(|p| p.trim().to_ascii_lowercase().starts_with("socks"))).unwrap_or(false)
    }

    /// 有没有哪种地址走 socks 代理
    pub fn socks(&self) -> bool {
        [&self.http, &self.https].into_iter().flatten().any(|p| p.trim().to_ascii_lowercase().starts_with("socks"))
    }
}

/// 共用的 HTTP 客户端（M3U8、直链 HEAD、自动更新、翻译接口）。
pub fn build_client(s: &Settings) -> reqwest::Client {
    build_with(&effective(s))
}

pub fn build_with(eff: &Effective) -> reqwest::Client {
    let mut b = reqwest::Client::builder().user_agent(UA).connect_timeout(Duration::from_secs(15));
    if eff.unknown {
        // 读不到系统代理：交给 reqwest 自己读（macos-system-configuration / 环境变量）
    } else if !eff.active() {
        b = b.no_proxy();
    } else {
        b = with_proxies(b, eff);
    }
    finish(b)
}

fn with_proxies(mut b: reqwest::ClientBuilder, eff: &Effective) -> reqwest::ClientBuilder {
    let np = || reqwest::NoProxy::from_string(&eff.no_proxy_list());
    if let Some(Ok(p)) = eff.http.as_deref().map(reqwest::Proxy::http) {
        b = b.proxy(p.no_proxy(np()));
    }
    if let Some(Ok(p)) = eff.https.as_deref().map(reqwest::Proxy::https) {
        b = b.proxy(p.no_proxy(np()));
    }
    b
}

fn finish(b: reqwest::ClientBuilder) -> reqwest::Client {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let b = match platform_tls() {
        Some(tls) => b.use_preconfigured_tls(tls),
        None => b,
    };
    b.build().unwrap_or_else(|_| reqwest::Client::new())
}

// ------------------------------------------------------------------ 内网地址检查

/// 被内网地址检查拦下的请求：放在 reqwest 的错误链里（`blocked_in` 认它），`errors::from_reqwest` 据此换成一句说得清的话
#[derive(Debug)]
pub struct Blocked {
    /// 被拦的主机名（写明内网 IP 的请求在连接前就挡掉了，那时不知道是哪个，留空）
    pub host: String,
}

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "internal address blocked: {}", self.host)
    }
}

impl std::error::Error for Blocked {}

/// 这个 IP 是不是这台机器自己或内网里的：回环、私网、链路本地（含 169.254.169.254 这类云平台的元数据地址）、
/// 运营商级 NAT 的 100.64.0.0/10（阿里云的元数据地址 100.100.100.200 在里面）、唯一本地和链路本地的 IPv6、
/// 里面包着 IPv4 的 IPv6（映射、兼容、NAT64、6to4）按包着的那个算。
/// 198.18.0.0/15 不算：Surge、Clash 的增强模式把所有域名都解析成这一段的假地址，算进去的话开着它们什么都下不了。
/// fc00::/18 也不算，同一个道理：sing-box 的假地址模式给 IPv6 用的是这一段（它文档里很长时间的示例写法，现成的配置大多照抄；
/// 2026-12 核对时文档已经换成 2001:2::/48，那是公网段，本来就不算）。域名解析出来的地址里有一个算内网就整个拦下，
/// 所以只放过 IPv4 的那一段不够。真的内网用的唯一本地地址在 fd00::/8（fc00::/8 这一半没有分配出去用）
pub fn is_internal_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(a) => internal_v4(a),
        std::net::IpAddr::V6(a) => internal_v6(a),
    }
}

fn internal_v4(a: std::net::Ipv4Addr) -> bool {
    let o = a.octets();
    a.is_loopback() || a.is_private() || a.is_link_local() || a.is_multicast()
        // 0.0.0.0/8（「这台机器」）
        || o[0] == 0
        // 100.64.0.0/10：运营商级 NAT，阿里云的元数据地址 100.100.100.200、Tailscale 都在这一段
        || (o[0] == 100 && o[1] & 0xc0 == 64)
        // 192.0.0.0/24：协议保留，Oracle 云的元数据地址 192.0.0.192 在这一段
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        // 240.0.0.0/4：保留，含广播地址
        || o[0] >= 240
}

fn internal_v6(a: std::net::Ipv6Addr) -> bool {
    let s = a.segments();
    let v4 = |hi: u16, lo: u16| internal_v4(std::net::Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8));
    // ::、::1，和 ::a.b.c.d（IPv4 兼容，已经废弃，系统照样认）
    if s[..6] == [0; 6] {
        return a.is_unspecified() || a.is_loopback() || v4(s[6], s[7]);
    }
    // ::ffff:a.b.c.d（映射到 IPv4）
    if s[..5] == [0; 5] && s[5] == 0xffff {
        return v4(s[6], s[7]);
    }
    // NAT64：64:ff9b::/96 和本地用的 64:ff9b:1::/48，最后 32 位是 IPv4
    if s[0] == 0x64 && s[1] == 0xff9b && (s[2..6] == [0; 4] || s[2] == 1) {
        return s[2] == 1 || v4(s[6], s[7]);
    }
    // 6to4：2002:a.b.c.d::/48
    if s[0] == 0x2002 {
        return v4(s[1], s[2]);
    }
    // fc00::/18：代理的假地址，不算（见 is_internal_ip 的说明）
    if s[0] == 0xfc00 && s[1] & 0xc000 == 0 {
        return false;
    }
    // 唯一本地 fc00::/7、链路本地 fe80::/10、站点本地 fec0::/10（已经废弃）、多播 ff00::/8
    s[0] & 0xfe00 == 0xfc00 || s[0] & 0xffc0 == 0xfe80 || s[0] & 0xffc0 == 0xfec0 || s[0] & 0xff00 == 0xff00
}

/// 主机名（网址里的那一段）是不是内网的：写明的内网 IP，或者 localhost、`.local`、`.internal`、`.lan`、`.home.arpa` 这类只在本机和内网里有意义的名字、不带点的名字
pub fn is_internal_host(host: &str) -> bool {
    let h = host.trim().trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_ascii_lowercase();
    if let Ok(ip) = h.parse::<std::net::IpAddr>() {
        return is_internal_ip(ip);
    }
    // 十进制、十六进制、八进制、缺段写法的 IPv4（`2130706433`、`0x7f.1`）：照网址的规矩解析一次，是 IP 就按 IP 算
    if let Ok(u) = url::Url::parse(&format!("http://{h}/")) {
        if let Some(url::Host::Ipv4(ip)) = u.host() {
            return internal_v4(ip);
        }
    }
    h.is_empty() || !h.contains('.') || [".localhost", ".local", ".localdomain", ".internal", ".lan", ".home.arpa"].iter().any(|s| h.ends_with(s))
}

/// 主机名写明了是内网的：不许
fn check_host(host: &str) -> Result<(), Blocked> {
    if is_internal_host(host) {
        return Err(Blocked { host: host.to_string() });
    }
    Ok(())
}

/// 解析域名（走系统的解析）。第二个值：测试里当成外网替身的名字（`test_dns`），正式版永远是 false
async fn lookup(host: &str) -> std::io::Result<(Vec<std::net::IpAddr>, bool)> {
    #[cfg(any(test, debug_assertions))]
    if let Some(v) = test_dns::get(host) {
        return Ok(v);
    }
    let host = host.to_string();
    Ok((tokio::net::lookup_host((host, 0)).await?.map(|a| a.ip()).collect(), false))
}

/// 这个地址能不能去连：只许 http / https；主机是内网的不许；不经代理（或者代理让本机解析域名）时先解析一次，解析出来有一个是内网地址就不许。
/// 走 http 代理、socks5h 时域名由代理那头解析，这里看不到真地址，只拦得到写明的内网 IP 和内网名字。
/// 交给 aria2c、yt-dlp、ffmpeg 之前用它查；Captae 自己的请求用 `build_guarded` 的客户端，跳转以后的地址也拦得到
pub async fn check_url(url: &str, eff: &Effective) -> Result<(), crate::errors::Failure> {
    let u = url::Url::parse(url.trim()).map_err(|_| blocked_failure(url))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(blocked_failure(url));
    }
    let Some(host) = u.host_str() else { return Err(blocked_failure(url)) };
    if is_internal_host(host) {
        return Err(blocked_failure(url));
    }
    if !matches!(u.host(), Some(url::Host::Domain(_))) || eff.proxy_for(&u).is_some_and(remote_dns) {
        return Ok(());
    }
    // 解析不出来的照常往下走（真去连的时候一样解析不出来）；解析太久的不放行：对方可以故意拖着这一次、等检查过了再答
    match tokio::time::timeout(Duration::from_secs(10), lookup(host)).await {
        Ok(Ok((ips, public))) if !public && ips.iter().any(|ip| is_internal_ip(*ip)) => Err(blocked_failure(url)),
        Ok(_) => Ok(()),
        Err(_) => Err(crate::errors::Failure::new(crate::errors::ErrorCode::Network, crate::tr!("解析这个地址的域名太久了，过一会儿再试"), format!("dns lookup timed out: {host}"))),
    }
}

/// 读正文，最多 `max` 字节，再多就停下报错（对方能一直发，不能整个读进内存）
pub async fn read_body(mut r: reqwest::Response, max: usize) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(c) = r.chunk().await? {
        if out.len() + c.len() > max {
            anyhow::bail!("response over {max} bytes");
        }
        out.extend_from_slice(&c);
    }
    Ok(out)
}

/// 交给外部程序（aria2c、yt-dlp、ffmpeg）或者不是 `Core::http` 的客户端之前查一次：这个工具箱要拦内网地址（`Toolbox::block_internal`，
/// 服务器模式、设置里打开了、或者这次的地址是网页给的）时照 `check_url` 查，不拦时直接放行。
/// 外部程序自己跟着跳转走、自己再解析一次域名，这两样这里管不到，由过滤代理管（[`gate`]，`Toolbox::prepare` 设上）
pub async fn guard_url(tools: &crate::tools::Toolbox, url: &str) -> anyhow::Result<()> {
    if tools.block_internal {
        check_url(url, &tools.proxy()).await?;
    }
    Ok(())
}

/// 这一步要靠 ffmpeg（或者 aria2c）自己去读网络地址，它不支持 socks 代理：明说做不了，不悄悄直连。`step` 是这一步叫什么
pub fn no_socks(step: &str, url: &str) -> crate::errors::Failure {
    crate::errors::Failure::new(crate::errors::ErrorCode::Unsupported, crate::tr!("{step}这一步不支持 socks 代理，换成 http 代理再试", step = step), format!("ffmpeg cannot use a socks proxy: {url}")).with_reason("socks_proxy")
}

/// 被拦时给人看的那句话
pub fn blocked_failure(url: &str) -> crate::errors::Failure {
    crate::errors::Failure::new(crate::errors::ErrorCode::Unavailable, crate::tr!("这个地址在这台机器上或内网里，Captae 不读这类地址"), format!("internal address blocked: {url}")).with_reason("internal_address")
}

/// 这个错误是不是内网地址检查拦下的（顺着错误链找 `Blocked`）
pub fn blocked_in(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut cur = Some(e);
    while let Some(x) = cur {
        if x.is::<Blocked>() {
            return true;
        }
        cur = x.source();
    }
    false
}

/// 带内网地址检查的 HTTP 客户端：代理设置和 `build_with` 一样，另外
/// - 写明内网 IP、内网名字的请求，连接前就挡掉（包括跳转以后的、M3U8 列表里写的）；
/// - 本机解析域名时，解析出来有内网地址的不连（解析和连接用的是同一份结果，中途换不了）。
pub fn build_guarded(eff: &Effective) -> reqwest::Client {
    // 系统代理读不出来时 `build_with` 交给 reqwest 自己读；这里要自己排代理的先后，改成读环境变量（reqwest 自己读的主要也是它）
    let eff = &eff.known();
    let mut b = reqwest::Client::builder().user_agent(UA).connect_timeout(Duration::from_secs(15)).no_proxy();
    // 写明内网 IP、内网名字的地址：排在最前面的一条「代理」规则把它们指到一个不存在的代理上，解析这个代理的名字时报 `Blocked`，连接不会发生。
    // reqwest 每建一条连接都按顺序问一遍代理规则，跳转以后的、列表里写的地址也都过这一条
    b = b.proxy(reqwest::Proxy::custom(|u| u.host_str().is_some_and(is_internal_host).then_some(BLACKHOLE)));
    if eff.active() {
        b = with_proxies(b, eff);
    }
    // 代理自己的主机名（`localhost:7890` 这种）照常解析，不算被拦的目标
    let allow = [&eff.http, &eff.https].into_iter().flatten().filter_map(|p| url::Url::parse(p).ok()).filter_map(|u| u.host_str().map(str::to_ascii_lowercase)).collect();
    finish(b.dns_resolver(std::sync::Arc::new(GuardResolver { allow })))
}

/// 不存在的代理：`.invalid` 是保留的顶级域，永远解析不出来；`GuardResolver` 看到这个名字直接报 `Blocked`
const BLACKHOLE: &str = "http://blocked.captae.invalid:9";
const BLACKHOLE_HOST: &str = "blocked.captae.invalid";

/// 带检查的客户端用的域名解析：解析出来有内网地址就报 `Blocked`、不把地址交出去
struct GuardResolver {
    /// 代理自己的主机名：不查
    allow: Vec<String>,
}

impl reqwest::dns::Resolve for GuardResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_ascii_lowercase();
        let allowed = self.allow.contains(&host);
        Box::pin(async move {
            if host == BLACKHOLE_HOST {
                return Err(Box::new(Blocked { host: String::new() }) as Box<dyn std::error::Error + Send + Sync>);
            }
            let (ips, public) = lookup(&host).await?;
            if !allowed && !public && ips.iter().any(|ip| is_internal_ip(*ip)) {
                return Err(Box::new(Blocked { host }) as Box<dyn std::error::Error + Send + Sync>);
            }
            let addrs: Vec<std::net::SocketAddr> = ips.into_iter().map(|ip| std::net::SocketAddr::new(ip, 0)).collect();
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// 测试用的域名表（只在测试和调试版里有，正式版不编译）：名字 → 地址，`public` 为真时当成外网的替身（解析出回环地址也放行）。
/// 本机起的假服务都在回环上，要测「外网的地址跳转到内网」「域名解析到内网」就得有这两样。
/// 调试版另外读环境变量 `CAPTAE_TEST_DNS`：`pub.test=127.0.0.1!,evil.test=127.0.0.1`（结尾的 `!` 表示当成外网的替身）
#[cfg(any(test, debug_assertions))]
pub mod test_dns {
    use std::collections::HashMap;
    use std::net::IpAddr;
    use std::sync::Mutex;

    type Map = Mutex<HashMap<String, (Vec<IpAddr>, bool)>>;
    static MAP: once_cell::sync::Lazy<Map> = once_cell::sync::Lazy::new(|| {
        let mut m = HashMap::new();
        for part in std::env::var("CAPTAE_TEST_DNS").unwrap_or_default().split(',') {
            let Some((name, ip)) = part.trim().split_once('=') else { continue };
            let public = ip.ends_with('!');
            if let Ok(ip) = ip.trim_end_matches('!').parse() {
                m.insert(name.trim().to_ascii_lowercase(), (vec![ip], public));
            }
        }
        Mutex::new(m)
    });

    pub fn set(name: &str, ips: &[&str], public: bool) {
        MAP.lock().unwrap().insert(name.to_ascii_lowercase(), (ips.iter().filter_map(|i| i.parse().ok()).collect(), public));
    }

    pub fn get(name: &str) -> Option<(Vec<IpAddr>, bool)> {
        MAP.lock().unwrap().get(&name.trim_end_matches('.').to_ascii_lowercase()).cloned()
    }
}

// ------------------------------------------------------------------ 手机上的证书校验

/// Android 上系统的证书校验要先在 Kotlin 那边初始化（JNI 拿到 Context，见 crates/captae-mobile 的 CaptaeTls）。
/// 初始化过才用；没初始化过（比如在 adb shell 里直接跑的冒烟程序，没有 JVM）退回编进程序的 Mozilla 根证书（webpki-roots），
/// 不然一校验就 panic。iOS 不用初始化，一直用系统的
#[cfg(target_os = "android")]
static PLATFORM_TLS_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Android：系统证书校验初始化好了（captae-mobile 的 JNI 入口调）。要在建 Core 之前调，Core 建好以后不会换掉已有的客户端
#[cfg(target_os = "android")]
pub fn set_platform_tls_ready() {
    PLATFORM_TLS_READY.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// 现在用的是哪种证书校验：platform（系统的）/ webpki（编进程序的 Mozilla 根证书）。排错、冒烟测试打印用
pub fn tls_kind() -> &'static str {
    #[cfg(target_os = "ios")]
    return "platform";
    #[cfg(target_os = "android")]
    return if PLATFORM_TLS_READY.load(std::sync::atomic::Ordering::SeqCst) { "platform" } else { "webpki" };
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    return "webpki";
}

/// 给系统的证书校验再包一层（Android 上用，见 captae-mobile 的 revoked.rs）
#[cfg(any(target_os = "ios", target_os = "android"))]
pub type WrapVerifier = fn(std::sync::Arc<dyn rustls::client::danger::ServerCertVerifier>) -> std::sync::Arc<dyn rustls::client::danger::ServerCertVerifier>;

#[cfg(any(target_os = "ios", target_os = "android"))]
static WRAP_VERIFIER: std::sync::OnceLock<WrapVerifier> = std::sync::OnceLock::new();

/// 要在建 Core 之前设，只有第一次设的生效
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn set_wrap_verifier(f: WrapVerifier) {
    let _ = WRAP_VERIFIER.set(f);
}

/// 用系统证书校验的 rustls 配置。和 reqwest 0.12 自己建的一样用 ring，只换掉证书校验
#[cfg(any(target_os = "ios", target_os = "android"))]
fn platform_tls() -> Option<rustls::ClientConfig> {
    if tls_kind() != "platform" {
        return None;
    }
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let r = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().and_then(|b| {
        let mut v: std::sync::Arc<dyn rustls::client::danger::ServerCertVerifier> = std::sync::Arc::new(rustls_platform_verifier::Verifier::new(provider)?);
        if let Some(wrap) = WRAP_VERIFIER.get() {
            v = wrap(v);
        }
        Ok(b.dangerous().with_custom_certificate_verifier(v).with_no_client_auth())
    });
    match r {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::warn!("系统证书校验用不了，退回编进程序的根证书：{e}");
            None
        }
    }
}

/// 和代理有关的环境变量
const PROXY_ENV: [&str; 8] = ["http_proxy", "HTTP_PROXY", "https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY", "no_proxy", "NO_PROXY"];

/// 子进程（yt-dlp、ffmpeg、ffprobe、aria2c）的代理环境变量。「不用代理」时清掉继承来的。
pub fn apply_env(c: &mut tokio::process::Command, eff: &Effective) {
    if eff.unknown {
        return;
    }
    for k in PROXY_ENV {
        c.env_remove(k);
    }
    if let Some(h) = &eff.http {
        c.env("http_proxy", h);
    }
    if let Some(h) = &eff.https {
        c.env("https_proxy", h);
    }
    if eff.active() {
        c.env("no_proxy", eff.no_proxy_list());
    }
}

/// aria2c 的代理参数。aria2 不支持 socks，系统只开了 socks 时不加。
pub fn aria2_args(eff: &Effective) -> Vec<String> {
    if eff.unknown {
        return vec![];
    }
    match eff.http_only() {
        Some(p) => vec![format!("--all-proxy={p}"), format!("--no-proxy={}", eff.no_proxy_list())],
        // 不用代理：明确告诉 aria2 别用（它会读 http_proxy 等环境变量）
        None => vec!["--all-proxy=".into()],
    }
}

/// yt-dlp 的代理参数：手动 → `--proxy 地址`；不用 → `--proxy ""`；跟随系统 → 不加（环境变量 + 它自己读系统设置）。
pub fn ytdlp_args(eff: &Effective) -> Vec<String> {
    match eff.mode {
        "manual" => eff.https.clone().map(|u| vec!["--proxy".to_string(), u]).unwrap_or_default(),
        "none" => vec!["--proxy".into(), String::new()],
        _ => vec![],
    }
}

/// 代理地址里「用户名:密码@」那一段（没有就是 None）：(`://` 后面开始的位置, 用户名, 密码)
fn userinfo(url: &str) -> Option<(usize, &str, &str)> {
    let start = url.find("://").map(|i| i + 3).unwrap_or(0);
    let rest = &url[start..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let at = authority.rfind('@')?;
    let (user, pass) = authority[..at].split_once(':')?;
    (!pass.is_empty()).then_some((start, user, pass))
}

/// 代理地址里的密码换成 `***`（`socks5://user:secret@host:1080` → `socks5://user:***@host:1080`）。给状态、命令行打印用
pub fn redact(url: &str) -> String {
    match userinfo(url) {
        Some((start, user, pass)) => format!("{}{user}:***{}", &url[..start], &url[start + user.len() + 1 + pass.len()..]),
        None => url.to_string(),
    }
}

/// 用过的代理密码（原样的和百分号解码以后的）。`scrub` 照着它把文字里的密码抹掉
static SECRETS: once_cell::sync::Lazy<Mutex<Vec<String>>> = once_cell::sync::Lazy::new(|| Mutex::new(Vec::new()));

fn remember_secret(proxy: &str) {
    let Some((_, _, pass)) = userinfo(proxy) else { return };
    let decoded = url::form_urlencoded::parse(format!("x={}", pass.replace('+', "%2B")).as_bytes()).next().map(|(_, v)| v.to_string()).unwrap_or_default();
    let mut g = SECRETS.lock().unwrap();
    for p in [pass.to_string(), decoded] {
        // 太短的不记：抹起来会把正常文字里碰巧一样的字也换掉
        if p.len() >= 4 && !g.contains(&p) {
            g.push(p);
        }
    }
}

/// 把文字里出现的代理密码换成 `***`：任务记录、错误原文进去之前都过一遍（外部程序连不上代理时会把整条代理地址打出来）
pub fn scrub(text: &str) -> std::borrow::Cow<'_, str> {
    let g = SECRETS.lock().unwrap();
    if g.is_empty() || !g.iter().any(|p| text.contains(p.as_str())) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = text.to_string();
    for p in g.iter() {
        out = out.replace(p.as_str(), "***");
    }
    std::borrow::Cow::Owned(out)
}

/// 设置页和命令行用：现在走的是什么代理、哪些路走它。地址里的密码抹掉了。
/// `through`（有代理时才有意义）：`captae` Captae 自己的请求（读取信息、M3U8、图集、订阅），`ytdlp`，
/// `direct` 直链（`directBy`：http 代理交给 aria2c，socks 代理用自己的下载器），
/// `ffmpeg` 要靠 ffmpeg 读网络地址的几步（yt-dlp 录 M3U8 直播、只下一段、命令行样片）：socks 时是 false，这几步明确报错、不悄悄直连
pub fn status(s: &Settings) -> serde_json::Value {
    let eff = effective(s);
    let socks = eff.socks();
    let red = |o: &Option<String>| o.as_deref().map(redact);
    let system = system_proxy().map(|sp| SystemProxy { http: red(&sp.http), https: red(&sp.https), socks: red(&sp.socks), ..sp });
    serde_json::json!({
        "mode": eff.mode,
        "http": red(&eff.http),
        "https": red(&eff.https),
        "noProxy": eff.no_proxy,
        "pac": eff.pac,
        "system": system,
        "aria2": eff.http_only().is_some() || !eff.active(),
        "socks": socks,
        "through": {
            "captae": true,
            "ytdlp": true,
            "direct": true,
            "directBy": if socks { "builtin" } else { "aria2" },
            "ffmpeg": !socks,
        },
    })
}

/// 测试用的假服务：只听回环的小网站、会记账的 SOCKS5 代理（照 work/1.0/spikes/s3/scripts/ 里那两个 deno 脚本写的）
#[cfg(test)]
pub(crate) mod testkit {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// 只听 127.0.0.1 的小网站：哪个路径都回 `body`（当成 MP4），认 Range，每读一次记一次；带 `?to=` 的回 302 跳到那个地址
    pub async fn local_site(body: Vec<u8>) -> (std::net::SocketAddr, Arc<AtomicUsize>) {
        serve(Arc::new(move |_| Some(body.clone()))).await
    }

    /// 同上，按路径给 `dir` 里的文件（没有的回 404）；类型按扩展名（m3u8、ts、jpg、别的当 MP4）
    pub async fn site_dir(dir: std::path::PathBuf) -> (std::net::SocketAddr, Arc<AtomicUsize>) {
        serve(Arc::new(move |path: &str| std::fs::read(dir.join(path.trim_start_matches('/'))).ok())).await
    }

    type Lookup = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

    async fn serve(lookup: Lookup) -> (std::net::SocketAddr, Arc<AtomicUsize>) {
        use axum::http::{header, HeaderMap, StatusCode, Uri};
        use axum::response::IntoResponse;
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
            let (h, lookup) = (h.clone(), lookup.clone());
            async move {
                if let Some(to) = uri.query().and_then(|q| url::form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "to").map(|(_, v)| v.to_string())) {
                    return axum::response::Redirect::temporary(&to).into_response();
                }
                h.fetch_add(1, Ordering::SeqCst);
                let Some(body) = lookup(uri.path()) else { return StatusCode::NOT_FOUND.into_response() };
                let ct = match uri.path().rsplit('.').next().unwrap_or("") {
                    "m3u8" => "application/vnd.apple.mpegurl",
                    "ts" => "video/mp2t",
                    "jpg" => "image/jpeg",
                    "key" => "application/octet-stream",
                    _ => "video/mp4",
                };
                let n = body.len();
                let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")).and_then(|v| v.split_once('-')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok())));
                match range {
                    Some((a, b)) if a < n => {
                        let b = b.unwrap_or(n - 1).min(n - 1);
                        (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_TYPE, ct.to_string()), (header::ACCEPT_RANGES, "bytes".to_string()), (header::CONTENT_RANGE, format!("bytes {a}-{b}/{n}"))], body[a..=b].to_vec()).into_response()
                    }
                    _ => ([(header::CONTENT_TYPE, ct), (header::ACCEPT_RANGES, "bytes")], body).into_response(),
                }
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        (addr, hits)
    }

    /// 最简单的 SOCKS5 代理（只支持 CONNECT）：每条连接记一行「CONNECT 主机:端口」。`auth` 有值时要用户名密码（RFC 1929），不对就拒绝并记「AUTH-FAIL」。
    /// `names`：代理这头的「域名解析」，名字 → 实际去连的地址（测试里的假域名都指到本机的小网站）
    pub async fn socks5(auth: Option<(&'static str, &'static str)>, names: Vec<(&'static str, std::net::SocketAddr)>) -> (u16, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let lg = log.clone();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = l.accept().await {
                let (lg, names) = (lg.clone(), names.clone());
                tokio::spawn(async move {
                    let r: std::io::Result<()> = async {
                        let mut h = [0u8; 2];
                        c.read_exact(&mut h).await?;
                        let mut methods = vec![0u8; h[1] as usize];
                        c.read_exact(&mut methods).await?;
                        if let Some((user, pass)) = auth {
                            if !methods.contains(&2) {
                                lg.lock().unwrap().push("AUTH-FAIL 没给用户名密码".into());
                                c.write_all(&[5, 0xff]).await?;
                                return Ok(());
                            }
                            c.write_all(&[5, 2]).await?;
                            let mut v = [0u8; 2];
                            c.read_exact(&mut v).await?;
                            let mut u = vec![0u8; v[1] as usize];
                            c.read_exact(&mut u).await?;
                            let mut n = [0u8; 1];
                            c.read_exact(&mut n).await?;
                            let mut p = vec![0u8; n[0] as usize];
                            c.read_exact(&mut p).await?;
                            if u != user.as_bytes() || p != pass.as_bytes() {
                                lg.lock().unwrap().push("AUTH-FAIL 用户名或密码不对".into());
                                c.write_all(&[1, 1]).await?;
                                return Ok(());
                            }
                            c.write_all(&[1, 0]).await?;
                        } else {
                            c.write_all(&[5, 0]).await?;
                        }
                        let mut q = [0u8; 4];
                        c.read_exact(&mut q).await?;
                        let host = match q[3] {
                            1 => {
                                let mut a = [0u8; 4];
                                c.read_exact(&mut a).await?;
                                std::net::Ipv4Addr::from(a).to_string()
                            }
                            3 => {
                                let mut n = [0u8; 1];
                                c.read_exact(&mut n).await?;
                                let mut d = vec![0u8; n[0] as usize];
                                c.read_exact(&mut d).await?;
                                String::from_utf8_lossy(&d).to_string()
                            }
                            _ => {
                                let mut a = [0u8; 16];
                                c.read_exact(&mut a).await?;
                                format!("[{}]", std::net::Ipv6Addr::from(a))
                            }
                        };
                        let mut p = [0u8; 2];
                        c.read_exact(&mut p).await?;
                        let port = u16::from_be_bytes(p);
                        lg.lock().unwrap().push(format!("CONNECT {host}:{port}"));
                        let to = names.iter().find(|(n, _)| *n == host).map(|(_, a)| a.to_string()).unwrap_or_else(|| format!("{host}:{port}"));
                        let mut up = tokio::net::TcpStream::connect(to).await?;
                        c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
                        let _ = tokio::io::copy_bidirectional(&mut c, &mut up).await;
                        Ok(())
                    }
                    .await;
                    let _ = r;
                });
            }
        });
        (port, log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 实测：本机（Surge）`scutil --proxy` 的输出
    const SURGE: &str = "<dictionary> {
  ExceptionsList : <array> {
    0 : 127.0.0.1
    1 : 192.168.0.0/16
    2 : 10.0.0.0/8
    3 : 172.16.0.0/12
    4 : 100.64.0.0/10
    5 : localhost
    6 : *.local
    7 : *.ts.net
  }
  ExcludeSimpleHostnames : 1
  FTPPassive : 1
  HTTPEnable : 1
  HTTPPort : 6152
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 6152
  HTTPSProxy : 127.0.0.1
  ProxyAutoConfigEnable : 0
  ProxyAutoDiscoveryEnable : 0
  SOCKSEnable : 0
}";

    #[test]
    fn scutil() {
        let p = parse_scutil(SURGE);
        assert_eq!(p.http.as_deref(), Some("127.0.0.1:6152"));
        assert_eq!(p.https.as_deref(), Some("127.0.0.1:6152"));
        assert_eq!(p.socks, None);
        assert_eq!(p.exceptions.len(), 8);
        assert_eq!(p.exceptions[6], "*.local");
        assert!(!p.pac);
        // 没开代理
        let off = parse_scutil("<dictionary> {\n  HTTPEnable : 0\n  HTTPSEnable : 0\n}");
        assert_eq!(off, SystemProxy::default());
        // 只开了 socks
        let s = parse_scutil("<dictionary> {\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : 10.0.0.2\n}");
        assert_eq!(s.socks.as_deref(), Some("10.0.0.2:1080"));
    }

    #[test]
    fn modes() {
        let manual = Settings { proxy_mode: "manual".into(), proxy_url: "127.0.0.1:7890".into(), ..Default::default() };
        let e = effective(&manual);
        assert_eq!(e.https.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(aria2_args(&e), vec!["--all-proxy=http://127.0.0.1:7890".to_string(), "--no-proxy=localhost,127.0.0.1,::1".to_string()]);
        assert_eq!(ytdlp_args(&e), vec!["--proxy".to_string(), "http://127.0.0.1:7890".to_string()]);
        let socks = Settings { proxy_mode: "manual".into(), proxy_url: "socks5://127.0.0.1:1080".into(), ..Default::default() };
        let e = effective(&socks);
        // aria2 不支持 socks：不给它代理（也不强制直连）
        assert_eq!(e.http_only(), None);
        assert_eq!(aria2_args(&e), vec!["--all-proxy=".to_string()]);
        assert_eq!(ytdlp_args(&e)[1], "socks5://127.0.0.1:1080");
        let off = Settings { proxy_mode: "none".into(), ..Default::default() };
        let e = effective(&off);
        assert!(!e.active());
        assert_eq!(ytdlp_args(&e), vec!["--proxy".to_string(), String::new()]);
        assert_eq!(aria2_args(&e), vec!["--all-proxy=".to_string()]);
        // 手动但没填地址：等于直连
        assert!(!effective(&Settings { proxy_mode: "manual".into(), ..Default::default() }).active());
    }

    #[test]
    fn exceptions_normalized() {
        let ex = normalize_exceptions(&["*.local".into(), "192.168.0.0/16".into(), "localhost".into(), "*".into()]);
        assert_eq!(ex, vec![".local", "192.168.0.0/16", "localhost", "127.0.0.1", "::1"]);
    }

    /// 打印全部环境变量的命令（unix 的 env，Windows 的 cmd /c set）
    fn env_cmd() -> tokio::process::Command {
        if cfg!(windows) {
            let mut c = tokio::process::Command::new("cmd");
            c.args(["/c", "set"]);
            c
        } else {
            tokio::process::Command::new("/usr/bin/env")
        }
    }

    #[tokio::test]
    async fn env_for_children() {
        let e = Effective { mode: "system", http: Some("http://127.0.0.1:6152".into()), https: Some("http://127.0.0.1:6152".into()), no_proxy: vec![".local".into(), "localhost".into()], unknown: false, pac: false };
        let mut c = env_cmd();
        apply_env(&mut c, &e);
        let out = c.output().await.unwrap();
        let s = String::from_utf8_lossy(&out.stdout);
        assert!(s.contains("https_proxy=http://127.0.0.1:6152"), "{s}");
        assert!(s.contains("no_proxy=.local,localhost"), "{s}");
        // 不用代理：继承来的环境变量也清掉
        let mut c = env_cmd();
        c.env("HTTPS_PROXY", "http://x:1");
        apply_env(&mut c, &Effective::direct());
        let s = String::from_utf8_lossy(&c.output().await.unwrap().stdout).to_string();
        assert!(!s.to_lowercase().contains("https_proxy"), "{s}");
    }

    #[test]
    fn windows_settings() {
        // 所有协议用同一个（Clash、v2rayN 这样写）；例外里的 <local> 认不了、跳过，127.* 换成网段
        let p = parse_windows(true, "127.0.0.1:7890", "localhost;127.*;10.*;172.16.*;192.168.*;*.local;<local>", "");
        assert_eq!((p.http.as_deref(), p.https.as_deref(), p.socks.as_deref()), (Some("127.0.0.1:7890"), Some("127.0.0.1:7890"), None));
        assert_eq!(p.exceptions, vec!["localhost", "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/16", "192.168.0.0/16", "*.local"]);
        assert!(!p.pac);
        // 按协议分开写
        let p = parse_windows(true, "http=127.0.0.1:8080;https=127.0.0.1:8443;ftp=x:21;socks=127.0.0.1:1080", "", "");
        assert_eq!((p.http.as_deref(), p.https.as_deref(), p.socks.as_deref()), (Some("127.0.0.1:8080"), Some("127.0.0.1:8443"), Some("127.0.0.1:1080")));
        // 只有 socks：http、https 都走 socks（effective 里按 socks5）
        let p = parse_windows(true, "socks=127.0.0.1:1080", "", "");
        assert_eq!((p.http, p.socks.as_deref()), (None, Some("127.0.0.1:1080")));
        // 有的软件写成带协议的
        assert_eq!(parse_windows(true, "http://127.0.0.1:7890/", "", "").https.as_deref(), Some("127.0.0.1:7890"));
        // 关着：直连（地址还留在注册表里也不用）
        assert_eq!(parse_windows(false, "127.0.0.1:7890", "localhost", ""), SystemProxy::default());
        // 只开了「使用设置脚本」（PAC）
        let p = parse_windows(false, "", "", "http://wpad/proxy.pac");
        assert!(p.pac && p.http.is_none());
    }

    #[test]
    fn gnome_settings() {
        // Ubuntu 22.04 上 `gsettings list-recursively org.gnome.system.proxy` 的样子
        let manual = "org.gnome.system.proxy use-same-proxy true
org.gnome.system.proxy mode 'manual'
org.gnome.system.proxy autoconfig-url ''
org.gnome.system.proxy ignore-hosts ['localhost', '127.0.0.0/8', '::1', '*.local']
org.gnome.system.proxy.ftp host ''
org.gnome.system.proxy.ftp port 0
org.gnome.system.proxy.socks host '127.0.0.1'
org.gnome.system.proxy.socks port 7891
org.gnome.system.proxy.http host '127.0.0.1'
org.gnome.system.proxy.http port 7890
org.gnome.system.proxy.http use-authentication false
org.gnome.system.proxy.http enabled false
org.gnome.system.proxy.https host '127.0.0.1'
org.gnome.system.proxy.https port 7890
";
        let p = parse_gsettings(manual).unwrap();
        assert_eq!((p.http.as_deref(), p.https.as_deref(), p.socks.as_deref()), (Some("127.0.0.1:7890"), Some("127.0.0.1:7890"), Some("127.0.0.1:7891")));
        assert_eq!(p.exceptions, vec!["localhost", "127.0.0.0/8", "::1", "*.local"]);
        // 没开：直连
        let none = manual.replace("mode 'manual'", "mode 'none'");
        assert_eq!(parse_gsettings(&none).unwrap(), SystemProxy::default());
        // 自动：当 PAC
        assert!(parse_gsettings(&manual.replace("mode 'manual'", "mode 'auto'")).unwrap().pac);
        // 手动但没填 https、例外是空列表
        let p = parse_gsettings("org.gnome.system.proxy mode 'manual'\norg.gnome.system.proxy ignore-hosts @as []\norg.gnome.system.proxy.http host 'proxy.lan'\norg.gnome.system.proxy.http port 3128\norg.gnome.system.proxy.https host ''\norg.gnome.system.proxy.https port 0\n").unwrap();
        assert_eq!((p.http.as_deref(), p.https.as_deref(), p.exceptions.len()), (Some("proxy.lan:3128"), None, 0));
        // 输出不对
        assert!(parse_gsettings("No such schema").is_none());
    }

    #[test]
    fn kde_settings() {
        let rc = "[$Version]\nupdate_info=kioslave.upd:change-proxy-types\n\n[Proxy Settings]\nNoProxyFor=localhost,127.0.0.1,.lan\nProxyType=1\nReversedException=false\nhttpProxy=http://127.0.0.1 7890\nhttpsProxy=http://127.0.0.1:7890\nsocksProxy=socks://127.0.0.1 7891\n";
        let p = parse_kioslaverc(rc).unwrap();
        assert_eq!((p.http.as_deref(), p.https.as_deref(), p.socks.as_deref()), (Some("127.0.0.1:7890"), Some("127.0.0.1:7890"), Some("127.0.0.1:7891")));
        assert_eq!(p.exceptions, vec!["localhost", "127.0.0.1", ".lan"]);
        assert_eq!(parse_kioslaverc(&rc.replace("ProxyType=1", "ProxyType=0")).unwrap(), SystemProxy::default());
        assert!(parse_kioslaverc(&rc.replace("ProxyType=1", "ProxyType=2")).unwrap().pac);
        // 「只有这些走代理」：例外不加
        assert!(parse_kioslaverc(&rc.replace("ReversedException=false", "ReversedException=true")).unwrap().exceptions.is_empty());
        assert!(parse_kioslaverc("[General]\nx=1\n").is_none());
    }

    #[test]
    fn env_proxy() {
        let vars = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let p = from_env(vars(&[("https_proxy", "http://127.0.0.1:7890/"), ("HTTP_PROXY", "127.0.0.1:7890"), ("no_proxy", "localhost, .lan")]));
        assert_eq!((p.http.as_deref(), p.https.as_deref(), p.socks), (Some("127.0.0.1:7890"), Some("127.0.0.1:7890"), None));
        assert_eq!(p.exceptions, vec!["localhost", ".lan"]);
        // all_proxy：socks 开头的当 socks，别的当 http、https 都用
        let p = from_env(vars(&[("ALL_PROXY", "socks5://127.0.0.1:1080")]));
        assert_eq!((p.http, p.socks.as_deref()), (None, Some("127.0.0.1:1080")));
        let p = from_env(vars(&[("all_proxy", "http://10.0.0.2:3128")]));
        assert_eq!((p.http.as_deref(), p.https.as_deref()), (Some("10.0.0.2:3128"), Some("10.0.0.2:3128")));
        assert_eq!(from_env(|_| None), SystemProxy::default());
    }
    /// 带用户名密码的代理：各个程序拿到的是原样的地址，状态里密码抹掉，任务记录和错误原文里的也抹掉
    #[test]
    fn proxy_password_is_not_shown() {
        let s = Settings { proxy_mode: "manual".into(), proxy_url: "socks5h://captae:s3cr%40t-pw@10.0.0.2:1080".into(), ..Default::default() };
        let e = effective(&s);
        // reqwest、yt-dlp 要原样的地址才能登录代理
        assert_eq!(e.https.as_deref(), Some("socks5h://captae:s3cr%40t-pw@10.0.0.2:1080"));
        assert_eq!(ytdlp_args(&e)[1], "socks5h://captae:s3cr%40t-pw@10.0.0.2:1080");
        assert!(e.socks() && e.socks_for("https://example.com/a.mp4") && !e.socks_for("http://localhost/a.mp4"));
        let st = status(&s).to_string();
        assert!(!st.contains("s3cr") && st.contains("socks5h://captae:***@10.0.0.2:1080"), "{st}");
        assert_eq!(redact("http://u:p@h:1/x"), "http://u:***@h:1/x");
        assert_eq!(redact("u:pw@h:1"), "u:***@h:1");
        assert_eq!(redact("http://h:1"), "http://h:1");
        assert_eq!(redact("socks5://onlyuser@h:1"), "socks5://onlyuser@h:1");
        // 外部程序的报错里带着整条代理地址：进错误原文、任务记录之前抹掉（编码过的和解码以后的都认）
        let raw = "ERROR: Unable to connect to proxy socks5h://captae:s3cr%40t-pw@10.0.0.2:1080 (password s3cr@t-pw rejected)";
        let f = crate::errors::Failure::new(crate::errors::ErrorCode::Network, "x", raw);
        assert!(!f.raw.contains("s3cr") && f.raw.contains("captae:***@10.0.0.2"), "{}", f.raw);
        assert_eq!(scrub("没有密码的文字"), "没有密码的文字");
        // 状态如实说哪些路走代理
        let v = status(&s);
        assert_eq!((v["socks"].as_bool(), v["through"]["directBy"].as_str(), v["through"]["ffmpeg"].as_bool(), v["aria2"].as_bool()), (Some(true), Some("builtin"), Some(false), Some(false)));
        let v = status(&Settings { proxy_mode: "manual".into(), proxy_url: "127.0.0.1:7890".into(), ..Default::default() });
        assert_eq!((v["socks"].as_bool(), v["through"]["directBy"].as_str(), v["through"]["ffmpeg"].as_bool(), v["aria2"].as_bool()), (Some(false), Some("aria2"), Some(true), Some(true)));
    }

    // ---------------------------------------------------------------- 内网地址检查

    #[test]
    fn internal_ips() {
        let yes = [
            "127.0.0.1", "127.8.9.1", "0.0.0.0", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.1.1", "169.254.169.254", "169.254.170.2",
            "100.64.0.1", "100.100.100.200", "192.0.0.192", "224.0.0.1", "255.255.255.255", "240.0.0.1",
            "::1", "::", "fc00:4000::1", "fc01::1", "fd00::1", "fd00:ec2::254", "fe80::1", "fec0::1", "ff02::1",
            // 里面包着 IPv4 的：映射、兼容、NAT64、6to4
            "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::ffff:169.254.169.254", "::127.0.0.1", "64:ff9b::7f00:1", "64:ff9b::a9fe:a9fe", "2002:7f00:1::1", "2002:c0a8:101::1",
        ];
        for ip in yes {
            assert!(is_internal_ip(ip.parse().unwrap()), "{ip} 应该算内网");
        }
        let no = [
            "1.1.1.1", "8.8.8.8", "93.184.216.34", "172.15.255.255", "172.32.0.1", "100.63.255.255", "100.128.0.1", "169.253.1.1", "192.0.1.1",
            // Surge、Clash 增强模式的假地址：不算
            "198.18.0.5", "198.19.255.254",
            // sing-box 这类代理的假地址模式给 IPv6 用的那一段（fc00::/18）：也不算
            "fc00::1", "fc00:3fff:ffff::9",
            "2606:4700:4700::1111", "2001:4860:4860::8888", "::ffff:8.8.8.8", "64:ff9b::808:808", "2002:808:808::1",
        ];
        for ip in no {
            assert!(!is_internal_ip(ip.parse().unwrap()), "{ip} 不该算内网");
        }
    }

    #[test]
    fn internal_hosts() {
        for h in ["localhost", "LOCALHOST", "localhost.", "a.localhost", "nas.local", "metadata.google.internal", "router.lan", "printer.home.arpa", "nas", "127.0.0.1", "[::1]", "::1", "10.0.0.8", "[fd00::1]"] {
            assert!(is_internal_host(h), "{h} 应该算内网");
        }
        for h in ["example.com", "localhost.example.com", "1.1.1.1", "[2606:4700:4700::1111]", "internal.example.com", "local.example.com", "198.18.0.9"] {
            assert!(!is_internal_host(h), "{h} 不该算内网");
        }
        // 网址里十进制、十六进制、八进制、缺段写法的 IP：url 解析时已经换成点分的，照样认得出
        for u in ["http://2130706433/", "http://0x7f000001/", "http://0x7f.1/", "http://017700000001/", "http://127.1/", "http://[::ffff:7f00:1]/", "http://[0:0:0:0:0:ffff:a00:1]/"] {
            let p = url::Url::parse(u).unwrap();
            assert!(is_internal_host(p.host_str().unwrap()), "{u} → {:?} 应该算内网", p.host_str());
        }
    }

    /// S3 第 8.1 节的三种读法：直接写回环地址、外网地址跳转到它、域名解析到它。带检查的客户端都不连，小服务一次访问都收不到
    #[tokio::test]
    async fn guarded_client_blocks_internal() {
        use std::sync::atomic::Ordering;
        let (addr, hits) = testkit::local_site(b"secret".to_vec()).await;
        let port = addr.port();
        test_dns::set("pub-a.captae.test", &["127.0.0.1"], true);
        test_dns::set("evil-a.captae.test", &["127.0.0.1"], false);
        test_dns::set("mixed-a.captae.test", &["93.184.216.34", "127.0.0.1"], false);
        let direct = Effective::direct();
        // 对照：不带检查的客户端读得到（桌面端默认就是它）
        let plain = build_with(&direct);
        assert_eq!(plain.get(format!("http://127.0.0.1:{port}/secret.mp4")).send().await.unwrap().status(), 200);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let g = build_guarded(&direct);
        // 外网的替身读得到：检查没有把正常的请求一起拦了
        assert_eq!(g.get(format!("http://pub-a.captae.test:{port}/secret.mp4")).send().await.unwrap().text().await.unwrap(), "secret");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let secret = format!("http://127.0.0.1:{port}/secret.mp4");
        let blocked = [
            // 1. 直接写内网地址（各种写法）
            secret.clone(),
            format!("http://localhost:{port}/secret.mp4"),
            format!("http://2130706433:{port}/secret.mp4"),
            format!("http://0x7f.1:{port}/secret.mp4"),
            format!("http://[::ffff:127.0.0.1]:{port}/secret.mp4"),
            format!("http://[::1]:{port}/secret.mp4"),
            "http://169.254.169.254/latest/meta-data/".to_string(),
            "https://127.0.0.1:9/x".to_string(),
            // 2. 外网地址跳转到内网地址、跳转到解析成内网的域名
            format!("http://pub-a.captae.test:{port}/go.mp4?to={}", urlenc(&secret)),
            format!("http://pub-a.captae.test:{port}/go.mp4?to={}", urlenc(&format!("http://evil-a.captae.test:{port}/secret.mp4"))),
            // 3. 域名解析到内网地址（解析出几个地址、其中一个是内网的也算）
            format!("http://evil-a.captae.test:{port}/secret.mp4"),
            format!("http://mixed-a.captae.test:{port}/secret.mp4"),
        ];
        for u in &blocked {
            let e = match tokio::time::timeout(Duration::from_secs(5), g.get(u).send()).await {
                Ok(Err(e)) => e,
                Ok(Ok(r)) => panic!("{u} 没被拦，回了 {}", r.status()),
                Err(_) => panic!("{u} 没被拦，一直在连"),
            };
            assert!(blocked_in(&e), "{u}：{e:?}");
            let f = crate::errors::from_reqwest(&e, u);
            assert_eq!((f.code, f.reason.as_deref()), (crate::errors::ErrorCode::Unavailable, Some("internal_address")), "{u}：{f:?}");
        }
        assert_eq!(hits.load(Ordering::SeqCst), 2, "被拦的请求一个都不该到小服务");
    }

    fn urlenc(s: &str) -> String {
        url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
    }

    /// 交给外部程序之前的检查（check_url）：和客户端里的规矩一样，另外只许 http / https
    #[tokio::test]
    async fn check_url_rules() {
        test_dns::set("pub-b.captae.test", &["127.0.0.1"], true);
        test_dns::set("evil-b.captae.test", &["10.0.0.5"], false);
        test_dns::set("ok-b.captae.test", &["93.184.216.34"], false);
        let direct = Effective::direct();
        for u in ["http://127.0.0.1:9911/internal-only.mp4", "http://localhost:9911/internal-2.mp4", "http://[::1]:9911/x.mp4", "http://169.254.169.254/latest/meta-data/x.mp4", "http://evil-b.captae.test/x.mp4", "http://nas/x.mp4", "file:///etc/passwd", "ftp://example.com/x.mp4", "http://192.168.1.1/goform/reboot"] {
            let f = check_url(u, &direct).await.expect_err(u);
            assert_eq!(f.reason.as_deref(), Some("internal_address"), "{u}");
        }
        for u in ["http://ok-b.captae.test/x.mp4", "https://pub-b.captae.test/x.mp4", "https://93.184.216.34/x.mp4", "http://198.18.0.7/x.mp4"] {
            check_url(u, &direct).await.unwrap_or_else(|f| panic!("{u} 不该被拦：{f:?}"));
        }
        // 走 http 代理、socks5h：域名由代理那头解析，本机不解析（解析了也不是代理看到的），只拦写明的
        let via = |p: &str| Effective { mode: "manual", http: Some(p.into()), https: Some(p.into()), no_proxy: vec!["localhost".into(), "127.0.0.1".into(), "::1".into()], unknown: false, pac: false };
        for p in ["http://10.9.9.9:3128", "socks5h://10.9.9.9:1080"] {
            check_url("http://evil-b.captae.test/x.mp4", &via(p)).await.unwrap();
            assert!(check_url("http://10.0.0.5/x.mp4", &via(p)).await.is_err());
            assert!(check_url("http://localhost/x.mp4", &via(p)).await.is_err());
        }
        // socks5（不带 h）是本机解析：照样查
        assert!(check_url("http://evil-b.captae.test/x.mp4", &via("socks5://10.9.9.9:1080")).await.is_err());
    }
}
