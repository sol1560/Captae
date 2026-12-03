//! `GET /files?p=<路径>[&dl=1]`：按路径取文件，带 Range / If-Range（播放、拖进度条、断点续传）。
//!
//! 只给这些目录下面的（[`roots`]）：保存位置（影片 / 音乐 / 图片 / 文稿下的 Captae、设置里选的）和缩略图目录（封面、胶片条、波形）。
//! 先把请求的路径解开符号链接（`canonicalize`），再和同样解开过的目录比：`..`、指到外面的符号链接都落不进来。
//! 数据目录里除了缩略图一律不给（素材库、设置里有代理密码和 AI 模型的密钥、队列、设备令牌），就算保存位置被设成了包着数据目录的文件夹。
//! 不给的、不存在的、是文件夹的都回 404，回应里不说原因，不透露服务器上有什么（原因记在日志里）。
//!
//! **对象存储**（核心库的 `storage/`，服务器模式下由环境变量打开）：文件传上去以后本地就没有了，这时
//! - 视频、声音、图片、字幕这些：回 302，指到**限时地址**（直接用密钥时是对象存储的预签名地址，经网关时是网关签的同域地址），
//!   内容由对象存储直接给，带不带 Range 都行；`dl=1` 时那个地址按下载给；
//! - 能当网页执行的类型（存下的网页、svg、pdf……）：不给限时地址，内容经这里转一道，带着和本地盘时一样的头
//!   （`Content-Security-Policy: sandbox`、`nosniff`、除了 html 都按下载给）。
//! 只认素材库里记着「在对象存储里」的路径（那张表里的路径都是保存位置和缩略图目录下面的），别的照旧 404。
//!
//! Range、ETag 的写法照 `crates/captae-remote/src/server/routes.rs` 的 `send_file`（S3 验证的原型也是这一份）。

use crate::{table, Api, Fail};
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use captae_core::Core;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

#[derive(Deserialize)]
pub(crate) struct FileQuery {
    p: String,
    /// 带上就按「下载到这台设备」给（Content-Disposition: attachment）
    dl: Option<String>,
}

fn mime_of(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mp3") => "audio/mpeg",
        Some("m4a" | "aac") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("ogg" | "opus") => "audio/ogg",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("srt" | "vtt" | "txt") => "text/plain; charset=utf-8",
        Some("json") => "application/json",
        // 存下的网页：按网页给，但一定带着沙盒（见 `send_file`），它在浏览器里没有这个域名的身份
        Some("html" | "htm") => "text/html; charset=utf-8",
        // 认不出的、别的能当成网页执行的（见 `active`）：浏览器拿到的是下载
        _ => "application/octet-stream",
    }
}

/// 沙盒：存下的网页、复刻的整站是别的网站的内容。不给 `allow-same-origin`，它在浏览器里是一个谁也不是的来源：
/// 读不到这个域名下的 Cookie 和存储，往接口发请求也不带会话（会话 Cookie 是 SameSite=Strict）。脚本、表单、弹窗也都不给
const SANDBOX: &str = "sandbox";

/// 能被浏览器当成网页执行的类型（脚本能在里面跑）：除了 html / htm 进沙盒按网页给，其余一律按下载给，同样带着沙盒
fn active(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("html" | "htm" | "xhtml" | "xht" | "shtml" | "svg" | "svgz" | "xml" | "xsl" | "xslt" | "mht" | "mhtml" | "js" | "mjs" | "wasm" | "swf" | "pdf"))
}

fn is_html(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("html" | "htm"))
}

/// `Range: bytes=a-b` / `bytes=a-` / `bytes=-n` → [起, 止]（含）。只认一段；多段、看不懂的当成没有 Range
pub(crate) fn parse_range(v: &str, len: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = v.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    let (a, b) = (a.trim(), b.trim());
    let r = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        if n == 0 {
            return Some(Err(()));
        }
        (len.saturating_sub(n), len.checked_sub(1)?)
    } else {
        let s: u64 = a.parse().ok()?;
        let e: u64 = if b.is_empty() { len.saturating_sub(1) } else { b.parse::<u64>().ok()?.min(len.saturating_sub(1)) };
        (s, e)
    };
    if len == 0 || r.0 >= len || r.0 > r.1 {
        return Some(Err(()));
    }
    Some(Ok(r))
}

/// 文件的 ETag：大小 + 修改时间（文件变了，续传就从头来）
fn etag_of(m: &std::fs::Metadata) -> String {
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    format!("\"{:x}-{:x}\"", m.len(), t)
}

/// 文件名放进 Content-Disposition（RFC 5987：UTF-8 百分号编码）
fn disposition(p: &Path) -> String {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let enc: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("attachment; filename*=UTF-8''{enc}")
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json("NOT_FOUND")).into_response()
}

/// 能给的目录（解开符号链接以后的；还不存在的目录不算）
pub(crate) fn roots(core: &Core) -> Vec<PathBuf> {
    let p = &core.paths;
    let mut dirs = vec![p.movies.clone(), p.music.clone(), p.pictures.clone(), p.documents.clone(), p.thumbs.clone()];
    let save = core.settings().save_dir;
    if !save.trim().is_empty() {
        dirs.push(PathBuf::from(save));
    }
    dirs.iter().filter_map(|d| d.canonicalize().ok()).collect()
}

