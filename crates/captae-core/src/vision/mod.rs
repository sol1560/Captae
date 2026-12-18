//! 搜画面：在素材库的搜索框里写一句话，找出画面里有它的镜头。只在本机算，画面不发给任何服务。
//!
//! 怎么做是 `work/1.0/spikes/s2/RESULT.md` 验证出来的（型号、精度、`ort` 的坑、分词、减平均向量、抽帧、量化、下限），各文件开头写了对应哪一节：
//!
//! | 文件 | 管什么 | 要不要 `vision` 特性 |
//! |---|---|---|
//! | [`manifest`] | 模型从哪下：清单、下载、核对、断点续传、取消 | 不要 |
//! | [`external`] | 下完以后把模型改存成外部数据格式 | 不要 |
//! | `model` | 图、文两个塔（ONNX Runtime）、图片预处理、分词 | **要** |
//! | `runtime` | Linux / Windows 上 ONNX Runtime 的动态库在哪 | 要 |
//! | [`frames`] | 一条视频看哪几帧（镜头、每 30 秒补一帧、上限）、怎么截 | 不要 |
//! | [`quant`] | 向量量化成 int8（一帧 772 字节） | 不要 |
//! | [`store`] | 素材库里的表：向量、每条素材看过没有、开关 | 不要 |
//! | [`index`] | 后台队列：一条条看素材，空闲时做，能暂停、关掉、重新来过，退出重开接着做 | 不要（算向量的那一步要） |
//! | [`search`] | 查询：减语言平均向量、打分、两道门、按素材分组 | 不要 |
//! | [`selfcheck`] | 模型自检：下好以后拿固定输入算一遍和参考向量比，算不对就不用它 | 不要（算的那一步要） |
//!
//! **精度按平台选**（[`Precision`]）：macOS 用 int8，Linux、Windows 用 fp16。2026-12-03 在四台机器上量过：int8 的模型只在 macOS 上算得对，
//! 别的平台上图片向量和 fp32 的余弦只有 0.65–0.91，建出来的索引搜不出东西；fp16 在各平台上都对（`docs/DESIGN.md` 6.3 有表）。
//!
//! 不开 `vision` 特性（手机端、`default-features = false` 的 `captae-api`）时照样编：状态里 `available` 是假的，搜不出画面，别的不受影响。
//! 给各个入口的操作在 [`crate::ops::vision`]。

pub mod external;
pub mod frames;
pub mod index;
pub mod manifest;
#[cfg(feature = "vision")]
pub mod model;
pub mod quant;
#[cfg(feature = "vision")]
pub mod runtime;
pub mod search;
pub mod selfcheck;
pub mod store;
// 用 S2 的测试集在正式实现上重算命中率（要真模型，没有就跳过）
#[cfg(all(test, feature = "vision"))]
mod eval_tests;

use crate::library::Asset;
use crate::{tr, Core, Event};
use anyhow::{anyhow, Result};
use manifest::Manifest;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// 向量有多少维
pub const DIM: usize = 768;

/// 强制选精度的环境变量：`int8` 或 `fp16`（测试和排查用；不认识的值当没设）
pub const PRECISION_ENV: &str = "CAPTAE_VISION_PRECISION";

/// 模型用哪种精度。两种各有自己的一组模型文件（`manifest.json`）、平均向量（`data/mean_*_<精度>.f32`）和素材库里记的名字，互不通用
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precision {
    /// 量化成 8 位整数的：小（共 412 MB）、快。只在 macOS 上算得对
    Int8,
    /// 半精度浮点的：共 785 MB，在各平台上算出来和 fp32 一样（余弦 0.9996 以上）
    Fp16,
}

impl Precision {
    pub const ALL: [Precision; 2] = [Precision::Int8, Precision::Fp16];

    /// 这个平台正式用哪种：macOS 用 int8（S2 和第 2 阶段 C 的命中率都是在它上面量的），别的用 fp16。
    /// 为什么不都用 fp16：大一倍，在 CPU 上还慢两成、内存多；为什么 Linux、Windows 不用 fp32：下载 1.5 GB，只快一成
    pub const fn platform() -> Precision {
        if cfg!(target_os = "macos") {
            Precision::Int8
        } else {
            Precision::Fp16
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Precision::Int8 => "int8",
            Precision::Fp16 => "fp16",
        }
    }

