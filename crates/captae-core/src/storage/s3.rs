//! S3 兼容的对象存储的客户端（Cloudflare R2、Backblaze B2、MinIO、AWS S3……）。只做 Captae 用得到的那几样：
//! 放一个对象（小的一次放，大的分段）、取（带 Range）、看在不在、删、按前缀列、给限时地址。
//!
//! 签名（AWS Signature Version 4）是自己写的，HTTP 用核心库本来就有的 reqwest：没有为它加任何依赖。
//! 比较过的几个库和为什么没用，见 docs/DESIGN.md 17.9。签名的算法对着 AWS 文档里的例子核对（本文件的测试）。
//!
//! 两种用法：
//! - **直接用密钥**：每个请求带 `Authorization`（`AWS4-HMAC-SHA256`），限时地址是 S3 的预签名地址（[`Client::presign_get`]）。
//! - **经网关**（`gateway`）：地址指向一个不验签名的 S3 兼容网关（Cloudflare 上是外面那个 Worker，用 R2 绑定读写），
//!   请求不签名，这个进程里没有任何密钥；限时地址问网关要（[`Client::gateway_sign`]，网关自己签、自己验）。

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// 怎么连对象存储。由服务器程序从环境变量读出来（名字见 docs/DESIGN.md 17.2）
#[derive(Debug, Clone)]
pub struct S3Config {
    /// 接口地址：`https://<账号>.r2.cloudflarestorage.com`、`http://minio:9000`；经网关时是网关的地址
    pub endpoint: String,
    /// 浏览器用的地址（限时地址里的主机）。服务器连的是内网地址（`http://minio:9000`）、浏览器要用另一个地址时才设
    pub public_endpoint: Option<String>,
    pub bucket: String,
    /// 区域：R2 是 `auto`，MinIO 默认 `us-east-1`
    pub region: String,
    /// 键的前缀（一个桶里放几样东西时用），不带开头结尾的斜杠；空 = 不加
    pub prefix: String,
    /// 路径风格（`<地址>/<桶>/<键>`）。R2、B2、MinIO 都认；关掉是虚拟主机风格（`<桶>.<地址>/<键>`）
    pub path_style: bool,
    pub access_key: String,
    pub secret_key: String,
    /// 经网关：不签名，限时地址问网关要
    pub gateway: bool,
    /// 界面上写的名字：Cloudflare R2、Backblaze B2、MinIO……
    pub provider: String,
    /// 多大起分段、每段多大（字节）。S3 规定除最后一段外每段至少 5 MiB
    pub part_size: u64,
    /// 限时地址的有效期（秒）
    pub url_ttl: u64,
}

impl S3Config {
    /// 按地址猜是哪家（界面上「对象存储 · Cloudflare R2」那一行）
    pub fn guess_provider(endpoint: &str, gateway: bool) -> String {
        let host = url::Url::parse(endpoint).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).unwrap_or_default();
        if host.ends_with(".r2.cloudflarestorage.com") || (gateway && host.ends_with(".captae")) {
            "Cloudflare R2".into()
        } else if host.ends_with(".backblazeb2.com") {
            "Backblaze B2".into()
        } else if host.ends_with(".amazonaws.com") {
            "Amazon S3".into()
        } else {
            "S3".into()
        }
    }
}

/// 一个对象的大小和 ETag
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub size: u64,
    pub etag: String,
}

/// 对象存储回的错误：HTTP 状态码和它说的代码（`NoSuchKey`、`NoSuchUpload`、`NotImplemented`……）
#[derive(Debug, Clone)]
pub struct S3Error {
    pub status: u16,
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for S3Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "对象存储回了 {}（{}）{}", self.status, if self.code.is_empty() { "没有说明" } else { &self.code }, self.message)
    }
}
impl std::error::Error for S3Error {}

/// 这个错误是不是对象存储说的某个代码
pub fn is_code(e: &anyhow::Error, code: &str) -> bool {
    e.downcast_ref::<S3Error>().is_some_and(|x| x.code == code)
}

fn status_of(e: &anyhow::Error) -> Option<u16> {
    e.downcast_ref::<S3Error>().map(|x| x.status)
}

// ------------------------------------------------------------------ 签名

