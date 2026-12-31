//! 素材库页面用的命令：单条素材、移除 / 删到废纸篓、发给 AI、胶片条、波形、
//! 网站字幕列表、选声音文件、拼接。
//! 不碰窗口、访达、剪贴板的那些，逻辑在核心库的 `ops::library` / `ops::tasks`（HTTP 接口也用它们），这里只是 Tauri 命令的封装，
//! 外加桌面端自己的一步：放行页面用 asset 协议读这些素材的文件（asset_scope.rs）。

use super::{e, App, R};
use captae_core::library::Asset;
use captae_core::ops;
use captae_core::tr;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::State;

/// 打开 `#asset=<id>` 时，这条素材可能不在已经加载的那一页里
#[tauri::command]
pub fn library_get(handle: tauri::AppHandle, app: State<App>, id: i64) -> R<Option<Asset>> {
    let a = app.core.lib.get(id).map_err(e)?;
    // 打开某一条素材：它所在的文件夹放行（预览播放）
    crate::asset_scope::allow_assets(&handle, a.iter());
    Ok(a)
}

/// 搜台词（素材库搜索时网格上面的「字幕里说到的」）：哪些素材的哪几句里有这几个字，每个素材前 per 句。
/// 这些素材所在的文件夹放行（封面、点了从那一秒播）。异步命令：不在主线程上查库
#[tauri::command]
pub async fn library_cues_search(handle: tauri::AppHandle, app: State<'_, App>, q: String, per: Option<usize>, kind: Option<String>) -> R<Value> {
    let r = ops::library::cues_search(&app.core, &q, per, kind).map_err(e)?;
    crate::asset_scope::allow_assets(&handle, r.groups.iter().map(|g| &g.asset));
    Ok(json!(r))
}

/// 某条素材的逐句字幕（lang 不给时取原文那一份）：{lang, langs, cues}
#[tauri::command]
pub async fn library_cues(app: State<'_, App>, id: i64, lang: Option<String>) -> R<Value> {
    ops::library::cues(&app.core, id, lang.as_deref()).map_err(e)
}

/// 剪出这一句 / 几句拼成一段（captae_core::subtitle::cut_lines）：进度挂在第一句的素材上，结果放进素材库、挂在它下面
#[tauri::command]
pub async fn task_cut_lines(app: State<'_, App>, lines: Vec<captae_core::subtitle::LineCut>) -> R<Value> {
    ops::tasks::cut_lines(&app.core, lines).await.map_err(e)
}

/// 把拖进窗口的文件、文件夹放进素材库（Core::import_paths）：文件留在原来的位置，只放行这些文件本身。
/// 放的过程发 `import` 事件（第几个 / 一共几个），界面的提示条跟着走
#[tauri::command]
pub async fn library_import(handle: tauri::AppHandle, app: State<'_, App>, paths: Vec<PathBuf>) -> R<Value> {
    let h2 = handle.clone();
    let r = ops::library::import(
        &app.core,
        &paths,
        |k, n| {
            use tauri::Emitter;
            let _ = handle.emit("captae://import", ops::library::import_progress(k, n));
        },
        |assets| crate::asset_scope::allow_assets(&h2, assets),
    )
    .await
    .map_err(e)?;
    Ok(json!(r))
}

/// 素材库的「复制文件」：把这些素材的文件本身放进剪贴板（文件不在了的跳过）。
/// 异步命令、放到别的线程上做：读素材库、开剪贴板（Windows 上剪贴板被占着时会重试）都不卡窗口
#[tauri::command]
pub async fn copy_files(app: State<'_, App>, ids: Vec<i64>) -> R<usize> {
    let core = app.core.clone();
    tokio::task::spawn_blocking(move || {
        let paths: Vec<PathBuf> = ids.iter().filter_map(|id| core.lib.get(*id).ok().flatten()).filter(|a| a.exists).map(|a| a.path).collect();
        if paths.is_empty() {
            return Err(tr!("文件已经不在了"));
        }
        captae_core::share::copy_files(&paths).map_err(e)?;
        Ok(paths.len())
    })
    .await
    .map_err(e)?
}

/// 下载页输入框：这个链接素材库里有没有（「素材库里已有 · 打开」）。和插件的「下载过了」同一套规则（native_host::check）：
/// 录直播、只下一段、存的网页和整站不算；只查库、不联网
/// 异步命令：Tauri 的同步命令在主线程上跑，素材库被别的写入占着锁时会卡住窗口（输入框每停 300ms 就问一次）
#[tauri::command]
pub async fn library_find_url(app: State<'_, App>, url: String) -> R<Option<serde_json::Value>> {
    ops::library::find_url(&app.core, &url).map_err(e)
}

/// 只从素材库里去掉记录，不碰文件（文件已经不在了时用）
#[tauri::command]
pub fn library_remove(app: State<App>, id: i64) -> R<()> {
    ops::library::remove(&app.core, id).map_err(e)
}

