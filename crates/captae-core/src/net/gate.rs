//! 本机过滤代理：要拦内网地址时，yt-dlp（和它启动的 ffmpeg、aria2c）、Captae 自己起的 ffmpeg 都从这里出网。
//!
//! 为什么要有它：`guard_url` 只查得到交给外部程序的那一条地址。外部程序自己跟着跳转走、自己去下页面里写的字幕和列表地址、
//! 自己再解析一次域名，网页拿一个 302 就能让它去读本机和内网（2026-12-08 安全扫描 F7，F1、F14 也是这一类）。
//! 这里站在它们和网络之间，**每一条连接**都查：写明的内网 IP 和名字不连；域名在这里解析，解析出内网地址不连，
//! 而且连的就是查过的那几个地址（中途换不了，DNS 重绑定也拦得到）。TLS 照旧是外部程序和网站之间的，这里只搬字节，看不到内容。
//!
//! - 只听 127.0.0.1 的随机端口，要随机口令才给用（`http://captae:<口令>@127.0.0.1:<端口>`），别的程序和网页借不走。
//!   口令只放进子进程的环境变量，不出现在命令行参数里；报错原文里的口令由 `scrub` 抹掉。
//! - 用户自己的代理接在后面（http、socks5、socks5h，带用户名密码的也行）：按这个地址本来该走哪个代理去连。
//!   域名由代理那头解析时（http、socks5h）看不到真地址，只拦得到写明的内网 IP 和内网名字，和 `check_url` 一样。
//!   https://、socks4 这两种代理接不上，照旧直接交给外部程序（只剩 `guard_url` 那一层，见 docs/DESIGN.md 4.4）。
//! - 整个进程共用一个，第一次用到才起，自己一条线程、自己的运行时：起子进程的地方不一定在 tokio 里。

use super::{check_host, lookup, proxy_scheme, remember_secret, remote_dns, Effective};
use base64::Engine as _;
use futures_util::stream::{FuturesUnordered, StreamExt};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

/// 被拦时回的状态说明：yt-dlp、ffmpeg 会把它原样写进报错，`errors` 靠它认出是内网地址检查拦的（[`blocked_in`]）
const BLOCKED: &str = "Captae-Blocked-Internal-Address";
/// 连不上时的状态说明都以它开头，后面跟的是 `errors` 本来就认得的说法（[`plain`] 会去掉前面这一截）
const MARK: &str = "Captae-Gate";
/// 起不来时给外部程序的代理：没有东西在听，什么都连不上。宁可报错，也不能悄悄放行
const DEAD: &str = "http://127.0.0.1:9";

const HEAD_MAX: usize = 64 * 1024;
const HEAD_WAIT: Duration = Duration::from_secs(30);
const DNS_WAIT: Duration = Duration::from_secs(10);
const CONNECT_WAIT: Duration = Duration::from_secs(15);
/// 一个域名有几个地址时，隔多久再试下一个（前面的没回音，不干等到超时）
const STAGGER: Duration = Duration::from_millis(300);

struct Gate {
    port: u16,
    /// 口令 → 这一路后面接的代理。设置里换了代理就多一条，旧的留着给还没跑完的子进程用
    routes: Mutex<Vec<(String, Effective)>>,
}

static GATE: Mutex<Option<Arc<Gate>>> = Mutex::new(None);

/// 给外部程序用的代理地址。None = 用户的代理接不上（https://、socks4），照旧直接用用户的代理
pub fn url_for(eff: &Effective) -> Option<String> {
    let eff = eff.known();
    let ok = |p: &Option<String>| p.as_deref().is_none_or(|p| matches!(proxy_scheme(p).as_str(), "http" | "socks5" | "socks5h"));
    if !ok(&eff.http) || !ok(&eff.https) {
        return None;
    }
    let mut g = GATE.lock().unwrap();
    if g.is_none() {
        match start() {
            Ok(x) => *g = Some(x),
            Err(e) => {
                tracing::error!("本机过滤代理起不来，这一次外部程序不联网：{e}");
                return Some(DEAD.into());
            }
        }
    }
    let gate = g.as_ref().unwrap().clone();
    drop(g);
    let mut routes = gate.routes.lock().unwrap();
    let token = match routes.iter().find(|(_, e)| *e == eff) {
        Some((t, _)) => t.clone(),
        None => {
            let t = new_token();
            routes.push((t.clone(), eff));
            t
        }
    };
    let url = format!("http://captae:{token}@127.0.0.1:{}", gate.port);
    remember_secret(&url);
    Some(url)
}

