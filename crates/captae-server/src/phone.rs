//! 手机（iOS / Android 上的 Captae）连这台服务器：出门在外也能发任务、看素材。
//!
//! 手机对服务器说的是它对局域网里的电脑说的同一套话（`/v1/*`，`crates/captae-remote`），这里把那份白名单路由寄进来
//! （`Remote::hosted`），自己只管三件事：**认人**、**配对**、**开关**。
//!
//! - **认人**：设备令牌（`Authorization: Bearer cpp_…`），范围 `phone`，存在 `server_devices` 表里（只存哈希），能列出来、能断开。
//!   它只到得了 `/v1/*`；拿它调 `/api/*`、`/ext/*`、`/files`、`/events`、`/upload` 都是 401（那些认会话或者插件的令牌）。
//!   反过来，会话 Cookie、插件的令牌到不了 `/v1/*`。
//! - **能做什么**：`/v1/*` 那份路由列出来的（和 `captae-api` 的 `Lan` 那张表是同一批事：加任务、对任务做动作、查素材库、
//!   逐句字幕、搜台词、剪辑方案、按素材编号取文件……），没列的一律 403。手机能做的事在局域网和公网上一样。
//! - **配对**：主人登录着，在「设置 › 手机」里出一个二维码（命令 `phone_pairing`），里面是对外地址和一个一次性的配对值
//!   （十分钟内、只能用一次）；手机扫了以后 `POST /v1/pair` 拿它换令牌。配对值猜错进限速（`limit.rs` 的 `Gate::Pair`）。
//!   **只在对外地址是 https 时才出二维码**：令牌和素材不走明文；手机那头用系统的证书校验，也只认 https。
//! - **开关**：「让手机连接这台服务器」，记在 `server_kv` 的 `phones`，默认关。关着时配对过的手机拿到的是 503
//!   （在它那边是「离线」，不是「被断开」），不出二维码，`POST /v1/pair` 回「没有在显示配对码」。
//!
//! 整个 `/v1/` 下面的请求在门里（`gate`）就转到这里，从头到尾不经过别的路由：拿着手机的令牌碰不到界面的文件、
//! 也碰不到任何别的处理函数。

use crate::auth::{sha, Deny};
use crate::limit::Gate;
use crate::{Ctx, Srv};
use axum::extract::Request;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use captae_api::{Api, Fail};
use captae_core::library::rusqlite::{params, OptionalExtension};
use captae_core::{tr, Core};
use captae_remote::proto::{self, code, PairReq, ServerLink, ServerPaired};
use captae_remote::server::{Hosted, Phone, Remote};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// 设备令牌的范围
pub const SCOPE: &str = "phone";
/// 「上次连接」多久往库里记一次（毫秒）
const TOUCH_EVERY_MS: i64 = 60_000;

/// 一台配对过的手机
#[derive(Debug, Clone)]
pub struct PhoneDevice {
    pub id: String,
    /// 手机名（它自己报的）：加的任务记成「来自 <手机名>」
    pub name: String,
    /// ios / android / other
    pub platform: String,
    pub paired_at: i64,
    pub last_seen: Option<i64>,
}

/// 现在显示的那个配对值
struct Pairing {
    code: String,
    /// 毫秒时间戳
    expires: i64,
}

#[derive(Default)]
struct Book {
    /// 令牌的哈希 → 手机
    devices: HashMap<String, PhoneDevice>,
    pairing: Option<Pairing>,
    enabled: bool,
}

pub struct Phones {
    core: Core,
    book: Arc<Mutex<Book>>,
    /// `captae-remote` 那份白名单路由（寄在这里的）
    remote: Remote,
    router: axum::Router,
    /// 往开着的页面推事件（「设置 › 手机」里的列表跟着变）
    api: Api,
}

fn now_ms() -> i64 {
    captae_core::util::now_ms()
}

