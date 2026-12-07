//! 只有 Mac 桌面端能做的几件事：ShazamKit 认歌、问「音乐」的控制权限、用 Apple 事件把文件加进「音乐」、在「音乐」里显示。
//!
//! 核心库只定接口，桌面端（`apps/desktop/src-tauri/src/music_mac.rs`）启动时用 [`set_host`] 登记实现，照抖音读网页的先例（`webpage::set_reader`）。
//! 为什么不在核心库里直接调：系统问「是否允许控制『音乐』」时算在发 Apple 事件的那个进程头上，命令行、MCP 自己的进程里调会算到终端、AI 客户端头上；
//! ShazamKit 按 App 的 App ID 认身份，也要在 Captae.app 自己的进程里调（S1：没开通的标识、本地签名一律报 202）。
//! 所以命令行、MCP 在桌面端开着时转给桌面端做，桌面端没开时报「打开 Captae 再试」。

use anyhow::Result;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Shazam 认出来的一段
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShazamHit {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub apple_music_id: Option<String>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub explicit: bool,
    /// 这一段的开头在原曲里的位置（秒）
    pub match_offset: f64,
}

/// 「音乐」的控制权限
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Perm {
    /// 已允许
    Yes,
    /// 还没问过（第一次加入时系统会问）
    Ask,
    /// 没允许（要去「系统设置 › 隐私与安全性 › 自动化」打开）
    No,
}

/// 加进去以后「音乐」里的这一首
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Added {
    /// 「音乐」里这一首的编号，不会变（查有没有、在「音乐」中显示用）
    pub persistent_id: String,
    /// 「音乐」记的文件位置：默认它会复制一份进自己的媒体文件夹（S2），这时我们那份可以删
    pub location: Option<PathBuf>,
    /// song / music video
    pub media_kind: String,
}

/// 加进「音乐」时被拒：用户没允许 Captae 控制「音乐」（Apple 事件报 -1743）。这时改放进「自动添加到音乐」文件夹
#[derive(Debug)]
pub struct NotAllowed;

impl std::fmt::Display for NotAllowed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::tr!("Captae 没被允许控制「音乐」"))
    }
}
impl std::error::Error for NotAllowed {}

pub trait MusicHost: Send + Sync + 'static {
    /// 认一段声音：`wav` 是 44.1kHz 单声道 float32 的 WAV，十几秒（S1：整个文件生成的签名太长，认不了）。
    /// 没认出来回 `Ok(None)`；ShazamKit 报错（偶尔的 202）回 `Err`，调用的人重试一次
    fn shazam(&self, wav: PathBuf) -> BoxFuture<'static, Result<Option<ShazamHit>>>;
    /// 查控制「音乐」的权限，不弹窗
    fn permission(&self) -> BoxFuture<'static, Perm>;
    /// 加进「音乐」的资料库和 `playlist` 播放列表（没有就建）。用户没允许时回 [`NotAllowed`]
    fn add(&self, file: PathBuf, playlist: String, video: bool) -> BoxFuture<'static, Result<Added>>;
    /// 「自动添加到音乐」文件夹（没允许控制时的退路）：从「音乐」的偏好读媒体文件夹的位置
    fn auto_add_dir(&self) -> Option<PathBuf>;
    /// 这一首还在不在「音乐」里
    fn exists(&self, persistent_id: String) -> BoxFuture<'static, Result<bool>>;
    /// 在「音乐」里显示这一首（把「音乐」叫到前面）
    fn reveal(&self, persistent_id: String) -> BoxFuture<'static, Result<()>>;
    /// 打开「系统设置 › 隐私与安全性 › 自动化」
    fn open_privacy(&self) -> Result<()>;
    /// （M2 加的）在后台打开「音乐」（不抢到前面），等它能接 Apple 事件；打不开只记日志（接下来的 `add` 会报清楚）。
    /// 加入之前先做：「音乐」没开时查不出权限（一律当「没问过」），任务会错标成「等你在系统窗口里点『好』」
    fn launch(&self) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

static HOST: RwLock<Option<Arc<dyn MusicHost>>> = RwLock::new(None);