fn hmac(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// SigV4 规定的百分号编码：字母、数字、`-`、`_`、`.`、`~` 原样，别的都编。`slash` 为真时 `/` 也原样（对象的键）
pub fn uri_encode(s: &str, slash: bool) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || (slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `20130524T000000Z`
fn amz_date(t: time::OffsetDateTime) -> String {
    let t = t.to_offset(time::UtcOffset::UTC);
    format!("{:04}{:02}{:02}T{:02}{:02}{:02}Z", t.year(), t.month() as u8, t.day(), t.hour(), t.minute(), t.second())
}

const UNSIGNED: &str = "UNSIGNED-PAYLOAD";
/// 空请求体的 SHA-256
const EMPTY_SHA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// 签名要的几样（和网络无关，测试里对着 AWS 的例子核对）
struct Signer<'a> {
    access_key: &'a str,
    secret_key: &'a str,
    region: &'a str,
}

impl Signer<'_> {
    fn scope(&self, date: &str) -> String {
        format!("{}/{}/s3/aws4_request", &date[..8], self.region)
    }

    fn key(&self, date: &str) -> [u8; 32] {
        let k = hmac(format!("AWS4{}", self.secret_key).as_bytes(), date[..8].as_bytes());
        let k = hmac(&k, self.region.as_bytes());
        let k = hmac(&k, b"s3");
        hmac(&k, b"aws4_request")
    }

    /// 排好序、编好码的查询串
    fn canonical_query(query: &[(String, String)]) -> String {
        let mut q: Vec<(String, String)> = query.iter().map(|(k, v)| (uri_encode(k, false), uri_encode(v, false))).collect();
        q.sort();
        q.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&")
    }

    /// 算签名。`path` 是已经编好码的路径；`headers` 是要签的头（名字小写）；返回（签名，签了哪些头）
    fn sign(&self, method: &str, path: &str, query: &[(String, String)], headers: &[(String, String)], payload_hash: &str, date: &str) -> (String, String) {
        let mut hs: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.split_whitespace().collect::<Vec<_>>().join(" "))).collect();
        hs.sort();
        let signed = hs.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
        let canonical = format!("{method}\n{path}\n{}\n{}\n{signed}\n{payload_hash}", Self::canonical_query(query), hs.iter().map(|(k, v)| format!("{k}:{v}\n")).collect::<String>());
        let to_sign = format!("AWS4-HMAC-SHA256\n{date}\n{}\n{}", self.scope(date), hex::encode(Sha256::digest(canonical.as_bytes())));
        (hex::encode(hmac(&self.key(date), to_sign.as_bytes())), signed)
    }

    /// `Authorization` 头的值
    fn authorization(&self, method: &str, path: &str, query: &[(String, String)], headers: &[(String, String)], payload_hash: &str, date: &str) -> String {
        let (sig, signed) = self.sign(method, path, query, headers, payload_hash, date);
        format!("AWS4-HMAC-SHA256 Credential={}/{},SignedHeaders={signed},Signature={sig}", self.access_key, self.scope(date))
    }

    /// 预签名地址的查询串（已经带上签名）。只签 `host`
    fn presign_query(&self, method: &str, host: &str, path: &str, extra: &[(String, String)], expires: u64, date: &str) -> String {
        let mut q: Vec<(String, String)> = vec![
            ("X-Amz-Algorithm".into(), "AWS4-HMAC-SHA256".into()),
            ("X-Amz-Credential".into(), format!("{}/{}", self.access_key, self.scope(date))),
            ("X-Amz-Date".into(), date.into()),
            ("X-Amz-Expires".into(), expires.to_string()),
            ("X-Amz-SignedHeaders".into(), "host".into()),
        ];
        q.extend(extra.iter().cloned());
        let (sig, _) = self.sign(method, path, &q, &[("host".into(), host.into())], UNSIGNED, date);
        format!("{}&X-Amz-Signature={sig}", Self::canonical_query(&q))
    }
}

// ------------------------------------------------------------------ XML（只认用得到的那几个标签）

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `<Tag>值</Tag>` 里的值（第一个）
fn tag(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let a = xml.find(&open)? + open.len();
    let b = xml[a..].find(&format!("</{name}>"))? + a;
    Some(unescape(&xml[a..b]))
}

