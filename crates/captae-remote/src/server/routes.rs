//! 白名单接口。这里没列的路径和方法一律 403 `NOT_ALLOWED`（路由的 fallback 和 method_not_allowed_fallback）。
//! 请求体自己解析（`deny_unknown_fields`）：带了保存位置、yt-dlp / ffmpeg 参数这类字段的请求整个拒掉，不悄悄丢掉那几项。
//!
//! 不用登录：`GET /v1/info`、`POST /v1/pair`、`POST /v1/pair/start`、`POST /v1/pair/finish`
//! 要带 `Authorization: Bearer <设备令牌>`：其余全部。
//!
//! 手机能带什么、看到什么（加任务只认那几个字段、任务和素材里没有电脑上的路径）这套规则在核心库的 `ops::lan`，
//! `captae-api` 的 `Lan` 入口用的是同一份；查素材库、分类、逐句字幕、搜台词也是调 `captae_core::ops` 里和桌面端界面同一批函数。
//!
//! 1.0 第 4 阶段给手机放开的（都要令牌，逻辑是 `ops::edit`、`ops::play` 里现成的，回去的东西里没有电脑上的路径）：
//! - 剪辑方案：`GET` / `PUT /v1/library/{id}/edl`
//! - 时间轴：`GET /v1/library/{id}/keyframes`、`/frame`（一张小图）、`/waveform`
//! - 按方案导出：`POST /v1/exports`（马上回任务，导出在后台做）、`GET /v1/exports`、`POST /v1/exports/{任务}/cancel`；
//!   进度经实时事件推（`{"type": "export", "task": …}`）。手机只看得到、取消得了手机发起的导出，别的后台任务碰不到
//! - 边下边播：`GET /v1/library/{id}/playable`（系统播放器能不能放）、`POST …/prepare`（换个封装的那一份）、`GET …/stream`（带 Range 取它）
//! - 加任务认 `section`（只下一段）；`GET /v1/info` 多一项 `caps`（这台电脑会什么）
//!
//! 1.0 第 3 阶段：这份路由也寄在自己部署的服务器里（[`hosted_router`]）。那里没有配对的三条（服务器有自己的配对），
//! 认人由服务器程序做；文件已经传到对象存储、本地没有时，文件和封面回 302 指到限时地址（手机的客户端跟着跳）。

use super::{now_ms, Remote, Session, Shared};
use crate::proto::{self, code, AddJob, ExportReq, LibQuery, PairReq, SpakeFinish, SpakeStart, SpakeStarted};
use axum::body::{Body, Bytes};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use captae_core::edl_export::ExportOpts;
use axum::{Json, Router};
use captae_core::errors::{code_in, failure_in};
use captae_core::model::{Event, JobAction};
use captae_core::ops::lan::{asset_json, job_json};
use captae_core::{ops, tr};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

type St = State<Remote>;

/// 已经验过令牌的手机（中间件放进请求里；寄在服务器里时由服务器程序放）
#[derive(Clone)]
pub struct Phone {
    /// 设备编号（撤销、认「还在不在名单上」用）
    pub id: String,
    /// 手机名：加的任务记成「来自 <手机名>」
    pub name: String,
}

/// 要认过人才能到的那些
fn authed_routes() -> Router<Remote> {
    Router::new()
        .route("/v1/me", get(me))
        .route("/v1/jobs", get(jobs).post(add))
        .route("/v1/jobs/{id}/action", post(action))
        .route("/v1/jobs/{id}/variant", post(variant))
        .route("/v1/jobs/{id}/entries", post(entries))
        .route("/v1/probe", post(probe))
        .route("/v1/library", get(library))
        .route("/v1/library/{id}", get(asset))
        .route("/v1/library/{id}/thumb", get(thumb))
        .route("/v1/library/{id}/file", get(file))
        .route("/v1/library/{id}/edl", get(edl_get).put(edl_set))
        .route("/v1/library/{id}/keyframes", get(keyframes))
        .route("/v1/library/{id}/frame", get(frame))
        .route("/v1/library/{id}/waveform", get(waveform))
        .route("/v1/library/{id}/playable", get(playable))
        .route("/v1/library/{id}/prepare", post(prepare))
        .route("/v1/library/{id}/stream", get(stream))
        .route("/v1/exports", get(exports).post(export_start))
        .route("/v1/exports/{id}/cancel", post(export_cancel))
        .route("/v1/categories", get(categories))
        .route("/v1/cues", get(cues))
        .route("/v1/cues/search", get(cues_search))
        .route("/v1/frames/search", get(frames_search))
        .route("/v1/events", get(events))
}

