//! 加入 Apple Music 的几条命令（`music_prepare`、`task_music_add`、`music_reveal`、`music_permission`、`music_open_privacy`，
//! M3 加的 `music_pack_install`、`music_pack_remove`）。
//! 做法在 [`crate::music`]。只有 Mac 版能用：别的系统直接报错；Mac 上要有桌面端登记的 [`MusicHost`]（命令行、MCP 在桌面端没开时没有它）。

use crate::music::host::{self, MusicHost, Perm};
use crate::music::{self, MusicAddOpts, MusicPrep};
use crate::{tr, Core};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::Arc;

/// 这台机器能不能加进「音乐」：不是 Mac 报「只有 Mac 版能用」，Mac 上没有桌面端（命令行、MCP 自己跑的时候）报「打开 Captae 再试」
pub fn host() -> Result<Arc<dyn MusicHost>> {
    if !cfg!(target_os = "macos") {
        return Err(anyhow!(tr!("加入 Apple Music 只有 Mac 版能用")));
    }
    host::host().ok_or_else(|| anyhow!(tr!("加入 Apple Music 要在 Captae 里做：打开 Captae 再试")))
}

/// `music_prepare`：认歌、找歌词，给弹窗看。`force` 为真时不用存下的、重新认
pub async fn prepare(core: &Core, id: i64, force: bool) -> Result<MusicPrep> {
    let h = host()?;
    let p = music::prepare(core, Some(&h), id, force).await?;
    Ok(music::view(core, Some(&h), id, &p).await)
}

/// `task_music_add`：后台任务，进度走 task 事件（种类 `music`，`step` 是第几步）
pub async fn add(core: &Core, id: i64, opts: MusicAddOpts) -> Result<Value> {
    let h = host()?;
    let a = super::asset(core, id)?;
    let c2 = core.clone();
    let title = tr!("把「{title}」加入 Apple Music", title = a.title);
    core.run_task("music", title, Some(id), |rep| async move {
        let done = music::add(&c2, &h, id, opts, &rep).await?;
        Ok(json!(done))
    })
    .await
}

/// `music_reveal`：在「音乐」里显示加进去的那一首
pub async fn reveal(core: &Core, id: i64) -> Result<()> {
    let h = host()?;
    let rec = music::added(core, Some(&h), id).await.ok_or_else(|| anyhow!(tr!("这条还没加进「音乐」")))?;
    let pid = rec.persistent_id.ok_or_else(|| anyhow!(tr!("这首是放进「自动添加到音乐」文件夹的，在「音乐」里按歌名找")))?;
    h.reveal(pid).await
}

/// `music_permission`：控制「音乐」的权限（yes / ask / no）
pub async fn permission() -> Result<Perm> {
    Ok(host()?.permission().await)
}

/// `music_open_privacy`：打开「系统设置 › 隐私与安全性 › 自动化」
pub fn open_privacy() -> Result<()> {
    host()?.open_privacy()
}

// ---- M3：在本机对歌词时间的组件

/// 认得的组件：`align`「更准的对时间」（人声分离 + 精确对齐）。语音识别照旧走 `install_whisper`
fn pack_key(key: &str) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(anyhow!(tr!("加入 Apple Music 只有 Mac 版能用")));
    }
    if key != "align" {
        return Err(anyhow!(tr!("不认识的组件：{key}", key = key)));
    }
    Ok(())
}

/// 装、取消以后的清理、删，同一时间只做一样。
/// 原来只看「有没有正在装的任务」：点了取消以后任务先变成「已取消」、然后才去删没装完的环境，这一两秒里界面上「下载」已经回来了，
/// 这时再点，新的安装和删除同时动同一个环境（pip 往正在被删的目录里写），留下一个装了一半、之后每次都「装好了但起不来」的环境
static PACK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 这个组件是不是正在装
fn pack_running(core: &Core, key: &str) -> bool {
    core.any_task(|t| t.kind == "music_pack" && t.st == "run" && t.pack.as_deref() == Some(key))
}

/// `music_pack_install { key }`：下载、安装一个组件，后台任务（种类 `music_pack`，进度带 `pack`），回装好以后的 `{ key, ok, bytes }`
pub async fn pack_install(core: &Core, key: &str) -> Result<Value> {
    pack_key(key)?;
    if pack_running(core, key) {
        return Err(anyhow!(tr!("正在下载，等它装好")));
    }
    // 上一次取消以后的清理还没做完时在这里等它（一两秒）
    let _one = PACK.lock().await;
    let c2 = core.clone();
    let key = key.to_string();
    let r = core
        .run_task("music_pack", tr!("更准的对时间"), None, |rep| async move {
            rep.pack(&key);
            let st = music::align::install(&c2, |p, note, eta| rep.progress(p, note, eta)).await?;
            Ok(json!({"key": key, "ok": st.ok, "bytes": st.bytes}))
        })
        .await;
    // 用户点了「取消」：没装完的环境和模型（可能已经下了一两 GB）一起删掉，不悄悄占着磁盘。
    // 下载失败的照旧留着，下次点「下载」接着装（install 里「上次没装完的环境接着用」）
    if r.as_ref().is_err_and(|e| e.to_string() == crate::tasks::CANCELLED) {
        if let Err(e) = music::align::remove(core).await {
            tracing::warn!("取消以后删「更准的对时间」没装完的部分失败：{e:#}");
        }
    }
    r
}

/// `music_pack_remove { key }`：删掉一个组件（环境和模型，磁盘上不留东西）。正在装的时候不删（先取消）
pub async fn pack_remove(core: &Core, key: &str) -> Result<()> {
    pack_key(key)?;
    if pack_running(core, key) {
        return Err(anyhow!(tr!("正在下载，先取消再删")));
    }
    let _one = PACK.lock().await;
    music::align::remove(core).await
}