    pub fn parse(s: &str) -> Option<Precision> {
        Precision::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(s.trim()))
    }

    /// 现在用哪种：设了 [`PRECISION_ENV`] 用它说的，没设用这个平台的。整个进程里只定一次（中途换会让模型文件、平均向量、素材库里的名字对不上）
    pub fn current() -> Precision {
        static NOW: std::sync::OnceLock<Precision> = std::sync::OnceLock::new();
        *NOW.get_or_init(|| match std::env::var(PRECISION_ENV) {
            Ok(v) if !v.trim().is_empty() => Precision::parse(&v).unwrap_or_else(|| {
                tracing::warn!("{PRECISION_ENV}={v} 不认识（只认 int8、fp16），照这个平台的用 {}", Precision::platform().name());
                Precision::platform()
            }),
            _ => Precision::platform(),
        })
    }

    /// 清单里的型号名字：型号 / 精度
    pub const fn model(self) -> &'static str {
        match self {
            Precision::Int8 => "siglip2-base-patch16-224/int8",
            Precision::Fp16 => "siglip2-base-patch16-224/fp16",
        }
    }

    /// 素材库里记的「这些向量是用什么算的」：型号 / 精度 / 量化办法。三样里换了哪一样，这个名字都要跟着换，
    /// 换了以后旧的向量不再参与查询，素材一条条重新看（S2 第 13 节：int8 和 fp32 的图片塔算出来的向量余弦只有 0.98，不能混在一个库里比）。
    /// 所以把素材库从 Mac 搬到 Windows（int8 → fp16）以后画面会重新看一遍
    pub const fn tag(self) -> &'static str {
        match self {
            Precision::Int8 => "siglip2-base-patch16-224/int8/q8-1",
            Precision::Fp16 => "siglip2-base-patch16-224/fp16/q8-1",
        }
    }
}

/// 现在这种精度在素材库里记的名字（[`Precision::tag`]）
pub fn model_tag() -> &'static str {
    Precision::current().tag()
}

/// 查询的话最多看多少个字符（再长也会被分词截到 64 个词）
#[cfg(feature = "vision")]
const MAX_QUERY_CHARS: usize = 400;

/// 两个塔闲了这么久放掉（下次搜索再花 0.6 秒加载文字塔）
#[cfg(feature = "vision")]
const IDLE: std::time::Duration = std::time::Duration::from_secs(600);

