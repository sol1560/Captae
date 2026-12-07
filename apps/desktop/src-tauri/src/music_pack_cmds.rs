//! 加入 Apple Music 在本机对歌词时间的组件（M3）：`music_pack_install`、`music_pack_remove`。只在 macOS 编。
//! 逻辑在核心库的 `ops::music`（`music::align` 装、删「更准的对时间」），这里只是 Tauri 命令的封装；不进 HTTP 接口（`captae-api` 的 `ELSEWHERE`：网页版没有 Apple Music）。

use super::{e, App, R};
use captae_core::ops;
use serde_json::Value;
use tauri::State;

/// 下载、安装一个组件（`key`：`align`「更准的对时间」），后台任务，进度走 task 事件（`kind = music_pack`，带 `pack`）。回 `{ key, ok, bytes }`
#[tauri::command]
pub async fn music_pack_install(app: State<'_, App>, key: String) -> R<Value> {
    ops::music::pack_install(&app.core, &key).await.map_err(e)
}

/// 删掉一个组件（环境和模型）
#[tauri::command]
pub async fn music_pack_remove(app: State<'_, App>, key: String) -> R<()> {
    ops::music::pack_remove(&app.core, &key).await.map_err(e)
}
