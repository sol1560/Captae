//! Captae 的后端接口：在核心库上面只写一份 HTTP + WebSocket 接口，三个入口共用。
//!
//! | 入口 | 谁用 | 怎么进来 |
//! |---|---|---|
//! | [`Entry::Desktop`] | 桌面端自己的界面 | 进程内（界面照旧走 Tauri 的 `invoke`，两边调的是核心库里同一批函数 `captae_core::ops`） |
//! | [`Entry::Lan`] | 局域网里配对过的手机、平板 | `captae-remote`（它有自己的协议 `/v1/*`，不走这里的路由，共用的是 `captae_core::ops`） |
//! | [`Entry::Web`] | 公网上登录过的主人：网页版、不在家时的手机 | 以后的 `captae-server`（第 3 阶段）把 [`router`] 挂到自己的路由里 |
//!
//! 这个 crate 只是库，不含 `main`，**不管认证**：调用方先认好人（会话、设备令牌），再用对应的入口建路由。
//! 不同入口各建一个 [`Api`]，各挂在各自认过人的那一段路由下面。
//!
//! ## 接口
//!
//! - `POST /api/<命令名>`：请求体是参数对象（JSON），和 Tauri `invoke` 的参数一样（键名照界面传的写法：`id`、`assetId`……）；
//!   没有参数时请求体可以是空的。成功回 200 和返回值（JSON，没有返回值的是 `null`）。
//!   失败回一句话的 JSON 字符串（界面现有的 `errText(e)` 不用改），状态码和 `X-Captae-Code` 头说明是哪一种：
//!   `403 NOT_ALLOWED`（这个入口不能调这条命令，或者表里根本没有）、`400 BAD_REQUEST`（参数不对）、`400 FAILED`（命令本身失败）。
//! - `GET /events`：WebSocket，原样转核心库的 `Event`（`{"type": "job", …}`，和桌面端的 `captae://event` 一样）。另外两种不是核心库发的：
//!   `{"type": "preset_step", "task", "step"}`（预设试运行的一步）、`{"type": "import", "done", "total"}`（放进素材库的进度，桌面端是 `captae://import`）。
//!   推得太慢落下了发 `{"type": "resync"}`，页面重新调一次 `boot` 对齐。
//! - `GET /files?p=<路径>[&dl=1]`：按路径取文件，带 `Range` / `If-Range`（播放、拖进度条、断点续传）。只给保存位置和缩略图目录下面的，
//!   解开符号链接后再判断；数据目录里的素材库、设置、队列这些一律不给。`dl=1` 时按「下载到这台设备」给（`Content-Disposition: attachment`）。
//!   不给的和不存在的都回 404，不透露服务器上有什么。
//!
//! ## 哪个入口能调哪条命令
//!
//! 见 [`table`]：[`COMMANDS`] 里登记了 68 条命令各自的入口，没登记的一律 403。桌面端另外 55 条命令（窗口、访达、剪贴板、登录窗口、
//! 应用内更新、本机 MCP 配置这些）不在表里，[`ELSEWHERE`] 记着它们在网页版里各自换成什么。
//! `Lan` 入口不能连 `/events`、不能取 `/files`（[`table::full_access`]）。
//!
//! 除了「能不能调」，有几条命令按入口多管一层参数（`guard.rs`）：
//! - `Lan` 的 `add_job` 只认链接、清晰度、格式、只要声音、预设名（和 `captae-remote` 一样，带了别的字段整个拒掉），来源记成 `remote:<手机名>`；
//!   `Lan` 拿到的任务和素材里没有电脑上的路径。
//! - `Web` 的 `add_job` 不许带保存位置和原始参数；`set_settings` 不许改保存位置；`library_import` 只认保存位置下面的文件
//!   （网页版放文件进来是上传，第 3 阶段做）。
//!
//! ## 加一条命令
//!
//! 1. 逻辑写进 `captae_core::ops`（不依赖 Tauri、不依赖 `desktop` 特性）。
//! 2. 在 [`table::COMMANDS`] 里登记命令名和能调它的入口。
//! 3. 在 `cmds.rs` 的 `run` 里接上：取参数、调 `ops`。
//! 4. 桌面端加同名的 Tauri 命令（一两行，调同一个 `ops` 函数），登记进 `main.rs` 的 `invoke_handler`。
//! 5. 在 `tests.rs` 里至少调一次。

