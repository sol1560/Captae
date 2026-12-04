//! 测试用的假 S3：只认路径风格，东西都在内存里，会数请求、能让某一步出错。核心库和服务器程序的测试都对着它（不连外网）。
//! 只在测试里编进来（`fake-s3` 特性：别的 crate 的测试要用它时打开）。
//! 桶名固定是 [`BUCKET`]；带了 `Authorization` 的请求要是 [`ACCESS_KEY`] 签的（只看是谁、带没带那几个头，不重算签名：
//! 签名的算法在 `s3.rs` 的测试里对着 AWS 文档的例子核对，真的 S3 实现在容器里用 MinIO 测）。

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub const BUCKET: &str = "captae-test";
pub const ACCESS_KEY: &str = "test-key";
pub const SECRET_KEY: &str = "test-secret";

#[derive(Default)]
pub struct Fake {
    pub objects: Mutex<BTreeMap<String, Vec<u8>>>,
    /// 分段上传：编号 → （键，各段）
    pub uploads: Mutex<BTreeMap<String, (String, BTreeMap<u32, Vec<u8>>)>>,
    /// 每一种请求来了几次：`PUT`、`PART 2`、`GET`、`SIGN`……
    pub seen: Mutex<BTreeMap<String, usize>>,
    /// 要出错的请求（同上面的名字）→ 还要错几次（usize::MAX 就是一直错）
    pub fail: Mutex<BTreeMap<String, usize>>,
    /// 不带 Authorization 的请求有几个（经网关时应该全是，直接用密钥时应该一个没有）
    pub unsigned: AtomicUsize,
    /// 不认「这次分段上传已经有哪几段」这个问法（Cloudflare 的网关）
    pub no_list_parts: std::sync::atomic::AtomicBool,
    next: AtomicUsize,
}

pub type Sh = Arc<Fake>;

impl Fake {
    pub fn count(&self, what: &str) -> usize {
        self.seen.lock().unwrap().get(what).copied().unwrap_or(0)
    }
    pub fn fail_next(&self, what: &str, times: usize) {
        self.fail.lock().unwrap().insert(what.into(), times);
    }
    pub fn heal(&self) {
        self.fail.lock().unwrap().clear();
    }
    /// 记一次；该出错就回 true
    fn note(&self, what: &str) -> bool {
        *self.seen.lock().unwrap().entry(what.into()).or_default() += 1;
        let mut f = self.fail.lock().unwrap();
        match f.get_mut(what) {
            Some(0) | None => false,
            Some(n) => {
                if *n != usize::MAX {
                    *n -= 1;
                }
                true
            }
        }
    }
}

fn xml(status: StatusCode, body: String) -> Response {
    Response::builder().status(status).header("content-type", "application/xml").body(Body::from(body)).unwrap()
}

fn err(status: StatusCode, code: &str) -> Response {
    xml(status, format!("<Error><Code>{code}</Code><Message>{code}</Message></Error>"))
}

fn query(req: &Request) -> BTreeMap<String, String> {
    url::form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes()).into_owned().collect()
}

