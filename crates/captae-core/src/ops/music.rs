//! 加入 Apple Music 的几条命令（`music_prepare`、`task_music_add`、`music_reveal`、`music_permission`、`music_open_privacy`）。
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