/// 把文件已经不在了的一批从素材库里去掉，不碰文件；文件又回来了的留着。回 `{done, back, failed}`
#[tauri::command]
pub async fn library_remove_missing(app: State<'_, App>, ids: Vec<i64>) -> R<ops::library::RemovedMissing> {
    let core = app.core.clone();
    tokio::task::spawn_blocking(move || ops::library::remove_missing(&core, &ids)).await.map_err(e)
}

/// 把文件移到废纸篓，再从素材库里去掉
#[tauri::command]
pub async fn library_trash(app: State<'_, App>, id: i64) -> R<()> {
    let a: Asset = ops::asset(&app.core, id).map_err(e)?;
    if a.path.exists() {
        let p = a.path.clone();
        tokio::task::spawn_blocking(move || move_to_trash(&p)).await.map_err(e)?.map_err(trash_error)?;
    }
    app.core.lib.remove(id).map_err(e)?;
    ops::library::drop_thumb(&app.core, &a);
    app.core.emit_library();
    Ok(())
}

/// 多选以后一起移到废纸篓（GitHub issue #21）：一条一条移，移成的从素材库里去掉，移不成的留着、说清是哪几条和原因。
/// 回 `{done: [id], failed: [{id, err}]}`。
///
/// 为什么不让界面循环调 `library_trash`：几百条时那样是几百次来回、几百个 library 事件（界面每收到一个就重读一遍网格），
/// 窗口在中途关了还会只删到一半。这里一次交给后台线程做完（移废纸篓、写库都不在主线程上），最后只发一个 library 事件；
/// 界面发出这一条命令以后就算窗口关了，这一批也照样做完。
/// 已经不在素材库里的（别处刚删掉）算移成了：用户要的结果就是它不在了。
#[tauri::command]
pub async fn library_trash_many(app: State<'_, App>, ids: Vec<i64>) -> R<Value> {
    let core = app.core.clone();
    let (done, failed) = tokio::task::spawn_blocking(move || {
        let mut done: Vec<i64> = Vec::with_capacity(ids.len());
        let mut failed: Vec<Value> = vec![];
        for id in ids {
            let a = match core.lib.get(id) {
                Ok(Some(a)) => a,
                Ok(None) => {
                    done.push(id);
                    continue;
                }
                Err(x) => {
                    failed.push(json!({"id": id, "err": e(x)}));
                    continue;
                }
            };
            // 文件已经不在了的（素材库里标着「文件不在了」）：和单条一样，只去掉记录
            if a.path.exists() {
                if let Err(x) = move_to_trash(&a.path) {
                    failed.push(json!({"id": id, "err": trash_error(x)}));
                    continue;
                }
            }
            match core.lib.remove(id) {
                Ok(()) => {
                    ops::library::drop_thumb(&core, &a);
                    done.push(id);
                }
                // 文件已经进了废纸篓、记录没去掉：下次打开素材库时它会标成「文件不在了」，这里照实说没做完
                Err(x) => failed.push(json!({"id": id, "err": e(x)})),
            }
        }
        if !done.is_empty() {
            core.emit_library();
        }
        // 日志里只有条数（错误原文里有文件路径，界面上会给人看，这里不重复）
        tracing::info!("多选移到废纸篓：移成 {} 条，没移成 {} 条", done.len(), failed.len());
        (done, failed)
    })
    .await
    .map_err(e)?;
    Ok(json!({"done": done, "failed": failed}))
}

/// 移不进去时给人看的话：系统里那个地方的叫法按系统换（macOS 废纸篓，Windows、Linux 回收站——GNOME、KDE 的中文界面都叫回收站）。
/// Linux 上外置盘、网络盘、只读的位置常常没有回收站（规范要求在那个盘的根目录建 .Trash-<uid>，建不了就移不进去），多说一句怎么办
pub(crate) fn trash_error(x: trash::Error) -> String {
    if cfg!(target_os = "macos") {
        tr!("没能移到废纸篓：{err}", err = x)
    } else if cfg!(windows) {
        tr!("没能移到回收站：{err}", err = x)
    } else {
        tr!("没能移到回收站：{err}。外置盘、网络盘上可能没有回收站，可以在文件管理器里直接删除", err = x)
    }
}

pub(crate) fn move_to_trash(p: &Path) -> Result<(), trash::Error> {
    #[cfg(target_os = "macos")]
    {
        // 默认的 Finder 方式会弹「要控制访达」的权限请求，这里直接用 NSFileManager
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut ctx = trash::TrashContext::default();
        ctx.set_delete_method(DeleteMethod::NsFileManager);
        ctx.delete(p)
    }
    #[cfg(not(target_os = "macos"))]
    {
        trash::delete(p)
    }
}