/// 搜画面的状态（给界面）：开没开、模型在不在、看到第几条
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Status {
    /// 开关。没设过时：桌面端开（模型下了才真的开始看），服务器模式关
    pub enabled: bool,
    /// 这个程序算不算得了向量（编的时候带没带 `vision`、Linux / Windows 上找不找得到 ONNX Runtime 的库）
    pub available: bool,
    pub model: ModelStatus,
    /// 看过的素材数、要看的素材一共多少（视频和图片）
    pub indexed: u64,
    pub total: u64,
    /// 记下了多少帧
    pub frames: u64,
    pub paused: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ModelStatus {
    /// 界面上的名字
    pub name: String,
    /// 要下载多少字节
    pub bytes: u64,
    pub have: bool,
    /// 正在下载时的进度
    pub downloading: Option<Downloading>,
    /// 上一次没下成的原因（再点下载、下成了就清掉）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// 模型在、但在这台电脑上用不了的原因：自检没过（算出来的和参考差得太多），或者自检没做成（模型加载不了）。
    /// 有它的时候不建索引、不出画面结果，别的搜索照常
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unusable: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Downloading {
    pub done: u64,
    pub total: u64,
}

/// 一次搜画面的结果：`status` 是当时的状态（界面据此决定在这一组的位置上显示结果还是一行状态），`total` 是过了两道门的帧数
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub status: Status,
    pub total: usize,
    pub groups: Vec<FoundGroup>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoundGroup {
    pub asset: Asset,
    pub hits: Vec<FoundHit>,
    /// 这条素材里还有几帧没列出来
    pub more: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct FoundHit {
    /// 第几秒（图片素材是 0，界面不显示）
    pub at: f64,
    /// 这一帧的小图
    pub thumb: PathBuf,
    /// 相似度（余弦）。界面不显示，AI 助手拿去参考
    pub score: f32,
}

struct Dl {
    progress: Arc<manifest::Progress>,
    total: u64,
    cancel: CancellationToken,
}

/// `Core` 里搜画面的那一份状态
#[derive(Default)]
pub struct State {
    dl: Mutex<Option<Dl>>,
    dl_error: Mutex<Option<String>>,
    /// 另一份清单（`CAPTAE_VISION_MANIFEST` 是 http 地址时下载前读到的）
    manifest: Mutex<Option<Manifest>>,
    /// 读进内存的向量；素材库里的版本号变了才重读
    cache: Mutex<Option<Arc<store::Loaded>>>,
    #[cfg(feature = "vision")]
    embedder: Mutex<Option<Arc<model::Embedder>>>,
    /// 叫醒后台队列（开关变了、模型下好了、重新来过）
    pub(crate) wake: tokio::sync::Notify,
    /// 正在看哪条素材（没在看是 None）
    pub(crate) current: Mutex<Option<i64>>,
    /// 「重新来过」了几次：正在看的那条素材发现它变了就丢掉重来（[`rebuild`]）
    pub(crate) epoch: std::sync::atomic::AtomicU64,
    /// 测试时换掉「抽帧 + 算向量」那一步；设了以后当作模型在、算得了
    pub(crate) backend: Mutex<Option<Arc<dyn index::Backend>>>,
    /// 上次发出去的状态（一样的不重发）
    last: Mutex<Option<Status>>,
    /// 模型自检在这个进程里的结论（[`ensure_checked`] 写）
    check: Mutex<Checked>,
    /// 同一时间只做一遍自检
    #[cfg(feature = "vision")]
    check_run: tokio::sync::Mutex<()>,
}

/// 自检在这个进程里的结论。两个都空：还没核对过（素材库旁边可能有上次记下的，[`status`] 先照它显示）
#[derive(Default)]
struct Checked {
    /// 核对过的记录：运行库、精度、模型都和现在的一样
    record: Option<selfcheck::Record>,
    /// 没做成的原因（模型加载不了）。不记到文件里，下次启动再试
    error: Option<String>,
    /// 没做成是运行库加载不了（Windows 缺 VC++ 运行库这类）：原因原样显示，不说成「模型自检没做成」
    runtime: bool,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("vision::State")
    }
}

/// 模型放在哪：数据目录的 `models/vision/`
pub fn model_dir(core: &Core) -> PathBuf {
    core.paths.data.join("models").join("vision")
}

/// 抽出来的小图放在哪：缩略图目录的 `frames/<素材编号>/<第几毫秒>.jpg`（缩略图目录界面本来就读得到）
pub fn frames_dir(core: &Core) -> PathBuf {
    core.paths.thumbs.join("frames")
}

/// 某条素材某一帧的小图
pub fn frame_path(core: &Core, asset: i64, at_ms: i64) -> PathBuf {
    frames_dir(core).join(asset.to_string()).join(format!("{at_ms}.jpg"))
}

/// 现在用的清单：下载前读到的那一份 → `CAPTAE_VISION_MANIFEST` 指的本机文件 → 编进程序的
fn manifest_now(core: &Core) -> Manifest {
    if let Some(m) = core.vision.manifest.lock().unwrap().clone() {
        return m;
    }
    if let Some(p) = std::env::var_os(manifest::MANIFEST_ENV).map(PathBuf::from).filter(|p| p.is_file()) {
        if let Some(m) = std::fs::read_to_string(&p).ok().and_then(|t| Manifest::parse(&t, Precision::current()).ok()) {
            return m;
        }
    }
    Manifest::builtin()
}

/// ONNX Runtime 的动态库另外去哪找（Linux、Windows）：附带程序的目录、模型目录的 runtime/
#[cfg(feature = "vision")]
fn lib_dirs(core: &Core) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = core.toolbox().sidecar_dir.into_iter().collect();
    v.push(model_dir(core).join("runtime"));
    v
}

/// 这个程序算不算得了向量
pub fn available(core: &Core) -> bool {
    if core.vision.backend.lock().unwrap().is_some() {
        return true;
    }
    #[cfg(feature = "vision")]
    {
        model::runtime_available(&lib_dirs(core))
    }
    #[cfg(not(feature = "vision"))]
    {
        false
    }
}

/// 模型在不在
pub fn have_model(core: &Core) -> bool {
    core.vision.backend.lock().unwrap().is_some() || manifest::have(&model_dir(core), &manifest_now(core))
}

/// 开关：没设过时桌面端开、服务器模式关（小 VPS 上建画面索引很吃 CPU）
pub fn enabled(core: &Core) -> bool {
    match store::meta_get(&core.lib, "enabled").ok().flatten().as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => !core.server_mode(),
    }
}

