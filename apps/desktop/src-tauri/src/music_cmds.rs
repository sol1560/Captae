//! 加入 Apple Music 的 Tauri 命令（M2）。只在 macOS 编、只在 macOS 注册（main.rs 的 `generate_handler!` 里带 `#[cfg]`），别的系统界面也不出入口。
//! 逻辑在核心库的 `ops::music`，这里只是封装（docs/DESIGN.md 第 16 节）；系统接口（ShazamKit、Apple 事件）在 music_mac.rs。
//! 都登记在 `captae-api` 的 `ELSEWHERE`：网页版没有 Apple Music。字段形状见维护者本机 `work/apple-music/design/NOTES.md` 第 5 节。

use super::{e, App, R};
use captae_core::music::host::Perm;
use captae_core::music::{MusicAddOpts, MusicPrep};
use captae_core::ops;
use captae_core::tr;
use serde_json::Value;
use tauri::State;

/// 弹窗第一步：认歌、找歌词（`force` 为真时不用存下的、重新认）
#[tauri::command]
pub async fn music_prepare(handle: tauri::AppHandle, app: State<'_, App>, id: i64, force: Option<bool>) -> R<MusicPrep> {
    let p = ops::music::prepare(&app.core, id, force.unwrap_or(false)).await.map_err(e)?;
    // 本机的封面（视频画面、自己选的图片）放行给页面用 asset 协议读
    for c in &p.covers {
        if !c.src.starts_with("http://") && !c.src.starts_with("https://") {
            crate::asset_scope::allow_file(&handle, std::path::Path::new(&c.src));
        }
    }
    Ok(p)
}

/// 加入 Apple Music：后台任务（种类 `music`），进度走 task 事件，结果是 `MusicDone`
#[tauri::command]
pub async fn task_music_add(app: State<'_, App>, id: i64, opts: MusicAddOpts) -> R<Value> {
    ops::music::add(&app.core, id, opts).await.map_err(e)
}

/// 在「音乐」里显示这条素材加进去的那一首
#[tauri::command]
pub async fn music_reveal(app: State<'_, App>, id: i64) -> R<()> {
    ops::music::reveal(&app.core, id).await.map_err(e)
}

/// 控制「音乐」的权限：yes / ask / no（不弹窗）
#[tauri::command]
pub async fn music_permission() -> R<Perm> {
    ops::music::permission().await.map_err(e)
}

/// 打开「系统设置 › 隐私与安全性 › 自动化」
#[tauri::command]
pub async fn music_open_privacy() -> R<()> {
    // 里面要等 `open` 这个子进程退出：放到阻塞线程上（不写 async 的命令是在主线程上跑的，系统设置冷启动慢的时候窗口会跟着卡住）
    tokio::task::spawn_blocking(ops::music::open_privacy).await.map_err(e)?.map_err(e)
}

/// 「换一张 › 从文件选…」：从电脑里选一张图片当封面，回路径（取消了回 null）。选的图片放行给页面显示。
/// 只列 ffmpeg 读得了的格式（封面由附带的 ffmpeg 裁成正方形，`music::media::cover`）；HEIC 它读不稳，不列
#[tauri::command]
pub async fn pick_image_file(handle: tauri::AppHandle) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    handle
        .dialog()
        .file()
        .set_title(tr!("选择一张图片"))
        .add_filter(tr!("图片§选图片文件的窗口里的文件类型"), &["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff"])
        .pick_file(move |f| {
            let _ = tx.send(f);
        });
    let Some(f) = rx.await.map_err(e)? else { return Ok(None) };
    let p = f.into_path().map_err(e)?;
    crate::asset_scope::allow_file(&handle, &p);
    Ok(Some(p.display().to_string()))
}
