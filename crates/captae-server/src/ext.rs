//! 给浏览器插件（以后还有手机）用的地址，认设备令牌（`Authorization: Bearer cpd_…`），不认会话 Cookie。
//!
//! 令牌怎么来：插件自己生成一个随机的验证值，带着它的 SHA-256（挑战值）打开服务器的 `/connect?challenge=…&browser=…&os=…&version=…`；
//! 主人在那一页登录、点「允许」（命令 `ext_approve`）；插件拿验证值来 `POST /ext/v1/token` 取令牌，只取得到一次。
//! 令牌不经过网址、不经过页面，页面上的脚本拿不到它。
//!
//! **配对码**（[`pair_code`]）：`/connect` 的网址谁都能拼一个发给主人（带着他自己的挑战值），主人登录着又点了「允许」，对方就拿到一个令牌。
//! 所以批准页和插件面板两边各显示一个从挑战值算出来的 6 位短码，页面上写明「只在你自己从插件里发起连接、两边的码一样的时候点允许」：
//! 别人给的链接，主人自己的插件面板上没有这个码（或者是另一个）。批准页的码是问服务器要的（命令 `ext_pair`）：
//! 用 http 的局域网地址打开时页面里没有 `crypto.subtle`，自己算不了；插件那头是自己算的（`extension/lib/server.js`，两边的算法要一样）。
//! 主人点了「不允许」（命令 `ext_deny`）：插件来取令牌时回 403 `DENIED`，它马上停下，不用等到超时。
//!
//! 令牌带范围。`extension` 能做的只有：
//!
//! | 地址 | 做什么 |
//! |---|---|
//! | `GET /ext/v1/me` | 令牌还能不能用、服务器的版本和剩余空间 |
//! | `POST /ext/v1/add` | 加一个下载任务（标成插件来的：内网地址一律拦） |
//! | `POST /ext/v1/jobs` | 插件加的任务现在的状态 |
//! | `POST /ext/v1/job` | 取消、停止并保存、移除一个插件加的任务（面板上点进度环；主人在网页上加的任务它动不了） |
//! | `POST /ext/v1/downloaded` | 这几个链接下载过没有 |
//! | `POST /ext/v1/cookies` | 把某一个网站的登录状态交上来 |
//!
//! 拿设备令牌调不到 `/api/*`、`/files`、`/events`、`/upload`（那些只认会话）。

use crate::{Ctx, Srv};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use captae_core::login::{self, Cookie};
use captae_core::login_server::Via;
use captae_core::ops::lan;
use captae_core::{tr, AddRequest, JobAction};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// 这个范围的令牌能不能到这个地址
pub fn allows(scope: &str, path: &str) -> bool {
    scope == "extension" && matches!(path, "/ext/v1/me" | "/ext/v1/add" | "/ext/v1/jobs" | "/ext/v1/job" | "/ext/v1/downloaded" | "/ext/v1/cookies")
}

/// 配对码用的字母表：和认领码、恢复码同一张（去掉了容易看错的 0 O 1 I），正好 32 个
const PAIR_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// 配对码：`SHA-256("captae-pair-v1:" + 挑战值)` 的前 6 个字节，每个取低 5 位查字母表，中间加一道横线（`K7M-2QX`）。
/// 一共 30 位：它不是密码，只是让主人看得出「页面上问的这一次」是不是自己插件里发起的那一次。
/// 插件那头的算法在 `extension/lib/server.js` 的 `pairCode`，两边要一样（`scripts/test-extension.mjs` 和这里的测试用同一组例子）
pub fn pair_code(challenge: &str) -> String {
    let d = Sha256::digest(format!("captae-pair-v1:{challenge}").as_bytes());
    let c: Vec<u8> = d[..6].iter().map(|b| PAIR_ALPHABET[(b & 31) as usize]).collect();
    format!("{}-{}", String::from_utf8_lossy(&c[..3]), String::from_utf8_lossy(&c[3..]))
}

fn bad(msg: String) -> Response {
    (StatusCode::BAD_REQUEST, Json(Value::String(msg))).into_response()
}

fn failed(e: impl std::fmt::Display) -> Response {
    (StatusCode::BAD_REQUEST, Json(Value::String(e.to_string()))).into_response()
}

