//! 搜画面的三条命令（1.0 第 2 阶段 C 块）。逻辑在核心库的 `ops::vision`（HTTP 接口也用它），这里只是 Tauri 命令的封装，
//! 外加桌面端自己的一步：放行页面用 asset 协议读搜到的素材（点一张小图要从那一秒播）。小图在缩略图目录里，启动时已经放行。

use super::{e, App, R};
use captae_core::ops;
use captae_core::vision::{Found, Status};
use tauri::State;

/// 搜索结果里「画面相近的」那一组：按一句话查画面，按素材分组
#[tauri::command]
pub async fn library_frames_search(handle: tauri::AppHandle, app: State<'_, App>, q: String, kind: Option<String>, per: Option<usize>) -> R<Found> {
    let r = ops::vision::frames_search(&app.core, &q, kind, per).await.map_err(e)?;
    crate::asset_scope::allow_assets(&handle, r.groups.iter().map(|g| &g.asset));
    Ok(r)
}

/// 搜画面的状态（设置里的「搜索」一组）
#[tauri::command]
pub async fn frame_index_status(app: State<'_, App>) -> R<Status> {
    Ok(ops::vision::status(&app.core))
}

/// 开关和几个动作：enable / pause（带 on）、download、cancel、delete、rebuild
#[tauri::command]
pub async fn frame_index_set(app: State<'_, App>, action: String, on: Option<bool>) -> R<Status> {
    ops::vision::set(&app.core, &action, on).map_err(e)
}
