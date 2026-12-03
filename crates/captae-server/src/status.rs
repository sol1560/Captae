//! 服务器状态、关于和查新版、测试代理。

use crate::{Ctx, Srv, VERSION};
use captae_api::Fail;
use captae_core::engine::ytdlp::{probe_url, ProbeReq};
use captae_core::errors::ErrorCode;
use captae_core::tr;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 记一会儿的东西：这个镜像带不带语音转文字（要起一次 Python 才知道，十分钟看一次）
#[derive(Default)]
pub struct Cache {
    whisper: Mutex<Option<(Instant, bool)>>,
}

/// 这块盘还剩多少、一共多大（字节）
#[cfg(unix)]
pub fn disk(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // statvfs 只往我们给的结构里写；路径是以 0 结尾的 C 字符串
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let unit = st.f_frsize as u64;
    Some((st.f_bavail as u64 * unit, st.f_blocks as u64 * unit))
}

#[cfg(not(unix))]
pub fn disk(_p: &Path) -> Option<(u64, u64)> {
    None
}

async fn has_whisper(s: &Srv) -> bool {
    if let Some((at, v)) = *s.status.whisper.lock().unwrap() {
        if at.elapsed() < Duration::from_secs(600) {
            return v;
        }
    }
    let tools = s.core.toolbox();
    let ok = match tools.command(captae_core::tools::Tool::Python) {
        Ok(mut c) => tokio::time::timeout(Duration::from_secs(20), captae_core::tools::output(c.args(["-c", "import faster_whisper"]))).await.ok().and_then(Result::ok).is_some_and(|o| o.status.success()),
        Err(_) => false,
    };
    *s.status.whisper.lock().unwrap() = Some((Instant::now(), ok));
    ok
}

/// `server_status`：侧栏底部那一行、设置里「保存位置」用。结构见 `apps/desktop/src/web/types.ts` 的 `ServerStatus`
pub async fn server_status(s: &Srv, ctx: &Ctx) -> Result<Value, Fail> {
    let (used, files): (i64, i64) = s.core.lib.server_db(|db| Ok(db.query_row("SELECT COALESCE(SUM(size), 0), COUNT(*) FROM assets", [], |r| Ok((r.get(0)?, r.get(1)?)))?))?;
    let d = disk(&s.cfg.home);
    let storage = match s.core.storage().info() {
        // 对象存储：没有上限（free、total 是空的），另外说临时盘还剩多少（单个文件不能比它大）
        Some(i) => json!({"kind": "s3", "path": i.bucket, "provider": i.provider, "used": used, "free": null, "total": null, "scratchFree": d.map(|x| x.0), "files": files}),
        None => json!({"kind": "local", "path": s.cfg.home.display().to_string(), "used": used, "free": d.map(|x| x.0), "total": d.map(|x| x.1), "files": files}),
    };
    Ok(json!({
        "origin": ctx.origin,
        "version": VERSION,
        "deploy": s.cfg.deploy,
        "storage": storage,
        "auth": s.auth.method(),
        // 访问密码：部署的人开没开、设没设过（设过的话，最后一把通行密钥也可以删）
        "password": {"allowed": s.cfg.allow_password, "set": s.cfg.allow_password && s.auth.has_password()},
        // 上传单个文件最多多大（字节）：界面发之前先比一下，太大的不用传到一半才知道
        "uploadMax": s.cfg.upload_max,
        "whisper": has_whisper(s).await,
    }))
}

/// `server_about`：设置里「关于」。有没有新版是上次查到的（`server_check_update` 才去查）
pub fn server_about(s: &Srv) -> Value {
    let seen: Value = s.auth.note("update").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or(Value::Null);
    // 上次查到的「新版」现在已经装上了（换过镜像）：不算新版
    let latest = seen.get("latest").and_then(Value::as_str).filter(|l| newer(l, VERSION));
    json!({
        "version": VERSION,
        "image": if s.cfg.image.is_empty() { format!("captae-server {VERSION}") } else { s.cfg.image.clone() },
        "arch": format!("{}/{}", std::env::consts::OS, match std::env::consts::ARCH { "aarch64" => "arm64", "x86_64" => "amd64", a => a }),
        "latest": latest,
        "lastCheck": seen.get("at").and_then(Value::as_i64),
        "deploy": s.cfg.deploy,
    })
}