#[cfg(feature = "server")]
pub fn router(r: Remote) -> Router {
    let authed = authed_routes().route_layer(middleware::from_fn_with_state(r.clone(), auth));
    Router::new()
        .route("/v1/info", get(info))
        .route("/v1/pair", post(pair))
        .route("/v1/pair/start", post(pair_start))
        .route("/v1/pair/finish", post(pair_finish))
        .merge(authed)
        .fallback(not_allowed)
        .method_not_allowed_fallback(not_allowed)
        .with_state(r)
}

/// 寄在服务器里的那一份：`/v1/info` 和要认过人的那些，都要调用方先认好人（请求里有 [`Phone`]），没有的一律 401。
/// 没有配对的三条。别的路径和方法照旧 403
pub fn hosted_router(r: Remote) -> Router {
    Router::new()
        .route("/v1/info", get(info))
        .merge(authed_routes())
        .route_layer(middleware::from_fn(need_phone))
        .fallback(not_allowed)
        .method_not_allowed_fallback(not_allowed)
        .with_state(r)
}

/// 请求里要有调用方放的 [`Phone`]（它认过设备令牌了）；没有就是 401，不往下走
async fn need_phone(req: Request, next: Next) -> Response {
    if req.extensions().get::<Phone>().is_none() {
        return reply(StatusCode::UNAUTHORIZED, code::UNAUTHORIZED, tr!("这台手机还没配对，或者已经被断开了"));
    }
    next.run(req).await
}

// ------------------------------------------------------------------ 回应

fn reply(status: StatusCode, code: &str, msg: String) -> Response {
    (status, Json(json!({"error": msg, "code": code}))).into_response()
}

async fn not_allowed() -> Response {
    reply(StatusCode::FORBIDDEN, code::NOT_ALLOWED, tr!("手机上不能做这件事"))
}

fn bad(msg: String) -> Response {
    reply(StatusCode::BAD_REQUEST, code::BAD_REQUEST, msg)
}

fn not_found() -> Response {
    reply(StatusCode::NOT_FOUND, code::NOT_FOUND, tr!("找不到了，可能已经在电脑上删掉"))
}

/// 核心库的错误 → 回应。分类过的下载失败带上 `fail`（和桌面端同一套错误码），有固定代码的带上代码
fn fail(e: anyhow::Error) -> Response {
    let msg = e.to_string();
    if let Some(f) = failure_in(&e) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": msg, "code": code::FAILED, "fail": f.to_json()}))).into_response();
    }
    let c = code_in(&e).unwrap_or(code::FAILED).to_string();
    let st = match c.as_str() {
        code::NOT_FOUND => StatusCode::NOT_FOUND,
        code::PAIR_EXPIRED | code::PAIR_VOID => StatusCode::GONE,
        code::PAIR_CLOSED => StatusCode::CONFLICT,
        _ => StatusCode::BAD_REQUEST,
    };
    reply(st, &c, msg)
}

/// 同 [`fail`]，给要读电脑上文件的那几条用：说明里带着电脑上的路径的（文件不在了、ffmpeg 报的错）换成一句不带路径的
fn fail_clean(r: &Remote, e: anyhow::Error) -> Response {
    let msg = ops::lan::scrub(&r.0.core, &e.to_string());
    let c = code_in(&e).unwrap_or(code::FAILED).to_string();
    let st = if c == code::NOT_FOUND { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST };
    reply(st, &c, msg)
}

/// 请求体 → 结构。多了字段、类型不对都拒掉
fn parse<T: DeserializeOwned>(b: &Bytes) -> Result<T, Response> {
    serde_json::from_slice(b).map_err(|e| {
        tracing::debug!("手机发来的请求不对：{e}");
        bad(tr!("请求的格式不对"))
    })
}

fn path_id(p: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Result<u64, Response> {
    p.map(|x| x.0).map_err(|_| not_found())
}

// ------------------------------------------------------------------ 登录

async fn auth(State(r): St, mut req: Request, next: Next) -> Response {
    let token = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::trim).map(str::to_string);
    match token.and_then(|t| r.0.device_by_token(&t)) {
        Some(d) => {
            req.extensions_mut().insert(Phone { id: d.id, name: d.name });
            next.run(req).await
        }
        None => reply(StatusCode::UNAUTHORIZED, code::UNAUTHORIZED, tr!("这台手机还没配对，或者已经在电脑上撤销了")),
    }
}

async fn info(State(r): St) -> Json<Value> {
    let s = &r.0;
    // `caps`（1.0 第 4 阶段加的）：这台电脑会什么。旧的手机 App 不看它；新 App 连 0.5.0 的电脑端时没有这一项，就不调新地址、不带新参数
    Json(json!({"app": "captae", "v": proto::VERSION, "version": env!("CARGO_PKG_VERSION"), "name": s.opts.name, "caps": ops::lan::caps(&s.core)}))
}