fn random_hex<const N: usize>() -> String {
    use rand::RngCore;
    let mut b = [0u8; N];
    rand::rng().fill_bytes(&mut b);
    hex::encode(b)
}

/// 手机报的名字：去掉控制字符和首尾空白，最多 40 个字
fn clean_name(s: &str) -> Option<String> {
    let t: String = s.chars().filter(|c| !c.is_control()).take(40).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

impl Phones {
    /// 读开关和配对过的手机。`name` 是 `/v1/info` 里报的名字
    pub fn open(core: &Core, api: &Api, name: String) -> anyhow::Result<Phones> {
        let (enabled, devices) = core.lib.server_db(|db| {
            let on: Option<String> = db.query_row("SELECT value FROM server_kv WHERE key = 'phones'", [], |r| r.get(0)).optional()?;
            let mut st = db.prepare("SELECT hash, id, name, os, created_at, last_seen FROM server_devices WHERE scope = ?1")?;
            let devices: HashMap<String, PhoneDevice> =
                st.query_map([SCOPE], |r| Ok((r.get(0)?, PhoneDevice { id: r.get(1)?, name: r.get(2)?, platform: r.get(3)?, paired_at: r.get(4)?, last_seen: r.get(5)? })))?.filter_map(Result::ok).collect();
            Ok((on.as_deref() == Some("1"), devices))
        })?;
        let book = Arc::new(Mutex::new(Book { devices, pairing: None, enabled }));
        let (b2, api2) = (book.clone(), api.clone());
        let remote = Remote::hosted(
            core.clone(),
            Hosted {
                name,
                // 手机连上、断开实时事件：页面上的「连着」跟着变
                on_change: Some(Arc::new(move || api2.push(json!({"type": "remote"})))),
                has_device: Arc::new(move |id| b2.lock().unwrap().devices.values().any(|d| d.id == id)),
            },
        );
        let router = remote.hosted_router();
        Ok(Phones { core: core.clone(), book, remote, router, api: api.clone() })
    }

    fn changed(&self) {
        self.api.push(json!({"type": "remote"}));
    }

    fn kv_set(&self, key: &str, value: &str) -> anyhow::Result<()> {
        self.core.lib.server_db(|db| {
            db.execute("INSERT OR REPLACE INTO server_kv(key, value) VALUES (?1, ?2)", params![key, value])?;
            Ok(())
        })
    }

    pub fn enabled(&self) -> bool {
        self.book.lock().unwrap().enabled
    }

    /// 「让手机连接这台服务器」开关。关掉：现在的配对值作废，连着的实时事件马上断开（配对过的手机留着，再打开就又连得上）
    pub fn set_enabled(&self, on: bool) -> anyhow::Result<()> {
        self.kv_set("phones", if on { "1" } else { "0" })?;
        {
            let mut b = self.book.lock().unwrap();
            b.enabled = on;
            if !on {
                b.pairing = None;
            }
        }
        if !on {
            self.remote.drop_connections();
        }
        tracing::info!("「让手机连接这台服务器」{}", if on { "打开了" } else { "关掉了" });
        self.changed();
        Ok(())
    }

    /// 这台服务器自己的编号（第一次要的时候生成，记在库里）。手机按它认「是不是配对过的那台」：对外地址以后换了它也不变
    pub fn server_id(&self) -> anyhow::Result<String> {
        self.core.lib.server_db(|db| {
            let have: Option<String> = db.query_row("SELECT value FROM server_kv WHERE key = 'server_id'", [], |r| r.get(0)).optional()?;
            if let Some(id) = have.filter(|x| x.len() >= 8) {
                return Ok(id);
            }
            let id = random_hex::<12>();
            db.execute("INSERT OR REPLACE INTO server_kv(key, value) VALUES ('server_id', ?1)", [&id])?;
            Ok(id)
        })
    }

    /// 现在的配对值；没有、过期了、`refresh` 时换一个新的。回（配对值，到期的毫秒时间戳）。开关关着时没有
    pub fn pairing(&self, refresh: bool) -> Option<(String, i64)> {
        let mut b = self.book.lock().unwrap();
        if !b.enabled {
            return None;
        }
        let now = now_ms();
        if refresh || b.pairing.as_ref().is_none_or(|p| p.expires <= now) {
            // 128 位随机数：猜不中；限速是第二道
            b.pairing = Some(Pairing { code: proto::random_b64(16), expires: now + proto::SERVER_PAIR_TTL_MS });
        }
        b.pairing.as_ref().map(|p| (p.code.clone(), p.expires))
    }

    /// 测试用：让现在的配对值马上过期
    #[cfg(test)]
    pub fn expire_pairing(&self) {
        if let Some(p) = self.book.lock().unwrap().pairing.as_mut() {
            p.expires = now_ms() - 1;
        }
    }

    /// 手机拿配对值来换令牌。对了：这个配对值作废（只能用一次），记下这台手机，回令牌（只这一次给，库里只存哈希）
    pub fn pair(&self, s: &Srv, got: &str, name: &str, platform: &str, ip: IpAddr) -> Result<(String, PhoneDevice), Deny> {
        s.auth.limiter.check(Gate::Pair, ip).map_err(Deny::locked)?;
        let closed = || Deny { status: 409, code: code::PAIR_CLOSED, message: tr!("服务器上现在没有在显示配对二维码。在服务器的网页上打开 设置 › 手机，扫那里的二维码"), left: None, wait: None };
        let mut b = self.book.lock().unwrap();
        if !b.enabled {
            return Err(closed());
        }
        let Some(p) = b.pairing.as_ref() else { return Err(closed()) };
        if !proto::same(&p.code, got.trim()) {
            drop(b);
            let wait = s.auth.limiter.fail(Gate::Pair, ip);
            return Err(Deny { status: 403, code: code::PAIR_WRONG, message: tr!("这个二维码已经换过了，扫服务器网页上现在显示的"), left: None, wait });
        }
        if p.expires <= now_ms() {
            b.pairing = None;
            return Err(Deny { status: 410, code: code::PAIR_EXPIRED, message: tr!("这个二维码过期了，在服务器的网页上换一个新的"), left: None, wait: None });
        }
        b.pairing = None;
        let token = format!("cpp_{}", random_hex::<32>());
        let platform = match platform.trim().to_ascii_lowercase().as_str() {
            p @ ("ios" | "android") => p.to_string(),
            _ => "other".to_string(),
        };
        let name = clean_name(name).unwrap_or_else(|| match platform.as_str() {
            "ios" => "iPhone".to_string(),
            "android" => tr!("Android 手机"),
            _ => tr!("手机"),
        });
        let d = PhoneDevice { id: random_hex::<6>(), name, platform, paired_at: now_ms(), last_seen: Some(now_ms()) };
        let hash = sha(&token);
        self.core
            .lib
            .server_db(|db| {
                db.execute("INSERT INTO server_devices(id, hash, scope, name, browser, os, version, created_at, last_seen) VALUES (?1, ?2, ?3, ?4, '', ?5, '', ?6, ?6)", params![d.id, hash, SCOPE, d.name, d.platform, d.paired_at])?;
                Ok(())
            })
            .map_err(Deny::internal)?;
        b.devices.insert(hash, d.clone());
        drop(b);
        s.auth.limiter.pass(Gate::Pair, ip);
        tracing::info!("配对了一台手机：{}（{}）", d.name, d.platform);
        self.changed();
        Ok((token, d))
    }

    /// 请求带的设备令牌（`Authorization: Bearer …`）对应的手机
    pub fn by_token(&self, h: &HeaderMap) -> Option<PhoneDevice> {
        let v = h.get(header::AUTHORIZATION)?.to_str().ok()?;
        let token = v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer "))?.trim();
        let hash = sha(token);
        let now = now_ms();
        let (out, touch) = {
            let mut b = self.book.lock().unwrap();
            let d = b.devices.get_mut(&hash)?;
            let touch = d.last_seen.is_none_or(|t| now - t >= TOUCH_EVERY_MS);
            if touch {
                d.last_seen = Some(now);
            }
            (d.clone(), touch)
        };
        if touch {
            let _ = self.core.lib.server_db(|db| {
                db.execute("UPDATE server_devices SET last_seen = ?2 WHERE hash = ?1", params![hash, now])?;
                Ok(())
            });
        }
        Some(out)
    }

    /// 配对过的手机，按配对的先后
    pub fn list(&self) -> Vec<PhoneDevice> {
        let mut v: Vec<PhoneDevice> = self.book.lock().unwrap().devices.values().cloned().collect();
        v.sort_by_key(|d| d.paired_at);
        v
    }

    /// 断开一台手机：它的令牌马上不能用，连着的实时事件马上断开
    pub fn revoke(&self, id: &str) -> bool {
        let gone = {
            let mut b = self.book.lock().unwrap();
            let n = b.devices.len();
            b.devices.retain(|_, d| d.id != id);
            b.devices.len() != n
        };
        if !gone {
            return false;
        }
        let _ = self.core.lib.server_db(|db| {
            db.execute("DELETE FROM server_devices WHERE id = ?1 AND scope = ?2", params![id, SCOPE])?;
            Ok(())
        });
        self.remote.devices_changed();
        tracing::info!("断开了一台手机（{id}）");
        self.changed();
        true
    }

    /// 程序要退出：连着的实时事件都断开
    pub fn stop(&self) {
        self.remote.drop_connections();
    }

    /// `phone_status`：开关、这个地址下能不能配对、配对过的手机。形状照桌面端「设置 › 手机」用的那一份，多 `available`、`reason`、`origin`
    pub fn status(&self, ctx: &Ctx) -> Value {
        let enabled = self.enabled();
        let online = self.remote.online_devices();
        let devices: Vec<Value> = self
            .list()
            .into_iter()
            .map(|d| json!({"id": d.id, "name": d.name, "platform": d.platform, "pairedAt": d.paired_at, "lastSeen": d.last_seen, "online": online.contains(&d.id)}))
            .collect();
        json!({
            "enabled": enabled,
            // 手机只认 https：对外地址不是 https 时这一组只说明原因，不出二维码
            "available": ctx.secure,
            "reason": if ctx.secure { Value::Null } else { json!("http") },
            "running": enabled && ctx.secure,
            "origin": ctx.origin,
            // 主机名（对外地址去掉协议那一段；http 的地址也一样去掉）
            "name": ctx.origin.split_once("://").map(|x| x.1).unwrap_or(&ctx.origin),
            "hosts": [],
            "devices": devices,
        })
    }
}

// ------------------------------------------------------------------ 命令（只有登录过的主人调得到，`cmds.rs`）

fn not_https() -> Fail {
    Fail::Failed(tr!("这台服务器现在的地址不是 https，手机连不了。先给它配上 https"))
}

/// `phone_status`、`phone_enable`、`phone_pairing`、`phone_revoke`
pub fn command(s: &Srv, cmd: &str, args: &Value, ctx: &Ctx) -> Result<Value, Fail> {
    let p = &s.phones;
    match cmd {
        "phone_enable" => {
            let on = args.get("on").and_then(Value::as_bool).ok_or_else(|| Fail::BadRequest(tr!("这条命令的参数 {name} 不对", name = "on")))?;
            if on && !ctx.secure {
                return Err(not_https());
            }
            p.set_enabled(on)?;
            Ok(p.status(ctx))
        }
        "phone_pairing" => {
            if !ctx.secure {
                return Err(not_https());
            }
            let refresh = args.get("refresh").and_then(Value::as_bool).unwrap_or(false);
            let (code, expires) = p.pairing(refresh).ok_or_else(|| Fail::Failed(tr!("先打开「让手机连接这台服务器」")))?;
            let link = ServerLink { origin: proto::server_origin(&ctx.origin).ok_or_else(not_https)?, code, name: proto::server_host(&ctx.origin) };
            Ok(json!({"uri": link.to_uri(), "expiresAt": expires}))
        }
        "phone_revoke" => {
            let id = args.get("id").and_then(Value::as_str).ok_or_else(|| Fail::BadRequest(tr!("这条命令的参数 {name} 不对", name = "id")))?;
            if !p.revoke(id) {
                return Err(Fail::Failed(tr!("没有这台手机")));
            }
            Ok(p.status(ctx))
        }
        _ => Ok(p.status(ctx)),
    }
}

// ------------------------------------------------------------------ `/v1/*`

/// 给手机的回应：和 `captae-remote` 一个样子（`{"error": 给人看的一句, "code": 代码}`）
fn reply(status: StatusCode, code: &str, msg: String) -> Response {
    (status, Json(json!({"error": msg, "code": code}))).into_response()
}

fn deny(d: Deny) -> Response {
    let mut v = json!({"error": d.message, "code": d.code});
    if let Some(w) = d.wait {
        v["wait"] = w.into();
    }
    let mut r = (StatusCode::from_u16(d.status).unwrap_or(StatusCode::BAD_REQUEST), Json(v)).into_response();
    if let Some(w) = d.wait {
        if let Ok(v) = axum::http::HeaderValue::from_str(&w.to_string()) {
            r.headers_mut().insert(header::RETRY_AFTER, v);
        }
    }
    r
}

/// `/v1/` 下面的请求全在这里回答（门直接转过来，不再往后面的路由走）：
/// `POST /v1/pair` 不用令牌（拿配对值来换令牌）；别的先认设备令牌，再交给 `captae-remote` 的那份白名单路由
pub async fn serve(s: &Srv, ctx: Ctx, mut req: Request) -> Response {
    use tower::ServiceExt;
    let p = &s.phones;
    if crate::is_public(req.method(), req.uri().path()) {
        return pair(s, &ctx, req).await;
    }
    let Some(d) = p.by_token(req.headers()) else {
        return reply(StatusCode::UNAUTHORIZED, code::UNAUTHORIZED, tr!("这台手机还没配对，或者已经在服务器上被断开了"));
    };
    // 开关关着：配对还在，只是现在不让连。回 503，手机那边当成「离线」，不会把令牌删掉
    if !p.enabled() {
        return reply(StatusCode::SERVICE_UNAVAILABLE, "OFF", tr!("服务器上的「让手机连接这台服务器」关着"));
    }
    req.extensions_mut().insert(Phone { id: d.id, name: d.name });
    match p.router.clone().oneshot(req).await {
        Ok(r) => r,
        Err(e) => match e {},
    }
}

/// `POST /v1/pair`：`{code, name, platform}` → `{token, device, name, id}`
async fn pair(s: &Srv, ctx: &Ctx, req: Request) -> Response {
    debug_assert!(req.method() == Method::POST);
    let Ok(body) = axum::body::to_bytes(req.into_body(), 16 * 1024).await else {
        return reply(StatusCode::BAD_REQUEST, code::BAD_REQUEST, tr!("请求的格式不对"));
    };
    let Ok(b) = serde_json::from_slice::<PairReq>(&body) else {
        return reply(StatusCode::BAD_REQUEST, code::BAD_REQUEST, tr!("请求的格式不对"));
    };
    let id = match s.phones.server_id() {
        Ok(id) => id,
        Err(e) => return deny(Deny::internal(format!("{e:#}"))),
    };
    match s.phones.pair(s, &b.code, &b.phone.name, &b.phone.platform, ctx.ip) {
        Ok((token, d)) => {
            let mut r = Json(ServerPaired { token, device: d.id, name: proto::server_host(&ctx.origin), id }).into_response();
            r.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
            r
        }
        Err(d) => deny(d),
    }
}