/// 所有 `<Tag>…</Tag>` 块的内容
fn blocks<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut out = vec![];
    let mut rest = xml;
    while let Some(a) = rest.find(&open) {
        let from = a + open.len();
        let Some(b) = rest[from..].find(&close) else { break };
        out.push(&rest[from..from + b]);
        rest = &rest[from + b + close.len()..];
    }
    out
}

// ------------------------------------------------------------------ 客户端

/// 传的时候每送出一块调一次（参数是这一块的字节数）
pub type OnSent = Arc<dyn Fn(u64) + Send + Sync>;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    /// 传文件用的：没有「多久没收到响应头就算超时」那一条（见 [`Client::send_file`]）
    http_up: reqwest::Client,
    cfg: Arc<S3Config>,
}

/// 传文件时多久一个字节都没送出去算断了
const UPLOAD_STALL: Duration = Duration::from_secs(120);

/// 文件里的一段，读成流（边读边发，不整段读进内存）
fn file_body(path: &Path, offset: u64, len: u64, on: Option<OnSent>, beat: Arc<std::sync::Mutex<std::time::Instant>>) -> reqwest::Body {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let path = path.to_path_buf();
    // (文件, 还剩多少)。第一次取的时候才打开
    let st: (Option<tokio::fs::File>, u64) = (None, len);
    let stream = futures_util::stream::try_unfold(st, move |(file, left)| {
        let (path, on, beat) = (path.clone(), on.clone(), beat.clone());
        async move {
            if left == 0 {
                return Ok::<_, std::io::Error>(None);
            }
            let mut f = match file {
                Some(f) => f,
                None => {
                    let mut f = tokio::fs::File::open(&path).await?;
                    if offset > 0 {
                        f.seek(std::io::SeekFrom::Start(offset)).await?;
                    }
                    f
                }
            };
            let mut buf = vec![0u8; left.min(256 * 1024) as usize];
            let n = f.read(&mut buf).await?;
            if n == 0 {
                // 文件比说好的短（传的时候被别人截短了）：让这次请求失败，不要悄悄传一个短的
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "文件比开始传的时候短了"));
            }
            buf.truncate(n);
            // 网络那头来要下一块了：说明上一块送出去了
            *beat.lock().unwrap() = std::time::Instant::now();
            if let Some(on) = &on {
                on(n as u64);
            }
            Ok(Some((buf, (Some(f), left - n as u64))))
        }
    });
    reqwest::Body::wrap_stream(stream)
}