async fn me(State(r): St, Extension(p): Extension<Phone>) -> Json<Value> {
    Json(json!({"device": p.id, "name": p.name, "computer": r.0.opts.name, "version": env!("CARGO_PKG_VERSION")}))
}

// ------------------------------------------------------------------ 配对

/// 现在有效的一轮配对码（没有、过期了就报错）
fn live_pairing(s: &Shared) -> Result<(), Response> {
    let p = s.pairing.lock().unwrap();
    match p.as_ref() {
        None => Err(reply(StatusCode::CONFLICT, code::PAIR_CLOSED, tr!("电脑上没有在显示配对码，在电脑上打开 Captae › 设置 › 手机"))),
        Some(x) if x.expires <= now_ms() => Err(reply(StatusCode::GONE, code::PAIR_EXPIRED, tr!("配对码过期了，在电脑上换一个新的"))),
        Some(_) => Ok(()),
    }
}

/// 扫二维码配对：一次性码对了就发令牌
async fn pair(State(r): St, body: Bytes) -> Response {
    let req: PairReq = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let s = &r.0;
    if let Err(e) = live_pairing(s) {
        return e;
    }
    {
        let mut p = s.pairing.lock().unwrap();
        // 上面看的时候还在配对、到这里已经没了（另一个请求刚把这一轮作废，或者电脑上关了配对）：照「没有在配对」回。
        // 原来这里直接 unwrap，撞上就 panic，还把这把锁弄坏，之后「设置 › 手机」里的每个动作都跟着 panic
        let Some(x) = p.as_mut() else {
            return reply(StatusCode::CONFLICT, code::PAIR_CLOSED, tr!("电脑上没有在显示配对码，在电脑上打开 Captae › 设置 › 手机"));
        };
        if !proto::same(&x.qr, req.code.trim()) {
            x.qr_wrong += 1;
            // 128 位的码猜不中；有人乱试 20 次，整轮作废，电脑上会换新的
            if x.qr_wrong >= 20 {
                *p = None;
                drop(p);
                s.changed();
            }
            return reply(StatusCode::FORBIDDEN, code::PAIR_WRONG, tr!("这个二维码已经换过了，扫电脑上现在显示的"));
        }
    }
    match s.add_device(&req.phone) {
        Ok(x) => Json(x).into_response(),
        Err(e) => fail(e),
    }
}

