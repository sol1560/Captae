//! 订阅页用的命令：都回订阅页要的整份（subs_list 的样子），页面拿到就换上。逻辑在核心库的 `ops::subs`，这里只是 Tauri 命令的封装。
//! 后台每 10 分钟看一遍到期的订阅（6 小时查一次），查出新的发 `subs` 事件（侧栏的数字、提示条）：
//! 那个循环在核心库的 `ops::background`，main.rs 启动时起。

use super::{e, App, R};
use captae_core::ops::subs as ops;
use serde_json::Value;
use tauri::State;

#[tauri::command]
pub fn subs_list(app: State<App>) -> R<Value> {
    ops::list(&app.core).map_err(e)
}

/// 订阅一个频道、播放列表或播客：要联网读一次列表（异步，不卡窗口）
#[tauri::command]
pub async fn sub_add(app: State<'_, App>, url: String, mode: Option<String>, fmt: Option<String>) -> R<Value> {
    ops::add(&app.core, &url, mode.as_deref(), fmt.as_deref()).await.map_err(e)
}

#[tauri::command]
pub fn sub_update(app: State<App>, id: i64, mode: Option<String>, fmt: Option<String>) -> R<Value> {
    ops::update(&app.core, id, mode.as_deref(), fmt.as_deref()).map_err(e)
}

#[tauri::command]
pub fn sub_remove(app: State<App>, id: i64) -> R<Value> {
    ops::remove(&app.core, id).map_err(e)
}

/// 「现在查一遍」：全部订阅都查（一个一个来）。只提醒的查出新的照样发事件弹提示条；
/// 回复里多一个 `checked`（查了几个、几个新的、几个没查成），页面据此说一句
#[tauri::command]
pub async fn sub_check(app: State<'_, App>, id: Option<i64>) -> R<Value> {
    ops::check(&app.core, id).await.map_err(e)
}

/// 订阅页上对一条做的事：download / skip / new
#[tauri::command]
pub fn sub_item(app: State<App>, id: i64, act: String) -> R<Value> {
    ops::item(&app.core, id, &act).map_err(e)
}
