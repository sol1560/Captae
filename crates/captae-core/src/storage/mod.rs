//! 「存到哪」：下完的文件放在哪。两种：
//!
//! - **本地卷**（[`Storage::local`]）：桌面端、手机端、Docker、Railway。文件就在保存位置里，这个模块什么都不做。
//! - **S3 兼容的对象存储**（R2、B2、MinIO……）：服务器模式下由环境变量打开（docs/DESIGN.md 17.2、17.9）。
//!   下载、合并、转换、剪辑照旧在本地盘上做（这时它只是临时盘），做完**传上去、核对过大小、再删本地的**。
//!
//! 素材库里记的路径不变（`/data/Movies/a.mp4`），对象的键由路径算出来（[`key_of`]：`files/Movies/a.mp4`、`thumbs/1.jpg`），
//! 所以两种存法用的是同一个库，别的代码看到的还是路径。对象存储下多出来的几件事都在这里：
//!
//! | 事 | 入口 |
//! |---|---|
//! | 传上去再删本地的（大文件分段、断了接着传、失败留着本地那一份） | [`Core::stash`]、[`Core::stash_later`] |
//! | 「文件在不在」问存储，不看本地盘 | 库里的 `server_objects` 表（素材的 `exists`）；[`Core::stored`] |
//! | 播放、「下载到这台设备」给限时地址 | [`Core::file_url`] |
//! | 要读内容的操作先取回临时盘，用完过一会儿清掉；临时盘不够明说 | [`Core::hold`] |
//! | 不能交给限时地址的（存下的网页要带沙盒头）由服务器转一道 | [`Core::file_open`] |
//! | 删 | [`Core::file_delete`] |
//!
//! 「在不在」记在库里（库是持续复制出去的，和文件是不是真的传上去了一起落盘），不在每次列素材时去问存储；
//! 启动时在后台和桶里实际有的对一遍（[`Core::storage_start`]）：桶里没了的去掉记录，上次没传完的接着传。

// 测试用的假 S3（核心库自己的测试，和打开 fake-s3 特性的别的 crate 的测试）
#[cfg(any(test, feature = "fake-s3"))]
pub mod fake;
pub mod s3;
#[cfg(test)]
mod tests;

pub use s3::S3Config;

use crate::config::Paths;
use crate::{tr, Core};
use anyhow::{anyhow, bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// 存到哪
#[derive(Debug, Clone, Default)]
pub enum Config {
    /// 本地卷
    #[default]
    Local,
    /// S3 兼容的对象存储
    S3(S3Config),
}

/// 库里的两张表。和 `library.rs` 的 `SERVER_SCHEMA` 一样只在服务器模式、用对象存储时建
const SCHEMA: &str = r#"
-- 已经在对象存储里的文件：素材、封面记的那个路径 → 对象的键。素材「在不在」看的就是这张表
CREATE TABLE IF NOT EXISTS server_objects (
  path  TEXT PRIMARY KEY,
  key   TEXT NOT NULL,
  size  INTEGER NOT NULL,
  -- 文件原来的修改时间（毫秒）：取回临时盘时放回去，按修改时间做的缓存（胶片条、波形、能不能放）不用重算
  mtime INTEGER NOT NULL DEFAULT 0,
  etag  TEXT NOT NULL DEFAULT '',
  at    INTEGER NOT NULL
);
-- 传到一半的分段上传：断了、重启了接着传。parts 是已经传好的段 [[第几段, ETag], …]
CREATE TABLE IF NOT EXISTS server_uploads (
  path      TEXT PRIMARY KEY,
  key       TEXT NOT NULL,
  upload_id TEXT NOT NULL,
  size      INTEGER NOT NULL,
  mtime     INTEGER NOT NULL,
  part_size INTEGER NOT NULL,
  parts     TEXT NOT NULL DEFAULT '[]',
  at        INTEGER NOT NULL
);
"#;

/// 一个已经在对象存储里的文件
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub key: String,
    pub size: u64,
    /// 原来的修改时间（毫秒）
    pub mtime: i64,
    pub etag: String,
}

/// 传的进度：（已经传了多少，一共多少），字节
pub type Progress = Arc<dyn Fn(u64, u64) + Send + Sync>;
/// 这块盘还剩多少字节（服务器程序接上 statvfs；核心库自己不依赖 libc）
pub type FreeSpace = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;
/// 本地那一份删掉之前要做的事（服务器程序在这里用 ffprobe 看一眼编码，免得以后为了看编码再取回来）
pub type BeforeEvict = Arc<dyn Fn(i64, PathBuf) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send + Sync>;

/// 取回文件时临时盘上另外要留出的地方（库、正在下的别的任务）
const RESERVE: u64 = 256 << 20;

struct Use {
    users: usize,
    last: Instant,
}