/// 6 位数配对第一步：收手机的 SPAKE2 消息，回电脑的消息和确认码。每次开始算试一次（一次只能验证一个猜测）
#[cfg(feature = "server")]
async fn pair_start(State(r): St, body: Bytes) -> Response {
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    let req: SpakeStart = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let Some(msg_phone) = proto::unb64(&req.msg) else { return bad(tr!("请求的格式不对")) };
    let s = &r.0;
    if let Err(e) = live_pairing(s) {
        return e;
    }
    let (gen, digits) = {
        let mut p = s.pairing.lock().unwrap();
        // 上面看的时候还在配对、到这里已经没了（另一个请求刚把这一轮作废，或者电脑上关了配对）：照「没有在配对」回。
        // 原来这里直接 unwrap，撞上就 panic，还把这把锁弄坏，之后「设置 › 手机」里的每个动作都跟着 panic
        let Some(x) = p.as_mut() else {
            return reply(StatusCode::CONFLICT, code::PAIR_CLOSED, tr!("电脑上没有在显示配对码，在电脑上打开 Captae › 设置 › 手机"));
        };
        if x.void || x.tries >= proto::PAIR_MAX_TRIES {
            x.void = true;
            return reply(StatusCode::GONE, code::PAIR_VOID, tr!("配对码错了 5 次，已经作废，在电脑上换一个新的"));
        }
        x.tries += 1;
        let gen = x.gen;
        let digits = x.digits.clone();
        drop(p);
        s.changed();
        (gen, digits)
    };
    let fp = match super::tls::fingerprint_of(&s.dir) {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    let (st, msg_desktop) = Spake2::<Ed25519Group>::start_b(&Password::new(digits.as_bytes()), &Identity::new(proto::SPAKE_ID_PHONE), &Identity::new(proto::SPAKE_ID_DESKTOP));
    let key = match st.finish(&msg_phone) {
        Ok(k) => k,
        Err(_) => return bad(tr!("请求的格式不对")),
    };
    let confirm = proto::spake_confirm(&key, b"desktop", &fp, &msg_phone, &msg_desktop);
    let session = proto::random_b64(16);
    {
        let mut ss = s.sessions.lock().unwrap();
        let now = now_ms();
        ss.retain(|_, v| v.until > now);
        ss.insert(session.clone(), Session { gen, key, msg_phone, msg_desktop: msg_desktop.clone(), until: now + 60_000 });
    }
    Json(SpakeStarted { session, msg: proto::b64(&msg_desktop), confirm: proto::b64(&confirm), name: s.opts.name.clone() }).into_response()
}

/// 6 位数配对第二步：手机的确认码对了（手机知道 6 位数、看到的是这张证书）就发令牌
#[cfg(feature = "server")]
async fn pair_finish(State(r): St, body: Bytes) -> Response {
    let req: SpakeFinish = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let s = &r.0;
    let Some(ss) = s.sessions.lock().unwrap().remove(&req.session) else {
        return reply(StatusCode::GONE, code::PAIR_EXPIRED, tr!("配对码过期了，在电脑上换一个新的"));
    };
    if ss.until <= now_ms() {
        return reply(StatusCode::GONE, code::PAIR_EXPIRED, tr!("配对码过期了，在电脑上换一个新的"));
    }
    if let Err(e) = live_pairing(s) {
        return e;
    }
    let fp = match super::tls::fingerprint_of(&s.dir) {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    let ok = proto::unb64(&req.confirm).is_some_and(|c| proto::spake_check(&ss.key, b"phone", &fp, &ss.msg_phone, &ss.msg_desktop, &c));
    {
        let mut p = s.pairing.lock().unwrap();
        // 上面看的时候还在配对、到这里已经没了（另一个请求刚把这一轮作废，或者电脑上关了配对）：照「没有在配对」回。
        // 原来这里直接 unwrap，撞上就 panic，还把这把锁弄坏，之后「设置 › 手机」里的每个动作都跟着 panic
        let Some(x) = p.as_mut() else {
            return reply(StatusCode::CONFLICT, code::PAIR_CLOSED, tr!("电脑上没有在显示配对码，在电脑上打开 Captae › 设置 › 手机"));
        };
        if x.gen != ss.gen {
            return reply(StatusCode::GONE, code::PAIR_EXPIRED, tr!("配对码过期了，在电脑上换一个新的"));
        }
        if !ok {
            let left = proto::PAIR_MAX_TRIES.saturating_sub(x.tries);
            if left == 0 {
                x.void = true;
                drop(p);
                s.changed();
                return reply(StatusCode::GONE, code::PAIR_VOID, tr!("配对码错了 5 次，已经作废，在电脑上换一个新的"));
            }
            return (StatusCode::FORBIDDEN, Json(json!({"error": tr!("配对码不对，再看一眼电脑上的 6 位数"), "code": code::PAIR_WRONG, "left": left}))).into_response();
        }
    }
    match s.add_device(&req.phone) {
        Ok(x) => Json(x).into_response(),
        Err(e) => fail(e),
    }
}

// ------------------------------------------------------------------ 任务

async fn jobs(State(r): St) -> Json<Value> {
    Json(Value::Array(r.0.core.jobs().iter().map(job_json).collect()))
}

/// 加任务：只认链接、清晰度、格式、只要声音、预设名，和只下一段的起止时间。来源记成 `remote:<手机名>`，桌面端写「来自 iPhone」
async fn add(State(r): St, Extension(p): Extension<Phone>, body: Bytes) -> Response {
    let a: AddJob = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let section = a.section.map(|s| captae_core::model::Section { start: s.start, end: s.end, precise: s.precise });
    let req = match ops::lan::add_request_with(&a.url, a.quality, a.format, a.audio_only, a.preset, section, &p.name) {
        Ok(x) => x,
        Err(e) => return bad(e.to_string()),
    };
    match r.0.core.add(req) {
        Ok(j) => Json(job_json(&j)).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActBody {
    action: JobAction,
}

async fn action(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, body: Bytes) -> Response {
    let id = match path_id(id) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let b: ActBody = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if r.0.core.job(id).is_none() {
        return not_found();
    }
    match r.0.core.act(id, b.action) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VariantBody {
    index: usize,
}

/// M3U8 选清晰度（倒计时里换一档）。选好马上开始用 action `pickgo`
async fn variant(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, body: Bytes) -> Response {
    let id = match path_id(id) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let b: VariantBody = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if r.0.core.job(id).is_none() {
        return not_found();
    }
    match r.0.core.set_variant(id, b.index) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntriesBody {
    ids: Vec<String>,
}

/// 播放列表、多视频帖子选条目：每个条目一个新任务（`["all"]` = 全部）
async fn entries(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, body: Bytes) -> Response {
    let id = match path_id(id) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let b: EntriesBody = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if r.0.core.job(id).is_none() {
        return not_found();
    }
    match r.0.core.choose(id, &b.ids) {
        Ok(js) => Json(Value::Array(js.iter().map(job_json).collect())).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeBody {
    url: String,
}

/// 读取视频信息（标题、时长、封面、各清晰度大小）。不带任何登录状态
async fn probe(State(r): St, body: Bytes) -> Response {
    let b: ProbeBody = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let url = match ops::lan::clean_url(&b.url) {
        Ok(u) => u,
        Err(e) => return bad(e.to_string()),
    };
    let core = &r.0.core;
    let (tools, http) = (core.toolbox(), core.http());
    match captae_core::probe::probe(&tools, &http, &url, &Default::default()).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => fail(e),
    }
}

// ------------------------------------------------------------------ 素材库

async fn library(State(r): St, q: Result<Query<LibQuery>, axum::extract::rejection::QueryRejection>) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    let query = captae_core::library::Query {
        q: q.q,
        kind: q.kind,
        site: q.site,
        format: q.format,
        days: q.days,
        since: None,
        tags: q.tag.into_iter().collect(),
        // 按分类筛（1.0 加的，可选）：分类编号，0 = 未分类。旧客户端不带，照旧不筛
        cat: q.category,
        category: None,
        missing: false,
        limit: Some(q.limit.unwrap_or(60).clamp(1, 200)),
        offset: q.offset,
    };
    match r.0.core.lib.query(&query) {
        Ok((items, total)) => Json(json!({"items": items.iter().map(|a| asset_out(&r, a)).collect::<Vec<_>>(), "total": total})).into_response(),
        Err(e) => fail(e),
    }
}

/// 全部分类（各带条数）和未分类的条数：`{items: [{id, name, desc, sort, count, …}], none}`。只读
async fn categories(State(r): St) -> Response {
    match ops::category::list(&r.0.core) {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CuesQuery {
    /// 素材编号
    id: u64,
    /// 要哪种语言的那一份；不给是原文那一份
    lang: Option<String>,
}

/// 某条素材的逐句字幕：`{lang, langs, cues: [{start, end, text}]}`。只读；素材没有逐句字幕时 `cues` 是空的
async fn cues(State(r): St, q: Result<Query<CuesQuery>, axum::extract::rejection::QueryRejection>) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    let core = &r.0.core;
    match core.lib.get(q.id as i64) {
        Ok(Some(_)) => {}
        Ok(None) => return not_found(),
        Err(e) => return fail(e),
    }
    match ops::library::cues(core, q.id as i64, q.lang.as_deref()) {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CueSearchQuery {
    /// 要找的字
    q: String,
    /// video / audio：只在这一类素材里找
    kind: Option<String>,
    /// 每个素材给前几句（默认 3，最多 20）
    per: Option<usize>,
}

/// 搜台词：哪些素材的哪几句里有这几个字。`{total, assets, groups: [{asset, lines: [{start, end, text}], more}]}`，
/// 最多 50 个素材；`asset` 和 `/v1/library` 里的一样（没有电脑上的路径）。只读
async fn cues_search(State(r): St, q: Result<Query<CueSearchQuery>, axum::extract::rejection::QueryRejection>) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    if q.q.trim().is_empty() || q.q.len() > 400 {
        return bad(tr!("请求的格式不对"));
    }
    match ops::lan::cues_search(&r.0.core, &q.q, q.per, q.kind) {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

/// 按画面内容搜（能力 `frames_search`，电脑上搜得了时 `/v1/info` 才报它）：`{status, total, groups: [{asset, hits: [{at, score}], more}]}`。
/// 没有电脑上的路径，也不带小图：手机按「素材 + 第几秒」走 `/v1/library/{id}/frame` 取。只读
async fn frames_search(State(r): St, q: Result<Query<CueSearchQuery>, axum::extract::rejection::QueryRejection>) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    if q.q.trim().is_empty() || q.q.len() > 400 {
        return bad(tr!("请求的格式不对"));
    }
    match ops::lan::frames_search(&r.0.core, &q.q, q.kind).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

fn get_asset(r: &Remote, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Result<captae_core::library::Asset, Response> {
    let id = path_id(id)?;
    match r.0.core.lib.get(id as i64) {
        Ok(Some(a)) => Ok(a),
        Ok(None) => Err(not_found()),
        Err(e) => Err(fail(e)),
    }
}

async fn asset(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Response {
    match get_asset(&r, id) {
        Ok(a) => Json(asset_out(&r, &a)).into_response(),
        Err(e) => e,
    }
}

/// 素材给手机看的样子（[`asset_json`]）。封面本地没有、在对象存储里的也算有（服务器的磁盘是临时的那种平台上，封面用到才取）
fn asset_out(r: &Remote, a: &captae_core::library::Asset) -> Value {
    let mut v = asset_json(a);
    if v["hasThumb"] != true && a.thumb.as_deref().is_some_and(|t| r.0.core.stored(t).is_some()) {
        v["hasThumb"] = json!(true);
    }
    v
}

/// 文件本地没有、已经传到对象存储了（自己部署的服务器把保存位置设成对象存储时）：回 302 指到限时地址，内容由对象存储直接给，
/// 带不带 Range 都行。手机的客户端跟着跳过去（换了主机时不带设备令牌）。不在对象存储里回 None。
/// 素材库里记着「在对象存储里」的路径都是保存位置和缩略图目录下面的，这里的路径又只来自素材库，不会给出别的东西
async fn send_stored(r: &Remote, p: &std::path::Path, attach: bool) -> Option<Response> {
    let core = &r.0.core;
    core.stored(p)?;
    Some(match core.file_url(p, attach).await {
        Ok(Some(url)) => match HeaderValue::from_str(&url) {
            // 地址有期限：不让中间的缓存把这次跳转记住
            Ok(v) => Response::builder().status(StatusCode::FOUND).header(header::LOCATION, v).header(header::CACHE_CONTROL, "private, no-store").body(Body::empty()).unwrap_or_else(|_| not_found()),
            Err(_) => not_found(),
        },
        Ok(None) => return None,
        Err(e) => {
            tracing::error!("没拿到素材文件的限时地址：{e:#}");
            reply(StatusCode::BAD_GATEWAY, code::FAILED, tr!("服务器现在读不到存文件的地方，过一会儿再试"))
        }
    })
}

async fn thumb(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, h: HeaderMap) -> Response {
    let a = match get_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match a.thumb {
        Some(p) if p.is_file() => send_file(&p, &h, false).await,
        Some(p) => send_stored(&r, &p, false).await.unwrap_or_else(not_found),
        None => not_found(),
    }
}

/// 下载素材文件。支持 `Range: bytes=a-b`（断点续传）和 `If-Range`
async fn file(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, h: HeaderMap) -> Response {
    let a = match get_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    if !a.path.is_file() {
        return send_stored(&r, &a.path, true).await.unwrap_or_else(not_found);
    }
    send_file(&a.path, &h, true).await
}

// ------------------------------------------------------------------ 剪辑：方案、时间轴、导出（1.0 第 4 阶段）

/// 取一条素材，文件要还在（时间轴、导出、播放都要读文件）。文件不在了回「找不到」，不把电脑上的路径带出去
fn media_asset(r: &Remote, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Result<captae_core::library::Asset, Response> {
    let a = get_asset(r, id)?;
    // 本地没有、在对象存储里的也算在（要读内容的操作会先把它取回临时盘）
    if !a.path.is_file() && r.0.core.stored(&a.path).is_none() {
        return Err(not_found());
    }
    Ok(a)
}

/// 这条素材的剪辑方案：`{v, segments: [{id, start, end}], cut, pad}`（`docs/DESIGN.md` 6.2）；没存过回默认的
async fn edl_get(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Response {
    let a = match get_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match ops::edit::edl_get(&r.0.core, a.id) {
        Ok(e) => Json(e).into_response(),
        Err(e) => fail_clean(&r, e),
    }
}

/// 存这条素材的剪辑方案（整份换掉，和桌面端存的是同一份；两边同时改时后写的算数）。回存下的那一份（校验、整理过的）
async fn edl_set(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, body: Bytes) -> Response {
    let a = match get_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let edl: captae_core::edl::Edl = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    match ops::edit::edl_set(&r.0.core, a.id, edl) {
        Ok(e) => Json(e).into_response(),
        Err(e) => fail_clean(&r, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpanQuery {
    from: Option<f64>,
    to: Option<f64>,
}

/// 关键帧的位置：`{keys, total, from, to}`。不带范围是整条的（太多时只给前两万个），带 `from` / `to` 是这一截里的
async fn keyframes(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, q: Result<Query<SpanQuery>, axum::extract::rejection::QueryRejection>) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    let a = match media_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match ops::edit::keyframes(&r.0.core, a.id, q.from, q.to).await {
        Ok(k) => Json(k).into_response(),
        Err(e) => fail_clean(&r, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameQuery {
    /// 哪一级：相邻两张隔多少毫秒（`timeline::TIERS` 里的一个）
    tier: u64,
    /// 这一级里的第几张（第 k 张是 `(k + 0.5) × 间隔` 秒）
    idx: u64,
}

/// 时间轴的一张小图（JPEG，高 120）。手机按级和第几张要，取过的电脑上有缓存；手机这头不要了就断开这次请求
async fn frame(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, q: Result<Query<FrameQuery>, axum::extract::rejection::QueryRejection>, h: HeaderMap) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    let a = match media_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let Some(tier) = captae_core::timeline::TIERS.iter().copied().find(|t| (t * 1000.0).round() as u64 == q.tier) else { return bad(tr!("请求的格式不对")) };
    let from = q.idx as f64 * tier;
    // 这一张整个在片尾以后：没有
    if a.duration.is_none_or(|d| from >= d) {
        return not_found();
    }
    match ops::edit::frames_at(&r.0.core, a.id, Some(from), Some(from + tier), Some(1), None).await {
        Ok(p) if !p.is_empty() => send_file(&p[0], &h, false).await,
        Ok(_) => not_found(),
        Err(e) => fail_clean(&r, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WaveQuery {
    /// 要多少根（默认 150）
    n: Option<usize>,
    from: Option<f64>,
    to: Option<f64>,
}

/// 波形：`{peaks: [0..1]}`。带 `from` / `to` 是时间轴要的那一段，不带是整条的
async fn waveform(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, q: Result<Query<WaveQuery>, axum::extract::rejection::QueryRejection>) -> Response {
    let Ok(Query(q)) = q else { return bad(tr!("请求的格式不对")) };
    let a = match media_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match ops::edit::waveform(&r.0.core, a.id, q.n, q.from, q.to).await {
        Ok(p) => Json(json!({"peaks": p})).into_response(),
        Err(e) => fail_clean(&r, e),
    }
}

/// 手机发起的导出，新的在前：`[{id, assetId, title, pct, st, note, step, err, files, secs, ranges, assetIds}]`
async fn exports(State(r): St) -> Json<Value> {
    let s = &r.0;
    let list: Vec<Value> = s.export_ids().into_iter().filter_map(|(id, assets)| s.core.task(id).and_then(|t| ops::lan::export_json(&s.core, &t, assets.as_deref()))).collect();
    Json(Value::Array(list))
}

/// 按存着的剪辑方案在电脑上导出。马上回 `{task: …}`，导出在后台接着做：进度经实时事件推，做完结果留在电脑的素材库里。
/// 还没开始就做不了的（没标段、这一段不在方案里了）直接把原因回给手机
async fn export_start(State(r): St, body: Bytes) -> Response {
    let b: ExportReq = match parse(&body) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let s = r.0.clone();
    match s.core.lib.get(b.id) {
        Ok(Some(a)) if a.path.is_file() || s.core.stored(&a.path).is_some() => {}
        Ok(_) => return not_found(),
        Err(e) => return fail(e),
    }
    let task = s.core.new_task_id();
    let mut rx = s.core.subscribe();
    // 先记下再开始：任务的头几条进度也推得出去
    s.export_started(task);
    let s2 = s.clone();
    let opts = ExportOpts { lossless: b.lossless, join: b.join, only: b.only };
    let mut run = tokio::spawn(async move {
        let out = ops::edit::export_edl_as(&s2.core, task, b.id, opts).await;
        if let Ok(v) = &out {
            s2.export_done(task, v["assetIds"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default());
        }
        out.map(|_| ())
    });
    loop {
        tokio::select! {
            done = &mut run => {
                // 任务已经起来过（导出得很快，或者做到一半出了错）：照常回任务，结果在任务的状态里
                if s.core.task(task).is_some() {
                    break;
                }
                s.export_forget(task);
                return match done {
                    Ok(Err(e)) => fail_clean(&r, e),
                    _ => reply(StatusCode::BAD_REQUEST, code::FAILED, tr!("没能开始导出")),
                };
            }
            ev = rx.recv() => match ev {
                Ok(Event::Task { task: t }) if t.id == task => break,
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    if s.core.task(task).is_some() {
                        break;
                    }
                }
                Err(_) => break,
            },
        }
    }
    match s.core.task(task).and_then(|t| ops::lan::export_json(&s.core, &t, s.export_of(task).flatten().as_deref())) {
        Some(v) => Json(json!({"task": v})).into_response(),
        None => reply(StatusCode::BAD_REQUEST, code::FAILED, tr!("没能开始导出")),
    }
}

/// 取消一次导出（只认手机发起的）。写到一半的文件电脑上会删掉
async fn export_cancel(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Response {
    let id = match path_id(id) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if r.0.export_of(id).is_none() {
        return not_found();
    }
    Json(json!({"ok": r.0.core.cancel_task(id)})).into_response()
}

// ------------------------------------------------------------------ 边下边播（1.0 第 4 阶段）

/// 手机的系统播放器能不能放：`{play: direct / remux / no, reason, container, video, video_tag, pix_fmt, audio, bytes}`
async fn playable(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Response {
    let a = match media_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match ops::play::playable(&r.0.core, a.id).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => fail_clean(&r, e),
    }
}

/// 准备换好封装的那一份：`{state: ready / running, pct, bytes}`。running 时过一会儿再问
async fn prepare(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>) -> Response {
    let a = match media_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match ops::play::prepare(&r.0.core, a.id).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => fail_clean(&r, e),
    }
}

/// 换好封装的那一份（MP4），带 Range。还没准备好回「找不到」
async fn stream(State(r): St, id: Result<Path<u64>, axum::extract::rejection::PathRejection>, h: HeaderMap) -> Response {
    let a = match media_asset(&r, id) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match ops::play::stream_file(&r.0.core, a.id) {
        Ok(p) => send_file(&p, &h, false).await,
        Err(_) => not_found(),
    }
}

fn mime_of(p: &std::path::Path) -> &'static str {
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
        Some("srt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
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
fn disposition(p: &std::path::Path) -> String {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let enc: String = name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("attachment; filename*=UTF-8''{enc}")
}

async fn send_file(p: &std::path::Path, h: &HeaderMap, attach: bool) -> Response {
    let Ok(mut f) = tokio::fs::File::open(p).await else { return not_found() };
    let Ok(meta) = f.metadata().await else { return not_found() };
    let len = meta.len();
    let etag = etag_of(&meta);
    // If-Range 对不上（文件换过了）：整个重新给
    let if_range_ok = h.get(header::IF_RANGE).and_then(|v| v.to_str().ok()).is_none_or(|v| v == etag);
    let range = h.get(header::RANGE).and_then(|v| v.to_str().ok()).filter(|_| if_range_ok).and_then(|v| parse_range(v, len));
    let mut res = Response::builder()
        .header(header::CONTENT_TYPE, mime_of(p))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, etag);
    if attach {
        if let Ok(v) = HeaderValue::from_str(&disposition(p)) {
            res = res.header(header::CONTENT_DISPOSITION, v);
        }
    }
    let (status, start, n) = match range {
        None => (StatusCode::OK, 0, len),
        Some(Err(())) => {
            return (StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{len}"))], Json(json!({"error": tr!("请求的范围超出了文件大小"), "code": code::RANGE}))).into_response();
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

// ------------------------------------------------------------------ 实时事件

/// 推给手机的事件：只有任务（`job`、`job_removed`、`finished`）和素材库（`library`），设置、AI 调用、剪贴板这些不推。
/// 手机发起的导出另外推 `export`（在 `ws_loop` 里，要看是不是手机发起的）
pub(crate) fn event_json(e: &Event) -> Option<Value> {
    match e {
        Event::Job { job } => Some(json!({"type": "job", "job": job_json(job)})),
        Event::JobRemoved { id } => Some(json!({"type": "job_removed", "id": id})),
        Event::Finished { id, title, asset_id, .. } => Some(json!({"type": "finished", "id": id, "title": title, "asset_id": asset_id})),
        Event::Library => Some(json!({"type": "library"})),
        _ => None,
    }
}

async fn events(State(r): St, Extension(p): Extension<Phone>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |sock| ws_loop(sock, r.0.clone(), p))
}

fn text(v: &Value) -> Message {
    Message::Text(v.to_string().into())
}

fn close(code: u16, why: &str) -> Message {
    Message::Close(Some(CloseFrame { code, reason: why.to_string().into() }))
}

/// 一条实时事件连接：先发一份任务快照（`{"type":"jobs","jobs":[…]}`，断线重连后据此对齐），再一条条推。
/// 推得太慢落下了也发快照。这台手机被撤销、服务关掉时用 4001 / 4002 关掉
async fn ws_loop(mut ws: WebSocket, s: Arc<Shared>, p: Phone) {
    let Some(cancel) = s.cancel_token() else { return };
    let mut rx = s.core.subscribe();
    let mut extra = s.push.subscribe();
    let mut rev = s.revoked.subscribe();
    s.set_online(&p.id, 1);
    let snap = |s: &Shared| json!({"type": "jobs", "jobs": s.core.jobs().iter().map(job_json).collect::<Vec<_>>()});
    let mut ok = ws.send(text(&snap(&s))).await.is_ok();
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    ping.tick().await;
    while ok {
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = ws.send(close(proto::CLOSE_STOPPED, "stopped")).await;
                break;
            }
            c = rev.changed() => {
                if c.is_err() || !s.has_device(&p.id) {
                    let _ = ws.send(close(proto::CLOSE_REVOKED, "revoked")).await;
                    break;
                }
            }
            ev = rx.recv() => match ev {
                // 手机发起的导出：进度也推（别的后台任务不推）
                Ok(Event::Task { task }) => {
                    if let Some(v) = s.export_of(task.id).and_then(|assets| ops::lan::export_json(&s.core, &task, assets.as_deref())) {
                        ok = ws.send(text(&json!({"type": "export", "task": v}))).await.is_ok();
                    }
                }
                Ok(e) => {
                    if let Some(v) = event_json(&e) {
                        ok = ws.send(text(&v)).await.is_ok();
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => ok = ws.send(text(&snap(&s))).await.is_ok(),
                Err(_) => break,
            },
            v = extra.recv() => {
                if let Ok(v) = v {
                    ok = ws.send(text(&v)).await.is_ok();
                }
            }
            m = ws.recv() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {}
            },
            _ = ping.tick() => ok = ws.send(Message::Ping(Bytes::new())).await.is_ok(),
        }
    }
    s.set_online(&p.id, -1);
}