/// 桌面端启动时登记
pub fn set_host(h: Arc<dyn MusicHost>) {
    *HOST.write().unwrap() = Some(h);
}

/// 有没有能加进「音乐」的实现（只有 Mac 桌面端有）
pub fn host() -> Option<Arc<dyn MusicHost>> {
    HOST.read().unwrap().clone()
}

/// 测试用的假实现：认歌的结果按段的顺序给，加进去的记下来
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Fake {
        /// 第几段认出什么（按 WAV 文件名里的序号 `seg-<n>.wav`）；`Err` 表示这一段 ShazamKit 报错
        pub hits: Mutex<std::collections::HashMap<usize, std::result::Result<Option<ShazamHit>, String>>>,
        pub perm: Mutex<Option<Perm>>,
        /// 加进去的文件：（文件, 播放列表, 是不是音乐视频）
        pub added: Mutex<Vec<(PathBuf, String, bool)>>,
        /// 假装「音乐」把文件复制进自己的媒体文件夹：复制到这里
        pub media_dir: Option<PathBuf>,
        pub auto_dir: Option<PathBuf>,
        pub shazam_calls: Mutex<usize>,
        /// 加进去时报这个错（不是 NotAllowed 的那种）
        pub fail_add: Option<String>,
        /// 加进去以后不说文件在哪
        pub no_location: bool,
        /// （M2）在后台打开「音乐」几次
        pub launched: Mutex<usize>,
        /// 加进去那一下要多久（测「最后一步进行中被取消」）
        pub slow_add: Option<std::time::Duration>,
    }

    impl MusicHost for Fake {
        fn shazam(&self, wav: PathBuf) -> BoxFuture<'static, Result<Option<ShazamHit>>> {
            *self.shazam_calls.lock().unwrap() += 1;
            let n: usize = wav.file_stem().and_then(|s| s.to_str()).and_then(|s| s.strip_prefix("seg-")).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
            let r = self.hits.lock().unwrap().get(&n).cloned().unwrap_or(Ok(None));
            assert!(wav.exists(), "认歌的 WAV 要在");
            Box::pin(async move { r.map_err(|e| anyhow::anyhow!(e)) })
        }
        fn permission(&self) -> BoxFuture<'static, Perm> {
            let p = self.perm.lock().unwrap().unwrap_or(Perm::Yes);
            Box::pin(async move { p })
        }
        fn add(&self, file: PathBuf, playlist: String, video: bool) -> BoxFuture<'static, Result<Added>> {
            let perm = self.perm.lock().unwrap().unwrap_or(Perm::Yes);
            let media = self.media_dir.clone();
            let no_location = self.no_location;
            if let Some(e) = self.fail_add.clone() {
                return Box::pin(async move { Err(anyhow::anyhow!(e)) });
            }
            if perm != Perm::No {
                self.added.lock().unwrap().push((file.clone(), playlist, video));
            }
            let slow = self.slow_add;
            Box::pin(async move {
                if perm == Perm::No {
                    return Err(anyhow::Error::new(NotAllowed));
                }
                if let Some(d) = slow {
                    tokio::time::sleep(d).await;
                }
                let location = match media {
                    Some(d) => {
                        std::fs::create_dir_all(&d)?;
                        let to = d.join(file.file_name().unwrap());
                        std::fs::copy(&file, &to)?;
                        Some(to)
                    }
                    None => Some(file.clone()),
                };
                let location = if no_location { None } else { location };
                Ok(Added { persistent_id: "A264200500E7F418".into(), location, media_kind: if video { "music video".into() } else { "song".into() } })
            })
        }
        fn auto_add_dir(&self) -> Option<PathBuf> {
            self.auto_dir.clone()
        }
        fn exists(&self, _: String) -> BoxFuture<'static, Result<bool>> {
            Box::pin(async { Ok(true) })
        }
        fn reveal(&self, _: String) -> BoxFuture<'static, Result<()>> {
            Box::pin(async { Ok(()) })
        }
        fn open_privacy(&self) -> Result<()> {
            Ok(())
        }
        fn launch(&self) -> BoxFuture<'static, ()> {
            *self.launched.lock().unwrap() += 1;
            Box::pin(async {})
        }
    }
}