pub fn paused(core: &Core) -> bool {
    store::meta_get(&core.lib, "paused").ok().flatten().as_deref() == Some("1")
}

/// 现在的状态
pub fn status(core: &Core) -> Status {
    let m = manifest_now(core);
    let have = have_model(core);
    let downloading = core.vision.dl.lock().unwrap().as_ref().map(|d| Downloading { done: d.progress.done.load(Ordering::Relaxed).min(d.total), total: d.total });
    let (indexed, total, frames) = store::counts(&core.lib, model_tag()).unwrap_or((0, 0, 0));
    Status {
        enabled: enabled(core),
        available: available(core),
        model: ModelStatus { name: m.title.clone(), bytes: m.bytes(), have, downloading, error: core.vision.dl_error.lock().unwrap().clone(), unusable: if have { unusable(core) } else { None } },
        // 模型不在时什么都没看过（别的型号留下的不算）
        indexed: if have { indexed } else { 0 },
        total,
        frames: if have { frames } else { 0 },
        paused: paused(core),
    }
}

/// 状态变了就发事件（`frame_index`）。和上次发的一样时不发
pub fn tell(core: &Core) -> Status {
    let st = status(core);
    let mut last = core.vision.last.lock().unwrap();
    if last.as_ref() != Some(&st) {
        *last = Some(st.clone());
        core.emit(Event::FrameIndex { status: st.clone() });
    }
    st
}

/// 开始下载模型（已经在下、已经有了就什么都不做）。马上回来，进度从状态里读
pub fn download(core: &Core) -> Result<()> {
    if !available(core) {
        return Err(anyhow!(tr!("这个版本的 Captae 还不能搜画面")));
    }
    if have_model(core) {
        return Ok(());
    }
    let (progress, cancel) = {
        let mut g = core.vision.dl.lock().unwrap();
        if g.is_some() {
            return Ok(());
        }
        let d = Dl { progress: Arc::new(manifest::Progress::default()), total: manifest_now(core).bytes(), cancel: CancellationToken::new() };
        let r = (d.progress.clone(), d.cancel.clone());
        *g = Some(d);
        r
    };
    *core.vision.dl_error.lock().unwrap() = None;
    let c = core.clone();
    tokio::spawn(async move {
        // 进度每 400 毫秒说一次
        let ticker = {
            let c = c.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    tell(&c);
                }
            })
        };
        let http = c.http();
        let r = async {
            let m = Manifest::resolve(&http).await?;
            if let Some(d) = c.vision.dl.lock().unwrap().as_mut() {
                d.total = m.bytes();
            }
            *c.vision.manifest.lock().unwrap() = Some(m.clone());
            manifest::download(&http, &m, &model_dir(&c), progress, cancel).await
        }
        .await;
        ticker.abort();
        *c.vision.dl.lock().unwrap() = None;
        match r {
            Ok(()) => {
                tracing::info!("搜画面的模型下好了");
                // 第一次用之前先自检：这台电脑上算不对的话，状态里马上说明，不等后台队列轮到
                *c.vision.check.lock().unwrap() = Checked::default();
                tell(&c);
                ensure_checked(&c).await;
            }
            Err(e) if e.is::<manifest::Cancelled>() => tracing::info!("搜画面的模型：下载取消了"),
            Err(e) => {
                tracing::warn!("搜画面的模型没下成：{e:#}");
                *c.vision.dl_error.lock().unwrap() = Some(e.to_string());
            }
        }
        tell(&c);
        c.vision.wake.notify_one();
    });
    tell(core);
    Ok(())
}