struct Remote {
    s3: s3::Client,
    /// 取回临时盘的那些文件：有几处在用、最后一次用是什么时候（[`Core::hold`]）
    held: Mutex<HashMap<PathBuf, Use>>,
    /// 同一个文件同时只传一次、只取一次
    locks: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    /// 正在往对象存储传的文件数（「忙不忙」算它）
    uploading: AtomicUsize,
    /// 经网关时要来的限时地址记一会儿：（键，是不是按下载给）→（地址，什么时候不再用它）
    urls: Mutex<HashMap<(String, bool), (String, Instant)>>,
    free_space: RwLock<Option<FreeSpace>>,
    before_evict: RwLock<Vec<BeforeEvict>>,
    /// 取回来的文件没人用以后留多久（默认 10 分钟：剪辑时来回拖时间轴不用每次重取）
    keep: RwLock<Duration>,
    /// 传一段失败以后隔多久再试（测试里调短）
    retry: RwLock<Vec<Duration>>,
    /// 「这个名字对象存储里有没有人用着」的那个问法（[`Storage::claim_names`]）：拿在这里它才一直有效
    names: Mutex<Option<Arc<crate::util::Taken>>>,
}

/// 「正在传」的计数：建的时候加一，丢掉的时候减一。传到一半任务被暂停、取消时那个 future 是直接被丢掉的，
/// 写成两行 `fetch_add` / `fetch_sub` 的话后一行走不到，计数再也回不来（服务器一直算「在忙」，按用量计费的平台上实例不睡）
struct Uploading(Arc<Remote>);

impl Uploading {
    fn begin(r: &Arc<Remote>) -> Uploading {
        r.uploading.fetch_add(1, Ordering::SeqCst);
        Uploading(r.clone())
    }
}

impl Drop for Uploading {
    fn drop(&mut self) {
        self.0.uploading.fetch_sub(1, Ordering::SeqCst);
    }
}

/// 存到哪。便宜，可以随便 clone
#[derive(Clone, Default)]
pub struct Storage(Option<Arc<Remote>>);

/// 给界面看的：哪家、哪个桶
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub provider: String,
    pub bucket: String,
    pub gateway: bool,
    /// 限时地址指到哪个源（直接用密钥时是对象存储自己的地址，页面的内容安全策略要放行它）；经网关时和页面同源，是 None
    pub url_origin: Option<String>,
}

impl Storage {
    pub fn local() -> Storage {
        Storage(None)
    }

    pub fn open(cfg: &Config) -> Result<Storage> {
        match cfg {
            Config::Local => Ok(Storage(None)),
            Config::S3(c) => Ok(Storage(Some(Arc::new(Remote {
                s3: s3::Client::new(c.clone())?,
                held: Mutex::new(HashMap::new()),
                locks: Mutex::new(HashMap::new()),
                uploading: AtomicUsize::new(0),
                urls: Mutex::new(HashMap::new()),
                free_space: RwLock::new(None),
                before_evict: RwLock::new(vec![]),
                keep: RwLock::new(Duration::from_secs(600)),
                retry: RwLock::new(vec![Duration::from_secs(1), Duration::from_secs(4), Duration::from_secs(10)]),
                names: Mutex::new(None),
            })))),
        }
    }

    /// 是不是对象存储
    pub fn is_remote(&self) -> bool {
        self.0.is_some()
    }

    pub fn info(&self) -> Option<Info> {
        let r = self.0.as_ref()?;
        let c = r.s3.config();
        // 直接用密钥时限时地址指到对象存储自己（浏览器够得着的那个地址）；虚拟主机风格时主机名前面是桶名
        let url_origin = if c.gateway {
            None
        } else {
            url::Url::parse(c.public_endpoint.as_deref().unwrap_or(&c.endpoint)).ok().map(|u| {
                let port = u.port().map(|p| format!(":{p}")).unwrap_or_default();
                let host = u.host_str().unwrap_or_default();
                if c.path_style {
                    format!("{}://{host}{port}", u.scheme())
                } else {
                    format!("{}://{}.{host}{port}", u.scheme(), c.bucket)
                }
            })
        };
        Some(Info { provider: c.provider.clone(), bucket: c.bucket.clone(), gateway: c.gateway, url_origin })
    }

    /// 正在往对象存储传的文件数
    pub fn uploading(&self) -> usize {
        self.0.as_ref().map(|r| r.uploading.load(Ordering::SeqCst)).unwrap_or(0)
    }

    /// 接上「这块盘还剩多少」（取回文件之前核对临时盘够不够）
    pub fn set_free_space(&self, f: FreeSpace) {
        if let Some(r) = &self.0 {
            *r.free_space.write().unwrap() = Some(f);
        }
    }

    /// 本地那一份删掉之前要做的事
    pub fn on_before_evict(&self, f: BeforeEvict) {
        if let Some(r) = &self.0 {
            r.before_evict.write().unwrap().push(f);
        }
    }

    /// 取回来的文件没人用以后留多久
    pub fn set_keep(&self, d: Duration) {
        if let Some(r) = &self.0 {
            *r.keep.write().unwrap() = d;
        }
    }

    /// 传一段失败以后隔多久再试（给了几个就再试几次）
    pub fn set_retry(&self, v: Vec<Duration>) {
        if let Some(r) = &self.0 {
            *r.retry.write().unwrap() = v;
        }
    }

    /// 对象存储下取新文件名时，`roots`（保存位置）下面的路径除了看盘上还要问 `f`（库里记着这个路径在对象存储里就算有人用着）。
    /// 本地卷什么都不做。见 `util::also_taken`
    pub fn claim_names(&self, roots: Vec<PathBuf>, f: Arc<crate::util::Taken>) {
        if let Some(r) = &self.0 {
            crate::util::also_taken(roots, &f);
            *r.names.lock().unwrap() = Some(f);
        }
    }

