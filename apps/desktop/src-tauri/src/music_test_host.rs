//! M4 测试用的假「音乐」：只在开发版（debug 编译）里有，设了 `CAPTAE_TEST_MUSIC_HOST=<目录>` 才登记，正式版里没有这个文件的代码。
//! 用途：在这台 Mac 上用真的开发版桌面端把「加入 Apple Music」的界面从头点到尾（认歌、确认、加入中、加好了、已经加过、出错、改放进文件夹），
//! 又不碰这台 Mac 真的「音乐」资料库（M-COMMON 第 9 条：往「音乐」里加歌只在虚拟机里做）。真的实现是 M2 的 `music_mac.rs`；
//! 两个都登记时后登记的算数，这个放在后面，设了环境变量就用假的。
//!
//! - 认歌：不发给 Apple。默认一律认不出，核心库接着按视频标题去 iTunes、MusicBrainz 搜（真联网）；
//!   设了 `CAPTAE_TEST_MUSIC_SHAZAM=<json 文件>` 时按段的序号（核心库切出来的 `seg-<n>.wav`）回文件里写好的结果：`{"<n>": {ShazamHit 的字段}}`，
//!   用来在真的桌面端里走「Shazam 认出来」那条路（时间对应、剪掉前后）；文件里的 matchOffset 由测试脚本按 MV 和原曲的真实对应算好；
//! - 加入：把文件复制进 `<目录>/Media/`，记一笔（`<目录>/library.json`），回一个假的 persistent ID；删掉复制的那份就当在「音乐」里删掉了；
//! - 权限：`CAPTAE_TEST_MUSIC_PERM=yes|ask|no`（默认 yes）；no 时加入报 [`NotAllowed`]，核心库改放进 `<目录>/Automatically Add to Music/`；
//! - 出错：`CAPTAE_TEST_MUSIC_FAIL=<说法>` 时加入那一步报这句；
//! - 在「音乐」中显示、打开系统设置：只记日志（`tracing`），另外各记一行到 `<目录>/calls.log`，测试脚本看它核对点没点到。

use anyhow::{anyhow, Result};
use captae_core::music::host::{set_host, Added, MusicHost, NotAllowed, Perm, ShazamHit};
use std::future::Future;
use std::io::Write;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

type Fut<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

struct Fake {
    dir: PathBuf,
    shazam: Option<PathBuf>,
    perm: Perm,
    fail: Option<String>,
    lock: Arc<Mutex<()>>,
}

impl Fake {
    fn note(&self, what: &str) {
        tracing::info!("假的「音乐」：{what}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("calls.log")) {
            let _ = writeln!(f, "{} {what}", captae_core::util::now_ms());
        }
    }
    fn library(dir: &std::path::Path) -> serde_json::Map<String, serde_json::Value> {
        std::fs::read_to_string(dir.join("library.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
}

impl MusicHost for Fake {
    fn shazam(&self, wav: PathBuf) -> Fut<Result<Option<ShazamHit>>> {
        let n = wav.file_stem().and_then(|s| s.to_str()).and_then(|s| s.strip_prefix("seg-")).unwrap_or("").to_string();
        let hit = self.shazam.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).and_then(|v| v.get(&n).cloned());
        let hit = hit.and_then(|v| serde_json::from_value::<ShazamHit>(v).ok());
        self.note(&format!("shazam seg-{n} → {}", hit.as_ref().map(|h| format!("{} @ {:.2}", h.title, h.match_offset)).unwrap_or_else(|| "认不出".into())));
        Box::pin(async move { Ok(hit) })
    }
    fn permission(&self) -> Fut<Perm> {
        let p = self.perm;
        Box::pin(async move { p })
    }
    fn add(&self, file: PathBuf, playlist: String, video: bool) -> Fut<Result<Added>> {
        self.note(&format!("add {} → {playlist}{}", file.display(), if video { "（音乐视频）" } else { "" }));
        let (dir, perm, fail, lock) = (self.dir.clone(), self.perm, self.fail.clone(), self.lock.clone());
        Box::pin(async move {
            // 像真的「音乐」一样要一会儿（看得到「加进「音乐」」那一步）
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            if perm == Perm::No {
                return Err(anyhow::Error::new(NotAllowed));
            }
            if let Some(f) = fail {
                return Err(anyhow!(f));
            }
            let media = dir.join("Media");
            std::fs::create_dir_all(&media)?;
            let to = captae_core::util::unique_path(media.join(file.file_name().ok_or_else(|| anyhow!("文件名不对"))?));
            std::fs::copy(&file, &to)?;
            let pid = format!("{:016X}", captae_core::util::now_ms() as u64 ^ 0x5A5A_0000_0000);
            let _g = lock.lock().unwrap();
            let mut lib = Fake::library(&dir);
            lib.insert(pid.clone(), serde_json::json!({ "path": to, "playlist": playlist, "video": video }));
            std::fs::write(dir.join("library.json"), serde_json::to_string_pretty(&lib)?)?;
            Ok(Added { persistent_id: pid, location: Some(to), media_kind: if video { "music video".into() } else { "song".into() } })
        })
    }
    fn auto_add_dir(&self) -> Option<PathBuf> {
        let d = self.dir.join("Automatically Add to Music");
        std::fs::create_dir_all(&d).ok()?;
        Some(d)
    }
    fn exists(&self, persistent_id: String) -> Fut<Result<bool>> {
        let dir = self.dir.clone();
        Box::pin(async move {
            let lib = Fake::library(&dir);
            Ok(lib.get(&persistent_id).and_then(|v| v.get("path")).and_then(|p| p.as_str()).is_some_and(|p| std::path::Path::new(p).exists()))
        })
    }
    fn reveal(&self, persistent_id: String) -> Fut<Result<()>> {
        self.note(&format!("reveal {persistent_id}"));
        Box::pin(async { Ok(()) })
    }
    fn open_privacy(&self) -> Result<()> {
        self.note("open_privacy");
        Ok(())
    }
}

/// 设了 `CAPTAE_TEST_MUSIC_HOST` 就登记假的「音乐」（桌面端启动时调一次）
pub fn install() {
    let Some(dir) = std::env::var_os("CAPTAE_TEST_MUSIC_HOST").map(PathBuf::from).filter(|d| d.is_absolute()) else { return };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        tracing::warn!("假的「音乐」目录建不了：{err}");
        return;
    }
    let perm = match std::env::var("CAPTAE_TEST_MUSIC_PERM").as_deref() {
        Ok("ask") => Perm::Ask,
        Ok("no") => Perm::No,
        _ => Perm::Yes,
    };
    let fail = std::env::var("CAPTAE_TEST_MUSIC_FAIL").ok().filter(|s| !s.is_empty());
    let shazam = std::env::var_os("CAPTAE_TEST_MUSIC_SHAZAM").map(PathBuf::from);
    tracing::warn!("开发版：用假的「音乐」（{}，权限 {perm:?}，认歌 {}），不碰真的「音乐」", dir.display(), shazam.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "一律认不出".into()));
    set_host(Arc::new(Fake { dir, shazam, perm, fail, lock: Arc::new(Mutex::new(())) }));
}