/// 发给 AI：整理文字稿和关键帧，放进剪贴板。作为后台任务跑，界面按 assetId 收进度。
/// 复刻的整站里 AI 写的工程（插件的「用 AI 复刻成可改的工程」写进 project/）：有就返回文件夹
#[tauri::command]
pub fn site_project_dir(app: State<App>, id: i64) -> R<Option<String>> {
    Ok(app.core.site_project_dir(id).map_err(e)?.map(|p| p.display().to_string()))
}

/// 复刻的整站里第一页的定格版（原网站的代码回放不了时看它）：真有这个文件才返回路径，没存成是 None（详情里就不出这个按钮）
#[tauri::command]
pub fn site_snapshot(app: State<App>, id: i64) -> R<Option<String>> {
    Ok(ops::library::site_snapshot(&app.core, id).map_err(e)?.map(|p| p.display().to_string()))
}

/// 预览 AI 写的工程：经回放服务打开（入口地址先换访问令牌的 cookie，再跳到 /__captae/project/），用默认浏览器
#[tauri::command]
pub async fn site_open_project(app: State<'_, App>, id: i64) -> R<String> {
    let o = app.core.serve_site(id).await.map_err(e)?;
    let u = o.url("/__captae/project/");
    tauri_plugin_opener::open_url(u.clone(), None::<&str>).map_err(e)?;
    Ok(u)
}

/// 打开复刻的整站：起回放服务（captae_core::site），用默认浏览器打开第一页（入口地址带访问令牌），返回地址
#[tauri::command]
pub async fn site_open(app: State<'_, App>, id: i64) -> R<String> {
    let url = app.core.open_site(id).await.map_err(e)?;
    tauri_plugin_opener::open_url(url.clone(), None::<&str>).map_err(e)?;
    Ok(url)
}

#[tauri::command]
pub async fn library_share(app: State<'_, App>, id: i64) -> R<Value> {
    let core = app.core.clone();
    let (a, _) = ops::asset_path(&core, id).map_err(e)?;
    let c2 = core.clone();
    // 任务标题先单独算好：tr! 的参数是借用（&dyn Display，不能跨线程），不能一直留到下面的 .await
    let title = tr!("把「{title}」发给 AI", title = a.title);
    let r = core
        .run_task("share", title, Some(id), |rep| async move {
            let o = captae_core::share::ShareOpts { asset_id: Some(id), copy: true, ..Default::default() };
            let b = captae_core::share::share(&c2, o, |p, _| rep.pct(p)).await?;
            Ok(json!({"copied": b.copied, "dir": b.dir, "frames": b.frames.len(), "transcript": b.transcript_source}))
        })
        .await
        .map_err(e)?;
    if r["copied"] != json!(true) {
        return Err(tr!("整理好了，但没能放进剪贴板"));
    }
    Ok(r)
}

/// 剪辑面板的胶片条：均匀取几帧小图，缓存在缩略图目录里。
#[tauri::command]
pub async fn library_frames(app: State<'_, App>, id: i64, n: Option<usize>) -> R<Vec<PathBuf>> {
    ops::library::frames(&app.core, id, n).await.map_err(e)
}

/// 声音波形：`n` 个 0..1 的峰值，缓存成 JSON。带了 `from` / `to`（时间轴放大以后）是那一段的，从整条存下来的峰值里取
#[tauri::command]
pub async fn library_waveform(app: State<'_, App>, id: i64, n: Option<usize>, from: Option<f64>, to: Option<f64>) -> R<Vec<f32>> {
    ops::edit::waveform(&app.core, id, n, from, to).await.map_err(e)
}

/// 字幕面板要知道的：网站上有哪些字幕（按素材缓存）、文件有没有声音、
/// 本地识别和烧录能不能用。
#[tauri::command]
pub async fn subtitle_tracks(app: State<'_, App>, id: i64, refresh: Option<bool>) -> R<Value> {
    ops::library::subtitle_tracks(&app.core, id, refresh.unwrap_or(false)).await.map_err(e)
}

/// 「换一段声音」：从电脑里选一个声音文件（视频文件也行，用它的声音）
#[tauri::command]
pub async fn pick_audio_file(app: tauri::AppHandle) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(tr!("选择一段声音"))
        .add_filter(tr!("声音§选声音文件的窗口里的文件类型"), &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "aiff", "aif", "caf", "mp4", "mov", "m4v", "webm", "mkv"])
        .pick_file(move |f| {
            let _ = tx.send(f);
        });
    let Some(f) = rx.await.map_err(e)? else { return Ok(None) };
    Ok(Some(f.into_path().map_err(e)?.display().to_string()))
}

/// 拼接：按 ids 的顺序，结果放在第一段旁边并加入素材库。
#[tauri::command]
pub async fn task_concat(app: State<'_, App>, ids: Vec<i64>) -> R<Value> {
    ops::tasks::concat(&app.core, ids).await.map_err(e)
}