    fn lock_of(r: &Remote, p: &Path) -> Arc<tokio::sync::Mutex<()>> {
        let mut m = r.locks.lock().unwrap();
        // 顺手清掉没人拿着的
        m.retain(|_, l| Arc::strong_count(l) > 1);
        m.entry(p.to_path_buf()).or_default().clone()
    }
}

/// 取回临时盘的文件的把手：拿着它的时候这个文件不会被清掉；放手以后过一会儿（没有别人在用）才清
#[must_use = "把手一放，文件过一会儿就会从临时盘上清掉"]
pub struct Held(Option<(Arc<Remote>, PathBuf)>);

impl Held {
    fn none() -> Held {
        Held(None)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some((r, p)) = self.0.take() {
            if let Some(u) = r.held.lock().unwrap().get_mut(&p) {
                u.users = u.users.saturating_sub(1);
                u.last = Instant::now();
            }
        }
    }
}

/// 保存位置和缩略图目录下面的路径 → 对象的键。别处的（拖进来的本机文件、数据目录里的库和设置）、带 `..` 的回 None：不往对象存储传
pub fn key_of(paths: &Paths, p: &Path) -> Option<String> {
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return None;
    }
    let roots: [(&Path, &str); 5] = [(&paths.movies, "files/Movies"), (&paths.music, "files/Music"), (&paths.pictures, "files/Pictures"), (&paths.documents, "files/Documents"), (&paths.thumbs, "thumbs")];
    for (root, name) in roots {
        if let Ok(rel) = p.strip_prefix(root) {
            let rel = rel.to_str()?;
            if rel.is_empty() {
                return None;
            }
            // Windows 上的反斜杠也写成斜杠
            return Some(format!("{name}/{}", rel.replace('\\', "/")));
        }
    }
    None
}

/// 按扩展名给对象写上类型（限时地址直接给浏览器用，类型要对；能当网页执行的那些不走限时地址，见 captae-api 的 files.rs）
pub fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mp3") => "audio/mpeg",
        Some("m4a" | "aac") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("ogg" | "opus") => "audio/ogg",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn stored_row(db: &Connection, path: &Path) -> Result<Option<Stored>> {
    Ok(db
        .prepare_cached("SELECT key, size, mtime, etag FROM server_objects WHERE path = ?1")?
        .query_row([path_text(path)], |r| Ok(Stored { key: r.get(0)?, size: r.get::<_, i64>(1)? as u64, mtime: r.get(2)?, etag: r.get(3)? }))
        .optional()?)
}

/// 素材库列素材时问的：这个路径在不在对象存储里。没有那张表（桌面端、本地卷）就是不在。
/// 只在本地没有这个文件时才问到这里（`library.rs` 里是 `path.exists() || …`）
pub(crate) fn in_object_store(db: &Connection, path: &Path) -> bool {
    match db.prepare_cached("SELECT 1 FROM server_objects WHERE path = ?1") {
        Ok(mut st) => st.exists([path_text(path)]).unwrap_or(false),
        Err(_) => false,
    }
}

/// 分段上传记到哪了
struct Upload {
    key: String,
    upload_id: String,
    size: u64,
    mtime: i64,
    part_size: u64,
    parts: Vec<(u32, String)>,
}

impl Core {
    /// 存到哪
    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// 这个路径在对象存储里的那一份（没有、本地卷都是 None）
    pub fn stored(&self, path: &Path) -> Option<Stored> {
        self.storage.0.as_ref()?;
        self.lib.with_db(|db| stored_row(db, path)).ok().flatten()
    }