async fn handle(State(f): State<Sh>, req: Request) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let q = query(&req);
    let headers: HeaderMap = req.headers().clone();
    if path == "/-/sign" {
        f.note("SIGN");
        let dl = if q.contains_key("dl") { "&dl=1" } else { "" };
        return Response::builder().header("content-type", "application/json").body(Body::from(serde_json::json!({"url": format!("/r2/{}/{}?exp=1&sig=fake{dl}", q["bucket"], q["key"])}).to_string())).unwrap();
    }
    if !headers.contains_key("authorization") {
        f.unsigned.fetch_add(1, Ordering::SeqCst);
    } else if !headers["authorization"].to_str().unwrap().starts_with(&format!("AWS4-HMAC-SHA256 Credential={ACCESS_KEY}/")) || !headers.contains_key("x-amz-date") || !headers.contains_key("x-amz-content-sha256") {
        return err(StatusCode::FORBIDDEN, "SignatureDoesNotMatch");
    }
    let decoded = percent(&path);
    let rest = decoded.trim_start_matches('/');
    let (bucket, key) = rest.split_once('/').unwrap_or((rest, ""));
    if bucket != BUCKET {
        return err(StatusCode::NOT_FOUND, "NoSuchBucket");
    }
    let body = axum::body::to_bytes(req.into_body(), usize::MAX).await;
    let Ok(body) = body else { return err(StatusCode::BAD_REQUEST, "IncompleteBody") };
    if let Some(n) = headers.get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok()) {
        if n != body.len() {
            return err(StatusCode::BAD_REQUEST, "IncompleteBody");
        }
    }
    // ---- 桶：列
    if key.is_empty() {
        if f.note("LIST") {
            return err(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
        }
        let prefix = q.get("prefix").cloned().unwrap_or_default();
        let objs = f.objects.lock().unwrap();
        let items: String = objs.iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(k, v)| format!("<Contents><Key>{}</Key><Size>{}</Size></Contents>", k.replace('&', "&amp;"), v.len())).collect();
        return xml(StatusCode::OK, format!("<ListBucketResult><IsTruncated>false</IsTruncated>{items}</ListBucketResult>"));
    }
    match method {
        Method::POST if q.contains_key("uploads") => {
            if f.note("CREATE") {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
            }
            let id = format!("up-{}", f.next.fetch_add(1, Ordering::SeqCst));
            f.uploads.lock().unwrap().insert(id.clone(), (key.to_string(), BTreeMap::new()));
            xml(StatusCode::OK, format!("<InitiateMultipartUploadResult><UploadId>{id}</UploadId></InitiateMultipartUploadResult>"))
        }
        Method::POST if q.contains_key("uploadId") => {
            if f.note("COMPLETE") {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
            }
            let Some((k, parts)) = f.uploads.lock().unwrap().remove(&q["uploadId"]) else { return err(StatusCode::NOT_FOUND, "NoSuchUpload") };
            let text = String::from_utf8_lossy(&body).into_owned();
            let want: Vec<u32> = text.split("<PartNumber>").skip(1).filter_map(|x| x.split('<').next()?.parse().ok()).collect();
            if want.iter().any(|n| !parts.contains_key(n)) || want.is_empty() {
                return err(StatusCode::BAD_REQUEST, "InvalidPart");
            }
            let all: Vec<u8> = want.iter().flat_map(|n| parts[n].clone()).collect();
            f.objects.lock().unwrap().insert(k, all);
            xml(StatusCode::OK, "<CompleteMultipartUploadResult/>".into())
        }
        Method::PUT if q.contains_key("partNumber") => {
            let n: u32 = q["partNumber"].parse().unwrap();
            if f.note(&format!("PART {n}")) {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
            }
            let mut ups = f.uploads.lock().unwrap();
            let Some(u) = ups.get_mut(&q["uploadId"]) else { return err(StatusCode::NOT_FOUND, "NoSuchUpload") };
            u.1.insert(n, body.to_vec());
            Response::builder().header("etag", format!("\"etag-{n}-{}\"", body.len())).body(Body::empty()).unwrap()
        }
        Method::PUT => {
            if f.note("PUT") {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
            }
            f.objects.lock().unwrap().insert(key.to_string(), body.to_vec());
            Response::builder().header("etag", "\"whole\"").body(Body::empty()).unwrap()
        }
        Method::GET if q.contains_key("uploadId") => {
            f.note("LISTPARTS");
            if f.no_list_parts.load(Ordering::SeqCst) {
                return err(StatusCode::NOT_IMPLEMENTED, "NotImplemented");
            }
            let ups = f.uploads.lock().unwrap();
            let Some(u) = ups.get(&q["uploadId"]) else { return err(StatusCode::NOT_FOUND, "NoSuchUpload") };
            let items: String = u.1.iter().map(|(n, b)| format!("<Part><PartNumber>{n}</PartNumber><ETag>\"etag-{n}-{}\"</ETag><Size>{}</Size></Part>", b.len(), b.len())).collect();
            xml(StatusCode::OK, format!("<ListPartsResult><IsTruncated>false</IsTruncated>{items}</ListPartsResult>"))
        }
        Method::GET | Method::HEAD => {
            let what = if method == Method::GET { "GET" } else { "HEAD" };
            if f.note(what) {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "InternalError");
            }
            let objs = f.objects.lock().unwrap();
            let Some(v) = objs.get(key) else { return err(StatusCode::NOT_FOUND, "NoSuchKey") };
            let r = Response::builder().header("etag", "\"stored\"").header("content-length", v.len());
            if method == Method::HEAD {
                return r.body(Body::empty()).unwrap();
            }
            // 只认 bytes=a-b
            let range = headers.get("range").and_then(|x| x.to_str().ok()).and_then(|x| x.strip_prefix("bytes=")).and_then(|x| x.split_once('-')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?)));
            match range {
                Some((a, b)) if a <= b && b < v.len() => Response::builder().status(StatusCode::PARTIAL_CONTENT).header("content-range", format!("bytes {a}-{b}/{}", v.len())).body(Body::from(v[a..=b].to_vec())).unwrap(),
                _ => r.body(Body::from(v.clone())).unwrap(),
            }
        }
        Method::DELETE if q.contains_key("uploadId") => {
            f.note("ABORT");
            f.uploads.lock().unwrap().remove(&q["uploadId"]);
            Response::builder().status(StatusCode::NO_CONTENT).body(Body::empty()).unwrap()
        }
        Method::DELETE => {
            f.note("DELETE");
            f.objects.lock().unwrap().remove(key);
            Response::builder().status(StatusCode::NO_CONTENT).body(Body::empty()).unwrap()
        }
        _ => err(StatusCode::METHOD_NOT_ALLOWED, "MethodNotAllowed"),
    }
}

fn percent(s: &str) -> String {
    url::form_urlencoded::parse(format!("k={}", s.replace('+', "%2B")).as_bytes()).next().map(|x| x.1.into_owned()).unwrap_or_default()
}

/// 起一个假的 S3（只听 127.0.0.1 的一个随机端口），回（它，地址）
pub async fn start() -> (Sh, String) {
    let f: Sh = Arc::new(Fake::default());
    let app = axum::Router::new().fallback(handle).with_state(f.clone());
    let l = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    (f, format!("http://{addr}"))
}