/// 取消正在进行的下载（下到一半的留着，下次接着下）
pub fn cancel_download(core: &Core) {
    if let Some(d) = core.vision.dl.lock().unwrap().as_ref() {
        d.cancel.cancel();
    }
}

/// 删掉模型。记下的画面留着（再下回来不用重看）；正在下就先取消
pub fn delete_model(core: &Core) {
    cancel_download(core);
    #[cfg(feature = "vision")]
    {
        *core.vision.embedder.lock().unwrap() = None;
    }
    manifest::remove(&model_dir(core), &manifest_now(core));
    selfcheck::forget(&model_dir(core));
    *core.vision.check.lock().unwrap() = Checked::default();
}

/// 模型在、但在这台电脑上用不了时的那句原因（给状态）。只看记下的结论，不在这里算：
/// 这个进程里核对过的 → 没做成的原因 → 模型目录里上次记下的（运行库换没换要加载了才知道，先照它显示，真用之前 [`ensure_checked`] 会核对）
fn unusable(core: &Core) -> Option<String> {
    if core.vision.backend.lock().unwrap().is_some() {
        return None;
    }
    let rec = {
        let g = core.vision.check.lock().unwrap();
        if let Some(e) = &g.error {
            return Some(if g.runtime { e.clone() } else { tr!("模型自检没做成：{why}", why = e) });
        }
        g.record.clone()
    };
    let dir = model_dir(core);
    let rec = rec.or_else(|| selfcheck::load(&dir).filter(|r| r.matches_model(Precision::current().model(), manifest::ready_at(&dir))))?;
    (!rec.ok).then(|| tr!("模型自检没过（图片 {image}，文字 {text}）", image = crate::i18n::decimal(rec.image as f64, 3), text = crate::i18n::decimal(rec.text as f64, 3)))
}

/// 自检在这个进程里有结论了没有：`Some(true)` 过了，`Some(false)` 没过或者没做成，`None` 还没核对
fn checked(core: &Core) -> Option<bool> {
    if core.vision.backend.lock().unwrap().is_some() {
        return Some(true);
    }
    let g = core.vision.check.lock().unwrap();
    if g.error.is_some() {
        return Some(false);
    }
    g.record.as_ref().map(|r| r.ok)
}

/// 模型能不能用：自检核对过、而且过了（后台队列每一帧都问一次，只看内存里的结论）
pub fn usable(core: &Core) -> bool {
    checked(core) == Some(true)
}