/// 插件拿验证值来取令牌。主人还没点「允许」、过期了、取过了：都是 401 `PENDING`；主人点了「不允许」：403 `DENIED`（只说这一次）
pub async fn token(State(s): State<Srv>, Json(b): Json<Value>) -> Response {
    let verifier = b.get("verifier").and_then(Value::as_str).unwrap_or("");
    // 验证值至少 32 个字符（插件用 32 个随机字节）：太短的不认，免得有人拿好猜的值来碰
    let r = if verifier.len() >= 32 && verifier.len() <= 256 { s.auth.ext_token(verifier) } else { Err("PENDING") };
    let mut out = match r {
        Ok(v) => Json(v).into_response(),
        Err("DENIED") => (StatusCode::FORBIDDEN, Json(Value::String("DENIED".into()))).into_response(),
        Err(_) => (StatusCode::UNAUTHORIZED, Json(Value::String("PENDING".into()))).into_response(),
    };
    // 回应里有令牌：哪一层都不要存
    out.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    out
}

pub async fn me(State(s): State<Srv>, Extension(ctx): Extension<Ctx>) -> Response {
    let d = ctx.device.expect("gate 核对过设备令牌");
    let disk = crate::status::disk(&s.cfg.home);
    Json(json!({"id": d.id, "scope": d.scope, "server": {"version": crate::VERSION, "origin": ctx.origin, "free": disk.map(|x| x.0)}})).into_response()
}

/// 加任务能带的字段：链接、清晰度、格式、点名要的那一路、只要声音、来源页面和标题、请求头（过防盗链用）、浏览器的 User-Agent，
/// 还有「从现在开始录」（正在直播的）和「多视频的帖子里只下第几个」（插件在网页上认出来的那一个）。
/// 带了别的（保存位置、给底层工具的原始参数……）整个拒掉，不悄悄丢掉那几项
const ADD_FIELDS: &[&str] = &["url", "quality", "format", "stream", "audio_only", "page_url", "page_title", "headers", "user_agent", "record_live", "playlist_item"];

pub async fn add(State(s): State<Srv>, Extension(ctx): Extension<Ctx>, Json(b): Json<Value>) -> Response {
    let Some(o) = b.as_object() else { return bad(tr!("请求的格式不对")) };
    if o.keys().any(|k| !ADD_FIELDS.contains(&k.as_str())) {
        return bad(tr!("请求的格式不对"));
    }
    let st = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
    let Some(url) = st("url") else { return bad(tr!("请求的格式不对")) };
    let url = match lan::clean_url(&url) {
        Ok(u) => u,
        Err(e) => return failed(e),
    };
    let headers: BTreeMap<String, String> = match o.get("headers") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(h) => match serde_json::from_value(h.clone()) {
            Ok(h) => h,
            Err(_) => return bad(tr!("请求的格式不对")),
        },
    };
    // 标成插件来的（origin = extension）：地址是网页给的，不管设置里拦不拦内网，这一条都拦（AddRequest::from_web）
    let req = AddRequest {
        url,
        quality: st("quality"),
        format: st("format"),
        stream: st("stream"),
        audio_only: o.get("audio_only").and_then(Value::as_bool).unwrap_or(false),
        page_url: st("page_url"),
        page_title: st("page_title"),
        headers,
        user_agent: st("user_agent"),
        record_live: o.get("record_live").and_then(Value::as_bool).unwrap_or(false),
        playlist_item: match o.get("playlist_item") {
            None | Some(Value::Null) => None,
            Some(v) => match serde_json::from_value(v.clone()) {
                Ok(n) => Some(n),
                Err(_) => return bad(tr!("请求的格式不对")),
            },
        },
        origin: Some("extension".into()),
        web: true,
        ..Default::default()
    };
    let who = ctx.device.map(|d| d.id).unwrap_or_default();
    match s.core.add(req) {
        Ok(job) => {
            tracing::info!("插件（设备 {who}）加了任务 {}", job.id);
            let mut v = serde_json::to_value(&job).unwrap_or_default();
            lan::strip_job(&mut v);
            Json(v).into_response()
        }
        Err(e) => failed(e),
    }
}

/// 插件加的任务现在的状态（`{ids?: [...]}`，不给就是全部）。任务里没有服务器上的路径
pub async fn jobs(State(s): State<Srv>, Json(b): Json<Value>) -> Response {
    let ids: Option<Vec<u64>> = b.get("ids").and_then(|v| serde_json::from_value(v.clone()).ok());
    let out: Vec<Value> = s
        .core
        .jobs()
        .into_iter()
        .filter(|j| j.req.origin.as_deref() == Some("extension"))
        .filter(|j| ids.as_ref().is_none_or(|ids| ids.contains(&j.id)))
        .filter_map(|j| serde_json::to_value(&j).ok())
        .map(|mut v| {
            lan::strip_job(&mut v);
            v
        })
        .collect();
    Json(out).into_response()
}