mod cmds;
mod events;
mod files;
mod guard;
pub mod table;
#[cfg(test)]
mod tests;

pub use guard::keep_proxy_password;
pub use table::{allowed, Cmd, Entry, COMMANDS, ELSEWHERE};

use axum::body::Bytes;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use captae_core::ops::login::LoginJar;
use captae_core::{tr, Core};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::broadcast;

/// 一个入口的接口。便宜，可以随便 clone
#[derive(Clone)]
pub struct Api(Arc<Inner>);

struct Inner {
    core: Core,
    entry: Entry,
    /// 登录状态的存储（「已登录的网站」用）。没有时列表照样列、退出只是让 Captae 忘掉
    jar: Option<Arc<dyn LoginJar>>,
    /// `boot` 回的 `mcpCommand`（AI 助手页显示的那条命令）
    mcp_command: String,
    /// 不是核心库发的事件（预设试运行的每一步、放进素材库的进度），和核心库的事件一起从 `/events` 推出去
    extra: broadcast::Sender<Value>,
}

/// 调这条命令的是谁（调用方的认证中间件放进请求的 extensions 里）。`Lan` 入口加任务时把来源记成 `remote:<name>`，桌面端写「来自 iPhone」
#[derive(Debug, Clone)]
pub struct Caller {
    pub name: String,
}

/// 命令没做成的三种情况
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fail {
    /// 这个入口不能调这条命令，或者表里根本没有（HTTP 403）
    NotAllowed(String),
    /// 参数不对（HTTP 400）
    BadRequest(String),
    /// 命令本身失败（HTTP 400）。里面是给人看的一句话，和 Tauri 命令 reject 的那句一样
    Failed(String),
}

impl Fail {
    /// 给人看的那句话
    pub fn message(&self) -> &str {
        match self {
            Fail::NotAllowed(m) | Fail::BadRequest(m) | Fail::Failed(m) => m,
        }
    }

    /// `X-Captae-Code` 头里的代码
    pub fn code(&self) -> &'static str {
        match self {
            Fail::NotAllowed(_) => "NOT_ALLOWED",
            Fail::BadRequest(_) => "BAD_REQUEST",
            Fail::Failed(_) => "FAILED",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Fail::NotAllowed(_) => StatusCode::FORBIDDEN,
            Fail::BadRequest(_) | Fail::Failed(_) => StatusCode::BAD_REQUEST,
        }
    }

    fn not_allowed(cmd: &str) -> Fail {
        // 命令名是请求里来的：只留前 64 个字符
        let cmd: String = cmd.chars().take(64).collect();
        Fail::NotAllowed(tr!("{cmd} 不允许在这里调用", cmd = cmd))
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl From<anyhow::Error> for Fail {
    fn from(e: anyhow::Error) -> Fail {
        Fail::Failed(e.to_string())
    }
}

impl From<serde_json::Error> for Fail {
    fn from(e: serde_json::Error) -> Fail {
        Fail::Failed(e.to_string())
    }
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let mut r = (self.status(), Json(Value::String(self.message().to_string()))).into_response();
        r.headers_mut().insert("x-captae-code", HeaderValue::from_static(self.code()));
        r
    }
}

impl Api {
    pub fn new(core: Core, entry: Entry) -> Api {
        let (extra, _) = broadcast::channel(256);
        Api(Arc::new(Inner { core, entry, jar: None, mcp_command: "captae".into(), extra }))
    }

    /// 接上登录状态的存储（「已登录的网站」列出来、退出时用）
    pub fn with_login_jar(self, jar: Arc<dyn LoginJar>) -> Api {
        self.rebuild(|i| i.jar = Some(jar))
    }

