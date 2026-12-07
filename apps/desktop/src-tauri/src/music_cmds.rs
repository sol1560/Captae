//! M4 加的「加入 Apple Music」Tauri 命令（只在 macOS 编，别的系统不注册，界面也不出入口；work/apple-music/PLAN.md 2.9）。
//! 逻辑都在核心库 `ops::music`，这里只是封装（DESIGN 第 16 节）；界面在 `src/pages/library/MusicDialog.tsx`、`src/dialogs/SettingsMusic.tsx`。
//! 合并时注意：M2（Mac 系统接口）的说明里也要加这几条命令。两边合到一起时只留一份（以 M2 的为准），
//! 删掉这里重复的；`music_reveal` 收素材编号、错误连着原因给界面（下面的 `e`），界面照这两点写的。
//! `music_pack_install` / `music_pack_remove` 是 M3 的，不在这里。

use super::{App, R};
use captae_core::music::host::Perm;
use captae_core::music::{MusicAddOpts, MusicPrep};
use captae_core::ops;
use captae_core::tr;
use serde_json::Value;
use tauri::State;

/// 核心库的错误连着原因一起给界面（「没加进「音乐」: 「音乐」没有回应…」）；只给最外层那句看不出为什么。取消照旧是 `CANCELLED`
fn e(x: anyhow::Error) -> String {
    format!("{x:#}")
}

/// 弹窗第 1 步：认歌、找歌词、看权限和组件（核心库按素材存一天，`force` 为真时重新认）
#[tauri::command]
pub async fn music_prepare(app: State<'_, App>, id: i64, force: Option<bool>) -> R<MusicPrep> {
    ops::music::prepare(&app.core, id, force.unwrap_or(false)).await.map_err(e)
}

/// 加进「音乐」：后台任务（种类 `music`，`step` 是第几步），结果是 `MusicDone`
#[tauri::command]
pub async fn task_music_add(app: State<'_, App>, id: i64, opts: MusicAddOpts) -> R<Value> {
    ops::music::add(&app.core, id, opts).await.map_err(e)
}

/// 在「音乐」里显示这条素材加进去的那一首
#[tauri::command]
pub async fn music_reveal(app: State<'_, App>, id: i64) -> R<()> {
    ops::music::reveal(&app.core, id).await.map_err(e)
}

/// 控制「音乐」的权限（不弹系统的询问）
#[tauri::command]
pub async fn music_permission() -> R<Perm> {
    ops::music::permission().await.map_err(e)
}

/// 打开「系统设置 › 隐私与安全性 › 自动化」
#[tauri::command]
pub fn music_open_privacy() -> R<()> {
    ops::music::open_privacy().map_err(e)
}

/// 「换一张 › 从文件选…」：选一张图片当封面。选了就放行页面用 asset 协议读它（弹窗里要显示）
#[tauri::command]
pub async fn pick_image_file(handle: tauri::AppHandle) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    handle
        .dialog()
        .file()
        .set_title(tr!("选择一张图片"))
        .add_filter(tr!("图片§选图片的窗口里的文件类型"), &["jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff"])
        .pick_file(move |f| {
            let _ = tx.send(f);
        });
    let Some(f) = rx.await.map_err(|x| x.to_string())? else { return Ok(None) };
    let p = f.into_path().map_err(|x| x.to_string())?;
    crate::asset_scope::allow_file(&handle, &p);
    Ok(Some(p.display().to_string()))
}