/// 子进程的代理环境变量：都指到过滤代理。不留 `no_proxy`：例外列表由这里按用户的设置算
pub fn apply_env(c: &mut tokio::process::Command, url: &str) {
    for k in super::PROXY_ENV {
        c.env_remove(k);
    }
    c.env("http_proxy", url).env("https_proxy", url);
}

/// 外部程序的报错里有没有「被内网地址检查拦下」的记号
pub fn blocked_in(text: &str) -> bool {
    text.to_ascii_lowercase().contains(&BLOCKED.to_ascii_lowercase())
}

/// 经过这里才多出来的那截「HTTP Error 502: Captae-Gate」去掉，剩下的就是平时连不上时的说法，归类和以前一样
pub fn plain(text: &str) -> std::borrow::Cow<'_, str> {
    static RE: once_cell::sync::Lazy<regex::Regex> =
        once_cell::sync::Lazy::new(|| regex::Regex::new(&format!(r"(?i)(?:http error |error |failed: |returned )?50[24]:? {MARK} ")).unwrap());
    RE.replace_all(text, "")
}

fn new_token() -> String {
    use rand::RngCore;
    let mut b = [0u8; 24];
    rand::rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn start() -> std::io::Result<Arc<Gate>> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    l.set_nonblocking(true)?;
    let gate = Arc::new(Gate { port: l.local_addr()?.port(), routes: Mutex::new(vec![]) });
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("captae-gate").enable_all().build()?;
    let g = gate.clone();
    std::thread::Builder::new().name("captae-gate-main".into()).spawn(move || {
        rt.block_on(async move {
            let l = match tokio::net::TcpListener::from_std(l) {
                Ok(l) => l,
                Err(e) => return tracing::error!("本机过滤代理听不了：{e}"),
            };
            loop {
                match l.accept().await {
                    Ok((c, _)) => {
                        tokio::spawn(serve(c, g.clone()));
                    }
                    // 文件句柄用完这类：等一等再接
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        })
    })?;
    Ok(gate)
}

/// 没连成的几种
#[derive(Debug, PartialEq)]
enum Fail {
    Blocked,
    /// 请求本身看不懂
    Bad,
    /// 口令不对
    Auth,
    /// 连不上：后面是给 `errors` 归类用的说法
    Down(&'static str),
    /// 用户的代理回的不是 200：状态码和说明原样转给外部程序
    Upstream(u16, String),
}

impl Fail {
    fn reply(&self) -> String {
        let (code, reason) = match self {
            Fail::Blocked => (403, BLOCKED.to_string()),
            Fail::Bad => (400, "Bad Request".into()),
            Fail::Auth => (407, "Proxy Authentication Required".into()),
            Fail::Down(why) => (502, format!("{MARK} {why}")),
            Fail::Upstream(c, r) => (*c, r.clone()),
        };
        let auth = if code == 407 { "Proxy-Authenticate: Basic realm=\"captae\"\r\n" } else { "" };
        format!("HTTP/1.1 {code} {reason}\r\n{auth}Content-Length: 0\r\nConnection: close\r\n\r\n")
    }
}

/// 读到的请求头，和一起读进来的后面那几个字节
struct Head {
    method: String,
    target: String,
    version: String,
    headers: Vec<(String, Vec<u8>)>,
    rest: Vec<u8>,
}

async fn serve(mut c: TcpStream, gate: Arc<Gate>) {
    let _ = c.set_nodelay(true);
    let head = match tokio::time::timeout(HEAD_WAIT, read_head(&mut c)).await {
        Ok(Some(h)) => h,
        _ => return,
    };
    match open(&gate, &head).await {
        Ok((mut up, hello)) => {
            let _ = up.set_nodelay(true);
            let tunnel = head.method == "CONNECT";
            if tunnel && c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.is_err() {
                return;
            }
            if up.write_all(&hello).await.is_err() || up.write_all(&head.rest).await.is_err() {
                return;
            }
            let _ = tokio::io::copy_bidirectional(&mut c, &mut up).await;
        }
        Err(f) => {
            if f == Fail::Blocked {
                tracing::warn!("外部程序要连内网地址，没有放行：{}", target_host(&head));
            }
            let _ = c.write_all(f.reply().as_bytes()).await;
            let _ = c.shutdown().await;
            // 对方还在发请求正文时直接关，它可能收不到上面这句，等它一下
            let mut sink = [0u8; 4096];
            let _ = tokio::time::timeout(Duration::from_secs(1), async { while matches!(c.read(&mut sink).await, Ok(n) if n > 0) {} }).await;
        }
    }
}

/// 记日志用：只写主机，不写路径（路径里可能有令牌）
fn target_host(h: &Head) -> String {
    match Url::parse(&h.target).ok().and_then(|u| u.host_str().map(str::to_string)) {
        Some(x) => x,
        None => h.target.chars().take(100).collect(),
    }
}

async fn read_head(c: &mut TcpStream) -> Option<Head> {
    let mut buf = Vec::with_capacity(2048);
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > HEAD_MAX || c.read_buf(&mut buf).await.ok()? == 0 {
            return None;
        }
    };
    let rest = buf[end + 4..].to_vec();
    let mut lines = buf[..end].split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l));
    let first = std::str::from_utf8(lines.next()?).ok()?;
    let mut p = first.split(' ');
    let (method, target, version) = (p.next()?.to_string(), p.next()?.to_string(), p.next()?.to_string());
    if p.next().is_some() || !version.starts_with("HTTP/1.") {
        return None;
    }
    let mut headers = vec![];
    for l in lines {
        let i = l.iter().position(|b| *b == b':')?;
        headers.push((std::str::from_utf8(&l[..i]).ok()?.to_string(), l[i + 1..].trim_ascii().to_vec()));
    }
    Some(Head { method, target, version, headers, rest })
}