    /// `boot` 回的 `mcpCommand`。不设是 `captae`
    pub fn with_mcp_command(self, cmd: impl Into<String>) -> Api {
        let cmd = cmd.into();
        self.rebuild(|i| i.mcp_command = cmd)
    }

    fn rebuild(self, f: impl FnOnce(&mut Inner)) -> Api {
        let i = &self.0;
        let mut n = Inner { core: i.core.clone(), entry: i.entry, jar: i.jar.clone(), mcp_command: i.mcp_command.clone(), extra: i.extra.clone() };
        f(&mut n);
        Api(Arc::new(n))
    }

    pub fn core(&self) -> &Core {
        &self.0.core
    }

    pub fn entry(&self) -> Entry {
        self.0.entry
    }

    /// 调一条命令（进程内直接调；HTTP 的 `POST /api/<命令名>` 也是它）。`args` 是参数对象，`caller` 是调用的那台设备（没有就是 None）
    pub async fn call(&self, cmd: &str, args: Value, caller: Option<&Caller>) -> Result<Value, Fail> {
        self.permit(cmd)?;
        let args = guard::check(self, cmd, args, caller)?;
        let out = cmds::run(self, cmd, &cmds::Args(args)).await?;
        Ok(guard::shape(self, cmd, out))
    }

    /// 这个入口能不能调这条命令（查权限表）；不能就记一行日志、回 403 的那句话
    fn permit(&self, cmd: &str) -> Result<(), Fail> {
        if table::allowed(self.0.entry, cmd) {
            return Ok(());
        }
        tracing::warn!("拒绝了 {} 入口调用 {}", self.0.entry.name(), cmd.chars().take(64).collect::<String>());
        Err(Fail::not_allowed(cmd))
    }

    /// 这个入口的路由：`POST /api/{cmd}`、`GET /events`、`GET /files`。认证、静态文件、别的路径由调用方自己加
    pub fn router(&self) -> Router {
        Router::new().route("/api/{cmd}", post(api)).route("/events", get(events::serve)).route("/files", get(files::serve)).with_state(self.clone())
    }

    /// 只有事件和文件两条路由（`GET /events`、`GET /files`）：调用方自己接 `POST /api/{cmd}` 时用
    /// （服务器程序在前面先查自己的命令，没有再交给 [`Api::call`]）
    pub fn media_router(&self) -> Router {
        Router::new().route("/events", get(events::serve)).route("/files", get(files::serve)).with_state(self.clone())
    }

    /// 推一条不是核心库发的事件给连着 `/events` 的页面（服务器程序也用：手机配对了、连上了，「设置 › 手机」跟着变）
    pub fn push(&self, v: Value) {
        let _ = self.0.extra.send(v);
    }
}

/// `Api::new(core, entry).router()`
pub fn router(core: Core, entry: Entry) -> Router {
    Api::new(core, entry).router()
}

/// `POST /api/<命令名>`。命令在另一个任务里跑：请求断了（页面关掉、超时）也跑完，和 Tauri 的 invoke 一样，
/// 不会留下一个做了一半、状态停在「进行中」的后台任务
async fn api(State(api): State<Api>, Path(cmd): Path<String>, caller: Option<Extension<Caller>>, body: Bytes) -> Response {
    // 先看能不能调，再看请求体：不能调的命令不管带了什么都是 403
    if let Err(f) = api.permit(&cmd) {
        return f.into_response();
    }
    let args: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => {
                tracing::debug!("{cmd} 的请求体不是 JSON：{e}");
                return Fail::BadRequest(tr!("请求的格式不对")).into_response();
            }
        }
    };
    let caller = caller.map(|c| c.0);
    let done = tokio::spawn(async move { api.call(&cmd, args, caller.as_ref()).await }).await;
    match done {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(f)) => f.into_response(),
        Err(e) => {
            tracing::error!("命令的任务没跑完：{e}");
            Fail::Failed(e.to_string()).into_response()
        }
    }
}