/// 模型自检：模型下好以后、第一次用之前，拿程序里自带的固定输入各算一遍，和随程序带的参考向量比（[`selfcheck`]）。
/// 结论记在模型目录里（连同运行库、精度），对得上就不重算，所以平时只是读一个小文件；要算的时候两个塔都要加载，一两秒。
/// 回能不能用。没过、没做成时状态里有一句原因（[`ModelStatus::unusable`]），不建索引、不出画面结果
pub async fn ensure_checked(core: &Core) -> bool {
    if let Some(ok) = checked(core) {
        return ok;
    }
    #[cfg(not(feature = "vision"))]
    {
        false
    }
    #[cfg(feature = "vision")]
    {
        let _one = core.vision.check_run.lock().await;
        if let Some(ok) = checked(core) {
            return ok;
        }
        if !have_model(core) || !available(core) {
            return false;
        }
        let dir = model_dir(core);
        let run = match embedder(core) {
            Ok(e) => tokio::task::spawn_blocking(move || -> Result<selfcheck::Record> {
                let key = selfcheck::Key { model: Precision::current().model().to_string(), runtime: e.runtime()?, ready_at: manifest::ready_at(&dir) };
                let r = selfcheck::ensure(&dir, &key, || selfcheck::measure(&e))?;
                if r.ok {
                    // 图片塔先放掉：命令行、MCP 这些只查不建索引的进程用不着它（没有人替它们放闲着的塔）；文字塔留着，多半马上要查
                    e.release_image();
                } else {
                    // 用不了的模型不占着内存
                    e.release_idle(std::time::Duration::ZERO);
                }
                Ok(r)
            })
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r),
            Err(e) => Err(e),
        };
        let ok = match run {
            Ok(r) => {
                if r.ok {
                    tracing::info!("搜画面：模型自检过了（{}；图片 {:.4}，文字 {:.4}）", r.model, r.image, r.text);
                } else {
                    tracing::warn!("搜画面：模型自检没过，这台电脑上 {} 算不对（图片 {:.4}，要 {} 以上；文字 {:.4}，要 {} 以上；{}）。不建画面索引", r.model, r.image, selfcheck::MIN_IMAGE, r.text, selfcheck::MIN_TEXT, r.runtime);
                }
                let ok = r.ok;
                core.vision.check.lock().unwrap().record = Some(r);
                ok
            }
            Err(e) => {
                tracing::warn!("搜画面：模型自检没做成：{e:#}");
                // 运行库加载不了时那句话已经说清楚了（缺 VC++ 运行库就说去装，model::load_failure），原样给状态
                let rt = model::runtime_error();
                let mut g = core.vision.check.lock().unwrap();
                g.runtime = rt.is_some();
                g.error = Some(rt.unwrap_or_else(|| e.to_string()));
                false
            }
        };
        tell(core);
        ok
    }
}

/// 重新来过：清掉记下的全部画面和小图，从头再看
pub fn rebuild(core: &Core) -> Result<()> {
    // 先让正在看的那一条知道：它前半截截好的小图马上要被下面删掉，不能再当成看完了存进去
    // （原来它接着截剩下的、最后把全部帧记成看完，前半截的命中在搜索结果里就永远没有图）
    core.vision.epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    store::clear(&core.lib)?;
    let _ = std::fs::remove_dir_all(frames_dir(core));
    *core.vision.cache.lock().unwrap() = None;
    Ok(())
}

/// 界面上的几个动作（`frame_index_set`）：enable / pause（`on`）、download、cancel、delete、rebuild。回动作以后的状态
pub fn set(core: &Core, action: &str, on: Option<bool>) -> Result<Status> {
    match action {
        "enable" => store::meta_set(&core.lib, "enabled", if on.unwrap_or(true) { "1" } else { "0" })?,
        "pause" => store::meta_set(&core.lib, "paused", if on.unwrap_or(true) { "1" } else { "0" })?,
        "download" => download(core)?,
        "cancel" => cancel_download(core),
        "delete" => delete_model(core),
        "rebuild" => rebuild(core)?,
        other => return Err(anyhow!("frame_index_set: unknown action {other}")),
    }
    core.vision.wake.notify_one();
    Ok(tell(core))
}

/// 算向量的东西（两个塔用到时才加载）
#[cfg(feature = "vision")]
pub fn embedder(core: &Core) -> Result<Arc<model::Embedder>> {
    let files = model::Files::in_dir(&model_dir(core), Precision::current());
    let mut g = core.vision.embedder.lock().unwrap();
    if let Some(e) = g.as_ref().filter(|e| *e.files() == files) {
        return Ok(e.clone());
    }
    if !manifest::have(&model_dir(core), &manifest_now(core)) {
        return Err(anyhow!(tr!("搜画面的模型还没下载")));
    }
    let e = Arc::new(model::Embedder::new(files, lib_dirs(core)));
    *g = Some(e.clone());
    Ok(e)
}

