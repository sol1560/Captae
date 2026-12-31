//! 「每次下载都问我存到哪」（设置 › 下载）：核心库加任务时停下来发 `Event::AskDir`，这里弹系统的文件夹窗口，选好了任务才开始。
//!
//! - 一次只开一个窗口。前后脚加进来的（一次粘了几条链接、插件「全部下载」）问一次，存到同一个文件夹；窗口开着时又来的，关了再一起问。
//! - 刚加的任务，窗口里点「取消」就是不下了，和浏览器的「另存为」一样；重开以后点「选位置」的，取消了任务还留着。
//! - 下载常常是在浏览器里点的，Captae 在后面甚至藏着：先把主窗口拿到前面，文件夹窗口挂在它上面，不然会被浏览器挡住。

use std::path::PathBuf;
use std::time::Duration;

use captae_core::model::{Event, JobAction, JobId};
use captae_core::{tr, Core};
use serde_json::json;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{broadcast::error::RecvError, mpsc, Mutex};

use crate::{e, show_main, App, R};

/// 隔这么久没有新的任务进来，就当这一批加完了
const GATHER: Duration = Duration::from_millis(300);

/// 文件夹窗口开着
static OPEN: Mutex<()> = Mutex::const_new(());

pub fn start(app: &AppHandle, core: &Core) {
    let mut rx = core.subscribe();
    core.set_asks_dir(true);
    // 收事件和弹窗口分开：窗口可能开着好几分钟，这期间别的任务的进度事件会把广播队列挤满，在同一个循环里会漏掉后来的
    let (tx, mut asks) = mpsc::unbounded_channel::<(Vec<JobId>, bool)>();
    let c = core.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let ask = match rx.recv().await {
                Ok(Event::AskDir { ids, new }) => (ids, new),
                Ok(_) => continue,
                // 漏了几条事件：把还在等的都问一遍
                Err(RecvError::Lagged(_)) => (c.jobs().into_iter().filter(|j| j.ask_dir).map(|j| j.id).collect(), false),
                Err(RecvError::Closed) => break,
            };
            if tx.send(ask).is_err() {
                break;
            }
        }
    });
    let (app, core) = (app.clone(), core.clone());
    tauri::async_runtime::spawn(async move {
        while let Some(first) = asks.recv().await {
            let mut batch = vec![first];
            while let Ok(Some(x)) = tokio::time::timeout(GATHER, asks.recv()).await {
                batch.push(x);
            }
            let _open = OPEN.lock().await;
            let waiting = |new: bool| -> Vec<JobId> {
                let mut ids: Vec<JobId> = batch.iter().filter(|(_, n)| *n == new).flat_map(|(ids, _)| ids.iter().copied()).filter(|id| core.job(*id).is_some_and(|j| j.ask_dir)).collect();
                ids.sort_unstable();
                ids.dedup();
                ids
            };
            let fresh = waiting(true);
            let ids: Vec<JobId> = fresh.iter().copied().chain(waiting(false).into_iter().filter(|id| !fresh.contains(id))).collect();
            if ids.is_empty() {
                continue;
            }
            match pick(&app, &core, &ids).await {
                Ok(Some(dir)) => {
                    if let Err(err) = core.set_job_dir(&ids, &dir) {
                        tracing::warn!("没能存到选的文件夹：{err:#}");
                    }
                }
                Ok(None) => {
                    // 窗口开着时用户可能已经在列表里拿掉了几个
                    for id in fresh {
                        if core.job(id).is_some_and(|j| j.ask_dir) {
                            let _ = core.act(id, JobAction::Cancel);
                        }
                    }
                }
                // 窗口没开出来：任务停在列表里，那一行有「选位置」
                Err(err) => tracing::warn!("选文件夹的窗口没开出来：{err}"),
            }
        }
    });
}

/// 弹窗口问这几个任务存到哪，记住选的（下次从那里打开）。点了取消是 None
async fn pick(app: &AppHandle, core: &Core, ids: &[JobId]) -> R<Option<PathBuf>> {
    let title = match ids {
        [id] => match core.job(*id).filter(|j| !j.untitled) {
            Some(j) => tr!("把「{title}」存到哪个文件夹？", title = j.title),
            None => tr!("这个下载存到哪个文件夹？"),
        },
        _ => tr!("这{n}个下载存到哪个文件夹？", n = ids.len()),
    };
    // 没下过东西时「影片 › Captae」还没建：从上一层打开
    let start = ids.first().map(|id| core.ask_dir_start(*id)).unwrap_or_default();
    let start = start.ancestors().find(|p| p.is_dir()).map(PathBuf::from);
    show_main(app);
    let mut d = app.dialog().file().set_title(title);
    if let Some(w) = app.get_webview_window("main") {
        d = d.set_parent(&w);
    }
    if let Some(p) = start {
        d = d.set_directory(p);
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    d.pick_folder(move |f| {
        let _ = tx.send(f);
    });
    let Some(dir) = rx.await.map_err(e)? else { return Ok(None) };
    let dir = dir.into_path().map_err(e)?;
    let last = dir.display().to_string();
    if core.settings().ask_dir_last != last {
        core.patch_settings(&json!({"askDirLast": last})).map_err(e)?;
    }
    Ok(Some(dir))
}

/// 列表里点「选位置」（还没选存到哪的），或者失败以后点「换保存位置」（单独选过文件夹的）：只管这一个任务。
/// 点了取消、已经有一个文件夹窗口开着时返回 false，任务不变
#[tauri::command]
pub async fn choose_job_dir(app: AppHandle, st: State<'_, App>, id: JobId) -> R<bool> {
    let Ok(_open) = OPEN.try_lock() else { return Ok(false) };
    let Some(dir) = pick(&app, &st.core, &[id]).await? else { return Ok(false) };
    st.core.set_job_dir(&[id], &dir).map_err(e)?;
    Ok(true)
}