/// 口令对得上的那一路
fn route(gate: &Gate, h: &Head) -> Option<Effective> {
    let v = h.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("proxy-authorization"))?;
    let v = std::str::from_utf8(&v.1).ok()?;
    let b64 = v.get(..6).filter(|s| s.eq_ignore_ascii_case("basic ")).map(|_| v[6..].trim())?;
    let raw = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(b64).ok()?).ok()?;
    let token = raw.split_once(':')?.1;
    // 比较不因为前几位对上而快一点
    let same = |a: &str| a.len() == token.len() && a.bytes().zip(token.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0;
    gate.routes.lock().unwrap().iter().find(|(t, _)| same(t)).map(|(_, e)| e.clone())
}

/// 查过以后连出去。返回连接和要先发给对面的字节（普通 http 请求改写过的请求头）
async fn open(gate: &Gate, h: &Head) -> Result<(TcpStream, Vec<u8>), Fail> {
    let eff = route(gate, h).ok_or(Fail::Auth)?;
    let tunnel = h.method == "CONNECT";
    let url = if tunnel {
        // 只认「主机:端口」。多出来的 / @ ? # 会让这里认的主机和别处认的不一样
        if h.target.contains(['/', '@', '?', '#', '\\']) {
            return Err(Fail::Bad);
        }
        Url::parse(&format!("https://{}/", h.target)).map_err(|_| Fail::Bad)?
    } else {
        Url::parse(&h.target).ok().filter(|u| u.scheme() == "http").ok_or(Fail::Bad)?
    };
    let (host, port) = (url.host_str().ok_or(Fail::Bad)?.to_string(), url.port_or_known_default().ok_or(Fail::Bad)?);
    check_host(&host).map_err(|_| Fail::Blocked)?;
    let Some(proxy) = eff.proxy_for(&url).map(str::to_string) else {
        let up = dial(&resolve(&host).await?, port).await?;
        return Ok((up, if tunnel { vec![] } else { rewrite(h, &url, None) }));
    };
    let p = Url::parse(&proxy).map_err(|_| Fail::Down("failed to establish connection (bad proxy address)"))?;
    let mut up = dial_proxy(&p).await?;
    if proxy_scheme(&proxy) == "http" {
        let auth = basic(&p);
        if !tunnel {
            return Ok((up, rewrite(h, &url, Some(auth))));
        }
        connect_via_http(&mut up, &h.target, auth).await?;
        return Ok((up, vec![]));
    }
    // socks5 在本机解析域名：解析出来的先查，再把 IP 交给它；socks5h 把名字交给它
    let to = if remote_dns(&proxy) && url.domain().is_some() { Dest::Name(host) } else { Dest::Ip(*resolve(&host).await?.first().ok_or(NO_DNS)?) };
    tokio::time::timeout(CONNECT_WAIT, socks5(&mut up, &p, to, port)).await.map_err(|_| TIMED_OUT)??;
    Ok((up, if tunnel { vec![] } else { rewrite(h, &url, None) }))
}