/// `1.0.1` 是不是比 `1.0.0` 新（按点分开逐段比数字；看不懂的当成不新）
pub fn newer(a: &str, b: &str) -> bool {
    let nums = |v: &str| -> Option<Vec<u64>> { v.trim().trim_start_matches('v').split(['-', '+']).next()?.split('.').map(|x| x.parse().ok()).collect() };
    match (nums(a), nums(b)) {
        (Some(x), Some(y)) => x > y,
        _ => false,
    }
}

/// `server_check_update`：查一次有没有新版。读的是桌面端应用内更新用的那份清单（GitHub Release 上的 latest.json，里面有版本号），
/// 走设置里的代理。查不到不算错（回上次的结果）。容器里不自己更新：有新版时界面说明怎么换镜像
pub async fn check_update(s: &Srv) -> Value {
    // 清单的地址是写死的（或者测试里给的），不是别人给的链接：用不带内网检查的那个客户端
    let got = async {
        let r = s.core.http_trusted().get(&s.cfg.update_url).timeout(Duration::from_secs(15)).send().await.ok()?;
        if !r.status().is_success() {
            return None;
        }
        let v: Value = r.json().await.ok()?;
        v.get("version").and_then(Value::as_str).map(|x| x.trim_start_matches('v').to_string())
    }
    .await;
    match got {
        Some(v) => s.auth.set_note("update", &json!({"latest": v, "at": captae_core::util::now_ms()}).to_string()),
        None => tracing::info!("这次没查到有没有新版（连不上，或者清单读不了）"),
    }
    server_about(s)
}

/// 代理地址里的主机和端口（给「连不上」那句话用），没有密码
fn proxy_host(u: &str) -> String {
    let default = |scheme: &str| match scheme {
        "https" => 443,
        "http" => 80,
        _ => 1080,
    };
    url::Url::parse(u).ok().and_then(|x| x.host_str().map(|h| format!("{h}:{}", x.port().unwrap_or_else(|| default(x.scheme()))))).unwrap_or_default()
}

/// 机房的 IP：按运营方的名字猜（云厂商、主机商）。只是给一句提示用，猜不准不影响别的
fn looks_hosted(org: &str) -> bool {
    let o = org.to_ascii_lowercase();
    ["amazon", "aws", "google", "microsoft", "azure", "digitalocean", "linode", "akamai", "ovh", "hetzner", "vultr", "choopa", "oracle", "alibaba", "tencent", "cloudflare", "contabo", "leaseweb", "railway", "fly.io", "m247", "datacamp", "scaleway", "hosting", "datacenter", "data center", "cloud", "server", "vps", "colo"]
        .iter()
        .any(|k| o.contains(k))
}

struct Exit {
    ip: String,
    country: String,
    city: String,
    hosted: bool,
}

/// 问一个地方「我的出口是哪」。认两种回答：JSON（ipinfo.io：ip / city / country / org），和一行一个 `键=值` 的文字（Cloudflare 的 /cdn-cgi/trace：ip / loc）
async fn ask_exit(http: &reqwest::Client, url: &str) -> Result<Exit, reqwest::Error> {
    let text = http.get(url).header("accept", "application/json").timeout(Duration::from_secs(12)).send().await?.error_for_status()?.text().await?;
    if let Ok(v) = serde_json::from_str::<Value>(&text) {
        let g = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        return Ok(Exit { ip: g("ip"), country: g("country"), city: g("city"), hosted: looks_hosted(&g("org")) });
    }
    let kv: BTreeMap<&str, &str> = text.lines().filter_map(|l| l.split_once('=')).collect();
    let g = |k: &str| kv.get(k).copied().unwrap_or("").to_string();
    Ok(Exit { ip: g("ip"), country: g("loc"), city: String::new(), hosted: false })
}