impl Client {
    pub fn new(cfg: S3Config) -> Result<Client> {
        if cfg.bucket.trim().is_empty() {
            bail!("对象存储没有写桶名（CAPTAE_S3_BUCKET）");
        }
        let u = url::Url::parse(&cfg.endpoint).map_err(|_| anyhow!("对象存储的地址要写成 https://主机 或 http://主机:端口，现在是 {}", cfg.endpoint))?;
        if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
            bail!("对象存储的地址要写成 https://主机 或 http://主机:端口，现在是 {}", cfg.endpoint);
        }
        if !cfg.gateway && (cfg.access_key.is_empty() || cfg.secret_key.is_empty()) {
            bail!("对象存储要一对访问密钥（CAPTAE_S3_ACCESS_KEY_ID、CAPTAE_S3_SECRET_ACCESS_KEY），或者经网关（CAPTAE_S3_GATEWAY）");
        }
        // 不走设置里的代理：那是给读视频网站用的，对象存储是部署的人自己配的地址（常常就在同一个内网里）
        let http = reqwest::Client::builder().no_proxy().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(120)).build()?;
        let http_up = reqwest::Client::builder().no_proxy().connect_timeout(Duration::from_secs(15)).build()?;
        Ok(Client { http, http_up, cfg: Arc::new(cfg) })
    }

    pub fn config(&self) -> &S3Config {
        &self.cfg
    }

    /// 带上前缀的完整的键
    fn full_key(&self, key: &str) -> String {
        if self.cfg.prefix.is_empty() {
            key.to_string()
        } else {
            format!("{}/{key}", self.cfg.prefix)
        }
    }

    /// （协议和主机，Host 头，路径）。`key` 为 None 是桶本身
    fn target(&self, endpoint: &str, key: Option<&str>) -> (String, String, String) {
        let u = url::Url::parse(endpoint).expect("构造时核对过");
        let host = u.host_str().unwrap_or_default();
        let hostport = match u.port() {
            Some(p) => format!("{host}:{p}"),
            None => host.to_string(),
        };
        // 地址里自带的路径（网关挂在子路径下时）
        let base = u.path().trim_end_matches('/');
        let key_part = key.map(|k| format!("/{}", uri_encode(&self.full_key(k), true))).unwrap_or_default();
        if self.cfg.path_style {
            let path = format!("{base}/{}{key_part}", uri_encode(&self.cfg.bucket, false));
            (format!("{}://{hostport}", u.scheme()), hostport, path)
        } else {
            let h = format!("{}.{hostport}", self.cfg.bucket);
            let path = if key_part.is_empty() { format!("{base}/") } else { format!("{base}{key_part}") };
            (format!("{}://{h}", u.scheme()), h, path)
        }
    }

    /// 发一个请求。`payload_hash`：空请求体用 [`EMPTY_SHA`]，小的请求体算出来，大的流用 `UNSIGNED-PAYLOAD`
    fn request(&self, method: reqwest::Method, key: Option<&str>, query: &[(&str, String)], payload_hash: &str) -> reqwest::RequestBuilder {
        self.request_on(&self.http, method, key, query, payload_hash)
    }

    fn request_on(&self, http: &reqwest::Client, method: reqwest::Method, key: Option<&str>, query: &[(&str, String)], payload_hash: &str) -> reqwest::RequestBuilder {
        let (origin, host, path) = self.target(&self.cfg.endpoint, key);
        let q: Vec<(String, String)> = query.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        let qs = Signer::canonical_query(&q);
        let url = if qs.is_empty() { format!("{origin}{path}") } else { format!("{origin}{path}?{qs}") };
        let date = amz_date(time::OffsetDateTime::now_utc());
        let mut rb = http.request(method.clone(), url).header("x-amz-content-sha256", payload_hash).header("x-amz-date", &date);
        if !self.cfg.gateway {
            let signer = Signer { access_key: &self.cfg.access_key, secret_key: &self.cfg.secret_key, region: &self.cfg.region };
            let headers = [("host".to_string(), host), ("x-amz-content-sha256".to_string(), payload_hash.to_string()), ("x-amz-date".to_string(), date.clone())];
            rb = rb.header("authorization", signer.authorization(method.as_str(), &path, &q, &headers, payload_hash, &date));
        }
        rb
    }

    /// 发出去，不是 2xx 的变成 [`S3Error`]
    async fn send(rb: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let r = rb.send().await.context("连不上对象存储")?;
        if r.status().is_success() {
            return Ok(r);
        }
        let status = r.status().as_u16();
        let body = r.text().await.unwrap_or_default();
        Err(S3Error { status, code: tag(&body, "Code").unwrap_or_default(), message: tag(&body, "Message").unwrap_or_default().chars().take(300).collect() }.into())
    }

    /// 发一个带着文件内容的请求（`file_body`）。不用客户端的读超时：reqwest 的那个钟从请求发出就开始走，
    /// 发请求体的时候不重置，而上传的响应头要等整段发完才回来——上行慢的机器（一段 32 MiB，低于 2.2 Mbps）
    /// 每一段都会在 120 秒整被掐断，永远传不上去。改成看「多久一个字节都没送出去」
    async fn send_file(rb: reqwest::RequestBuilder, beat: Arc<std::sync::Mutex<std::time::Instant>>) -> Result<reqwest::Response> {
        *beat.lock().unwrap() = std::time::Instant::now();
        let fut = Self::send(rb);
        tokio::pin!(fut);
        loop {
            tokio::select! {
                r = &mut fut => return r,
                _ = tokio::time::sleep(Duration::from_secs(5)) => {
                    let idle = beat.lock().unwrap().elapsed();
                    if idle >= UPLOAD_STALL {
                        bail!("传到对象存储时 {} 秒没有送出任何数据，这次先断开", idle.as_secs());
                    }
                }
            }
        }
    }

    fn etag_of(r: &reqwest::Response) -> String {
        r.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or("").trim_matches('"').to_string()
    }

    /// 桶连不连得上（启动时问一次，配错了早点说）
    pub async fn check(&self) -> Result<()> {
        Self::send(self.request(reqwest::Method::GET, None, &[("list-type", "2".into()), ("max-keys", "1".into())], EMPTY_SHA)).await.map(|_| ())
    }

    /// 在不在、多大。没有是 None
    pub async fn head(&self, key: &str) -> Result<Option<Meta>> {
        match Self::send(self.request(reqwest::Method::HEAD, Some(key), &[], EMPTY_SHA)).await {
            Ok(r) => {
                let size = r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
                Ok(Some(Meta { size, etag: Self::etag_of(&r) }))
            }
            Err(e) if status_of(&e) == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// 一次放一个小对象（内容在内存里）
    pub async fn put_bytes(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<String> {
        let hash = hex::encode(Sha256::digest(&bytes));
        let r = Self::send(self.request(reqwest::Method::PUT, Some(key), &[], &hash).header("content-type", content_type).header("content-length", bytes.len()).body(bytes)).await?;
        Ok(Self::etag_of(&r))
    }

    /// 一次放一个文件（边读边发）
    pub async fn put_file(&self, key: &str, path: &Path, size: u64, content_type: &str, on: Option<OnSent>) -> Result<String> {
        let beat = Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
        let r = Self::send_file(self.request_on(&self.http_up, reqwest::Method::PUT, Some(key), &[], UNSIGNED).header("content-type", content_type).header("content-length", size).body(file_body(path, 0, size, on, beat.clone())), beat).await?;
        Ok(Self::etag_of(&r))
    }

    /// 开始一次分段上传，返回它的编号
    pub async fn create_multipart(&self, key: &str, content_type: &str) -> Result<String> {
        let r = Self::send(self.request(reqwest::Method::POST, Some(key), &[("uploads", String::new())], EMPTY_SHA).header("content-type", content_type).header("content-length", 0)).await?;
        let body = r.text().await?;
        tag(&body, "UploadId").filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("对象存储没有给分段上传的编号"))
    }

    /// 传一段（`n` 从 1 起），返回这一段的 ETag
    pub async fn upload_part(&self, key: &str, upload_id: &str, n: u32, path: &Path, offset: u64, len: u64, on: Option<OnSent>) -> Result<String> {
        let q = [("partNumber", n.to_string()), ("uploadId", upload_id.to_string())];
        let beat = Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
        let r = Self::send_file(self.request_on(&self.http_up, reqwest::Method::PUT, Some(key), &q, UNSIGNED).header("content-length", len).body(file_body(path, offset, len, on, beat.clone())), beat).await?;
        let etag = Self::etag_of(&r);
        if etag.is_empty() {
            bail!("对象存储没有给第 {n} 段的 ETag");
        }
        Ok(etag)
    }

    /// 这次分段上传已经收到哪几段：（第几段，大小，ETag）。对象存储不支持这个问法（Cloudflare 的网关）回 None，调用方用自己记的
    pub async fn list_parts(&self, key: &str, upload_id: &str) -> Result<Option<Vec<(u32, u64, String)>>> {
        let mut out = vec![];
        let mut marker = String::new();
        loop {
            let mut q = vec![("uploadId", upload_id.to_string()), ("max-parts", "1000".to_string())];
            if !marker.is_empty() {
                q.push(("part-number-marker", marker.clone()));
            }
            let r = match Self::send(self.request(reqwest::Method::GET, Some(key), &q, EMPTY_SHA)).await {
                Ok(r) => r,
                Err(e) if matches!(status_of(&e), Some(501 | 405)) || is_code(&e, "NotImplemented") => return Ok(None),
                Err(e) => return Err(e),
            };
            let body = r.text().await?;
            for p in blocks(&body, "Part") {
                let n = tag(p, "PartNumber").and_then(|x| x.parse().ok()).unwrap_or(0);
                let size = tag(p, "Size").and_then(|x| x.parse().ok()).unwrap_or(0);
                out.push((n, size, tag(p, "ETag").unwrap_or_default().trim_matches('"').to_string()));
            }
            if tag(&body, "IsTruncated").as_deref() != Some("true") {
                break;
            }
            marker = tag(&body, "NextPartNumberMarker").unwrap_or_default();
            if marker.is_empty() {
                break;
            }
        }
        Ok(Some(out))
    }

    /// 把传好的各段拼成对象。`parts` 是（第几段，ETag），按段号排好
    pub async fn complete_multipart(&self, key: &str, upload_id: &str, parts: &[(u32, String)]) -> Result<()> {
        let xml = format!("<CompleteMultipartUpload>{}</CompleteMultipartUpload>", parts.iter().map(|(n, e)| format!("<Part><PartNumber>{n}</PartNumber><ETag>\"{}\"</ETag></Part>", escape(e))).collect::<String>());
        let hash = hex::encode(Sha256::digest(xml.as_bytes()));
        let r = Self::send(self.request(reqwest::Method::POST, Some(key), &[("uploadId", upload_id.to_string())], &hash).header("content-type", "application/xml").header("content-length", xml.len()).body(xml)).await?;
        // 这个接口会回 200 但正文里是错误（S3 的老规矩）
        let body = r.text().await.unwrap_or_default();
        if body.contains("<Error>") {
            return Err(S3Error { status: 200, code: tag(&body, "Code").unwrap_or_default(), message: tag(&body, "Message").unwrap_or_default() }.into());
        }
        Ok(())
    }

    /// 放弃一次分段上传（已经传上去的段不再占地方）
    pub async fn abort_multipart(&self, key: &str, upload_id: &str) -> Result<()> {
        match Self::send(self.request(reqwest::Method::DELETE, Some(key), &[("uploadId", upload_id.to_string())], EMPTY_SHA)).await {
            Ok(_) => Ok(()),
            Err(e) if status_of(&e) == Some(404) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// 取一个对象（可以带 `Range: bytes=…`）。回应原样交给调用方（状态码 200 / 206，正文是流）
    pub async fn get(&self, key: &str, range: Option<&str>) -> Result<reqwest::Response> {
        let mut rb = self.request(reqwest::Method::GET, Some(key), &[], EMPTY_SHA);
        if let Some(r) = range {
            rb = rb.header("range", r);
        }
        Self::send(rb).await
    }

    /// 删一个对象。本来就没有也算删掉了
    pub async fn delete(&self, key: &str) -> Result<()> {
        match Self::send(self.request(reqwest::Method::DELETE, Some(key), &[], EMPTY_SHA)).await {
            Ok(_) => Ok(()),
            Err(e) if status_of(&e) == Some(404) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// 按前缀列：（键，大小）。键是去掉配置里的前缀以后的
    pub async fn list(&self, prefix: &str) -> Result<Vec<(String, u64)>> {
        let mut out = vec![];
        let mut token = String::new();
        let strip = if self.cfg.prefix.is_empty() { String::new() } else { format!("{}/", self.cfg.prefix) };
        loop {
            let mut q = vec![("list-type", "2".to_string()), ("prefix", self.full_key(prefix)), ("max-keys", "1000".to_string())];
            if !token.is_empty() {
                q.push(("continuation-token", token.clone()));
            }
            let body = Self::send(self.request(reqwest::Method::GET, None, &q, EMPTY_SHA)).await?.text().await?;
            for c in blocks(&body, "Contents") {
                let Some(k) = tag(c, "Key") else { continue };
                let k = k.strip_prefix(&strip).unwrap_or(&k).to_string();
                out.push((k, tag(c, "Size").and_then(|x| x.parse().ok()).unwrap_or(0)));
            }
            if tag(&body, "IsTruncated").as_deref() != Some("true") {
                break;
            }
            token = tag(&body, "NextContinuationToken").unwrap_or_default();
            if token.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    /// 限时地址（直接用密钥时）：S3 的预签名 GET。`attach` 给了文件名就按「下载到这台设备」给（`response-content-disposition`）
    pub fn presign_get(&self, key: &str, secs: u64, attach: Option<&str>) -> String {
        self.presign_get_at(key, secs, attach, time::OffsetDateTime::now_utc(), true)
    }

    /// 给这台服务器上的工具（ffprobe）直接读的地址：用服务器自己连对象存储的那个地址。经网关时不用签名，就是对象的地址
    pub fn tool_url(&self, key: &str, secs: u64) -> String {
        if self.cfg.gateway {
            let (origin, _, path) = self.target(&self.cfg.endpoint, Some(key));
            return format!("{origin}{path}");
        }
        self.presign_get_at(key, secs, None, time::OffsetDateTime::now_utc(), false)
    }

    fn presign_get_at(&self, key: &str, secs: u64, attach: Option<&str>, now: time::OffsetDateTime, public: bool) -> String {
        let endpoint = self.cfg.public_endpoint.as_deref().filter(|_| public).unwrap_or(&self.cfg.endpoint);
        let (origin, host, path) = self.target(endpoint, Some(key));
        let signer = Signer { access_key: &self.cfg.access_key, secret_key: &self.cfg.secret_key, region: &self.cfg.region };
        let mut extra = vec![];
        if let Some(name) = attach {
            extra.push(("response-content-disposition".to_string(), format!("attachment; filename*=UTF-8''{}", uri_encode(name, false))));
        }
        format!("{origin}{path}?{}", signer.presign_query("GET", &host, &path, &extra, secs.clamp(1, 604_800), &amz_date(now)))
    }

    /// 限时地址（经网关时）：问网关要。网关回 `{"url": "/r2/…?exp=…&sig=…"}`，是相对页面那个域名的地址；
    /// 网关自己签、自己验，签名用的密钥不出网关
    pub async fn gateway_sign(&self, key: &str, secs: u64, attach: bool) -> Result<String> {
        let u = url::Url::parse(&self.cfg.endpoint)?;
        let url = format!("{}/-/sign?bucket={}&key={}&ttl={secs}{}", u.origin().ascii_serialization(), uri_encode(&self.cfg.bucket, false), uri_encode(&self.full_key(key), false), if attach { "&dl=1" } else { "" });
        let r = self.http.get(url).timeout(Duration::from_secs(10)).send().await.context("连不上对象存储的网关")?;
        if !r.status().is_success() {
            bail!("对象存储的网关没给限时地址（{}）", r.status());
        }
        let v: serde_json::Value = r.json().await?;
        v["url"].as_str().filter(|s| s.starts_with('/')).map(str::to_string).ok_or_else(|| anyhow!("对象存储的网关回的限时地址看不懂"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AK: &str = "AKIAIOSFODNN7EXAMPLE";
    const SK: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    const DATE: &str = "20130524T000000Z";

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    /// AWS 文档「Signature Calculations for the Authorization Header」里的两个例子：取对象的前 10 个字节、按前缀列
    #[test]
    fn signs_like_the_aws_examples() {
        let s = Signer { access_key: AK, secret_key: SK, region: "us-east-1" };
        let host = "examplebucket.s3.amazonaws.com";
        let h = pairs(&[("host", host), ("range", "bytes=0-9"), ("x-amz-content-sha256", EMPTY_SHA), ("x-amz-date", DATE)]);
        let (sig, signed) = s.sign("GET", "/test.txt", &[], &h, EMPTY_SHA, DATE);
        assert_eq!(signed, "host;range;x-amz-content-sha256;x-amz-date");
        assert_eq!(sig, "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");

        let h = pairs(&[("host", host), ("x-amz-content-sha256", EMPTY_SHA), ("x-amz-date", DATE)]);
        let (sig, _) = s.sign("GET", "/", &pairs(&[("max-keys", "2"), ("prefix", "J")]), &h, EMPTY_SHA, DATE);
        assert_eq!(sig, "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7");
    }

    /// AWS 文档「Authenticating Requests: Using Query Parameters」里的例子：一天有效的预签名 GET
    #[test]
    fn presigns_like_the_aws_example() {
        let s = Signer { access_key: AK, secret_key: SK, region: "us-east-1" };
        let q = s.presign_query("GET", "examplebucket.s3.amazonaws.com", "/test.txt", &[], 86400, DATE);
        assert!(q.ends_with("&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"), "{q}");
        assert!(q.starts_with("X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host"), "{q}");
    }

    #[test]
    fn encoding_and_addresses() {
        assert_eq!(uri_encode("files/Movies/片头 (2)+a&b.mp4", true), "files/Movies/%E7%89%87%E5%A4%B4%20%282%29%2Ba%26b.mp4");
        assert_eq!(uri_encode("a/b", false), "a%2Fb");
        assert_eq!(amz_date(time::OffsetDateTime::from_unix_timestamp(1_369_353_600).unwrap()), DATE);
        let cfg = |endpoint: &str, path_style: bool, prefix: &str| S3Config {
            endpoint: endpoint.into(),
            public_endpoint: None,
            bucket: "captae-media".into(),
            region: "auto".into(),
            prefix: prefix.into(),
            path_style,
            access_key: AK.into(),
            secret_key: SK.into(),
            gateway: false,
            provider: String::new(),
            part_size: 32 << 20,
            url_ttl: 3600,
        };
        let c = Client::new(cfg("http://minio:9000", true, "")).unwrap();
        assert_eq!(c.target("http://minio:9000", Some("files/a b.mp4")), ("http://minio:9000".into(), "minio:9000".into(), "/captae-media/files/a%20b.mp4".into()));
        let c = Client::new(cfg("https://s3.us-west-2.amazonaws.com", false, "captae")).unwrap();
        assert_eq!(c.target("https://s3.us-west-2.amazonaws.com", Some("thumbs/1.jpg")), ("https://captae-media.s3.us-west-2.amazonaws.com".into(), "captae-media.s3.us-west-2.amazonaws.com".into(), "/captae/thumbs/1.jpg".into()));
        assert_eq!(c.target("https://s3.us-west-2.amazonaws.com", None).2, "/");
        // 预签名地址用浏览器够得着的那个地址，带上「按下载给」
        let mut k = cfg("http://minio:9000", true, "");
        k.public_endpoint = Some("https://media.example.com".into());
        let u = Client::new(k).unwrap().presign_get_at("files/Movies/a.mp4", 600, Some("片头.mp4"), time::OffsetDateTime::from_unix_timestamp(1_369_353_600).unwrap(), true);
        assert!(u.starts_with("https://media.example.com/captae-media/files/Movies/a.mp4?X-Amz-Algorithm=AWS4-HMAC-SHA256&"), "{u}");
        assert!(u.contains("&X-Amz-Expires=600&") && u.contains("response-content-disposition=attachment%3B%20filename%2A%3DUTF-8%27%27%25E7%2589%2587%25E5%25A4%25B4.mp4") && u.contains("&X-Amz-Signature="), "{u}");
        // 配置不对早点说
        assert!(Client::new(cfg("minio:9000", true, "")).is_err());
        let mut no_key = cfg("http://minio:9000", true, "");
        no_key.access_key.clear();
        assert!(Client::new(no_key.clone()).is_err());
        no_key.gateway = true;
        assert!(Client::new(no_key).is_ok());
        assert_eq!(S3Config::guess_provider("https://abc123.r2.cloudflarestorage.com", false), "Cloudflare R2");
        assert_eq!(S3Config::guess_provider("https://s3.us-west-004.backblazeb2.com", false), "Backblaze B2");
        assert_eq!(S3Config::guess_provider("http://minio:9000", false), "S3");
        assert_eq!(S3Config::guess_provider("http://s3.captae", true), "Cloudflare R2");
    }

    #[test]
    fn reads_the_xml_it_needs() {
        let list = r#"<?xml version="1.0"?><ListBucketResult><Name>b</Name><IsTruncated>true</IsTruncated><NextContinuationToken>t&amp;1</NextContinuationToken><Contents><Key>files/Movies/a &amp; b.mp4</Key><Size>12</Size></Contents><Contents><Key>thumbs/1.jpg</Key><Size>3</Size></Contents></ListBucketResult>"#;
        let got: Vec<(String, u64)> = blocks(list, "Contents").into_iter().map(|c| (tag(c, "Key").unwrap(), tag(c, "Size").unwrap().parse().unwrap())).collect();
        assert_eq!(got, [("files/Movies/a & b.mp4".to_string(), 12), ("thumbs/1.jpg".to_string(), 3)]);
        assert_eq!(tag(list, "NextContinuationToken").as_deref(), Some("t&1"));
        assert_eq!(tag("<Error><Code>NoSuchUpload</Code><Message>gone</Message></Error>", "Code").as_deref(), Some("NoSuchUpload"));
        assert_eq!(tag("<a>1</a>", "b"), None);
    }
}
