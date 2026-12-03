//! 界面的静态文件（`npm run build:web` 的产物，`CAPTAE_WEB_DIR`）。
//!
//! 目录里是两份互不相干的构建：
//! - 主界面：`index.html` 和 `assets/`。只有登录过才拿得到（[`crate::gate`] 在前面挡着）；
//! - 登录前的几页（认领、设通行密钥、登录……）：`_login/index.html` 和 `_login/assets/`，不用登录就能拿。
//!   它自己带齐了要用的东西，不引用主界面的任何文件，所以不登录能看到的只有这一小份。
//!
//! 没登录时打开任何页面，回的是 401，正文是登录页（[`login_page`]）；`/connect`（浏览器插件来连接）登录以后给的也是它，由它问「允许吗」。
//! 这里是整个路由的 fallback：没有的路径回 404。

use crate::Srv;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use std::path::{Component, Path, PathBuf};

fn mime_of(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// 页面的内容安全策略：脚本、样式、连接都只许自己这个地址的（样式另许内联的：界面库和动效会往元素上写 style），
/// 图片另许别的网站的（订阅里的封面是视频网站的地址），不许别人把页面套进框里。
/// `connect-src` 把 ws / wss 的同一个地址写明：有的浏览器不把 'self' 算到 WebSocket 上
/// `media`：对象存储直接用密钥时，播放的限时地址指到对象存储自己的那个源，这里放行它（经网关时和页面同源，是 None）
fn csp(origin: &str, media: Option<&str>) -> String {
    let host = origin.split_once("://").map(|x| x.1).unwrap_or("");
    let media = media.map(|m| format!(" {m}")).unwrap_or_default();
    format!(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https: http:; media-src 'self' data: blob:{media}; font-src 'self' data:; connect-src 'self' ws://{host} wss://{host}; frame-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
    )
}

/// 请求的路径 → 目录里的文件。只认普通的路径段：`..`、绝对路径、点开头的都不认
fn resolve(dir: &Path, path: &str) -> Option<PathBuf> {
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let p = Path::new(rel);
    if !p.components().all(|c| matches!(c, Component::Normal(s) if !s.to_string_lossy().starts_with('.'))) || rel.contains('\\') {
        return None;
    }
    let full = dir.join(p);
    // 解开符号链接以后还要在目录里面
    let real = full.canonicalize().ok()?;
    (real.starts_with(dir.canonicalize().ok()?) && real.is_file()).then_some(real)
}

async fn send(file: &Path, url_path: &str, origin: &str, media: Option<&str>) -> Response {
    let Ok(bytes) = tokio::fs::read(file).await else { return not_found() };
    let html = file.extension().is_some_and(|e| e == "html");
    let mut r = (StatusCode::OK, bytes).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime_of(file)));
    if html {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if let Ok(v) = HeaderValue::from_str(&csp(origin, media)) {
            h.insert(header::CONTENT_SECURITY_POLICY, v);
        }
    } else if url_path.contains("/assets/") {
        // 构建产物的文件名带着内容的哈希：可以一直缓存
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable"));
    } else {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    }
    r
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json("NOT_FOUND")).into_response()
}

/// 登录页（`_login/index.html`）。镜像里没放界面文件时是 None
pub fn login_page(s: &Srv, origin: &str) -> Option<Response> {
    let file = resolve(s.cfg.web_dir.as_deref()?, "/_login/index.html")?;
    let bytes = std::fs::read(file).ok()?;
    let mut r = (StatusCode::OK, bytes).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // 登录页不放素材：不用放行对象存储的地址
    if let Ok(v) = HeaderValue::from_str(&csp(origin, None)) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    Some(r)
}

pub async fn serve(State(s): State<Srv>, req: Request) -> Response {
    if req.method() != Method::GET && req.method() != Method::HEAD {
        return not_found();
    }
    let path = req.uri().path();
    let origin = s.origin_of(req.headers());
    // 浏览器插件来连接：给登录前那一份，由它问「让这个浏览器的插件连接吗」
    if path == "/connect" {
        return login_page(&s, &origin).unwrap_or_else(not_found);
    }
    let Some(dir) = s.cfg.web_dir.as_deref() else { return not_found() };
    match resolve(dir, path) {
        Some(f) => send(&f, path, &origin, s.core.storage().info().and_then(|i| i.url_origin).as_deref()).await,
        None => not_found(),
    }
}
