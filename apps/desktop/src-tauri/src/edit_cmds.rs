//! 简单剪辑（1.0 第 2 阶段）的命令：读写剪辑方案、按方案导出，时间轴要的关键帧和小图。
//! 逻辑都在核心库的 `ops::edit`（HTTP 接口也用它），这里只是 Tauri 命令的封装。波形还是 `library_cmds::library_waveform`，多了 `from` / `to`。

use super::{e, App, R};
use captae_core::edl::Edl;
use captae_core::edl_export::ExportOpts;
use captae_core::ops;
use serde_json::Value;
use std::path::PathBuf;
use tauri::State;

/// 这条素材的剪辑方案（留下哪几段）；没存过回默认的
#[tauri::command]
pub async fn edl_get(app: State<'_, App>, id: i64) -> R<Edl> {
    ops::edit::edl_get(&app.core, id).map_err(e)
}

/// 存剪辑方案（先校验），回存下的那一份
#[tauri::command]
pub async fn edl_set(app: State<'_, App>, id: i64, edl: Edl) -> R<Edl> {
    ops::edit::edl_set(&app.core, id, edl).map_err(e)
}

/// 按存着的剪辑方案导出：后台任务（kind = export，能用 task_cancel 取消），结果放进素材库、挂在原素材下面
#[tauri::command]
pub async fn task_export_edl(app: State<'_, App>, id: i64, opts: Option<ExportOpts>) -> R<Value> {
    ops::edit::export_edl(&app.core, id, opts.unwrap_or_default()).await.map_err(e)
}

/// 关键帧的位置（秒）：不带范围是整条的，带 from / to 是那一截里的
#[tauri::command]
pub async fn library_keyframes(app: State<'_, App>, id: i64, from: Option<f64>, to: Option<f64>) -> R<ops::edit::Keyframes> {
    ops::edit::keyframes(&app.core, id, from, to).await.map_err(e)
}

/// 时间轴的胶片条：from–to 这一段里均匀的 n 张小图。同一个 lane 来了新的请求，上一次里还没取的不再取
#[tauri::command]
pub async fn library_frames_at(app: State<'_, App>, id: i64, from: Option<f64>, to: Option<f64>, n: Option<usize>, lane: Option<String>) -> R<Vec<PathBuf>> {
    ops::edit::frames_at(&app.core, id, from, to, n, lane).await.map_err(e)
}