/// `proxy_test`：经这个代理（空 = 服务器直连）问出口 IP 和地点，再读一条 YouTube 公开视频。三种结果照 `web/first/api.ts` 的 `ProxyResult`：
/// - `{st: "ok", ip, place, country, city, ms}`：读到了；
/// - `{st: "connect", why}`：连不上（`why` 是连不上的那台：代理的地址，或者直连时的 www.youtube.com）；
/// - `{st: "verify", ip, place, country, city, datacenter}`：连上了，YouTube 要验证不是机器人。
/// `place` 是「国家代码 · 城市」的原样，界面按自己的语言把国家代码换成名字。
/// 读视频用的就是下载时那条路（yt-dlp 带同一个代理），所以「能用」说的是真能下
pub async fn proxy_test(s: &Srv, url: &str) -> Result<Value, Fail> {
    let settings = s.core.settings();
    // 页面上代理的密码是抹掉的：没改过就用存着的那个
    let url = captae_api::keep_proxy_password(url.trim(), &settings.proxy_url);
    if !url.is_empty() && !url::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "socks5" | "socks5h") && u.host_str().is_some()) {
        return Err(Fail::BadRequest(tr!("代理地址要写成 协议://地址:端口")));
    }
    let eff = if url.is_empty() { captae_core::net::Effective::direct() } else { captae_core::net::effective_from("manual", &url) };
    // 不带内网检查：代理本身常常就在内网（同一个 compose 里的代理容器），要问的两处是写死的公网地址
    let http = captae_core::net::build_with(&eff);
    let t0 = Instant::now();
    let host = if url.is_empty() { String::new() } else { proxy_host(&url) };

    // ---- 0. 代理本身连不连得上（直接连它的地址和端口）。连不上就不用往下试了，说清楚是哪台
    if !url.is_empty() {
        let up = tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect(host.as_str())).await;
        if !matches!(up, Ok(Ok(_))) {
            return Ok(json!({"st": "connect", "why": host}));
        }
    }

    // ---- 1. 出口在哪
    let mut exit = None;
    for u in &s.cfg.probe.ip_urls {
        match ask_exit(&http, u).await {
            Ok(e) if !e.ip.is_empty() => {
                exit = Some(e);
                break;
            }
            Ok(_) => {}
            // 代理本身连不上：不用再试别的了
            Err(e) if e.is_connect() && !url.is_empty() => return Ok(json!({"st": "connect", "why": host})),
            Err(_) => {}
        }
    }
    let place = |e: &Exit| [e.country.as_str(), e.city.as_str()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
    let (ip, pl, country, city, hosted) = match &exit {
        Some(e) => (e.ip.clone(), place(e), e.country.clone(), e.city.clone(), e.hosted),
        None => Default::default(),
    };

    // ---- 2. 读一条 YouTube 公开视频
    let mut tools = s.core.toolbox();
    tools.proxy_mode = if url.is_empty() { "none".into() } else { "manual".into() };
    tools.proxy_url = url.clone();
    tools.block_internal = false;
    let headers = BTreeMap::new();
    let note = |_: String| {};
    let req = ProbeReq { url: &s.cfg.probe.video_url, headers: &headers, item: None, record_live: false, note: &note, auth: None, extra: vec![] };
    let r = tokio::time::timeout(Duration::from_secs(60), probe_url(&tools, &http, &req)).await;
    Ok(match r {
        Ok(Ok(_)) => json!({"st": "ok", "ip": ip, "place": pl, "country": country, "city": city, "ms": t0.elapsed().as_millis() as u64}),
        Ok(Err(f)) if matches!(f.code, ErrorCode::NeedVerify | ErrorCode::NeedLogin | ErrorCode::RateLimited) => json!({"st": "verify", "ip": ip, "place": pl, "country": country, "city": city, "datacenter": hosted}),
        // yt-dlp 本身起不来：这不是代理的问题，原样说出来
        Ok(Err(f)) if f.code == ErrorCode::Tool => return Err(Fail::Failed(f.message)),
        Ok(Err(f)) => {
            tracing::info!("测试代理：没读到 YouTube（{:?}）", f.code);
            json!({"st": "connect", "why": if host.is_empty() || exit.is_some() { "www.youtube.com".to_string() } else { host }})
        }
        Err(_) => json!({"st": "connect", "why": if host.is_empty() || exit.is_some() { "www.youtube.com".to_string() } else { host }}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_hosts() {
        assert!(newer("1.0.1", "1.0.0") && newer("v1.1.0", "1.0.9") && newer("1.0.0", "0.5.0") && newer("1.0.0.1", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.0") && !newer("0.9.9", "1.0.0") && !newer("nightly", "1.0.0") && !newer("", "1.0.0"));
        assert!(newer("1.0.1-beta.1", "1.0.0"));
        assert_eq!(proxy_host("socks5://sol:hunter2@proxy.example.net:1080"), "proxy.example.net:1080");
        assert!(looks_hosted("AS16509 Amazon.com, Inc.") && looks_hosted("AS14061 DigitalOcean, LLC") && !looks_hosted("AS2516 KDDI CORPORATION"));
    }
}