    /// 文件多大：本地有就看本地的，没有看对象存储里记的
    pub fn file_len(&self, path: &Path) -> Option<u64> {
        std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len()).or_else(|| self.stored(path).map(|s| s.size))
    }

    fn upload_row(&self, path: &Path) -> Option<Upload> {
        self.lib
            .with_db(|db| {
                Ok(db
                    .prepare_cached("SELECT key, upload_id, size, mtime, part_size, parts FROM server_uploads WHERE path = ?1")?
                    .query_row([path_text(path)], |r| {
                        let parts: String = r.get(5)?;
                        Ok(Upload { key: r.get(0)?, upload_id: r.get(1)?, size: r.get::<_, i64>(2)? as u64, mtime: r.get(3)?, part_size: r.get::<_, i64>(4)? as u64, parts: serde_json::from_str(&parts).unwrap_or_default() })
                    })
                    .optional()?)
            })
            .ok()
            .flatten()
    }

    fn save_upload(&self, path: &Path, u: &Upload) -> Result<()> {
        self.lib.with_db(|db| {
            db.prepare_cached("INSERT INTO server_uploads (path, key, upload_id, size, mtime, part_size, parts, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(path) DO UPDATE SET key = excluded.key, upload_id = excluded.upload_id, size = excluded.size, mtime = excluded.mtime, part_size = excluded.part_size, parts = excluded.parts, at = excluded.at")?
                .execute(params![path_text(path), u.key, u.upload_id, u.size as i64, u.mtime, u.part_size as i64, serde_json::to_string(&u.parts)?, crate::util::now_ms()])?;
            Ok(())
        })
    }

    fn drop_upload(&self, path: &Path) {
        let _ = self.lib.with_db(|db| Ok(db.execute("DELETE FROM server_uploads WHERE path = ?1", [path_text(path)])?));
    }

    /// 把一个本地文件传到对象存储并记进库。已经传过、文件没变的直接回。不删本地的（调用方定）
    async fn put_path(&self, path: &Path, on: Option<Progress>) -> Result<Stored> {
        let r = self.storage.0.clone().ok_or_else(|| anyhow!("没有配对象存储"))?;
        let key = key_of(&self.paths, path).ok_or_else(|| anyhow!(tr!("这个文件不在 Captae 的保存位置里，不往对象存储传：{path}", path = path.display())))?;
        let lock = Storage::lock_of(&r, path);
        let _one = lock.lock().await;
        let meta = tokio::fs::metadata(path).await.map_err(|e| anyhow!(tr!("要传的文件读不了：{path}：{err}", path = path.display(), err = e)))?;
        if !meta.is_file() {
            bail!(tr!("文件夹不往对象存储传：{path}", path = path.display()));
        }
        let (size, mtime) = (meta.len(), mtime_ms(&meta));
        if let Some(s) = self.stored(path).filter(|s| s.size == size && s.mtime == mtime) {
            return Ok(s);
        }
        let etag = {
            let _busy = Uploading::begin(&r);
            self.put_object(&r, path, &key, size, mtime, on).await?
        };
        // 传完再问一遍：大小对得上才算数（之后调用方才会删本地那一份）
        let head = r.s3.head(&key).await?.ok_or_else(|| anyhow!(tr!("传完以后对象存储里没有这个文件：{key}", key = key)))?;
        if head.size != size {
            bail!(tr!("传到对象存储的大小不对（本地 {local} 字节，那边 {remote} 字节），本地的留着", local = size, remote = head.size));
        }
        let s = Stored { key, size, mtime, etag: if head.etag.is_empty() { etag } else { head.etag } };
        self.lib.with_db(|db| {
            db.prepare_cached("INSERT INTO server_objects (path, key, size, mtime, etag, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(path) DO UPDATE SET key = excluded.key, size = excluded.size, mtime = excluded.mtime, etag = excluded.etag, at = excluded.at")?
                .execute(params![path_text(path), s.key, s.size as i64, s.mtime, s.etag, crate::util::now_ms()])?;
            Ok(())
        })?;
        Ok(s)
    }

    /// 真的去传：小的一次放，大的分段（记着传到哪，断了接着传）。返回 ETag
    async fn put_object(&self, r: &Arc<Remote>, path: &Path, key: &str, size: u64, mtime: i64, on: Option<Progress>) -> Result<String> {
        let part_size = r.s3.config().part_size.max(5 << 20);
        let ctype = content_type(path);
        let sent = Arc::new(AtomicU64::new(0));
        let tick: Option<s3::OnSent> = on.clone().map(|on| {
            let sent = sent.clone();
            Arc::new(move |n: u64| on(sent.fetch_add(n, Ordering::SeqCst) + n, size)) as s3::OnSent
        });
        let delays = r.retry.read().unwrap().clone();
        // 一步失败了隔一会儿再试；每次重试前把进度退回这一步开始的地方
        macro_rules! retrying {
            ($base:expr, $what:expr, $run:expr) => {{
                let mut left = delays.iter();
                loop {
                    sent.store($base, Ordering::SeqCst);
                    match $run.await {
                        Ok(v) => break Ok(v),
                        Err(e) => match left.next() {
                            Some(d) if !s3::is_code(&e, "NoSuchUpload") => {
                                tracing::warn!("传到对象存储：{}没成，{} 秒后再试：{e:#}", $what, d.as_secs_f32());
                                tokio::time::sleep(*d).await;
                            }
                            _ => break Err(e),
                        },
                    }
                }
            }};
        }
        if size <= part_size {
            self.drop_stale_upload(r, path).await;
            return retrying!(0, "这个文件", r.s3.put_file(key, path, size, ctype, tick.clone()));
        }

        // ---- 分段
        let count = size.div_ceil(part_size) as u32;
        let len_of = |n: u32| if n == count { size - part_size * (count as u64 - 1) } else { part_size };
        let mut up = match self.upload_row(path) {
            // 上次传到一半的：文件没变、段的大小没变才接着传
            Some(u) if u.key == key && u.size == size && u.mtime == mtime && u.part_size == part_size => match r.s3.list_parts(key, &u.upload_id).await {
                // 对象存储说它手上有哪几段：以它为准（大小对得上的才算）
                Ok(Some(have)) => Some(Upload { parts: have.into_iter().filter(|(n, sz, _)| *n >= 1 && *n <= count && *sz == len_of(*n)).map(|(n, _, e)| (n, e)).collect(), ..u }),
                // 问不了（Cloudflare 的网关）：用自己记的
                Ok(None) => Some(u),
                Err(e) => {
                    tracing::info!("上次传到一半的分段上传接不上了，从头传：{e:#}");
                    None
                }
            },
            Some(_) => {
                self.drop_stale_upload(r, path).await;
                None
            }
            None => None,
        };
        if up.is_none() {
            let upload_id = retrying!(0, "开始分段上传", r.s3.create_multipart(key, ctype))?;
            let u = Upload { key: key.to_string(), upload_id, size, mtime, part_size, parts: vec![] };
            self.save_upload(path, &u)?;
            up = Some(u);
        }
        let mut up = up.expect("上面刚补上");
        up.parts.sort();
        up.parts.dedup_by_key(|p| p.0);
        if !up.parts.is_empty() {
            tracing::info!("接着传 {}：{} 段里已经有 {} 段", path.display(), count, up.parts.len());
        }
        for n in 1..=count {
            let base: u64 = (1..n).map(len_of).sum();
            if up.parts.iter().any(|p| p.0 == n) {
                continue;
            }
            let etag = retrying!(base, format!("第 {n}/{count} 段"), r.s3.upload_part(key, &up.upload_id, n, path, part_size * (n as u64 - 1), len_of(n), tick.clone()));
            let etag = match etag {
                Ok(e) => e,
                Err(e) => {
                    // 这次分段上传在那边已经没了：记录去掉，下次从头传
                    if s3::is_code(&e, "NoSuchUpload") {
                        self.drop_upload(path);
                    }
                    return Err(e);
                }
            };
            up.parts.push((n, etag));
            up.parts.sort();
            // 传好一段记一次：进程这时候被结束，下次从这一段后面接着
            self.save_upload(path, &up)?;
        }
        if let Some(on) = &on {
            on(size, size);
        }
        match r.s3.complete_multipart(key, &up.upload_id, &up.parts).await {
            Ok(()) => {
                self.drop_upload(path);
                Ok(String::new())
            }
            Err(e) => {
                // 拼不起来（记的段和那边对不上）：放弃这一次，下次从头传
                let _ = r.s3.abort_multipart(key, &up.upload_id).await;
                self.drop_upload(path);
                Err(e)
            }
        }
    }

    /// 这个文件上次没传完的分段上传不要了（文件变了、改成一次传了）：让对象存储把已经收到的段放掉
    async fn drop_stale_upload(&self, r: &Arc<Remote>, path: &Path) {
        if let Some(u) = self.upload_row(path) {
            let _ = r.s3.abort_multipart(&u.key, &u.upload_id).await;
            self.drop_upload(path);
        }
    }

    /// 把一条素材传到对象存储：文件传上去、核对过大小、删掉本地的；封面也传一份（本地的留着当缓存）。
    /// 本地卷、文件不在保存位置里（拖进来的本机文件）、是文件夹（复刻的整站）时什么都不做，回 `false`。
    /// 传不成时本地那一份原样留着，回错误；启动时和每隔几分钟会再传（[`Core::storage_start`]）
    pub async fn stash(&self, asset_id: i64, on: Option<Progress>) -> Result<bool> {
        let Some(r) = self.storage.0.clone() else { return Ok(false) };
        let Some(a) = self.lib.get(asset_id)? else { return Ok(false) };
        // 封面：小，传不成不算这次失败（下次对账再传）
        if let Some(t) = a.thumb.as_ref().filter(|t| t.is_file() && key_of(&self.paths, t).is_some()) {
            if let Err(e) = self.put_path(t, None).await {
                tracing::warn!("封面没传到对象存储：{e:#}");
            }
        }
        if key_of(&self.paths, &a.path).is_none() || !a.path.is_file() {
            return Ok(false);
        }
        self.put_path(&a.path, on).await?;
        // 删本地那一份之前：有人正拿着它（正在转换、播放前的检查）就先不删，等它放手以后由清理那一圈去删
        let hooks = r.before_evict.read().unwrap().clone();
        for h in hooks {
            let _ = tokio::time::timeout(Duration::from_secs(30), h(asset_id, a.path.clone())).await;
        }
        let in_use = r.held.lock().unwrap().get(&a.path).is_some_and(|u| u.users > 0);
        // （占着的那一份留给清理那一圈：没人用了、放够久了再清）
        if !in_use {
            let lock = Storage::lock_of(&r, &a.path);
            let _one = lock.lock().await;
            if let Err(e) = tokio::fs::remove_file(&a.path).await {
                tracing::warn!("传到对象存储以后本地的没删掉（不碍事，下次清理再删）：{}：{e}", a.path.display());
            }
            r.held.lock().unwrap().remove(&a.path);
        }
        tracing::info!("素材 {asset_id} 已经在对象存储里：{}", key_of(&self.paths, &a.path).unwrap_or_default());
        Ok(true)
    }

    /// 放到后台去传（转换、剪辑的产物、上传的文件入库以后）。进度走 task 事件（kind 是 `store`）
    pub fn stash_later(&self, asset_id: i64) {
        if !self.storage.is_remote() {
            return;
        }
        let core = self.clone();
        tokio::spawn(async move {
            let Ok(Some(a)) = core.lib.get(asset_id) else { return };
            if key_of(&core.paths, &a.path).is_none() || !a.path.is_file() {
                // 只有封面要传
                let _ = core.stash(asset_id, None).await;
                return;
            }
            let id = core.new_task_id();
            let c2 = core.clone();
            // 标题先单独算好：tr! 的参数是借用，不能留到下面的 .await
            let title = tr!("传到对象存储：{title}", title = a.title);
            let r = core
                .run_task_as(id, "store", title, Some(asset_id), |rep| async move {
                    let on: Progress = Arc::new(move |sent, total| rep.pct(if total == 0 { 1.0 } else { (sent as f64 / total as f64).min(0.99) }));
                    c2.stash(asset_id, Some(on)).await?;
                    Ok(serde_json::json!({"assetId": asset_id}))
                })
                .await;
            if let Err(e) = r {
                tracing::error!("素材 {asset_id} 没传到对象存储，文件留在本地，过几分钟再传：{e:#}");
            }
        });
    }

    /// 要读这个文件的内容（转换、剪辑、字幕、截帧……）：对象存储下先把它取回临时盘（放回原来的路径），回一个把手。
    /// 拿着把手的时候文件不会被清；都放手以后再过一会儿（[`Storage::set_keep`]，默认 10 分钟）才清。
    /// 本地卷、文件本来就在本地、对象存储里也没有的：什么都不做（后面读文件的地方照原来的样子报错）。
    /// 临时盘不够时回一句明说的错误，不去取
    pub async fn hold(&self, path: &Path) -> Result<Held> {
        let Some(r) = self.storage.0.clone() else { return Ok(Held::none()) };
        // 不在保存位置里的（拖进来的本机文件）不归对象存储管
        if key_of(&self.paths, path).is_none() {
            return Ok(Held::none());
        }
        let take = |r: &Arc<Remote>| {
            let mut h = r.held.lock().unwrap();
            let u = h.entry(path.to_path_buf()).or_insert(Use { users: 0, last: Instant::now() });
            u.users += 1;
            u.last = Instant::now();
            Held(Some((r.clone(), path.to_path_buf())))
        };
        // 先占住再看在不在：清理那一圈看到有人占着就不会删
        let held = take(&r);
        // 还没传上去（刚下完、刚上传完，正在传）：本地那一份就是要用的，占着就行。
        // 不占的话它一传完本地的就被删掉，正用着它的转换、导出（要起好几次 ffmpeg 的）做到一半会找不到文件
        let Some(s) = self.stored(path) else { return Ok(held) };
        let lock = Storage::lock_of(&r, path);
        let _one = lock.lock().await;
        if tokio::fs::metadata(path).await.is_ok_and(|m| m.is_file() && m.len() == s.size) {
            return Ok(held);
        }
        let free = r.free_space.read().unwrap().clone();
        if let Some(free) = free.and_then(|f| f(path.parent().unwrap_or(path))) {
            if s.size.saturating_add(RESERVE) > free {
                bail!(tr!("服务器的临时盘不够：取回这个文件要 {need}，只剩 {free}。等别的任务做完，或者删掉一些还没传完的东西再试", need = crate::library::human_size(s.size), free = crate::library::human_size(free)));
            }
        }
        if let Some(d) = path.parent() {
            tokio::fs::create_dir_all(d).await?;
        }
        let part = PathBuf::from(format!("{}.captae-fetch", path.display()));
        let got = self.fetch_to(&r, &s, &part).await;
        if let Err(e) = got {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e.context(tr!("从对象存储取回文件失败：{path}", path = path.display())));
        }
        // 修改时间放回原来的：按它做的缓存不用重算
        if s.mtime > 0 {
            if let Ok(f) = std::fs::File::options().write(true).open(&part) {
                let _ = f.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(s.mtime as u64));
            }
        }
        tokio::fs::rename(&part, path).await?;
        tracing::info!("从对象存储取回了 {}（{} 字节）", path.display(), s.size);
        Ok(held)
    }

    async fn fetch_to(&self, r: &Arc<Remote>, s: &Stored, part: &Path) -> Result<()> {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;
        let resp = r.s3.get(&s.key, None).await?;
        let mut f = tokio::fs::File::create(part).await?;
        let mut stream = resp.bytes_stream();
        let mut n = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            n += chunk.len() as u64;
            f.write_all(&chunk).await?;
        }
        f.flush().await?;
        if n != s.size {
            bail!(tr!("取回来的大小不对（应该 {want} 字节，拿到 {got} 字节）", want = s.size, got = n));
        }
        Ok(())
    }

    /// 对象存储：刚下好的文件落在一个别的素材还用着的名字上时，给它换一个没人用的名字再入库，回新的路径。
    /// 自己取名的地方都问过 `util::taken`，走不到这里；yt-dlp 的文件名是它自己定的，它只看盘上有没有同名的，
    /// 而那条素材本地的一份早就传走删掉了——标题一样的第二条视频（不少网站的标题是「Video by 某某」）会写到同一个路径，
    /// 不改名的话入库是更新原来那一行、再传是覆盖原来那个对象，第一条视频的内容就没了。
    /// 记着的大小和这个文件一样的不动（同一个任务重下了一遍同一个文件）。本地卷什么都不做
    pub(crate) async fn settle_name(&self, path: &Path) -> PathBuf {
        let Some(s) = self.stored(path) else { return path.to_path_buf() };
        let Ok(meta) = tokio::fs::metadata(path).await else { return path.to_path_buf() };
        if !meta.is_file() || meta.len() == s.size {
            return path.to_path_buf();
        }
        let to = crate::util::unique_path(path.to_path_buf());
        match tokio::fs::rename(path, &to).await {
            Ok(()) => {
                tracing::info!("这个名字对象存储里已经有别的素材在用，新下的改名成 {}", to.display());
                to
            }
            Err(e) => {
                tracing::warn!("新下的文件和对象存储里的重名，改名没成（{e}）：{}", path.display());
                path.to_path_buf()
            }
        }
    }

    /// 取回一条素材的文件（[`Core::hold`]）。素材不在了回一个空把手
    pub async fn hold_asset(&self, asset_id: i64) -> Result<Held> {
        if !self.storage.is_remote() {
            return Ok(Held::none());
        }
        match self.lib.get(asset_id)? {
            Some(a) => self.hold(&a.path).await,
            None => Ok(Held::none()),
        }
    }

    /// 播放、「下载到这台设备」用的限时地址。这个路径不在对象存储里（本地卷、还没传上去）回 None。
    /// 直接用密钥时是对象存储自己的预签名地址；经网关时是网关签的、和页面同一个域名的相对地址
    pub async fn file_url(&self, path: &Path, attach: bool) -> Result<Option<String>> {
        let Some(r) = self.storage.0.as_ref() else { return Ok(None) };
        let Some(s) = self.stored(path) else { return Ok(None) };
        let c = r.s3.config();
        let ttl = c.url_ttl.max(60);
        if !c.gateway {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
            return Ok(Some(r.s3.presign_get(&s.key, ttl, attach.then_some(name))));
        }
        let k = (s.key.clone(), attach);
        if let Some((u, until)) = r.urls.lock().unwrap().get(&k) {
            if Instant::now() < *until {
                return Ok(Some(u.clone()));
            }
        }
        let u = r.s3.gateway_sign(&s.key, ttl, attach).await?;
        let mut m = r.urls.lock().unwrap();
        let now = Instant::now();
        m.retain(|_, v| v.1 > now);
        // 记到有效期的一半：给出去的地址至少还能用另一半时间
        m.insert(k, (u.clone(), now + Duration::from_secs(ttl / 2)));
        Ok(Some(u))
    }

    /// 给这台服务器上的工具直接读对象存储用的地址（ffprobe 看编码：只读它要的那几段，不用把整个文件取回临时盘）。
    /// 不在对象存储里回 None
    pub fn tool_url(&self, path: &Path) -> Option<String> {
        let r = self.storage.0.as_ref()?;
        let s = self.stored(path)?;
        Some(r.s3.tool_url(&s.key, 900))
    }

    /// 从对象存储读这个文件（可以带 `Range`），回应原样交回。不在对象存储里回 None。
    /// 服务器给存下的网页这类不能直接交给限时地址的文件用：内容经服务器转一道，才带得上沙盒头
    pub async fn file_open(&self, path: &Path, range: Option<&str>) -> Result<Option<(Stored, reqwest::Response)>> {
        let Some(r) = self.storage.0.as_ref() else { return Ok(None) };
        let Some(s) = self.stored(path) else { return Ok(None) };
        let resp = r.s3.get(&s.key, range).await?;
        Ok(Some((s, resp)))
    }

    /// 删掉对象存储里的这一份和库里的记录（本地有没有不管）。没传完的分段上传一起放弃。本地卷什么都不做
    pub async fn file_delete(&self, path: &Path) -> Result<()> {
        let Some(r) = self.storage.0.clone() else { return Ok(()) };
        self.drop_stale_upload(&r, path).await;
        if let Some(s) = self.stored(path) {
            r.s3.delete(&s.key).await?;
            self.lib.with_db(|db| Ok(db.execute("DELETE FROM server_objects WHERE path = ?1", [path_text(path)])?))?;
        }
        r.held.lock().unwrap().remove(path);
        Ok(())
    }

    /// 清一遍取回临时盘的文件：没人用、放了够久的删掉（对象存储里确实有才删）。返回删了几个
    pub async fn storage_sweep(&self) -> usize {
        let Some(r) = self.storage.0.clone() else { return 0 };
        let keep = *r.keep.read().unwrap();
        let idle: Vec<PathBuf> = r.held.lock().unwrap().iter().filter(|(_, u)| u.users == 0 && u.last.elapsed() >= keep).map(|(p, _)| p.clone()).collect();
        let mut n = 0;
        for p in idle {
            let lock = Storage::lock_of(&r, &p);
            let _one = lock.lock().await;
            // 拿到锁以后再看一眼：这一会儿可能又有人来用了
            {
                let mut h = r.held.lock().unwrap();
                match h.get(&p) {
                    Some(u) if u.users == 0 && u.last.elapsed() >= keep => {
                        h.remove(&p);
                    }
                    _ => continue,
                }
            }
            // 封面留着当缓存（小）；别的只有对象存储里确实有、而且就是这一份（一样大）才删
            let Some(s) = self.stored(&p) else { continue };
            if p.starts_with(&self.paths.thumbs) || !tokio::fs::metadata(&p).await.is_ok_and(|m| m.len() == s.size) {
                continue;
            }
            if tokio::fs::remove_file(&p).await.is_ok() {
                n += 1;
                tracing::info!("临时盘上取回来的文件用完了，清掉：{}", p.display());
            }
        }
        n
    }

    /// 还在本地、没传上去的素材，一条条传（启动时、之后每隔几分钟）。返回传成了几条
    pub async fn stash_pending(&self) -> usize {
        if !self.storage.is_remote() {
            return 0;
        }
        let rows: Vec<(i64, String)> = self.lib.with_db(|db| Ok(db.prepare("SELECT id, path FROM assets")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|x| x.ok()).collect())).unwrap_or_default();
        let mut n = 0;
        for (id, path) in rows {
            let p = PathBuf::from(&path);
            if key_of(&self.paths, &p).is_none() || !p.is_file() {
                continue;
            }
            // 正在跑的下载任务自己会传（它还没到「完成」那一步）
            if self.jobs().iter().any(|j| j.state.is_active() && j.asset_id == Some(id)) {
                continue;
            }
            match self.stash(id, None).await {
                Ok(true) => n += 1,
                Ok(false) => {}
                Err(e) => tracing::warn!("素材 {id} 这次还是没传到对象存储：{e:#}"),
            }
        }
        n
    }

    /// 和桶里实际有的对一遍：库里记着、桶里没有的去掉记录（素材会显示成「文件不见了」）；库里记着、本地还留着一份的（上次没来得及清）清掉。
    /// 列不出来（连不上）就什么都不动
    pub async fn storage_reconcile(&self) -> Result<(usize, usize)> {
        let Some(r) = self.storage.0.clone() else { return Ok((0, 0)) };
        // 先读库里记的，再去列桶：反过来的话，列的那几秒里刚传完、刚记进库的对象不在列出来的结果里，会被当成「桶里没有」去掉记录
        let rows: Vec<(String, String, i64)> = self.lib.with_db(|db| Ok(db.prepare("SELECT path, key, size FROM server_objects")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.filter_map(|x| x.ok()).collect()))?;
        let mut have: HashMap<String, u64> = HashMap::new();
        for prefix in ["files/", "thumbs/"] {
            have.extend(r.s3.list(prefix).await?);
        }
        let (mut gone, mut cleaned) = (0, 0);
        for (path, key, size) in rows {
            let p = PathBuf::from(&path);
            if have.get(&key).copied() != Some(size as u64) {
                tracing::warn!("对象存储里没有 {key} 了（或者大小变了），去掉记录");
                self.lib.with_db(|db| Ok(db.execute("DELETE FROM server_objects WHERE path = ?1", [&path])?))?;
                gone += 1;
            } else if !p.starts_with(&self.paths.thumbs) && std::fs::metadata(&p).is_ok_and(|m| m.is_file() && m.len() == size as u64) && !r.held.lock().unwrap().contains_key(&p) {
                // 对象存储里有、本地也有一样大的一份、没人记着在用：上次传完没来得及删，或者取回来以后进程被结束了。
                // 大小不一样的不删：那是另一份内容（还没传上去的新文件），删了就没了
                if tokio::fs::remove_file(&p).await.is_ok() {
                    cleaned += 1;
                }
            }
        }
        // 没传完、文件也不在了的分段上传：让对象存储放掉
        let stale: Vec<String> = self.lib.with_db(|db| Ok(db.prepare("SELECT path FROM server_uploads")?.query_map([], |r| r.get(0))?.filter_map(|x| x.ok()).collect()))?;
        for path in stale {
            let p = PathBuf::from(&path);
            if !p.is_file() {
                self.drop_stale_upload(&r, &p).await;
            }
        }
        if gone > 0 {
            self.emit_library();
        }
        Ok((gone, cleaned))
    }

    /// 服务器启动以后调一次（本地卷什么都不做）：在后台对账、把上次没传完的接着传，然后一直转着清理取回来的文件、隔几分钟补传一次。
    /// 回的把手丢掉不会停；要停（测试、退出）调它的 `abort`
    pub fn storage_start(&self) -> Option<tokio::task::JoinHandle<()>> {
        let r = self.storage.0.clone()?;
        let core = self.clone();
        Some(tokio::spawn(async move {
            match r.s3.check().await {
                Ok(()) => tracing::info!("对象存储连上了：{} · {}", r.s3.config().provider, r.s3.config().bucket),
                Err(e) => tracing::error!("对象存储连不上（下完的文件会先留在本地，连上以后自动补传）：{e:#}"),
            }
            match core.storage_reconcile().await {
                Ok((gone, cleaned)) if gone + cleaned > 0 => tracing::info!("和对象存储对了一遍：{gone} 个文件那边已经没有了，清掉了 {cleaned} 个本地留着的副本"),
                Ok(_) => {}
                Err(e) => tracing::warn!("这次没能和对象存储对账：{e:#}"),
            }
            let mut last_retry = Instant::now() - Duration::from_secs(3600);
            loop {
                if last_retry.elapsed() >= Duration::from_secs(300) {
                    last_retry = Instant::now();
                    let n = core.stash_pending().await;
                    if n > 0 {
                        tracing::info!("补传了 {n} 条素材到对象存储");
                        core.emit_library();
                    }
                }
                core.storage_sweep().await;
                let keep = *r.keep.read().unwrap();
                tokio::time::sleep((keep / 4).clamp(Duration::from_millis(200), Duration::from_secs(30))).await;
            }
        }))
    }
}

/// 建表（`Core::open_server_with` 用对象存储时调）
pub(crate) fn ensure_schema(lib: &crate::library::Library) -> Result<()> {
    lib.with_db(|db| {
        db.execute_batch(SCHEMA)?;
        Ok(())
    })
}