/// 这个路径能不能给：能就回解开符号链接以后的真实路径
pub(crate) fn resolve(core: &Core, p: &Path) -> Option<PathBuf> {
    if !p.is_absolute() {
        return None;
    }
    let real = p.canonicalize().ok()?;
    // 数据目录里只有缩略图能给
    if let Ok(data) = core.paths.data.canonicalize() {
        let thumbs = core.paths.thumbs.canonicalize().ok();
        if real.starts_with(&data) && !thumbs.is_some_and(|t| real.starts_with(t)) {
            return None;
        }
    }
    roots(core).iter().any(|r| real.starts_with(r)).then_some(real)
}

pub(crate) async fn serve(State(api): State<Api>, q: Result<Query<FileQuery>, axum::extract::rejection::QueryRejection>, h: HeaderMap) -> Response {
    if !table::full_access(api.entry()) {
        return Fail::not_allowed("files").into_response();
    }
    let Ok(Query(q)) = q else { return not_found() };
    let Some(real) = resolve(api.core(), Path::new(&q.p)) else {
        // 本地没有：也许已经传到对象存储了
        if let Some(r) = send_stored(api.core(), Path::new(&q.p), &h, q.dl.is_some()).await {
            return r;
        }
        tracing::warn!("文件接口没给：保存位置以外、数据目录里的或者不存在的路径 {}", q.p);
        return not_found();
    };
    send_file(&real, &h, q.dl.is_some()).await
}

/// 这个回应都要带的头：类型、`nosniff`、能执行的类型带沙盒、该按下载给的带文件名。本地盘和对象存储转一道时用同一份
fn guarded(p: &Path, attach: bool) -> axum::http::response::Builder {
    let mut res = Response::builder().header(header::CONTENT_TYPE, mime_of(p)).header("X-Content-Type-Options", "nosniff");
    if active(p) {
        res = res.header(header::CONTENT_SECURITY_POLICY, SANDBOX);
    }
    if attach || (active(p) && !is_html(p)) {
        if let Ok(v) = HeaderValue::from_str(&disposition(p)) {
            res = res.header(header::CONTENT_DISPOSITION, v);
        }
    }
    res
}

/// 文件在对象存储里（本地没有）：普通的媒体给限时地址，能执行的类型经这里转一道。不在对象存储里回 None
async fn send_stored(core: &Core, p: &Path, h: &HeaderMap, attach: bool) -> Option<Response> {
    // 库里那张表只记保存位置和缩略图目录下面的路径（核心库 `storage::key_of`）；这里再把不是老老实实的绝对路径的挡掉
    if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir)) {
        return None;
    }
    core.stored(p)?;
    if !active(p) {
        return Some(match core.file_url(p, attach).await {
            Ok(Some(url)) => match HeaderValue::from_str(&url) {
                // 地址有期限：不让浏览器把这次跳转记住
                Ok(v) => Response::builder().status(StatusCode::FOUND).header(header::LOCATION, v).header(header::CACHE_CONTROL, "private, no-store").body(Body::empty()).unwrap_or_else(|_| not_found()),
                Err(_) => not_found(),
            },
            Ok(None) => return None,
            Err(e) => {
                tracing::error!("没拿到 {} 的限时地址：{e:#}", p.display());
                (StatusCode::BAD_GATEWAY, Json("STORAGE")).into_response()
            }
        });
    }
    // 能执行的类型：经这里转，头和本地盘时一样
    let range = h.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (meta, resp) = match core.file_open(p, range).await {
        Ok(Some(x)) => x,
        Ok(None) => return None,
        Err(e) => {
            tracing::error!("从对象存储读 {} 失败：{e:#}", p.display());
            return Some((StatusCode::BAD_GATEWAY, Json("STORAGE")).into_response());
        }
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
    let mut res = guarded(p, attach).status(status).header(header::ACCEPT_RANGES, "bytes").header(header::CACHE_CONTROL, "private, no-cache");
    if !meta.etag.is_empty() {
        res = res.header(header::ETAG, format!("\"{}\"", meta.etag));
    }
    for name in ["content-range", "content-length"] {
        if let Some(v) = resp.headers().get(name).and_then(|v| HeaderValue::from_bytes(v.as_bytes()).ok()) {
            res = res.header(name, v);
        }
    }
    Some(res.body(Body::from_stream(resp.bytes_stream())).unwrap_or_else(|_| not_found()))
}

async fn send_file(p: &Path, h: &HeaderMap, attach: bool) -> Response {
    let Ok(mut f) = tokio::fs::File::open(p).await else { return not_found() };
    let Ok(meta) = f.metadata().await else { return not_found() };
    if !meta.is_file() {
        return not_found();
    }
    let len = meta.len();
    let etag = etag_of(&meta);
    // If-Range 对不上（文件换过了）：整个重新给
    let if_range_ok = h.get(header::IF_RANGE).and_then(|v| v.to_str().ok()).is_none_or(|v| v == etag);
    let range = h.get(header::RANGE).and_then(|v| v.to_str().ok()).filter(|_| if_range_ok).and_then(|v| parse_range(v, len));
    let mut res = guarded(p, attach)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, etag)
        // 素材是主人自己的东西：不让中间的代理缓存，浏览器每次用之前核对一下
        .header(header::CACHE_CONTROL, "private, no-cache");
    let (status, start, n) = match range {
        None => (StatusCode::OK, 0, len),
        Some(Err(())) => {
            return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{len}"))], Json("RANGE")).into_response();
        }
        Some(Ok((a, b))) => {
            res = res.header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{len}"));
            (StatusCode::PARTIAL_CONTENT, a, b - a + 1)
        }
    };
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return not_found();
    }
    let body = Body::from_stream(tokio_util::io::ReaderStream::with_capacity(f.take(n), 256 * 1024));
    res.status(status).header(header::CONTENT_LENGTH, n).body(body).unwrap_or_else(|_| not_found())
}