const NO_DNS: Fail = Fail::Down("failed to resolve host");
const TIMED_OUT: Fail = Fail::Down("connection timed out");
const REFUSED: Fail = Fail::Down("connection refused");
const PROXY_DOWN: Fail = Fail::Down("failed to establish connection to the proxy");

/// 解析域名并查一遍：有一个是内网地址就整个不连
async fn resolve(host: &str) -> Result<Vec<IpAddr>, Fail> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let (ips, public) = match tokio::time::timeout(DNS_WAIT, lookup(bare)).await {
        Ok(Ok(v)) => v,
        _ => return Err(NO_DNS),
    };
    if !public && ips.iter().any(|ip| super::is_internal_ip(*ip)) {
        return Err(Fail::Blocked);
    }
    if ips.is_empty() {
        return Err(NO_DNS);
    }
    Ok(ips)
}

/// 连这几个地址里先连上的那个：一个没回音就隔 0.3 秒再试下一个
async fn dial(ips: &[IpAddr], port: u16) -> Result<TcpStream, Fail> {
    let mut tries: FuturesUnordered<_> = ips
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, ip)| {
            let to = SocketAddr::new(*ip, port);
            async move {
                tokio::time::sleep(STAGGER * i as u32).await;
                TcpStream::connect(to).await
            }
        })
        .collect();
    let first = async {
        while let Some(r) = tries.next().await {
            if let Ok(s) = r {
                return Ok(s);
            }
        }
        Err(REFUSED)
    };
    tokio::time::timeout(CONNECT_WAIT, first).await.map_err(|_| TIMED_OUT)?
}

/// 连用户自己的代理：地址是用户在设置里填的，在本机、内网都正常，不查
async fn dial_proxy(p: &Url) -> Result<TcpStream, Fail> {
    let host = p.host_str().ok_or(PROXY_DOWN)?.trim_start_matches('[').trim_end_matches(']').to_string();
    let port = p.port().unwrap_or(if p.scheme() == "http" { 80 } else { 1080 });
    match tokio::time::timeout(CONNECT_WAIT, TcpStream::connect((host.as_str(), port))).await {
        Ok(Ok(s)) => {
            let _ = s.set_nodelay(true);
            Ok(s)
        }
        _ => Err(PROXY_DOWN),
    }
}

/// 代理地址里的用户名、密码（百分号解码以后的）
fn creds(p: &Url) -> Option<(String, String)> {
    let dec = |s: &str| url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B").replace('&', "%26")).as_bytes()).next().map(|(_, v)| v.to_string()).unwrap_or_default();
    (!p.username().is_empty()).then(|| (dec(p.username()), dec(p.password().unwrap_or(""))))
}