/// 对一个插件加的任务做动作：`{id, action}`，action 只认 `cancel`（取消，录到的、下到的不要了）、`stop`（录直播：停止并保存）、
/// `remove`（把失败的、下完的那一条从列表里去掉）。不是插件加的任务一律当成没有（主人在网页上加的它动不了、也看不到）
pub async fn job(State(s): State<Srv>, Extension(ctx): Extension<Ctx>, Json(b): Json<Value>) -> Response {
    let Some(id) = b.get("id").and_then(Value::as_u64) else { return bad(tr!("请求的格式不对")) };
    let action = match b.get("action").and_then(Value::as_str) {
        Some("cancel") => JobAction::Cancel,
        Some("stop") => JobAction::Stop,
        Some("remove") => JobAction::Remove,
        _ => return bad(tr!("请求的格式不对")),
    };
    if !s.core.job(id).is_some_and(|j| j.req.origin.as_deref() == Some("extension")) {
        return (StatusCode::NOT_FOUND, Json(Value::String(tr!("没有这个任务")))).into_response();
    }
    let who = ctx.device.map(|d| d.id).unwrap_or_default();
    match s.core.act(id, action) {
        Ok(()) => {
            tracing::info!("插件（设备 {who}）对任务 {id} 做了 {action:?}");
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => failed(e),
    }
}

/// 这几个链接下载过没有（`{urls: [...], page_url?}`）：回 `{found, assetId, title, …}`，规则和桌面端插件的「下载过了」一样
pub async fn downloaded(State(s): State<Srv>, Json(b): Json<Value>) -> Response {
    let urls: Vec<String> = b.get("urls").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
    if urls.len() > 50 {
        return bad(tr!("请求的格式不对"));
    }
    let page = b.get("page_url").and_then(Value::as_str);
    match captae_core::ops::library::downloaded(&s.core.lib, &s.core.paths, &urls, page) {
        Ok(mut v) => {
            // 「在哪」是服务器上的文件夹，对插件没有用
            if let Some(o) = v.as_object_mut() {
                o.remove("where");
            }
            Json(v).into_response()
        }
        Err(e) => failed(e),
    }
}

/// 交某一个网站的登录状态：`{url | site, cookies: [...]}`，cookies 是 `chrome.cookies.getAll` 的结果原样传。
/// 只收这个网站的域名下面的（别的丢掉，不信插件那头挑的）；回 `{site, count}`，不回任何 cookie
pub async fn cookies(State(s): State<Srv>, Extension(ctx): Extension<Ctx>, Json(b): Json<Value>) -> Response {
    let site = match (b.get("site").and_then(Value::as_str), b.get("url").and_then(Value::as_str)) {
        (Some(k), _) if !login::key_domains(k).is_empty() => k.to_string(),
        (_, Some(u)) => match login::site_key(u) {
            Some(k) => k,
            None => return bad(tr!("请求的格式不对")),
        },
        _ => return bad(tr!("请求的格式不对")),
    };
    let list: Vec<Cookie> = match b.get("cookies").map(|c| serde_json::from_value(c.clone())) {
        Some(Ok(v)) => v,
        _ => return bad(tr!("请求的格式不对")),
    };
    let from = ctx.device.map(|d| d.label()).unwrap_or_default();
    let jar = s.jar.clone();
    let site2 = site.clone();
    let r = tokio::task::spawn_blocking(move || jar.put(list, Via::Extension, &from, Some(&site2))).await;
    match r {
        Ok(Ok(all)) => {
            let n = all.iter().find(|x| x.site == site).map(|x| x.count).unwrap_or(0);
            Json(json!({"site": site, "count": n})).into_response()
        }
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 和 `scripts/test-extension.mjs` 里的是同一组例子：两边的算法不一样的话，这里和那里总有一个过不了
    #[test]
    fn pair_code_matches_the_extension() {
        assert_eq!(pair_code("47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"), "PLQ-QVE");
        assert_eq!(pair_code("LCa0a2j_xo_5m0U8HTBBNBNCLXBkg7-g-YpeiGJm564"), "EKM-E25");
        let c = pair_code(&"A".repeat(43));
        assert!(c.len() == 7 && c.as_bytes()[3] == b'-' && c.bytes().all(|b| b == b'-' || PAIR_ALPHABET.contains(&b)));
    }
}