/// 放掉闲了十分钟以上的塔（后台队列隔一阵调一次）：文字塔加分词器约 540 MB、图片塔约 200 MB，不搜、不建索引时不占着
pub(crate) fn release_idle(core: &Core) {
    #[cfg(feature = "vision")]
    if let Some(e) = core.vision.embedder.lock().unwrap().as_ref() {
        e.release_idle(IDLE);
    }
    #[cfg(not(feature = "vision"))]
    let _ = core;
}

/// 读进内存的向量：素材库里的版本号没变就用上次读的
pub fn loaded(core: &Core) -> Result<Arc<store::Loaded>> {
    let gen = store::gen(&core.lib)?;
    if let Some(l) = core.vision.cache.lock().unwrap().as_ref().filter(|l| l.gen == gen && l.model == model_tag()) {
        return Ok(l.clone());
    }
    let l = Arc::new(store::load(&core.lib, model_tag())?);
    *core.vision.cache.lock().unwrap() = Some(l.clone());
    Ok(l)
}

/// 查询的话算成向量（转小写、分词、过文字塔、减同语言平均向量的一半、归一化）
#[cfg(feature = "vision")]
async fn query_vector(core: &Core, text: &str) -> Result<Vec<f32>> {
    let e = embedder(core)?;
    let q: String = text.chars().take(MAX_QUERY_CHARS).collect();
    let lang = search::lang_of(&q);
    let mut v = tokio::task::spawn_blocking(move || e.text(&q)).await??;
    search::debias(&mut v, lang, Precision::current());
    Ok(v)
}

/// 按一句话查画面。`kind`：素材库顶上的类型筛选（video / image；别的类型没有画面可搜）。`per`：每条素材给几帧。
/// 模型没下、开关关着、这个程序算不了、模型自检没过时不报错：`groups` 是空的，`status` 说明原因
pub async fn find(core: &Core, q: &str, kind: Option<&str>, per: usize) -> Result<Found> {
    let st = status(core);
    let text = q.trim();
    let empty = |st: Status| Found { status: st, total: 0, groups: vec![] };
    if text.is_empty() || !st.enabled || !st.available || !st.model.have || kind.is_some_and(|k| k != "video" && k != "image") {
        return Ok(empty(st));
    }
    #[cfg(not(feature = "vision"))]
    {
        let _ = per;
        Ok(empty(st))
    }
    #[cfg(feature = "vision")]
    {
        // 还没自检过就先自检（桌面端后台队列一般已经做过；命令行、MCP 的进程在这里读一下记录）。没过：不出画面结果
        if !ensure_checked(core).await {
            return Ok(empty(status(core)));
        }
        let v = query_vector(core, text).await?;
        Ok(find_by_vector(core, st, &v, search::lang_of(text), kind, per))
    }
}

/// 拿着算好的查询向量去比（[`find`] 的后半段；测试里不用模型也能走到）
pub fn find_by_vector(core: &Core, st: Status, v: &[f32], lang: search::Lang, kind: Option<&str>, per: usize) -> Found {
    let Ok(l) = loaded(core) else { return Found { status: st, total: 0, groups: vec![] } };
    let hits = search::gate(&search::scores(&l, v), lang);
    // 命中的素材读出来（被删了的、类型不对的不要）
    let mut assets: std::collections::HashMap<i64, Option<Asset>> = Default::default();
    let mut get = |id: i64| assets.entry(id).or_insert_with(|| core.lib.get(id).ok().flatten().filter(|a| kind.is_none_or(|k| a.kind == k))).clone();
    let (total, groups) = search::group(&l, &hits, per.clamp(1, 24), |id| get(id).is_some());
    let groups = groups
        .into_iter()
        .filter_map(|g| {
            let asset = get(g.asset)?;
            let hits = g.hits.iter().map(|(at_ms, score)| FoundHit { at: *at_ms as f64 / 1000.0, thumb: frame_path(core, g.asset, *at_ms), score: (score * 1000.0).round() / 1000.0 }).collect();
            Some(FoundGroup { asset, hits, more: g.more })
        })
        .collect();
    Found { status: st, total, groups }
}