fn basic(p: &Url) -> Option<String> {
    let (u, pw) = creds(p)?;
    Some(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{u}:{pw}"))))
}

/// 普通 http 请求转出去的请求头。直接连网站时请求行只留路径；接在 http 代理后面时留完整地址、带上它的口令（`via`）。
/// 一条连接只转一个请求（`Connection: close`）：下一个请求可能是给别的主机的，要重新查
fn rewrite(h: &Head, url: &Url, via: Option<Option<String>>) -> Vec<u8> {
    let target = match &via {
        Some(_) => h.target.clone(),
        None => {
            let after = h.target.find("://").map(|i| &h.target[i + 3..]).unwrap_or("");
            match after.find(['/', '?', '#']) {
                Some(i) if after[i..].starts_with('/') => after[i..].split('#').next().unwrap_or("/").to_string(),
                Some(i) if after[i..].starts_with('?') => format!("/{}", after[i..].split('#').next().unwrap_or("")),
                _ => url.path().to_string(),
            }
        }
    };
    let mut out = format!("{} {target} {}\r\n", h.method, h.version).into_bytes();
    for (k, v) in &h.headers {
        if ["proxy-authorization", "proxy-connection", "connection", "keep-alive"].iter().any(|x| k.eq_ignore_ascii_case(x)) {
            continue;
        }
        out.extend_from_slice(k.as_bytes());
        out.extend_from_slice(b": ");
        out.extend_from_slice(v);
        out.extend_from_slice(b"\r\n");
    }
    if let Some(Some(auth)) = via {
        out.extend_from_slice(format!("Proxy-Authorization: {auth}\r\n").as_bytes());
    }
    out.extend_from_slice(b"Connection: close\r\n\r\n");
    out
}

/// 请用户的 http 代理打通一条隧道
async fn connect_via_http(up: &mut TcpStream, target: &str, auth: Option<String>) -> Result<(), Fail> {
    let auth = auth.map(|a| format!("Proxy-Authorization: {a}\r\n")).unwrap_or_default();
    let ask = async {
        up.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{auth}\r\n").as_bytes()).await.map_err(|_| PROXY_DOWN)?;
        // 一个字节一个字节读：头后面紧跟着的就是隧道里的数据，不能多读
        let mut buf = Vec::with_capacity(256);
        while !buf.ends_with(b"\r\n\r\n") {
            if buf.len() > HEAD_MAX {
                return Err(PROXY_DOWN);
            }
            buf.push(up.read_u8().await.map_err(|_| PROXY_DOWN)?);
        }
        Ok(String::from_utf8_lossy(&buf).lines().next().unwrap_or("").to_string())
    };
    let line = tokio::time::timeout(CONNECT_WAIT, ask).await.map_err(|_| TIMED_OUT)??;
    let mut p = line.splitn(3, ' ');
    let code: u16 = p.nth(1).and_then(|c| c.parse().ok()).ok_or(PROXY_DOWN)?;
    match code {
        200..=299 => Ok(()),
        // 407 换成别的码：外部程序看到 407 会以为是过滤代理的口令不对
        407 => Err(Fail::Upstream(502, "Proxy Authentication Required by the user's proxy".into())),
        _ => Err(Fail::Upstream(code, p.next().unwrap_or("Bad Gateway").chars().filter(|c| !c.is_control()).take(120).collect())),
    }
}

enum Dest {
    Name(String),
    Ip(IpAddr),
}

/// SOCKS5（RFC 1928、1929）：只用 CONNECT
async fn socks5(up: &mut TcpStream, p: &Url, to: Dest, port: u16) -> Result<(), Fail> {
    let down = |_| PROXY_DOWN;
    let creds = creds(p);
    let hello: &[u8] = if creds.is_some() { &[5, 2, 0, 2] } else { &[5, 1, 0] };
    up.write_all(hello).await.map_err(down)?;
    let mut r = [0u8; 2];
    up.read_exact(&mut r).await.map_err(down)?;
    match (r, creds) {
        ([5, 0], _) => {}
        ([5, 2], Some((u, pw))) if u.len() < 256 && pw.len() < 256 => {
            let mut m = vec![1, u.len() as u8];
            m.extend_from_slice(u.as_bytes());
            m.push(pw.len() as u8);
            m.extend_from_slice(pw.as_bytes());
            up.write_all(&m).await.map_err(down)?;
            up.read_exact(&mut r).await.map_err(down)?;
            if r[1] != 0 {
                return Err(PROXY_DOWN);
            }
        }
        _ => return Err(PROXY_DOWN),
    }
    let mut m = vec![5, 1, 0];
    match to {
        Dest::Name(n) if n.len() < 256 => {
            m.extend_from_slice(&[3, n.len() as u8]);
            m.extend_from_slice(n.as_bytes());
        }
        Dest::Name(_) => return Err(NO_DNS),
        Dest::Ip(IpAddr::V4(a)) => {
            m.push(1);
            m.extend_from_slice(&a.octets());
        }
        Dest::Ip(IpAddr::V6(a)) => {
            m.push(4);
            m.extend_from_slice(&a.octets());
        }
    }
    m.extend_from_slice(&port.to_be_bytes());
    up.write_all(&m).await.map_err(down)?;
    let mut h = [0u8; 4];
    up.read_exact(&mut h).await.map_err(down)?;
    match h[1] {
        0 => {}
        4 => return Err(NO_DNS),
        5 => return Err(REFUSED),
        6 => return Err(TIMED_OUT),
        _ => return Err(PROXY_DOWN),
    }
    // 后面跟着代理那头用的地址，读掉
    let n = match h[3] {
        1 => 4,
        4 => 16,
        3 => up.read_u8().await.map_err(down)? as usize,
        _ => return Err(PROXY_DOWN),
    };
    let mut skip = vec![0u8; n + 2];
    up.read_exact(&mut skip).await.map_err(down)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{test_dns, testkit as testnet};
    use super::*;

    fn via(proxy: &str) -> Effective {
        Effective { mode: "manual", http: Some(proxy.into()), https: Some(proxy.into()), ..Effective::direct() }
    }

    /// 走过滤代理的客户端
    fn client(eff: &Effective) -> reqwest::Client {
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).proxy(reqwest::Proxy::all(url_for(eff).unwrap()).unwrap()).build().unwrap()
    }

    async fn raw(req: &str) -> String {
        let u = Url::parse(&url_for(&Effective::direct()).unwrap()).unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", u.port().unwrap())).await.unwrap();
        let auth = basic(&u).unwrap();
        c.write_all(req.replace("{auth}", &format!("Proxy-Authorization: {auth}")).as_bytes()).await.unwrap();
        let mut b = vec![0u8; 512];
        let n = c.read(&mut b).await.unwrap();
        String::from_utf8_lossy(&b[..n]).to_string()
    }

    /// 扫描 F7：第一个地址在外网，跳转到内网、域名解析到内网的都连不出去；外网的照常
    #[tokio::test]
    async fn every_hop_is_checked() {
        let (inside, hits) = testnet::local_site(b"secret".to_vec()).await;
        test_dns::set("gate-pub.captae.test", &["127.0.0.1"], true);
        test_dns::set("gate-evil.captae.test", &["127.0.0.1"], false);
        let c = client(&Effective::direct());
        let p = inside.port();
        let ok = c.get(format!("http://gate-pub.captae.test:{p}/a.mp4?x=1")).send().await.unwrap();
        assert_eq!((ok.status().as_u16(), ok.text().await.unwrap().as_str()), (200, "secret"));
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        for to in [format!("http://127.0.0.1:{p}/x"), format!("http://[::1]:{p}/x"), format!("http://2130706433:{p}/x"), format!("http://localhost:{p}/x"), format!("http://gate-evil.captae.test:{p}/x")] {
            let mut u = Url::parse(&format!("http://gate-pub.captae.test:{p}/r")).unwrap();
            u.query_pairs_mut().append_pair("to", &to);
            // 自己跟这一步：reqwest 跳转以后不再带代理口令（yt-dlp、ffmpeg、aria2c 会带）
            let r = c.get(u).send().await.unwrap();
            let next = r.headers()["location"].to_str().unwrap().to_string();
            assert_eq!((r.status().as_u16(), next.as_str()), (307, to.as_str()));
            assert_eq!(c.get(next).send().await.unwrap().status().as_u16(), 403, "{to}");
        }
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1, "内网的一次都没被读到");
    }

    #[tokio::test]
    async fn tunnels_are_checked_and_carry_bytes() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let p = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut b = [0u8; 4];
            s.read_exact(&mut b).await.unwrap();
            s.write_all(&b).await.unwrap();
        });
        test_dns::set("gate-tls.captae.test", &["127.0.0.1"], true);
        for t in ["127.0.0.1:443", "[::1]:443", "169.254.169.254:443", "nas:443", "x@127.0.0.1:443", "router.lan:443"] {
            let r = raw(&format!("CONNECT {t} HTTP/1.1\r\n{{auth}}\r\n\r\n")).await;
            assert!(r.starts_with("HTTP/1.1 40") && !r.contains("200"), "{t}: {r}");
        }
        let u = Url::parse(&url_for(&Effective::direct()).unwrap()).unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", u.port().unwrap())).await.unwrap();
        c.write_all(format!("CONNECT gate-tls.captae.test:{p} HTTP/1.1\r\nProxy-Authorization: {}\r\n\r\nping", basic(&u).unwrap()).as_bytes()).await.unwrap();
        let mut got = vec![0u8; 39 + 4];
        c.read_exact(&mut got).await.unwrap();
        assert_eq!(String::from_utf8_lossy(&got), "HTTP/1.1 200 Connection established\r\n\r\nping");
    }

    #[tokio::test]
    async fn needs_the_token() {
        for a in ["", "Proxy-Authorization: Basic Y2FwdGFlOndyb25n\r\n", "Proxy-Authorization: Bearer x\r\n"] {
            let r = raw(&format!("CONNECT example.com:443 HTTP/1.1\r\n{a}\r\n")).await;
            assert!(r.starts_with("HTTP/1.1 407 ") && r.contains("Proxy-Authenticate: Basic"), "{r}");
        }
        assert!(raw("GET /x HTTP/1.1\r\n{auth}\r\n\r\n").await.starts_with("HTTP/1.1 400 "));
        assert!(raw("GET https://example.com/ HTTP/1.1\r\n{auth}\r\n\r\n").await.starts_with("HTTP/1.1 400 "));
    }

    /// 用户自己的代理接在后面：socks5h 把名字交过去、socks5 交解析好的 IP、带密码的也行；写明内网的在到代理之前就挡住
    #[tokio::test]
    async fn chains_the_users_proxy() {
        let (site, _) = testnet::local_site(b"via socks".to_vec()).await;
        let (port, log) = testnet::socks5(Some(("me", "p@ss")), vec![("gate-far.captae.test", site)]).await;
        let c = client(&via(&format!("socks5h://me:p%40ss@127.0.0.1:{port}")));
        let r = c.get("http://gate-far.captae.test/a.mp4").send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "via socks");
        assert_eq!(log.lock().unwrap().as_slice(), ["CONNECT gate-far.captae.test:80"]);
        assert_eq!(c.get("http://192.168.1.1/").send().await.unwrap().status().as_u16(), 403);
        assert_eq!(log.lock().unwrap().len(), 1, "内网地址没有交给代理");

        let (port, log) = testnet::socks5(None, vec![]).await;
        test_dns::set("gate-near.captae.test", &["127.0.0.1"], true);
        let c = client(&via(&format!("socks5://127.0.0.1:{port}")));
        let r = c.get(format!("http://gate-near.captae.test:{}/a.mp4", site.port())).send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "via socks");
        assert_eq!(log.lock().unwrap().as_slice(), [format!("CONNECT 127.0.0.1:{}", site.port())]);

        // http 代理：拿另一个过滤代理的地址当用户的代理用，请求行留完整地址、带上它的口令
        test_dns::set("gate-http.captae.test", &["127.0.0.1"], true);
        let c = client(&via(&url_for(&Effective::direct()).unwrap()));
        let r = c.get(format!("http://gate-http.captae.test:{}/a.mp4", site.port())).send().await.unwrap();
        assert_eq!((r.status().as_u16(), r.text().await.unwrap().as_str()), (200, "via socks"));
    }

    #[test]
    fn unsupported_proxies_are_left_alone() {
        assert_eq!(url_for(&via("https://127.0.0.1:8443")), None);
        assert_eq!(url_for(&via("socks4://127.0.0.1:1080")), None);
        let (a, b) = (url_for(&via("http://127.0.0.1:7890")).unwrap(), url_for(&via("http://127.0.0.1:7891")).unwrap());
        assert_ne!(a, b, "换了代理换口令");
        assert_eq!(a, url_for(&via("http://127.0.0.1:7890")).unwrap());
        assert!(super::super::scrub(&a).contains(":***@"), "口令不进日志");
    }

    /// 外部程序的报错：被拦的说清楚是内网地址，连不上的和不经过这里时归成一样
    #[tokio::test]
    async fn errors_read_the_same() {
        use crate::errors::{classify, classify_ffmpeg, ErrorCode};
        let u = "https://example.com/v";
        for t in [
            format!("ERROR: [generic] Unable to download webpage: HTTP Error 403: {BLOCKED} (caused by <HTTPError 403: {BLOCKED}>)"),
            format!("ERROR: unable to download video data: ('Unable to connect to proxy', OSError('Tunnel connection failed: 403 {BLOCKED}'))"),
        ] {
            let f = classify(&t, u);
            assert_eq!((f.code, f.reason.as_deref()), (ErrorCode::Unavailable, Some("internal_address")), "{f:?}");
        }
        let f = classify_ffmpeg(&format!("[http @ 0x1] HTTP error 403 {BLOCKED}\nhttp://x: Server returned 403 Forbidden (access denied)"), u);
        assert_eq!(f.reason.as_deref(), Some("internal_address"));
        let f = classify(&format!("ERROR: [generic] Unable to download webpage: ('Unable to connect to proxy', OSError('Tunnel connection failed: 502 {MARK} connection timed out'))"), u);
        let same = classify("ERROR: [generic] Unable to download webpage: connection timed out", u);
        assert_eq!((f.code, &f.message), (ErrorCode::Network, &same.message));
        let f = classify(&format!("ERROR: [generic] Unable to download webpage: HTTP Error 502: {MARK} failed to resolve host"), u);
        assert_eq!(f.code, ErrorCode::Network);
        assert!(!plain(&f.raw).contains("502"), "{}", f.raw);
    }
}
